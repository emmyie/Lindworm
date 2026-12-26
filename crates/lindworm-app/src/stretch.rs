//! Shows a picture with fewer pixels than the window has, so that slow graphics cards have
//! less to do. Also for windows that only take linear colors, which would blend otherwise.

pub(crate) struct Stretcher {
    pipeline: wgpu::RenderPipeline,
    /// Blends the pixels.
    smooth: wgpu::Sampler,
    /// Leaves them as squares.
    sharp: wgpu::Sampler,
    /// The brightness.
    look: wgpu::Buffer,
    picture: wgpu::Texture,
    bindings: [wgpu::BindGroup; 2],
}

/// How the picture gets into the window.
pub(crate) struct Stretch {
    /// Left, top, width and height in pixels.
    pub area: [u32; 4],
    pub is_sharp: bool,
    pub brightness: f32,
}

impl Stretcher {
    /// `format` is that of the window. The picture never converts colors.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2]) -> Stretcher {
        let plain = format.remove_srgb_suffix();
        let wants_linear = f64::from(u8::from(format != plain));
        let shader = device.create_shader_module(wgpu::include_wgsl!("stretch.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stretch"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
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
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = |filter| {
            let (mag_filter, min_filter) = (filter, filter);
            let wanted = wgpu::SamplerDescriptor { mag_filter, min_filter, ..Default::default() };
            device.create_sampler(&wanted)
        };
        let [smooth, sharp] = [wgpu::FilterMode::Linear, wgpu::FilterMode::Nearest].map(sampler);
        let look = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("brightness"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let picture = picture_of(device, plain, size);
        let bindings =
            [&smooth, &sharp].map(|sampler| bind(device, &pipeline, sampler, &picture, &look));
        Stretcher { pipeline, smooth, sharp, look, picture, bindings }
    }

    /// The picture to draw on, with this width and height.
    pub fn picture(&mut self, device: &wgpu::Device, size: [u32; 2]) -> &wgpu::Texture {
        if [self.picture.width(), self.picture.height()] != size {
            self.picture = picture_of(device, self.picture.format(), size);
            self.bindings = [&self.smooth, &self.sharp]
                .map(|sampler| bind(device, &self.pipeline, sampler, &self.picture, &self.look));
        }
        &self.picture
    }

    /// Puts the picture into its part of the target, and leaves the rest black.
    pub fn stretch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::Texture,
        how: &Stretch,
    ) {
        // The darkest that still shows something.
        let power = 1.0 / how.brightness.max(0.05);
        queue.write_buffer(&self.look, 0, bytemuck::cast_slice(&[power, 0.0, 0.0, 0.0]));
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("stretch"),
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
        let [left, top, width, height] = how.area.map(|side| side as f32);
        pass.set_viewport(left, top, width, height, 0.0, 1.0);
        pass.set_bind_group(0, &self.bindings[usize::from(how.is_sharp)], &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        queue.submit([encoder.finish()]);
    }
}

/// Like [`bind_picture`], and with the brightness.
fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    picture: &wgpu::Texture,
    look: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let view = picture.create_view(&Default::default());
    let resources = [
        wgpu::BindingResource::TextureView(&view),
        wgpu::BindingResource::Sampler(sampler),
        look.as_entire_binding(),
    ];
    let entries = (0..).zip(resources);
    let entries = entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stretch"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries.collect::<Vec<_>>(),
    })
}

/// One that can be drawn on and then read.
pub(crate) fn picture_of(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    [width, height]: [u32; 2],
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stretched picture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// For a pipeline that reads one picture.
pub(crate) fn bind_picture(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    picture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = picture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("stretch"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}
