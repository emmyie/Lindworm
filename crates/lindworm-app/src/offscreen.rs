use crate::canvas::Canvas;
use crate::renderer::{ShapePainter, open_device};
use crate::window::Layer;

/// The graphics card copies rows in multiples of 256 bytes, or 64 pixels.
const ROW_PIXELS: u32 = 64;

/// An image as rows of red, green, blue and opacity bytes, from the top.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Draws one frame without a window. The picture is at least `width` pixels
/// wide, rounded up to a multiple of 64.
///
/// # Errors
///
/// If there is no usable graphics card, or if it fails while drawing.
pub fn render_picture(
    view_half: [f32; 2],
    width: u32,
    draw: impl FnOnce(&mut Canvas),
) -> Result<Picture, String> {
    let width = width.next_multiple_of(ROW_PIXELS);
    let height = (width as f32 * view_half[1] / view_half[0]).round() as u32;
    let mut canvas = Canvas::new(view_half);
    draw(&mut canvas);
    let viewport = [0.0, 0.0, width as f32, height as f32];
    render_layers([width, height], &[Layer { viewport, canvas }])
}

/// Draws layers as a window would, but into a picture. The width is rounded up
/// to a multiple of 64.
///
/// # Errors
///
/// If there is no usable graphics card, or if it fails while drawing.
pub fn render_layers(size: [u32; 2], layers: &[Layer]) -> Result<Picture, String> {
    let [width, height] = [size[0].next_multiple_of(ROW_PIXELS), size[1]];
    let instance = wgpu::Instance::default();
    let (_, device, queue) = pollster::block_on(open_device(&instance, None))?;
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("picture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let target = texture.create_view(&Default::default());
    ShapePainter::new(&device, format).paint(&device, &queue, &target, layers);

    let pixels = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("picture"),
        size: u64::from(width) * u64::from(height) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &pixels,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    pixels.map_async(wgpu::MapMode::Read, .., |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| format!("the graphics card did not finish: {error}"))?;
    let rgba = pixels
        .get_mapped_range(..)
        .map_err(|error| format!("cannot read the picture back: {error}"))?
        .to_vec();
    Ok(Picture { width, height, rgba })
}
