//! Asks the graphics card how long it works on a picture.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// How many answers can be on their way. A card is at most a few pictures behind.
const ANSWERS: usize = 4;
/// Two times, of 8 bytes each.
const SIZE: u64 = 16;

pub(crate) struct Stopwatch {
    times: wgpu::QuerySet,
    /// The card cannot write its times into a buffer that programs can read.
    written: wgpu::Buffer,
    free: Vec<wgpu::Buffer>,
    /// Those that can be read, or that failed.
    ready: (Sender<Answer>, Receiver<Answer>),
    /// How many nanoseconds a step of the card's clock is.
    step: f32,
    last: Option<Duration>,
}

struct Answer {
    buffer: wgpu::Buffer,
    is_readable: bool,
}

impl Stopwatch {
    /// What a card needs for this. Not every one has it.
    pub const NEEDS: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY;

    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Stopwatch> {
        if !device.features().contains(Stopwatch::NEEDS) {
            return None;
        }
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("times"),
                size: SIZE,
                usage,
                mapped_at_creation: false,
            })
        };
        let read = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ;
        Some(Stopwatch {
            times: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("times"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            written: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            free: (0..ANSWERS).map(|_| buffer(read)).collect(),
            ready: channel(),
            step: queue.get_timestamp_period(),
            last: None,
        })
    }

    /// What notes the start. Hand it to the card together with the first work of the picture,
    /// or the card also counts the time until that work is ready. The card waits for the
    /// screen before it, so that this is not measured either.
    pub fn start(&self, device: &wgpu::Device, target: &wgpu::Texture) -> wgpu::CommandBuffer {
        let mut encoder = device.create_command_encoder(&Default::default());
        self.note(&mut encoder, target, wgpu::LoadOp::Clear(wgpu::Color::BLACK), 0);
        encoder.finish()
    }

    /// Call it after everything was drawn.
    pub fn stop(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::Texture) {
        // With all answers on their way, this picture is not measured.
        let Some(buffer) = self.free.pop() else { return };
        let mut encoder = device.create_command_encoder(&Default::default());
        self.note(&mut encoder, target, wgpu::LoadOp::Load, 1);
        encoder.resolve_query_set(&self.times, 0..2, &self.written, 0);
        encoder.copy_buffer_to_buffer(&self.written, 0, &buffer, 0, SIZE);
        queue.submit([encoder.finish()]);
        let (ready, read) = (self.ready.0.clone(), buffer.clone());
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            // Nobody listens any more when the window closes.
            let _ = ready.send(Answer { buffer: read, is_readable: result.is_ok() });
        });
    }

    /// Notes the time when a pass that draws nothing is done.
    fn note(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        load: wgpu::LoadOp<wgpu::Color>,
        place: u32,
    ) {
        let view = target.create_view(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("times"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: &self.times,
                beginning_of_pass_write_index: None,
                end_of_pass_write_index: Some(place),
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }

    /// How long one of the last pictures took. Never waits for the card.
    pub fn read(&mut self, device: &wgpu::Device) -> Option<Duration> {
        // A lost device shows itself elsewhere.
        let _ = device.poll(wgpu::PollType::Poll);
        while let Ok(Answer { buffer, is_readable }) = self.ready.1.try_recv() {
            if is_readable {
                if let Ok(bytes) = buffer.get_mapped_range(..) {
                    let times: Vec<u64> = bytemuck::pod_collect_to_vec(&bytes);
                    // Some cards start their clock again now and then.
                    let steps = times[1].saturating_sub(times[0]) as f32;
                    self.last = Some(Duration::from_secs_f32(steps * self.step / 1e9));
                }
                buffer.unmap();
            }
            self.free.push(buffer);
        }
        self.last
    }
}
