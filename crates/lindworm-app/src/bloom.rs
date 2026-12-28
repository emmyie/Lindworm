//! Lets what glows shine on what is around it.

use crate::stretch::{bind_picture, picture_of};

/// What the shapes are drawn on.
pub(crate) const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How many rows the smallest step has for the height of a view. It decides how far light
/// reaches, which is the same part of the view on every screen.
const FEWEST_ROWS: f32 = 16.0;
const MOST_ROWS: f32 = 512.0;

/// What light is spread on. Fine enough that dim light has no rings.
const FINE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// For the few browsers and old graphics cards that cannot draw on the other one.
const COARSE: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;

/// The best that this graphics card can draw on.
pub(crate) fn step_format(adapter: &wgpu::Adapter) -> wgpu::TextureFormat {
    let features = adapter.get_texture_format_features(FINE);
    let is_fine = features.allowed_usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        && features.flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
        && features.flags.contains(wgpu::TextureFormatFeatureFlags::FILTERABLE);
    if is_fine { FINE } else { COARSE }
}

pub(crate) struct Bloom {
    step_format: wgpu::TextureFormat,
    gather: wgpu::RenderPipeline,
    shrink: wgpu::RenderPipeline,
    widen: wgpu::RenderPipeline,
    shine: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// One for each height of a view that glows. Views of one height share it.
    sets: Vec<Pictures>,
    /// The one of the last [`light`](Bloom::light).
    current: usize,
}

struct Pictures {
    /// The height of the view that the steps were made for.
    rows: f32,
    light: Step,
    /// Each smaller than the one before.
    steps: Vec<Step>,
    is_used: bool,
}

struct Step {
    picture: wgpu::Texture,
    view: wgpu::TextureView,
    /// For the pipelines that read it.
    gather: wgpu::BindGroup,
    shrink: wgpu::BindGroup,
    widen: wgpu::BindGroup,
    shine: wgpu::BindGroup,
}

impl Bloom {
    pub fn new(
        device: &wgpu::Device,
        target: wgpu::TextureFormat,
        step_format: wgpu::TextureFormat,
    ) -> Bloom {
        let shader = device.create_shader_module(wgpu::include_wgsl!("bloom.wgsl"));
        let pipeline = |entry_point, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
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
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let part = |src_factor, dst_factor| wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        let (zero, one) = (wgpu::BlendFactor::Zero, wgpu::BlendFactor::One);
        let strength = wgpu::BlendState {
            color: part(wgpu::BlendFactor::Constant, zero),
            alpha: part(one, zero),
        };
        // Bright colors get less, so that they do not all turn into white.
        let softly = wgpu::BlendState {
            color: part(wgpu::BlendFactor::OneMinusDst, one),
            alpha: part(zero, one),
        };
        let mixing = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        Bloom {
            step_format,
            gather: pipeline("gather", step_format, Some(strength)),
            shrink: pipeline("shrink", step_format, None),
            widen: pipeline("widen", step_format, Some(mixing)),
            shine: pipeline("shine", target, Some(softly)),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            sets: Vec::new(),
            current: 0,
        }
    }

    /// Call it before each picture. It lets go of what the last one did not use.
    pub fn begin(&mut self) {
        self.sets.retain_mut(|set| std::mem::take(&mut set.is_used));
    }

    /// What the shapes that glow are drawn on. It is as large as the target. `rows` is the
    /// height of the view on it.
    pub fn light(
        &mut self,
        device: &wgpu::Device,
        size: [u32; 2],
        rows: f32,
    ) -> &wgpu::TextureView {
        let fits = |known: &Pictures| {
            let light = &known.light.picture;
            [light.width(), light.height()] == size && known.rows == rows
        };
        self.current = self.sets.iter().position(fits).unwrap_or_else(|| {
            self.sets.push(self.make(device, size, rows));
            self.sets.len() - 1
        });
        let set = &mut self.sets[self.current];
        set.is_used = true;
        &set.light.view
    }

    fn make(&self, device: &wgpu::Device, size: [u32; 2], rows: f32) -> Pictures {
        #[cfg(test)]
        MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let step = |format, size| {
            let picture = picture_of(device, format, size);
            let bind = |pipeline| bind_picture(device, pipeline, &self.sampler, &picture);
            Step {
                view: picture.create_view(&Default::default()),
                gather: bind(&self.gather),
                shrink: bind(&self.shrink),
                widen: bind(&self.widen),
                shine: bind(&self.shine),
                picture,
            }
        };
        let doubled = std::iter::successors(Some(FEWEST_ROWS), |rows| Some(rows * 2.0));
        let heights: Vec<f32> =
            doubled.take_while(|height| *height < rows.min(MOST_ROWS + 1.0)).collect();
        let steps = heights.iter().rev().map(|height| {
            let part = height / rows;
            step(self.step_format, size.map(|side| ((side as f32 * part).round() as u32).max(1)))
        });
        let steps = steps.collect();
        Pictures { rows, light: step(LIGHT, size), steps, is_used: false }
    }

    /// Adds the light to the target, but only inside of the view, which is given with its
    /// left, top, width and height.
    pub fn shine(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        view: [f32; 4],
        strength: f32,
    ) {
        let Some(Pictures { light, steps, .. }) = self.sets.get(self.current) else { return };
        let Some(first) = steps.first() else { return };
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        draw(encoder, &self.gather, &light.gather, &first.view, clear, |pass| {
            // The numbers are squares there.
            let part = f64::from(strength.clamp(0.0, 1.0)).powi(2);
            pass.set_blend_constant(wgpu::Color { r: part, g: part, b: part, a: 1.0 });
        });
        for pair in steps.windows(2) {
            draw(encoder, &self.shrink, &pair[0].shrink, &pair[1].view, clear, |_| {});
        }
        for pair in steps.windows(2).rev() {
            let [wide, narrow] = [&pair[1], &pair[0]];
            draw(encoder, &self.widen, &wide.widen, &narrow.view, wgpu::LoadOp::Load, |_| {});
        }
        let (width, height) = (light.picture.width(), light.picture.height());
        let [left, top] = [view[0].max(0.0) as u32, view[1].max(0.0) as u32];
        let right = ((view[0] + view[2]).max(0.0).ceil() as u32).min(width);
        let bottom = ((view[1] + view[3]).max(0.0).ceil() as u32).min(height);
        if left >= right || top >= bottom {
            return;
        }
        draw(encoder, &self.shine, &first.shine, target, wgpu::LoadOp::Load, |pass| {
            pass.set_scissor_rect(left, top, right - left, bottom - top);
        });
    }
}

/// How many sets of pictures for glow were made, for the tests.
#[cfg(test)]
pub(crate) static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Fills a picture with what the pipeline makes of another one.
fn draw(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    from: &wgpu::BindGroup,
    to: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    prepare: impl FnOnce(&mut wgpu::RenderPass),
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bloom"),
        color_attachments: &[Some(attachment(to, load))],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, from, &[]);
    prepare(&mut pass);
    pass.draw(0..3, 0..1);
}

pub(crate) fn attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
    }
}
