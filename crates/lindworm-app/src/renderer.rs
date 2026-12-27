use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use lindworm_draw::{Atlas, OwnPicture, PictureTextures, Reads, Shape, halved};
use web_time::Instant;

use crate::bloom::{Bloom, LIGHT, attachment, step_format};
use crate::quality::{Fill, Quality};
use crate::stopwatch::Stopwatch;
use crate::stretch::{Stretch, Stretcher};
use crate::window::{Layer, Screen};

/// Draws canvases to a texture of one format.
struct ShapePainter {
    pipeline: wgpu::RenderPipeline,
    /// The same, for a layer in which something glows.
    pipeline_with_light: wgpu::RenderPipeline,
    bloom: Bloom,
    /// The shapes and corners of the picture, which keep their room from one picture to the
    /// next.
    shapes: Vec<Shape>,
    corners_listed: Vec<[f32; 2]>,
    /// The shapes from back to front, with [`MOST_IN_BUFFER`] in each but the last.
    buffers: Vec<wgpu::Buffer>,
    /// Width and height of the target, for the shader.
    target_size: wgpu::Buffer,
    letters: wgpu::Texture,
    /// The atlases of small pictures, one layer for each.
    pictures: wgpu::Texture,
    /// The pictures that have a texture of their own.
    own: Vec<wgpu::Texture>,
    /// The corners of all forms of the frame.
    corners: wgpu::Texture,
    /// The letters of games.
    signs: wgpu::Texture,
    /// Small pictures of parts of maps.
    charts: wgpu::Texture,
    /// With the atlases of pictures first, and then with each texture of its own in their
    /// place.
    bindings: Vec<wgpu::BindGroup>,
    /// Goes to the graphics card together with the next work, and before it.
    goes_first: Option<wgpu::CommandBuffer>,
    /// It was said that something is too large, which is enough once.
    has_told_too_large: bool,
}

impl ShapePainter {
    /// `steps` is what light is spread on.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        steps: wgpu::TextureFormat,
    ) -> ShapePainter {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shapes.wgsl"));
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Unorm8x4, 6 => Unorm8x4, 7 => Uint32, 8 => Float32
        ];
        let layout = layout(device);
        let color = |format| {
            Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })
        };
        let new = |entry_point, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shapes"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Shape>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attributes,
                    })],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = new("fragment", &[color(format)]);
        let pipeline_with_light = new("fragment_with_light", &[color(format), color(LIGHT)]);
        let target_size = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("target size"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let letters = atlas_texture(device, 1, LETTERS);
        // With room for all its smaller copies, which the shader may ask for.
        let pictures = picture_texture(device, [1 << SMALLER_PICTURES; 2], 1);
        let corners = corner_texture(device, 1);
        let signs = atlas_texture(device, 1, LETTERS);
        let charts = atlas_texture(device, 1, PICTURES);
        let textures = [&letters, &pictures, &corners, &signs, &charts];
        let bindings = vec![bind(device, &pipeline, &target_size, textures)];
        let own = Vec::new();
        let buffers = vec![shape_buffer(device, 1024)];
        let (goes_first, has_told_too_large) = (None, false);
        ShapePainter {
            pipeline,
            pipeline_with_light,
            bloom: Bloom::new(device, format, steps),
            shapes: Vec::new(),
            corners_listed: Vec::new(),
            buffers,
            target_size,
            letters,
            pictures,
            own,
            corners,
            signs,
            charts,
            bindings,
            goes_first,
            has_told_too_large,
        }
    }

    /// Draws each layer into its viewport, from back to front, and leaves the
    /// rest black.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::Texture,
        layers: &[Layer],
    ) {
        let mut shapes = std::mem::take(&mut self.shapes);
        let mut corners = std::mem::take(&mut self.corners_listed);
        shapes.clear();
        corners.clear();
        self.bloom.begin();
        let mut parts: Vec<Part> = Vec::new();
        for layer in layers {
            let before = corners.len();
            let first = shapes.len();
            shapes.extend(to_pixels(layer).map(|shape| shape.after_corners(before)));
            corners.extend_from_slice(&layer.canvas.corners);
            let bloom = is_glowing(layer).then_some(layer.canvas.bloom);
            match parts.last_mut() {
                // Without any light, all of them can be drawn in one go.
                Some(part) if part.bloom.is_none() && bloom.is_none() => {
                    part.shapes.end = shapes.len();
                }
                _ => {
                    let shapes = first..shapes.len();
                    parts.push(Part { shapes, bloom, viewport: layer.viewport });
                }
            }
        }
        self.load_corners(device, queue, &mut corners);
        self.load_shapes(device, queue, &shapes);
        let size = [target.width() as f32, target.height() as f32, 0.0, 0.0];
        queue.write_buffer(&self.target_size, 0, bytemuck::cast_slice(&size));

        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        if parts.is_empty() {
            parts.push(Part { shapes: 0..0, bloom: None, viewport: [0.0; 4] });
        }
        for (place, part) in parts.iter().enumerate() {
            let size = [target.width(), target.height()];
            let light =
                part.bloom.map(|_| self.bloom.light(device, size, part.viewport[3]).clone());
            let rounds = rounds(&shapes, part.shapes.clone(), size);
            let last = rounds.len() - 1;
            for (turn, round) in rounds.into_iter().enumerate() {
                let load = if place == 0 && turn == 0 { clear } else { wgpu::LoadOp::Load };
                let load_light = if turn == 0 { clear } else { wgpu::LoadOp::Load };
                let light = light.as_ref().map(|light| Some(attachment(light, load_light)));
                let mut attachments = vec![Some(attachment(&view, load))];
                attachments.extend(light);
                self.draw(&mut encoder, &attachments, &shapes, round);
                if turn < last {
                    let next = device.create_command_encoder(&Default::default());
                    let done = std::mem::replace(&mut encoder, next);
                    self.submit(queue, done);
                }
            }
            if let Some(strength) = part.bloom {
                self.bloom.shine(&mut encoder, &view, part.viewport, strength);
            }
        }
        self.submit(queue, encoder);
        (self.shapes, self.corners_listed) = (shapes, corners);
    }

    fn submit(&mut self, queue: &wgpu::Queue, work: wgpu::CommandEncoder) {
        queue.submit(self.goes_first.take().into_iter().chain([work.finish()]));
    }

    /// Draws these shapes. The second attachment is for the light, if there is any.
    fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        attachments: &[Option<wgpu::RenderPassColorAttachment>],
        shapes: &[Shape],
        round: Range<usize>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shapes"),
            color_attachments: attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let has_light = attachments.len() > 1;
        pass.set_pipeline(if has_light { &self.pipeline_with_light } else { &self.pipeline });
        for (texture, run) in runs(shapes, round, self.bindings.len()) {
            pass.set_bind_group(0, &self.bindings[texture], &[]);
            for (buffer, first) in self.buffers.iter().zip((0..).step_by(MOST_IN_BUFFER)) {
                let start = run.start.max(first) - first;
                let end = run.end.min(first + MOST_IN_BUFFER).saturating_sub(first);
                if start < end {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..6, start as u32..end as u32);
                }
            }
        }
    }

    fn load_shapes(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, shapes: &[Shape]) {
        for (place, shapes) in shapes.chunks(MOST_IN_BUFFER).enumerate() {
            let known = self.buffers.get(place).map_or(0, wgpu::Buffer::size);
            if known < size_of_val(shapes) as u64 {
                self.buffers.truncate(place);
                self.buffers.push(shape_buffer(device, shapes.len().next_power_of_two()));
            }
            queue.write_buffer(&self.buffers[place], 0, bytemuck::cast_slice(shapes));
        }
    }

    /// Takes over what changed in the letters since the last time.
    pub fn load_letters(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, atlas: &mut Atlas) {
        if self.letters.width() != atlas.size() {
            self.letters = atlas_texture(device, atlas.size(), LETTERS);
            self.bind_again(device);
        }
        upload(queue, &self.letters, atlas);
    }

    /// The same for the pictures, but leaves out what the graphics card cannot hold.
    pub fn load_pictures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pictures: &mut PictureTextures,
    ) {
        let mut is_new = self.load_pages(device, queue, &mut pictures.pages);
        is_new |= self.load_own(device, queue, &mut pictures.own);
        if is_new {
            self.bind_again(device);
        }
    }

    /// Whether there is a new texture, which has to be bound.
    fn load_pages(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pages: &mut [Atlas],
    ) -> bool {
        let Some(size) = pages.first().map(Atlas::size) else { return false };
        if self.is_too_large(device, size, "pictures") {
            return false;
        }
        let layers = pages.len() as u32;
        let is_new =
            (self.pictures.width(), self.pictures.depth_or_array_layers()) != (size, layers);
        if is_new {
            self.pictures = picture_texture(device, [size; 2], layers);
            pages.iter_mut().for_each(Atlas::mark_all);
        }
        for (layer, page) in (0..).zip(pages) {
            upload_page(queue, &self.pictures, layer, page);
        }
        is_new
    }

    /// The same for the textures of pictures that are too large for an atlas.
    fn load_own(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        own: &mut [OwnPicture],
    ) -> bool {
        let mut is_new = self.own.len() > own.len();
        self.own.truncate(own.len());
        for (place, picture) in own.iter_mut().enumerate() {
            let longest = picture.size[0].max(picture.size[1]);
            let fits = !self.is_too_large(device, longest, "pictures");
            // Nothing is shown of one that the card cannot hold.
            let size = if fits { picture.size } else { [1 << SMALLER_PICTURES; 2] };
            let known = self.own.get(place).map(|texture| [texture.width(), texture.height()]);
            if known != Some(size) {
                let texture = picture_texture(device, size, 1);
                match self.own.get_mut(place) {
                    Some(old) => *old = texture,
                    None => self.own.push(texture),
                }
                (picture.is_changed, is_new) = (true, true);
            }
            if std::mem::take(&mut picture.is_changed) && fits {
                let pixels = Cow::Borrowed(picture.pixels.as_slice());
                upload_copies(queue, &self.own[place], 0, [0, size[0]], pixels);
            }
        }
        is_new
    }

    /// The same for the small pictures of parts of maps.
    pub fn load_charts(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, atlas: &mut Atlas) {
        if self.is_too_large(device, atlas.size(), "charts of maps") {
            return;
        }
        if self.charts.width() != atlas.size() {
            self.charts = atlas_texture(device, atlas.size(), PICTURES);
            self.bind_again(device);
        }
        upload(queue, &self.charts, atlas);
    }

    /// The same for the letters of a game.
    pub fn load_signs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, atlas: &mut Atlas) {
        if self.is_too_large(device, atlas.size(), "letters") {
            return;
        }
        if self.signs.width() != atlas.size() {
            self.signs = atlas_texture(device, atlas.size(), LETTERS);
            self.bind_again(device);
        }
        upload(queue, &self.signs, atlas);
    }

    /// An old graphics card may only hold less than a picture or an atlas has, which is
    /// `size` pixels along a side. `what` it is made of is not shown right then, but
    /// everything else goes on.
    fn is_too_large(&mut self, device: &wgpu::Device, size: u32, what: &str) -> bool {
        let most = device.limits().max_texture_dimension_2d;
        if size > most && !self.has_told_too_large {
            eprintln!(
                "The {what} need {size} x {size} pixels, and this graphics card can only hold \
                 {most} x {most}. They are not shown right."
            );
            self.has_told_too_large = true;
        }
        size > most
    }

    fn load_corners(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        corners: &mut Vec<[f32; 2]>,
    ) {
        if corners.is_empty() {
            return;
        }
        let rows = corners.len().div_ceil(CORNERS_IN_ROW as usize) as u32;
        // Only more corners than the screen has pixels do not fit, on any card of today.
        let most = device.limits().max_texture_dimension_2d;
        if rows > most && !self.has_told_too_large {
            eprintln!(
                "The forms of one picture have more corners than this graphics card can hold. \
                 Some of them are not shown right."
            );
            self.has_told_too_large = true;
        }
        let rows = rows.min(most);
        if self.corners.height() < rows {
            self.corners = corner_texture(device, rows.next_power_of_two());
            self.bind_again(device);
        }
        corners.resize((rows * CORNERS_IN_ROW) as usize, [0.0; 2]);
        queue.write_texture(
            self.corners.as_image_copy(),
            bytemuck::cast_slice(corners),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(CORNERS_IN_ROW * size_of::<[f32; 2]>() as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d { width: CORNERS_IN_ROW, height: rows, depth_or_array_layers: 1 },
        );
    }

    fn bind_again(&mut self, device: &wgpu::Device) {
        let ShapePainter { pipeline, target_size, letters, corners, signs, charts, .. } = self;
        let with = |pictures| {
            bind(device, pipeline, target_size, [letters, pictures, corners, signs, charts])
        };
        self.bindings = std::iter::once(&self.pictures).chain(&self.own).map(with).collect();
    }
}

/// Cuts a range of shapes into pieces that can each be drawn with one of the bindings, and
/// says which: 0 is that of the atlases of pictures, and then one for each picture with a
/// texture of its own. There are this many.
fn runs(shapes: &[Shape], all: Range<usize>, bindings: usize) -> Vec<(usize, Range<usize>)> {
    // Without textures of their own, everything is drawn in one go.
    if bindings <= 1 {
        return vec![(0, all)];
    }
    let (mut runs, mut start, mut current) = (Vec::new(), all.start, 0);
    for place in all.clone() {
        let wanted = match shapes[place].reads() {
            // It can be drawn with any of them.
            Reads::Nothing => continue,
            Reads::Pages => 0,
            Reads::Own(number) if number + 1 < bindings => number + 1,
            Reads::Own(_) => 0,
        };
        if wanted != current {
            if start < place {
                runs.push((current, start..place));
            }
            (start, current) = (place, wanted);
        }
    }
    runs.push((current, start..all.end));
    runs
}

/// Draws canvases to a window, or to a picture first if the window cannot take them as they
/// are.
struct Painter {
    shapes: ShapePainter,
    /// That of the window.
    format: wgpu::TextureFormat,
    stretcher: Option<Stretcher>,
}

impl Painter {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        steps: wgpu::TextureFormat,
    ) -> Painter {
        // Colors blend as they do in browsers and drawing programs then.
        let shapes = ShapePainter::new(device, format.remove_srgb_suffix(), steps);
        Painter { shapes, format, stretcher: None }
    }

    /// Draws as many pixels as `fill` says, which can be fewer than the target has.
    fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::Texture,
        fill: &Fill,
        quality: &Quality,
        layers: &[Layer],
    ) {
        let is_plain = self.format == self.format.remove_srgb_suffix();
        let size = fill.size;
        let is_whole = size == [target.width(), target.height()];
        if is_plain && is_whole && quality.brightness == 1.0 {
            self.shapes.paint(device, queue, target, layers);
            return;
        }
        let new = || Stretcher::new(device, self.format, size);
        let stretcher = self.stretcher.get_or_insert_with(new);
        self.shapes.paint(device, queue, stretcher.picture(device, size), layers);
        let is_sharp = quality.whole_pixels && !is_whole;
        let how = Stretch { area: fill.area, is_sharp, brightness: quality.brightness };
        stretcher.stretch(device, queue, target, &how);
    }
}

/// Some of the shapes, which are drawn in one go.
struct Part {
    shapes: Range<usize>,
    /// How strongly something in it shines.
    bloom: Option<f32>,
    viewport: [f32; 4],
}

/// How many pixels are drawn before the graphics card gets the next piece of work. A system
/// takes a card for broken if one piece takes seconds, and then the game ends, or all
/// programs do. It is a hundred times a large screen, so only very many large particles need
/// more than one. Tests have a small screen.
const PIXELS_AT_ONCE: f32 = if cfg!(test) { 16_384.0 } else { 500_000_000.0 };

/// Splits these shapes into pieces of work. There is always at least one, which may be empty.
fn rounds(shapes: &[Shape], all: Range<usize>, target: [u32; 2]) -> Vec<Range<usize>> {
    let screen = target[0] as f32 * target[1] as f32;
    let (mut rounds, mut start, mut pixels) = (Vec::new(), all.start, 0.0);
    for (place, shape) in all.clone().zip(&shapes[all.clone()]) {
        let [width, height] = shape.half.map(|half| 2.0 * (half.abs() + 1.0 + shape.blur));
        pixels += (width * height).min(screen);
        if pixels > PIXELS_AT_ONCE {
            rounds.push(start..place + 1);
            (start, pixels) = (place + 1, 0.0);
        }
    }
    if start < all.end || rounds.is_empty() {
        rounds.push(start..all.end);
    }
    rounds
}

fn is_glowing(layer: &Layer) -> bool {
    layer.canvas.bloom > 0.0 && layer.canvas.shapes.iter().any(|shape| shape.glow > 0.0)
}

fn upload(queue: &wgpu::Queue, texture: &wgpu::Texture, atlas: &mut Atlas) {
    let size = atlas.size();
    if let Some((first_row, pixels)) = atlas.take_changes() {
        write_rows(queue, texture, [0, first_row, size, 0], pixels);
    }
}

/// The same for an atlas of pictures, which is one layer of its texture, and its smaller
/// copies.
fn upload_page(queue: &wgpu::Queue, texture: &wgpu::Texture, layer: u32, page: &mut Atlas) {
    let size = page.size();
    let Some((row, rows)) = page.take_changes_in(1 << SMALLER_PICTURES) else { return };
    upload_copies(queue, texture, layer, [row, size], Cow::Borrowed(rows));
}

/// Writes rows of pictures and of their smaller copies, which pictures that are drawn small
/// are read from. They are `width` pixels wide and start at `row`.
fn upload_copies(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    layer: u32,
    [mut row, width]: [u32; 2],
    mut pixels: Cow<[u8]>,
) {
    for copy in 0..=SMALLER_PICTURES {
        if copy > 0 {
            pixels = Cow::Owned(halved(&pixels, width >> (copy - 1)));
            row /= 2;
        }
        write_rows(queue, texture, [copy, row, width >> copy, layer], &pixels);
    }
}

/// Writes whole rows of one copy of a texture, from `row` on. It is `width` pixels wide.
fn write_rows(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    [copy, row, width, layer]: [u32; 4],
    pixels: &[u8],
) {
    let bytes_per_row = width * texture.format().block_copy_size(None).unwrap_or(1);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            mip_level: copy,
            origin: wgpu::Origin3d { x: 0, y: row, z: layer },
            ..texture.as_image_copy()
        },
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width,
            height: pixels.len() as u32 / bytes_per_row,
            depth_or_array_layers: 1,
        },
    );
}

/// Converts a layer to pixels from the top left of the window, behind a box
/// with its background color.
fn to_pixels(layer: &Layer) -> impl Iterator<Item = Shape> {
    let Layer { viewport: [left, top, width, height], canvas } = layer;
    let scale = [width / canvas.view_half[0] / 2.0, height / canvas.view_half[1] / 2.0];
    let middle = [left + width / 2.0, top + height / 2.0];
    let [camera_x, camera_y] = canvas.camera;
    let point = move |[x, y]: [f32; 2]| {
        [middle[0] + (x - camera_x) * scale[0], middle[1] - (y - camera_y) * scale[1]]
    };
    let edges = [*left, *top, left + width, top + height];
    let backdrop = Shape::rect(middle, [width / 2.0, height / 2.0], canvas.background);
    let shapes = canvas.shapes.iter().map(move |shape| {
        let [clip_left, clip_top] = point([shape.clip[0], shape.clip[3]]);
        let [clip_right, clip_bottom] = point([shape.clip[2], shape.clip[1]]);
        Shape {
            center: point(shape.center),
            half: [shape.half[0] * scale[0], shape.half[1] * scale[1]],
            turn: [shape.turn[0], -shape.turn[1]],
            border: shape.border * scale[1],
            blur: shape.blur * scale[1],
            corners: match shape.corners {
                // Two directions, which go down on the screen as they go up in the world.
                [a, b, c, d] if shape.is_chart() => [a, -b, c, -d].map(|way| way * scale[1]),
                corners => corners.map(|corner| corner * scale[1]),
            },
            clip: [
                clip_left.max(edges[0]),
                clip_top.max(edges[1]),
                clip_right.min(edges[2]),
                clip_bottom.min(edges[3]),
            ],
            ..*shape
        }
    });
    std::iter::once(backdrop).chain(shapes)
}

/// How many shapes one buffer holds. A buffer may have at most 256 MB, so more shapes need
/// several. Tests have few shapes, and also need several.
const MOST_IN_BUFFER: usize = if cfg!(test) { 1 << 10 } else { 1 << 20 };

fn shape_buffer(device: &wgpu::Device, shapes: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shapes"),
        size: (shapes * size_of::<Shape>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Only the opacity.
const LETTERS: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// Not as sRGB, because the shader blends colors the way drawing programs do.
const PICTURES: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// How many smaller copies the pictures have, each half as wide and high as the one before. The
/// shader knows this number too.
const SMALLER_PICTURES: u32 = 6;

/// How many corners are next to each other in their texture.
const CORNERS_IN_ROW: u32 = 1024;

fn corner_texture(device: &wgpu::Device, rows: u32) -> wgpu::Texture {
    texture(device, [CORNERS_IN_ROW, rows, 1], wgpu::TextureFormat::Rg32Float, 0)
}

fn atlas_texture(device: &wgpu::Device, size: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    texture(device, [size, size, 1], format, 0)
}

/// A texture for pictures, with room for their smaller copies.
fn picture_texture(device: &wgpu::Device, [width, height]: [u32; 2], layers: u32) -> wgpu::Texture {
    texture(device, [width, height, layers], PICTURES, SMALLER_PICTURES)
}

fn texture(
    device: &wgpu::Device,
    [width, height, layers]: [u32; 3],
    format: wgpu::TextureFormat,
    smaller_copies: u32,
) -> wgpu::Texture {
    // Old graphics cards in browsers have to be told that even one layer is one of many.
    let shape =
        (format == PICTURES && smaller_copies > 0).then_some(wgpu::TextureViewDimension::D2Array);
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shapes"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: layers },
        mip_level_count: smaller_copies + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: shape,
    })
}

/// The number that the shader has for the pictures.
const PICTURES_BINDING: u32 = 2;

/// How the shader sees the texture with this number: the pictures are layers.
fn dimension_of(binding: u32) -> wgpu::TextureViewDimension {
    if binding == PICTURES_BINDING {
        wgpu::TextureViewDimension::D2Array
    } else {
        wgpu::TextureViewDimension::D2
    }
}

/// What [`bind`] fills. Written down, because all pipelines for shapes share it.
fn layout(device: &wgpu::Device) -> wgpu::PipelineLayout {
    let size = wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let textures = (1..=5).map(|binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            // The shader reads single pixels.
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: dimension_of(binding),
            multisampled: false,
        },
        count: None,
    });
    let entries: Vec<wgpu::BindGroupLayoutEntry> = std::iter::once(size).chain(textures).collect();
    let group = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("shapes"),
        entries: &entries,
    });
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("shapes"),
        bind_group_layouts: &[Some(&group)],
        immediate_size: 0,
    })
}

/// The textures get the numbers from 1 on.
fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    target_size: &wgpu::Buffer,
    textures: [&wgpu::Texture; 5],
) -> wgpu::BindGroup {
    let views: Vec<wgpu::TextureView> = textures
        .iter()
        .zip(1..)
        .map(|(texture, binding)| {
            let dimension = Some(dimension_of(binding));
            texture.create_view(&wgpu::TextureViewDescriptor { dimension, ..Default::default() })
        })
        .collect();
    let size = wgpu::BindGroupEntry { binding: 0, resource: target_size.as_entire_binding() };
    let textures = views.iter().zip(1..).map(|(view, binding)| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    });
    let entries: Vec<wgpu::BindGroupEntry> = std::iter::once(size).chain(textures).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("shapes"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

/// Asks for no more than WebGL 2 offers, so that every platform behaves alike.
async fn open_device(
    instance: &wgpu::Instance,
    surface: &wgpu::Surface<'_>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(surface),
            ..Default::default()
        })
        .await
        .map_err(|error| format!("no usable graphics adapter: {error}"))?;
    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    // Only for measuring. Nothing that is drawn depends on it.
    let required_features = adapter.features() & Stopwatch::NEEDS;
    let wanted =
        wgpu::DeviceDescriptor { required_limits: limits, required_features, ..Default::default() };
    let (device, queue) = adapter
        .request_device(&wanted)
        .await
        .map_err(|error| format!("cannot open the graphics device: {error}"))?;
    Ok((adapter, device, queue))
}

/// Graphics APIs in the order to try them. OpenGL is slower, but can work where
/// the others fail.
const BACKENDS: [wgpu::Backends; 2] = [wgpu::Backends::PRIMARY, wgpu::Backends::GL];

/// A window and everything needed to draw in it.
pub(crate) struct WindowRenderer {
    pub window: Arc<Window>,
    /// What the next picture is drawn on, if that is known already. It has to be let go of
    /// before the surface changes.
    next: Option<wgpu::SurfaceTexture>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: Painter,
    quality: Quality,
    /// Only while somebody wants to know.
    stopwatch: Option<Stopwatch>,
    /// Whether a frame waits until the screen asks for one, where the system can say so.
    pub(crate) waits_for_screen: bool,
}

impl WindowRenderer {
    /// Uses the first graphics API that can draw in the window.
    pub async fn open(
        display: OwnedDisplayHandle,
        window: Arc<Window>,
    ) -> Result<WindowRenderer, String> {
        let mut message =
            "cannot draw on this computer. A newer graphics driver may help.".to_owned();
        for backends in BACKENDS {
            let backends = backends & wgpu::Instance::enabled_backend_features();
            if backends.is_empty() {
                continue;
            }
            match WindowRenderer::open_with(backends, display.clone(), window.clone()).await {
                Ok(renderer) => return Ok(renderer),
                Err(problem) => message += &format!("\n- {backends:?}: {problem}"),
            }
        }
        Err(message)
    }

    async fn open_with(
        backends: wgpu::Backends,
        display: OwnedDisplayHandle,
        window: Arc<Window>,
    ) -> Result<WindowRenderer, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display))
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| format!("cannot draw in the window: {error}"))?;
        let (adapter, device, queue) = open_device(&instance, &surface).await?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the graphics adapter cannot draw in this window")?;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        // Colors then blend as they do in browsers and drawing programs.
        let plain = config.format.remove_srgb_suffix();
        if surface.get_capabilities(&adapter).formats.contains(&plain) {
            config.format = plain;
        }

        // An adapter can claim to support the window and still fail here.
        // Without these scopes, that would be a panic.
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&device, &config);
        let validation = validation.pop().await;
        if let Some(error) = internal.pop().await.or(validation) {
            return Err(format!("cannot set up the window: {error}"));
        }
        let painter = Painter::new(&device, config.format, step_format(&adapter));
        let (next, quality, stopwatch) = (None, Quality::default(), None);
        Ok(WindowRenderer {
            window,
            next,
            surface,
            config,
            device,
            queue,
            painter,
            quality,
            stopwatch,
            waits_for_screen: true,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        // A minimized window has no size, and cannot be configured.
        if width > 0 && height > 0 {
            let limit = self.device.limits().max_texture_dimension_2d;
            self.config.width = width.min(limit);
            self.config.height = height.min(limit);
            self.configure();
        }
    }

    fn configure(&mut self) {
        self.next = None;
        self.surface.configure(&self.device, &self.config);
    }

    /// How the next pictures are drawn.
    pub fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
        let mode = match quality.is_unsynced {
            true => wgpu::PresentMode::AutoNoVsync,
            false => wgpu::PresentMode::AutoVsync,
        };
        let ahead = if quality.low_latency { 1 } else { 2 };
        let config = &mut self.config;
        if (config.present_mode, config.desired_maximum_frame_latency) != (mode, ahead) {
            (config.present_mode, config.desired_maximum_frame_latency) = (mode, ahead);
            self.configure();
        }
    }

    /// Width and height of the window, as far as the graphics card can fill it.
    pub fn window_size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }

    /// What is drawn now, and which part of the window it fills.
    pub fn fill(&self) -> Fill {
        Fill::new(&self.quality, self.window_size())
    }

    /// How wide and high a picture can be that the graphics card holds.
    pub fn largest_picture(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub fn screen(&self) -> Screen {
        let fill = self.fill();
        let size = fill.size.map(|side| side as f32);
        Screen { size, scale: self.window.scale_factor() as f32 * fill.shrink() }
    }

    pub fn load_letters(&mut self, atlas: &mut Atlas) {
        self.painter.shapes.load_letters(&self.device, &self.queue, atlas);
    }

    pub fn load_pictures(&mut self, pictures: &mut PictureTextures) {
        self.painter.shapes.load_pictures(&self.device, &self.queue, pictures);
    }

    pub fn load_signs(&mut self, atlas: &mut Atlas) {
        self.painter.shapes.load_signs(&self.device, &self.queue, atlas);
    }

    pub fn load_charts(&mut self, atlas: &mut Atlas) {
        self.painter.shapes.load_charts(&self.device, &self.queue, atlas);
    }

    /// Waits until the screen can take another picture. Without this, [`WindowRenderer::draw`]
    /// waits, and what the player did before it is older by that time. Browsers do not wait.
    #[cfg(not(target_family = "wasm"))]
    pub fn wait(&mut self) {
        if self.next.is_none() {
            self.next = self.take_next();
        }
    }

    fn take_next(&mut self) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Suboptimal, Success};
        match self.surface.get_current_texture() {
            Success(next) | Suboptimal(next) => Some(next),
            Outdated | Lost => {
                self.configure();
                None
            }
            // Hidden or busy: skip this frame.
            _ => None,
        }
    }

    /// Returns how long it took, or nothing if the window shows no new picture. The time that
    /// it waits is not in it.
    pub fn draw(&mut self, layers: &[Layer], is_measured: bool) -> Option<Duration> {
        let next = self.next.take().or_else(|| self.take_next())?;
        let start = Instant::now();
        let fill = self.fill();
        let (device, queue, target) = (&self.device, &self.queue, &next.texture);
        if !is_measured {
            self.stopwatch = None;
        } else if self.stopwatch.is_none() {
            self.stopwatch = Stopwatch::new(device, queue);
        }
        self.painter.shapes.goes_first =
            self.stopwatch.as_ref().map(|watch| watch.start(device, target));
        self.painter.paint(device, queue, target, &fill, &self.quality, layers);
        if let Some(stopwatch) = &mut self.stopwatch {
            stopwatch.stop(device, queue, target);
        }
        // On Wayland, this holds the next frame back until the screen asks for one.
        if self.waits_for_screen {
            self.window.pre_present_notify();
        }
        self.queue.present(next);
        Some(start.elapsed())
    }

    /// How long the graphics card worked on one of the last pictures, if that is measured and
    /// it can tell.
    pub fn graphics_time(&mut self) -> Option<Duration> {
        self.stopwatch.as_mut()?.read(&self.device)
    }
}

#[cfg(test)]
mod tests {
    use lindworm_draw::{Canvas, Color, OWN_TEXTURE, Spot};

    use super::*;
    use crate::waiting::wait_for as now;

    const SIDE: u32 = 64;
    const RED: Color = Color::hex(0xc80000);

    /// Nothing on computers without a graphics card, such as some that only run tests.
    fn open() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = now(instance.request_adapter(&Default::default())).ok()?;
        let required_limits = wgpu::Limits::downlevel_webgl2_defaults();
        let required_features = adapter.features() & Stopwatch::NEEDS;
        let wanted =
            wgpu::DeviceDescriptor { required_limits, required_features, ..Default::default() };
        now(adapter.request_device(&wanted)).ok()
    }

    fn target(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    /// The red of each pixel, row by row from the top.
    fn reds(device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::Texture) -> Vec<u8> {
        let row = 4 * SIDE;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * SIDE),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buffer, layout },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = buffer.slice(..).get_mapped_range().unwrap();
        bytes.iter().step_by(4).copied().collect()
    }

    #[test]
    fn more_shapes_than_a_buffer_holds_are_all_drawn_in_order() {
        let Some((device, queue)) = open() else { return };
        let target = target(&device, wgpu::TextureFormat::Rgba8Unorm);
        let mut painter =
            ShapePainter::new(&device, target.format(), wgpu::TextureFormat::Rgba16Float);
        // One for each pixel, then fewer again, which leaves buffers over.
        for count in [SIDE * SIDE, SIDE * SIDE - 1500, 10] {
            assert!(count == 10 || count as usize > 2 * MOST_IN_BUFFER);
            let half = SIDE as f32 / 2.0;
            let mut canvas = Canvas::new([half; 2]);
            canvas.background = Color::hex(0x000000);
            for place in 0..count {
                let [x, y] = [place % SIDE, place / SIDE].map(|part| part as f32 + 0.5 - half);
                canvas.rect([x, -y], [0.5; 2], Color::hex(0x640000));
            }
            // The last one covers the first.
            canvas.rect([0.5 - half, half - 0.5], [0.5; 2], Color::hex(0xc80000));
            let viewport = [0.0, 0.0, SIDE as f32, SIDE as f32];
            painter.paint(&device, &queue, &target, &[Layer { viewport, canvas }]);
            let expected = |place| match place {
                0 => 200,
                _ if place < count => 100,
                _ => 0,
            };
            let reds = reds(&device, &queue, &target);
            assert!(reds.into_iter().eq((0..SIDE * SIDE).map(expected)), "{count}");
        }
    }

    #[test]
    fn pictures_drawn_small_show_the_mean_of_their_own_pixels() {
        let Some((device, queue)) = open() else { return };
        let target = target(&device, wgpu::TextureFormat::Rgba8Unorm);
        let mut painter =
            ShapePainter::new(&device, target.format(), wgpu::TextureFormat::Rgba16Float);
        let mut atlas = Atlas::new(512, 4).aligned(16);
        let pixels = |width: u32, red: fn(u32, u32) -> u8| {
            let pixels = (0..width * 256).flat_map(|at| [red(at % width, at / width), 0, 0, 255]);
            pixels.collect::<Vec<u8>>()
        };
        // Every other pixel is red, which only shows as one color if all of them count.
        let checks = pixels(256, |x, y| if (x + y) % 2 == 0 { 200 } else { 0 });
        let checks = atlas.add(256, 256, &checks).unwrap();
        // Two frames of one picture next to each other, only the first of them red.
        let frames = pixels(64, |x, _| if x < 32 { 200 } else { 0 });
        let both = atlas.add(64, 256, &frames).unwrap();
        let first = Spot { width: 32, height: 32, ..both };
        let mut pictures = PictureTextures { pages: vec![atlas], own: Vec::new() };
        painter.load_pictures(&device, &queue, &mut pictures);
        let half = SIDE as f32 / 2.0;
        let mut draw = |shape: fn([f32; 2], Spot) -> Shape, spot, side: f32| {
            let mut canvas = Canvas::new([half; 2]);
            canvas.background = Color::hex(0x000000);
            canvas.shapes.push(shape([side / 2.0; 2], spot));
            let viewport = [0.0, 0.0, SIDE as f32, SIDE as f32];
            painter.paint(&device, &queue, &target, &[Layer { viewport, canvas }]);
            let reds = reds(&device, &queue, &target);
            // Only what is well inside of the shape, which reaches right and up from the middle.
            let inside =
                (1..side as u32 - 1).flat_map(|y| (1..side as u32 - 1).map(move |x| [x, y]));
            let at = |[x, y]: [u32; 2]| reds[((SIDE / 2 - 1 - y) * SIDE + SIDE / 2 + x) as usize];
            inside.map(at).collect::<Vec<u8>>()
        };
        let smooth = |center: [f32; 2], spot| {
            Shape::picture(center, center, spot, false, Color::hex(0xffffff))
        };
        let sharp = |center: [f32; 2], spot| {
            Shape::picture(center, center, spot, false, Color::hex(0xffffff)).sharp_when_small(true)
        };
        for side in [8.0, 24.0] {
            let found = draw(smooth, checks, side);
            assert!(found.iter().all(|red| (95..=105).contains(red)), "{side}: {found:?}");
            let found = draw(sharp, checks, side);
            assert!(found.iter().all(|red| [0, 200].contains(red)), "{side}: {found:?}");
        }
        // Eight times smaller than it is, and even smaller than one of its smallest copies.
        for side in [4.0, 3.0] {
            let found = draw(smooth, first, side);
            assert!(found.iter().all(|red| *red == 200), "{side}: {found:?}");
        }
    }

    #[test]
    fn pictures_of_all_textures_are_drawn_in_their_order() {
        let Some((device, queue)) = open() else { return };
        let target = target(&device, wgpu::TextureFormat::Rgba8Unorm);
        let mut painter =
            ShapePainter::new(&device, target.format(), wgpu::TextureFormat::Rgba16Float);
        let red =
            |width: u32, height: u32, red: u8| [red, 0, 0, 255].repeat((width * height) as usize);
        let mut pictures = PictureTextures { pages: vec![Atlas::new(64, 4)], own: Vec::new() };
        let first = pictures.pages[0].add(8, 8, &red(8, 8, 50)).unwrap();
        // Wider than the atlases, and not a whole number of the smallest copies.
        let wide = pictures.add_own([100, 3], &red(100, 3, 150));
        painter.load_pictures(&device, &queue, &mut pictures);
        // A second atlas comes later, so that the texture of the first is made anew.
        let mut second = Atlas::new(64, 4);
        let spot = second.add(8, 8, &red(8, 8, 100)).unwrap();
        pictures.pages.push(second);
        let second = Spot { page: 1, ..spot };
        let tall = pictures.add_own([3, 100], &red(3, 100, 200));
        painter.load_pictures(&device, &queue, &mut pictures);

        let half = SIDE as f32 / 2.0;
        let white = Color::hex(0xffffff);
        let mut canvas = Canvas::new([half; 2]);
        canvas.background = Color::hex(0x000000);
        // Columns of eight pixels, from the left. A box lies between, which every texture
        // can be drawn with.
        let spots = [first, wide, second, tall, first, wide];
        for (column, spot) in spots.into_iter().enumerate() {
            let center = [column as f32 * 8.0 + 4.0 - half, 0.0];
            canvas.shapes.push(Shape::picture(center, [4.0; 2], spot, false, white));
            canvas.rect([center[0], -16.0], [4.0; 2], Color::hex(0x0a0000));
        }
        // What comes last covers what was before, also from another texture.
        canvas.shapes.push(Shape::picture([4.0 - half, 0.0], [2.0; 2], tall, false, white));
        let viewport = [0.0, 0.0, SIDE as f32, SIDE as f32];
        painter.paint(&device, &queue, &target, &[Layer { viewport, canvas }]);
        let reds = reds(&device, &queue, &target);
        let row = |y: u32| [1, 9, 17, 25, 33, 41].map(|x| reds[(y * SIDE + x) as usize]);
        assert_eq!(row(SIDE / 2 - 3), [50, 150, 100, 200, 50, 150]);
        assert_eq!(row(SIDE / 2 + 16), [10; 6]);
        assert_eq!(reds[(SIDE / 2 * SIDE + 4) as usize], 200);
    }

    #[test]
    fn shapes_are_cut_where_the_texture_changes() {
        let white = Color::hex(0xffffff);
        let spot = |page| Spot { left: 0, top: 0, width: 1, height: 1, page };
        let picture = |page| Shape::picture([0.0; 2], [1.0; 2], spot(page), false, white);
        let plain = Shape::circle([0.0; 2], 1.0, white);
        let [page, own] = [picture(1), picture(OWN_TEXTURE)];
        let shapes = [plain, page, plain, own, plain, own, page, plain];
        assert_eq!(runs(&shapes, 0..8, 1), [(0, 0..8)]);
        assert_eq!(runs(&shapes, 0..8, 2), [(0, 0..3), (1, 3..6), (0, 6..8)]);
        assert_eq!(runs(&shapes, 3..6, 2), [(1, 3..6)]);
        assert_eq!(runs(&shapes, 0..0, 2), [(0, 0..0)]);
    }

    #[test]
    fn a_frame_with_many_large_shapes_is_several_pieces_of_work() {
        let small = Shape::circle([0.0; 2], 1.0, RED);
        let giant = Shape::circle([0.0; 2], f32::MAX, RED);
        let broken = Shape::circle([f32::NAN; 2], f32::NAN, RED);
        let split = |shapes: &[Shape], all| rounds(shapes, all, [SIDE; 2]);
        assert_eq!(split(&[], 0..0), vec![0..0; 1], "an empty screen is drawn too");
        assert_eq!(split(&[small; 100], 10..90), vec![10..90; 1]);
        // Four of them fill as many pixels as one piece may have.
        assert_eq!(split(&[giant; 12], 1..12), [1..6, 6..11, 11..12]);
        assert_eq!(split(&[giant; 10], 0..10), [0..5, 5..10]);
        assert_eq!(split(&[broken; 10], 0..10), [0..5, 5..10]);
    }

    #[test]
    fn light_shines_around_what_glows_and_is_covered_by_what_is_in_front() {
        let Some((device, queue)) = open() else { return };
        let [target, linear] =
            [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb]
                .map(|format| target(&device, format));
        let half = SIDE as f32 / 2.0;
        // How bright it is this many pixels to the right of the middle.
        let draw_on = |target: &wgpu::Texture, behind, steps, bloom, glow, covers: &[Shape]| {
            let mut painter = Painter::new(&device, target.format(), steps);
            let mut canvas = Canvas::new([half; 2]);
            canvas.background = Color::hex(behind);
            canvas.bloom = bloom;
            canvas.shapes.push(Shape { glow, ..Shape::circle([0.0; 2], 6.0, RED) });
            canvas.shapes.extend(covers);
            let viewport = [0.0, 0.0, SIDE as f32, SIDE as f32];
            let quality = Quality::default();
            let fill = Fill::new(&quality, [SIDE; 2]);
            let layers = [Layer { viewport, canvas }];
            painter.paint(&device, &queue, target, &fill, &quality, &layers);
            let reds = reds(&device, &queue, target);
            [0, 9, 14, 28].map(|right| reds[((SIDE + 1) * SIDE / 2 + right) as usize])
        };
        let draw =
            |steps, bloom, glow, covers: &[Shape]| draw_on(&target, 0, steps, bloom, glow, covers);
        // The second one is for graphics cards that cannot draw into the first.
        for steps in [wgpu::TextureFormat::Rgba16Float, wgpu::TextureFormat::Rgb10a2Unorm] {
            assert_eq!(draw(steps, 0.5, 0.0, &[]), [200, 0, 0, 0], "nothing glows");
            assert_eq!(draw(steps, 0.0, 1.0, &[]), [200, 0, 0, 0], "without bloom");
            let [middle, near, further, far] = draw(steps, 0.5, 1.0, &[]);
            assert!(middle >= 200 && near > further && further > far, "{near} {further} {far}");
            assert!(near > 10, "{near}");
            let [_, stronger, ..] = draw(steps, 1.0, 1.0, &[]);
            assert!(stronger > near);
            // So many large ones are more than one piece of work.
            let unseen = [Shape::rect([0.0; 2], [half; 2], Color::CLEAR); 20];
            assert_eq!(draw(steps, 0.5, 1.0, &unseen), [middle, near, further, far]);
            let cover = Shape::rect([0.0; 2], [8.0; 2], Color::hex(0x000000));
            assert_eq!(draw(steps, 0.5, 1.0, &[cover]), [0; 4]);
            // Some screens only take linear colors. Everything looks the same there, also what
            // can be seen through.
            let clear = Shape::rect([10.0, 0.0], [2.0; 2], Color::hex(0x808080).opacity(0.5));
            for behind in [0x000000, 0x808080, 0xe0e0e0] {
                let plain = draw_on(&target, behind, steps, 0.5, 1.0, &[clear]);
                let same = draw_on(&linear, behind, steps, 0.5, 1.0, &[clear]);
                for (one, other) in plain.into_iter().zip(same) {
                    assert!(one.abs_diff(other) <= 1, "{behind:x}: {plain:?} and {same:?}");
                }
            }
        }
    }

    /// The reds of a picture with one pixel in its upper left corner.
    fn one_pixel(quality: &Quality) -> Option<Vec<u8>> {
        let (device, queue) = open()?;
        let target = target(&device, wgpu::TextureFormat::Rgba8Unorm);
        let mut painter = Painter::new(&device, target.format(), LIGHT);
        let fill = Fill::new(quality, [SIDE; 2]);
        let [width, height] = fill.size.map(|side| side as f32);
        let mut canvas = Canvas::new([width / 2.0, height / 2.0]);
        canvas.background = Color::hex(0x320000);
        canvas.rect([0.5 - width / 2.0, height / 2.0 - 0.5], [0.5; 2], RED);
        let layers = [Layer { viewport: [0.0, 0.0, width, height], canvas }];
        painter.paint(&device, &queue, &target, &fill, quality, &layers);
        Some(reds(&device, &queue, &target))
    }

    #[test]
    fn whole_pixels_stay_sharp_squares() {
        // Three times as large, which leaves two rows above and below, and a column.
        let quality = Quality { rows: 20, whole_pixels: true, ..Quality::default() };
        let Some(reds) = one_pixel(&quality) else { return };
        let expected = |place: u32| match (place % SIDE, place / SIDE) {
            (63, _) | (_, 0 | 1 | 62 | 63) => 0,
            (0..3, 2..5) => 200,
            _ => 50,
        };
        assert!(reds.into_iter().eq((0..SIDE * SIDE).map(expected)));
    }

    #[test]
    fn a_brighter_picture_keeps_its_black() {
        let red = |brightness| {
            let quality = Quality { brightness, ..Quality::default() };
            one_pixel(&quality).map(|reds| [reds[0], reds[1]])
        };
        let Some(usual) = red(1.0) else { return };
        assert_eq!(usual, [200, 50]);
        let [Some(bright), Some(dark)] = [2.0, 0.5].map(red) else { panic!("there is a card") };
        // 255 * (50 / 255) ^ (1 / 2), and ^ 2.
        assert_eq!((bright, dark), ([226, 113], [157, 10]));
    }

    #[test]
    fn a_card_that_can_tell_its_time_does() {
        let Some((device, queue)) = open() else { return };
        let Some(mut stopwatch) = Stopwatch::new(&device, &queue) else { return };
        let target = target(&device, wgpu::TextureFormat::Rgba8Unorm);
        assert_eq!(stopwatch.read(&device), None);
        // More than can be on their way at once.
        for _ in 0..10 {
            queue.submit([stopwatch.start(&device, &target)]);
            stopwatch.stop(&device, &queue, &target);
        }
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let time = stopwatch.read(&device).expect("all of them are done");
        assert!(time < Duration::from_secs(1), "{time:?} for nothing");
    }

    #[test]
    fn the_time_until_a_picture_is_built_is_not_the_cards() {
        let Some((device, queue)) = open() else { return };
        let Some(mut stopwatch) = Stopwatch::new(&device, &queue) else { return };
        let target = target(&device, wgpu::TextureFormat::Rgba8Unorm);
        let slow = Duration::from_millis(200);
        let mut measured = || {
            let start_note = stopwatch.start(&device, &target);
            // As if the picture took long to put together.
            std::thread::sleep(slow);
            queue.submit([start_note]);
            stopwatch.stop(&device, &queue, &target);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            stopwatch.read(&device).expect("it is done")
        };
        // The card also counts it if the thread of the test is put aside between the two
        // marks, as it can be on a busy computer. So one clean try of a few is enough.
        let times: Vec<Duration> = (0..5).map(|_| measured()).collect();
        assert!(times.iter().any(|time| *time < slow / 2), "{times:?}");
    }
}
