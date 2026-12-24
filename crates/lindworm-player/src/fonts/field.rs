//! Turns the picture of a letter into one that says how far it is to its edge.

use lindworm_draw::SIGN_REACH;

use super::face::Image;

/// Further away than anything in a picture, squared.
const FAR: f32 = 1e12;

/// See [`Shape::smooth_sign`](lindworm_draw::Shape::smooth_sign).
pub fn field(image: &Image) -> Image {
    let reach = SIGN_REACH as usize;
    let (columns, rows) = (image.width as usize, image.height as usize);
    let [width, height] = [columns + 2 * reach, rows + 2 * reach];
    // For every pixel, the square of the way to the letter, and to what is around it. A
    // pixel that is partly filled is on the edge, or a part of a pixel away from it.
    let mut to_letter = vec![FAR; width * height];
    let mut to_outside = vec![0.0; width * height];
    for (index, ink) in image.pixels.iter().enumerate().filter(|(_, ink)| **ink > 0) {
        let place = (index / columns + reach) * width + index % columns + reach;
        let past = f32::from(*ink) / 255.0 - 0.5;
        to_letter[place] = (-past).max(0.0).powi(2);
        to_outside[place] = if *ink == 255 { FAR } else { past.max(0.0).powi(2) };
    }
    for ways in [&mut to_letter, &mut to_outside] {
        for column in 0..width {
            shorten(ways, (column, width, height));
        }
        for row in 0..height {
            shorten(ways, (row * width, 1, width));
        }
    }
    let ways = to_letter.iter().zip(&to_outside);
    let pixels = ways.map(|(to_letter, to_outside)| {
        let inside = to_outside.sqrt() - to_letter.sqrt();
        ((0.5 + inside / (2.0 * reach as f32)) * 255.0).round() as u8
    });
    Image {
        left: image.left - reach as i32,
        top: image.top + reach as i32,
        width: width as u32,
        height: height as u32,
        pixels: pixels.collect(),
    }
}

/// Finds shorter ways that go along a row or a column: its first pixel, the step to the
/// next one, and how many there are.
///
/// Over every pixel stands a parabola with the way from there to all others, and the
/// lowest one counts. This is the method of Felzenszwalb and Huttenlocher.
fn shorten(ways: &mut [f32], (first, step, count): (usize, usize, usize)) {
    let line: Vec<f32> = (0..count).map(|at| ways[first + at * step]).collect();
    let square = |number: usize| (number * number) as f32;
    // The parabolas that are the lowest somewhere, and from where on.
    let mut lowest: Vec<(usize, f32)> = vec![(0, f32::MIN)];
    for at in 1..count {
        while let Some((other, from)) = lowest.last().copied() {
            let rise = line[at] + square(at) - line[other] - square(other);
            let meets = rise / (2 * (at - other)) as f32;
            if meets > from {
                lowest.push((at, meets));
                break;
            }
            lowest.pop();
        }
    }
    let mut now = 0;
    for at in 0..count {
        while lowest.get(now + 1).is_some_and(|(_, from)| *from < at as f32) {
            now += 1;
        }
        let other = lowest[now].0;
        ways[first + at * step] = line[other] + square(at.abs_diff(other));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_tells_how_far_the_edge_is() {
        // A box of 9 x 5 pixels, whose last column is only half filled.
        let ink = |index: usize| if index % 9 == 8 { 128 } else { 255 };
        let pixels = (0..45).map(ink).collect();
        let field = field(&Image { left: 3, top: 5, width: 9, height: 5, pixels });
        assert_eq!((field.left, field.top, field.width, field.height), (-9, 17, 33, 29));
        let way = |x: usize, y: usize| {
            (f32::from(field.pixels[y * 33 + x]) / 255.0 - 0.5) * 2.0 * SIGN_REACH as f32
        };
        for (x, y, expected) in [
            (12, 14, 1.0),
            (14, 14, 3.0),
            (11, 14, -1.0),
            (4, 14, -8.0),
            (20, 14, 0.0),
            (24, 14, -4.0),
            (9, 8, -5.0),
            (0, 0, -12.0),
        ] {
            assert!((way(x, y) - expected).abs() < 0.06, "{x}, {y}: {}", way(x, y));
        }
    }
}
