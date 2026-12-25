use std::sync::Arc;

use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use lindworm_draw::{Atlas, Shape};

use crate::stretch::Stretcher;
use crate::window::{Layer, Screen};

/// Draws canvases to a texture of one format.
struct ShapePainter {
    pipeline: wgpu::RenderPipeline,
    /// The shapes from back to front, with [`MOST_IN_BUFFER`] in each but the last.
    buffers: Vec<wgpu::Buffer>,
    /// Width and height of the target, for the shader.
    target_size: wgpu::Buffer,
    letters: wgpu::Texture,
    pictures: wgpu::Texture,
    /// The corners of all forms of the frame.
    corners: wgpu::Texture,
    /// The letters of games.
    signs: wgpu::Texture,
    bindings: wgpu::BindGroup,
    /// It was said that something is too large, which is enough once.
    has_told_too_large: bool,
}

impl ShapePainter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> ShapePainter {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shapes.wgsl"));
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Unorm8x4, 6 => Unorm8x4, 7 => Uint32
        ];
        // The format converts colors to sRGB itself, so it needs linear ones.
        let wants_linear = f64::from(u8::from(format != format.remove_srgb_suffix()));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shapes"),
            layout: None,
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
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[("wants_linear", wants_linear)],
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let target_size = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("target size"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let letters = atlas_texture(device, 1, LETTERS);
        let pictures = atlas_texture(device, 1, PICTURES);
        let corners = corner_texture(device, 1);
        let signs = atlas_texture(device, 1, LETTERS);
        let textures = [&letters, &pictures, &corners, &signs];
        let bindings = bind(device, &pipeline, &target_size, textures);
        let buffers = vec![shape_buffer(device, 1024)];
        let has_told_too_large = false;
        ShapePainter {
            pipeline,
            buffers,
            target_size,
            letters,
            pictures,
            corners,
            signs,
            bindings,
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
        let (mut shapes, mut corners) = (Vec::new(), Vec::new());
        for layer in layers {
            let before = corners.len();
            shapes.extend(to_pixels(layer).map(|shape| shape.after_corners(before)));
            corners.extend_from_slice(&layer.canvas.corners);
        }
        self.load_corners(device, queue, corners);
        self.load_shapes(device, queue, &shapes);
        let size = [target.width() as f32, target.height() as f32, 0.0, 0.0];
        queue.write_buffer(&self.target_size, 0, bytemuck::cast_slice(&size));

        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shapes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        for (buffer, shapes) in self.buffers.iter().zip(shapes.chunks(MOST_IN_BUFFER)) {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..shapes.len() as u32);
        }
        drop(pass);
        queue.submit([encoder.finish()]);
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

    /// Like [`load_letters`](Self::load_letters), but leaves out what the graphics
    /// card cannot hold.
    pub fn load_pictures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, atlas: &mut Atlas) {
        if self.is_too_large(device, atlas, "pictures") {
            return;
        }
        if self.pictures.width() != atlas.size() {
            self.pictures = atlas_texture(device, atlas.size(), PICTURES);
            self.bind_again(device);
        }
        upload(queue, &self.pictures, atlas);
    }

    /// The same for the letters of a game.
    pub fn load_signs(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, atlas: &mut Atlas) {
        if self.is_too_large(device, atlas, "letters") {
            return;
        }
        if self.signs.width() != atlas.size() {
            self.signs = atlas_texture(device, atlas.size(), LETTERS);
            self.bind_again(device);
        }
        upload(queue, &self.signs, atlas);
    }

    /// An old graphics card may only hold less than an atlas has. `what` it is made of is
    /// not shown right then, but everything else goes on.
    fn is_too_large(&mut self, device: &wgpu::Device, atlas: &Atlas, what: &str) -> bool {
        let (size, most) = (atlas.size(), device.limits().max_texture_dimension_2d);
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
        mut corners: Vec<[f32; 2]>,
    ) {
        if corners.is_empty() {
            return;
        }
        let rows = corners.len().div_ceil(CORNERS_IN_ROW as usize) as u32;
        // What does not fit would be about as many corners as the screen has pixels.
        let rows = rows.min(device.limits().max_texture_dimension_2d);
        if self.corners.height() < rows {
            self.corners = corner_texture(device, rows.next_power_of_two());
            self.bind_again(device);
        }
        corners.resize((rows * CORNERS_IN_ROW) as usize, [0.0; 2]);
        queue.write_texture(
            self.corners.as_image_copy(),
            bytemuck::cast_slice(&corners),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(CORNERS_IN_ROW * size_of::<[f32; 2]>() as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d { width: CORNERS_IN_ROW, height: rows, depth_or_array_layers: 1 },
        );
    }

    fn bind_again(&mut self, device: &wgpu::Device) {
        let ShapePainter { pipeline, target_size, letters, pictures, corners, signs, .. } = self;
        self.bindings = bind(device, pipeline, target_size, [letters, pictures, corners, signs]);
    }
}

fn upload(queue: &wgpu::Queue, texture: &wgpu::Texture, atlas: &mut Atlas) {
    let size = atlas.size();
    let Some((first_row, pixels)) = atlas.take_changes() else { return };
    let bytes_per_row = size * texture.format().block_copy_size(None).unwrap_or(1);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x: 0, y: first_row, z: 0 },
            ..texture.as_image_copy()
        },
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: size,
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
            corners: shape.corners.map(|corner| corner * scale[1]),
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

/// How many corners are next to each other in their texture.
const CORNERS_IN_ROW: u32 = 1024;

fn corner_texture(device: &wgpu::Device, rows: u32) -> wgpu::Texture {
    texture(device, [CORNERS_IN_ROW, rows], wgpu::TextureFormat::Rg32Float)
}

fn atlas_texture(device: &wgpu::Device, size: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    texture(device, [size; 2], format)
}

fn texture(
    device: &wgpu::Device,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shapes"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// The textures get the numbers from 1 on.
fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    target_size: &wgpu::Buffer,
    textures: [&wgpu::Texture; 4],
) -> wgpu::BindGroup {
    let views = textures.map(|texture| texture.create_view(&Default::default()));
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
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() })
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
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: ShapePainter,
    /// How many rows of pixels are drawn. With 0, as many as the window has.
    rows: u32,
    stretcher: Option<Stretcher>,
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
        let painter = ShapePainter::new(&device, config.format);
        let (rows, stretcher) = (0, None);
        Ok(WindowRenderer { window, surface, config, device, queue, painter, rows, stretcher })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        // A minimized window has no size, and cannot be configured.
        if width > 0 && height > 0 {
            let limit = self.device.limits().max_texture_dimension_2d;
            self.config.width = width.min(limit);
            self.config.height = height.min(limit);
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// How the next pictures are drawn. `is_unsynced` means that they do not wait for the
    /// screen to be ready.
    pub fn set_quality(&mut self, rows: u32, is_unsynced: bool) {
        self.rows = rows;
        let mode =
            if is_unsynced { wgpu::PresentMode::AutoNoVsync } else { wgpu::PresentMode::AutoVsync };
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Width and height of the window, as far as the graphics card can fill it.
    pub fn window_size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }

    /// Width and height of what is drawn, which can be less than the window has.
    fn drawn_size(&self) -> [u32; 2] {
        let (width, height) = (self.config.width, self.config.height);
        if self.rows == 0 || self.rows >= height {
            return [width, height];
        }
        let columns = f64::from(width) * f64::from(self.rows) / f64::from(height);
        [(columns.round() as u32).max(1), self.rows]
    }

    /// How large a pixel of the window is in what is drawn. 1 is the same size.
    pub fn shrink(&self) -> f32 {
        self.drawn_size()[1] as f32 / self.config.height as f32
    }

    pub fn screen(&self) -> Screen {
        let size = self.drawn_size().map(|side| side as f32);
        Screen { size, scale: self.window.scale_factor() as f32 * self.shrink() }
    }

    pub fn load_letters(&mut self, atlas: &mut Atlas) {
        self.painter.load_letters(&self.device, &self.queue, atlas);
    }

    pub fn load_pictures(&mut self, atlas: &mut Atlas) {
        self.painter.load_pictures(&self.device, &self.queue, atlas);
    }

    pub fn load_signs(&mut self, atlas: &mut Atlas) {
        self.painter.load_signs(&self.device, &self.queue, atlas);
    }

    /// Returns whether the window shows a new picture now.
    pub fn draw(&mut self, layers: &[Layer]) -> bool {
        use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Suboptimal, Success};
        let frame = match self.surface.get_current_texture() {
            Success(frame) | Suboptimal(frame) => frame,
            Outdated | Lost => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            // Hidden or busy: skip this frame.
            _ => return false,
        };
        let size = self.drawn_size();
        let (device, queue) = (&self.device, &self.queue);
        if size == [self.config.width, self.config.height] {
            self.painter.paint(device, queue, &frame.texture, layers);
        } else {
            let new = || Stretcher::new(device, self.config.format, size);
            let stretcher = self.stretcher.get_or_insert_with(new);
            self.painter.paint(device, queue, stretcher.picture(device, size), layers);
            stretcher.stretch(device, queue, &frame.texture);
        }
        self.window.pre_present_notify();
        self.queue.present(frame);
        true
    }
}

#[cfg(test)]
mod tests {
    use lindworm_draw::{Canvas, Color};

    use super::*;
    use crate::waiting::wait_for as now;

    const SIDE: u32 = 64;

    /// Nothing on computers without a graphics card, such as some that only run tests.
    fn open() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = now(instance.request_adapter(&Default::default())).ok()?;
        let required_limits = wgpu::Limits::downlevel_webgl2_defaults();
        let wanted = wgpu::DeviceDescriptor { required_limits, ..Default::default() };
        now(adapter.request_device(&wanted)).ok()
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
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut painter = ShapePainter::new(&device, target.format());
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
}
