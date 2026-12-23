use std::sync::Arc;

use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use crate::canvas::{Canvas, Shape};
use crate::window::{Layer, Screen};

/// Draws canvases to a texture of one format.
pub(crate) struct ShapePainter {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    /// The format converts colors to sRGB itself, so it needs linear ones.
    wants_linear: bool,
}

impl ShapePainter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> ShapePainter {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shapes.wgsl"));
        let attributes =
            wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32];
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
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let wants_linear = format != format.remove_srgb_suffix();
        let buffer = shape_buffer(device, 1024);
        ShapePainter { pipeline, buffer, wants_linear }
    }

    /// Draws each layer into its viewport, from back to front, and leaves the
    /// rest black.
    pub fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        layers: &[Layer],
    ) {
        let mut shapes = Vec::new();
        let mut ends = Vec::new();
        for layer in layers {
            shapes.extend(self.to_screen(&layer.canvas));
            ends.push(shapes.len() as u32);
        }
        if self.buffer.size() < size_of_val(&shapes[..]) as u64 {
            self.buffer = shape_buffer(device, shapes.len().next_power_of_two());
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&shapes));

        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shapes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        let mut start = 0;
        for (layer, end) in layers.iter().zip(ends) {
            let [left, top, width, height] = layer.viewport;
            pass.set_viewport(left, top, width, height, 0.0, 1.0);
            pass.draw(0..6, start..end);
            start = end;
        }
        drop(pass);
        queue.submit([encoder.finish()]);
    }

    /// Converts world units to the graphics card's -1 to 1, behind a box that
    /// fills the view with the background color.
    fn to_screen(&self, canvas: &Canvas) -> Vec<Shape> {
        let [half_x, half_y] = canvas.view_half;
        let [camera_x, camera_y] = canvas.camera;
        let background = canvas.background.0;
        let backdrop = Shape { center: [0.0; 2], half: [1.0; 2], color: background, round: 0.0 };
        let shapes = canvas.shapes.iter().map(|shape| Shape {
            center: [(shape.center[0] - camera_x) / half_x, (shape.center[1] - camera_y) / half_y],
            half: [shape.half[0] / half_x, shape.half[1] / half_y],
            ..*shape
        });
        let color = |[r, g, b, a]: [f32; 4]| {
            if self.wants_linear {
                [to_linear(r), to_linear(g), to_linear(b), a]
            } else {
                [r, g, b, a]
            }
        };
        std::iter::once(backdrop)
            .chain(shapes)
            .map(|shape| Shape { color: color(shape.color), ..shape })
            .collect()
    }
}

fn shape_buffer(device: &wgpu::Device, shapes: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shapes"),
        size: (shapes * size_of::<Shape>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn to_linear(value: f32) -> f32 {
    if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

/// The largest area with the view's proportions that fits in the middle of
/// `area`. Both are left, top, width and height.
pub fn fit_viewport(area: [f32; 4], view_half: [f32; 2]) -> [f32; 4] {
    let [left, top, width, height] = area;
    let scale = (width / view_half[0]).min(height / view_half[1]);
    let fitted = [view_half[0] * scale, view_half[1] * scale];
    [left + (width - fitted[0]) / 2.0, top + (height - fitted[1]) / 2.0, fitted[0], fitted[1]]
}

/// Asks for no more than WebGL 2 offers, so that every platform behaves alike.
pub(crate) async fn open_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: surface,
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
        let (adapter, device, queue) = open_device(&instance, Some(&surface)).await?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the graphics adapter cannot draw in this window")?;
        config.present_mode = wgpu::PresentMode::AutoVsync;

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
        Ok(WindowRenderer { window, surface, config, device, queue, painter })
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

    pub fn screen(&self) -> Screen {
        let size = [self.config.width as f32, self.config.height as f32];
        Screen { size, scale: self.window.scale_factor() as f32 }
    }

    pub fn draw(&mut self, layers: &[Layer]) {
        use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Suboptimal, Success};
        let frame = match self.surface.get_current_texture() {
            Success(frame) | Suboptimal(frame) => frame,
            Outdated | Lost => return self.surface.configure(&self.device, &self.config),
            // Hidden or busy: skip this frame.
            _ => return,
        };
        let target = frame.texture.create_view(&Default::default());
        self.painter.paint(&self.device, &self.queue, &target, layers);
        self.window.pre_present_notify();
        self.queue.present(frame);
    }
}
