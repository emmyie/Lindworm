//! Draws the tiles of maps. The shader places them itself, from a texture that says which tile is
//! in which place. That texture stays on the graphics card while the map stays the same, so a
//! picture of a large map costs next to nothing to put together.

use std::ops::Range;

use lindworm_draw::{Shape, Tiles};

/// How many places are next to each other in their texture. The same as in the shader.
const PLACES_IN_ROW: u32 = 2048;
/// The same for what tiles look like, which take [`TEXELS`] each.
const LOOKS_IN_ROW: u32 = 256;
/// A [`Shape`] is this many texels of four numbers.
const TEXELS: u32 = (size_of::<Shape>() / 16) as u32;

/// How the graphics card gets from a layer of the world to pixels.
pub(crate) struct View {
    pub camera: [f32; 2],
    /// The middle of the viewport in pixels.
    pub middle: [f32; 2],
    /// Pixels for a unit of the world. Negative upwards, as pixels count down.
    pub scale: [f32; 2],
}

/// The tiles of one place, row by row. It has as many places as fit into one texture.
pub(crate) struct Piece {
    /// Which of the kept textures has them.
    pub kept: usize,
    /// The places of the whole field that are in it.
    pub places: Range<u32>,
}

struct Kept {
    /// The id of the field and the first of its places.
    of: (u64, u32),
    /// The version of the field that the places are of.
    version: u64,
    places: wgpu::Texture,
    looks: wgpu::Texture,
    placing: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// What the two hold, so that they are only written when it changes.
    looks_written: Vec<Shape>,
    placing_written: [u32; 20],
    is_used: bool,
    /// The picture that is being drawn has its field, so it is not for another one.
    is_expected: bool,
}

pub(crate) struct TilePainter {
    pipeline: wgpu::RenderPipeline,
    /// The same, for a layer in which something glows.
    pipeline_with_light: wgpu::RenderPipeline,
    group: wgpu::BindGroupLayout,
    kept: Vec<Kept>,
    /// How often places were written.
    #[cfg(test)]
    pub written: usize,
}

impl TilePainter {
    /// `shapes` is what the shapes are bound with, and the targets are those of shapes.
    pub fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        shapes: &wgpu::BindGroupLayout,
        [color, light]: [wgpu::ColorTargetState; 2],
    ) -> TilePainter {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty,
            count: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let numbers = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let entries = [entry(0, uniform), entry(1, numbers), entry(2, numbers)];
        let group = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tiles"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tiles"),
            bind_group_layouts: &[Some(shapes), Some(&group)],
            immediate_size: 0,
        });
        let new = |entry_point, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tiles"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("tile_vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = new("fragment", &[Some(color.clone())]);
        let pipeline_with_light = new("fragment_with_light", &[Some(color), Some(light)]);
        TilePainter {
            pipeline,
            pipeline_with_light,
            group,
            kept: Vec::new(),
            #[cfg(test)]
            written: 0,
        }
    }

    /// Call it before each picture. It lets go of what the last one did not use.
    pub fn begin(&mut self) {
        self.kept.retain_mut(|kept| std::mem::take(&mut kept.is_used));
        self.kept.iter_mut().for_each(|kept| kept.is_expected = false);
    }

    /// Call it for all tiles of a picture before any is placed. A field that changed or is new
    /// then takes no textures that another one still needs.
    pub fn expect(&mut self, tiles: &Tiles) {
        let id = tiles.field.id();
        self.kept
            .iter_mut()
            .filter(|kept| kept.of.0 == id)
            .for_each(|kept| kept.is_expected = true);
    }

    /// Puts the tiles of a layer onto the graphics card, or finds that they are there. `looks`
    /// is what they look like in pixels, each with its center counted from the middle of its
    /// cell.
    pub fn place(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tiles: &Tiles,
        looks: &[Shape],
        view: &View,
    ) -> Vec<Piece> {
        // Counted in u64 first, because the product can overflow a u32.
        let most = u64::from(device.limits().max_texture_dimension_2d) * u64::from(PLACES_IN_ROW);
        let most = u32::try_from(most).unwrap_or(u32::MAX);
        let all = tiles.field.places.len() as u32;
        (0..all)
            .step_by(most as usize)
            .map(|from| {
                let places = from..all.min(from.saturating_add(most));
                let kept = self.find(device, queue, tiles, places.clone(), looks.len() as u32);
                let found = &mut self.kept[kept];
                if found.looks_written != looks {
                    write_looks(queue, &found.looks, looks);
                    found.looks_written.clear();
                    found.looks_written.extend_from_slice(looks);
                }
                let wanted = placing(tiles, view, from);
                if found.placing_written != wanted {
                    queue.write_buffer(&found.placing, 0, bytemuck::cast_slice(&wanted));
                    found.placing_written = wanted;
                }
                Piece { kept, places }
            })
            .collect()
    }

    /// Textures with these places, with room for this many looks.
    fn find(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        tiles: &Tiles,
        places: Range<u32>,
        looks: u32,
    ) -> usize {
        let of = (tiles.field.id(), places.start);
        let size = |count: u32, in_row: u32| count.div_ceil(in_row).max(1);
        let [rows, look_rows] =
            [size(places.len() as u32, PLACES_IN_ROW), size(looks, LOOKS_IN_ROW)];
        let fits = |kept: &Kept| {
            !kept.is_used && kept.places.height() >= rows && kept.looks.height() >= look_rows
        };
        // The same places as before, or textures that nobody uses, or new ones.
        let same = self.kept.iter().position(|kept| kept.of == of && fits(kept));
        let free = |kept: &Kept| fits(kept) && !kept.is_expected;
        let found = same.or_else(|| self.kept.iter().position(free));
        let found = found.unwrap_or_else(|| {
            self.kept.push(self.make(device, rows, look_rows));
            self.kept.len() - 1
        });
        let kept = &mut self.kept[found];
        kept.is_used = true;
        let version = tiles.field.version();
        if same.is_none() || kept.version != version {
            (kept.of, kept.version) = (of, version);
            let range = places.start as usize..places.end as usize;
            write_places(queue, &kept.places, &tiles.field.places[range]);
            #[cfg(test)]
            {
                self.written += 1;
            }
        }
        found
    }

    fn make(&self, device: &wgpu::Device, rows: u32, look_rows: u32) -> Kept {
        let texture = |size: [u32; 2], format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tiles"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let places = texture([PLACES_IN_ROW, rows], wgpu::TextureFormat::R32Uint);
        let looks = texture([LOOKS_IN_ROW * TEXELS, look_rows], wgpu::TextureFormat::Rgba32Uint);
        let placing = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tiles"),
            size: size_of::<[u32; 20]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let views = [&places, &looks].map(|texture| texture.create_view(&Default::default()));
        let entries = [
            wgpu::BindGroupEntry { binding: 0, resource: placing.as_entire_binding() },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&views[1]),
            },
        ];
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tiles"),
            layout: &self.group,
            entries: &entries,
        });
        let (looks_written, placing_written) = (Vec::new(), [0; 20]);
        Kept {
            of: (0, 0),
            version: 0,
            places,
            looks,
            placing,
            bind,
            looks_written,
            placing_written,
            is_used: false,
            is_expected: false,
        }
    }

    /// Draws some places of a piece, with what the shapes are bound with.
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass,
        shapes: &wgpu::BindGroup,
        kept: usize,
        places: Range<u32>,
        has_light: bool,
    ) {
        pass.set_pipeline(if has_light { &self.pipeline_with_light } else { &self.pipeline });
        pass.set_bind_group(0, shapes, &[]);
        pass.set_bind_group(1, &self.kept[kept].bind, &[]);
        pass.draw(places.start * 6..places.end * 6, 0..1);
    }
}

/// The numbers of the `Placing` of the shader, in its order.
fn placing(tiles: &Tiles, view: &View, from: u32) -> [u32; 20] {
    let places = &tiles.places;
    let number = f32::to_bits;
    let whole = |steps: i64| steps as i32 as u32;
    let offset = [0, 1].map(|axis| places.origin[axis] - view.camera[axis]);
    [
        number(offset[0]),
        number(offset[1]),
        number(places.step[0]),
        number(places.step[1]),
        number(places.turn[0]),
        number(places.turn[1]),
        number(view.middle[0]),
        number(view.middle[1]),
        number(view.scale[0]),
        number(view.scale[1]),
        0,
        0,
        whole(places.first[0]),
        whole(places.first[1]),
        whole(places.across),
        whole(places.down),
        tiles.field.width,
        whole(places.shift),
        from,
        0,
    ]
}

/// Browsers copy rows at once if they are whole blocks of 256 bytes.
const BLOCK: usize = 256;

/// Writes the places into the first rows of their texture.
fn write_places(queue: &wgpu::Queue, texture: &wgpu::Texture, places: &[u32]) {
    let in_row = PLACES_IN_ROW as usize;
    let whole = places.len() / in_row * in_row;
    write(queue, texture, 0, [PLACES_IN_ROW, (whole / in_row) as u32], &places[..whole]);
    let mut rest = places[whole..].to_vec();
    rest.resize(rest.len().next_multiple_of(BLOCK / size_of::<u32>()), 0);
    write(queue, texture, (whole / in_row) as u32, [rest.len() as u32, 1], &rest);
}

fn write_looks(queue: &wgpu::Queue, texture: &wgpu::Texture, looks: &[Shape]) {
    let in_row = LOOKS_IN_ROW as usize;
    // Eight of them are three blocks.
    let mut all = looks.to_vec();
    all.resize(all.len().next_multiple_of(8), bytemuck::Zeroable::zeroed());
    for (row, looks) in (0..).zip(all.chunks(in_row)) {
        write(queue, texture, row, [looks.len() as u32 * TEXELS, 1], looks);
    }
}

/// Writes rows from `row` on, of this width and height in texels.
fn write<T: bytemuck::NoUninit>(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    row: u32,
    [width, height]: [u32; 2],
    numbers: &[T],
) {
    if width == 0 || height == 0 {
        return;
    }
    let texel = texture.format().block_copy_size(None).unwrap_or(4);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x: 0, y: row, z: 0 },
            ..texture.as_image_copy()
        },
        bytemuck::cast_slice(numbers),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * texel),
            rows_per_image: None,
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}
