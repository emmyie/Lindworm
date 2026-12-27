//! Makes the icon of a game from one of its pictures.

use lindworm_app::Icon;
use lindworm_draw::Spot;
use lindworm_world::Sheet;

use crate::pictures::{Image, frame_of};

/// The first frame of a PNG file as a square with this many pixels at each side. What is
/// not a square gets clear space around it. A small picture stays sharp when it grows.
///
/// # Errors
///
/// If it is no PNG file, or if it is too large.
pub fn icon_of(file: &[u8], sheet: Option<&Sheet>, side: u32) -> Result<Icon, String> {
    let image = Image::read(file)?;
    let frame = sheet.and_then(|sheet| frame_of(&image, sheet.columns, sheet.rows));
    let whole = Spot { left: 0, top: 0, width: image.width, height: image.height, page: 0 };
    let frame = frame.unwrap_or(whole);
    let rows = 0..side;
    let pixels = rows.flat_map(|y| (0..side).map(move |x| [x, y]));
    let pixels = pixels.flat_map(|at| mean(&image, frame, at, side)).collect();
    Ok(Icon { side, pixels })
}

/// The mean of all pixels of a frame that one pixel of the icon stands for.
fn mean(image: &Image, frame: Spot, at: [u32; 2], side: u32) -> [u8; 4] {
    let longest = frame.width.max(frame.height).max(1);
    // Which rows or columns of the frame, counted in a square around it.
    let part = |at: u32, length: u32| {
        let first = at * longest / side;
        let end = ((at + 1) * longest / side).max(first + 1);
        let before = (longest - length) / 2;
        (first..end).filter_map(move |place| place.checked_sub(before).filter(|at| *at < length))
    };
    let count = {
        let covered = |at: u32| ((at + 1) * longest / side).max(at * longest / side + 1);
        at.map(|at| covered(at) - at * longest / side).iter().product::<u32>()
    };
    let mut sum = [0_u32; 4];
    for y in part(at[1], frame.height) {
        for x in part(at[0], frame.width) {
            let place = ((frame.top + y) * image.width + frame.left + x) as usize * 4;
            for (sum, value) in sum.iter_mut().zip(&image.pixels[place..]) {
                *sum += u32::from(*value);
            }
        }
    }
    let [red, green, blue, alpha] = sum;
    // The colors of the image are multiplied with the opacity already.
    let color = |part: u32| (part * 255).checked_div(alpha).unwrap_or(0).min(255) as u8;
    [color(red), color(green), color(blue), (alpha / count) as u8]
}

/// The icon as a PNG file.
///
/// # Errors
///
/// If it has another number of pixels than it says.
pub fn icon_file(icon: &Icon) -> Result<Vec<u8>, String> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, icon.side, icon.side);
    encoder.set_color(png::ColorType::Rgba);
    let written = encoder.write_header().and_then(|mut writer| {
        writer.write_image_data(&icon.pixels)?;
        writer.finish()
    });
    written.map_err(|error| error.to_string())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn picture(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        let at = |place: u32| color(place % width, place / width);
        let pixels: Vec<u8> = (0..width * height).flat_map(at).collect();
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        file
    }

    fn pixel(icon: &Icon, x: u32, y: u32) -> [u8; 4] {
        let place = ((y * icon.side + x) * 4) as usize;
        icon.pixels[place..place + 4].try_into().unwrap()
    }

    #[test]
    fn a_small_picture_stays_sharp_and_a_large_one_is_blended() {
        let file = picture(2, 2, |x, _| if x == 0 { RED } else { BLUE });
        let large = icon_of(&file, None, 8).unwrap();
        assert_eq!([pixel(&large, 3, 0), pixel(&large, 4, 7)], [RED, BLUE]);
        let small = icon_of(&file, None, 1).unwrap();
        assert_eq!(small.pixels, [127, 0, 127, 255]);
    }

    #[test]
    fn a_wide_picture_gets_clear_space_and_a_sheet_gives_its_first_frame() {
        let file = picture(4, 2, |x, _| if x < 2 { RED } else { BLUE });
        let whole = icon_of(&file, None, 4).unwrap();
        assert_eq!(pixel(&whole, 0, 0), [0; 4]);
        assert_eq!([pixel(&whole, 0, 1), pixel(&whole, 3, 2)], [RED, BLUE]);
        let sheet = Sheet { columns: 2, ..Sheet::new("moth.png") };
        let first = icon_of(&file, Some(&sheet), 4).unwrap();
        assert!(first.pixels.as_chunks().0.iter().all(|pixel| *pixel == RED));
    }

    /// The colors of clear pixels are not mixed into those that can be seen.
    #[test]
    fn the_edge_of_a_picture_keeps_its_color() {
        let file = picture(2, 1, |x, _| if x == 0 { RED } else { [0, 255, 0, 0] });
        let icon = icon_of(&file, None, 1).unwrap();
        assert_eq!(icon.pixels[..3], RED[..3]);
        assert!(icon.pixels[3] < 255);
    }

    #[test]
    fn an_icon_becomes_a_picture_file() {
        let icon = icon_of(&picture(1, 1, |_, _| RED), None, 16).unwrap();
        let file = icon_file(&icon).unwrap();
        assert_eq!(icon_of(&file, None, 16), Ok(icon));
        assert!(icon_of(b"text", None, 16).is_err());
    }
}
