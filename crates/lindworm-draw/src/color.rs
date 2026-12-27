use bytemuck::{Pod, Zeroable};

/// Red, green, blue and opacity, from 0 to 255.
#[derive(Clone, Copy, PartialEq, Eq, Pod, Zeroable, Debug)]
#[repr(C)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const CLEAR: Color = Color([0; 4]);

    /// From a hexadecimal color such as `0xff8800`.
    pub const fn hex(rgb: u32) -> Color {
        Color([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
    }

    /// The reverse of [`Color::hex`]. Leaves out the opacity.
    pub fn to_hex(self) -> u32 {
        let Color([r, g, b, _]) = self;
        u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    }

    /// Red, green and blue as far as they are opaque, which is what mixes well.
    pub fn premultiplied(self) -> [u8; 4] {
        let Color([red, green, blue, alpha]) = self;
        let part = |value: u8| ((u16::from(value) * u16::from(alpha) + 127) / 255) as u8;
        [part(red), part(green), part(blue), alpha]
    }

    /// Makes it more transparent. 1 changes nothing.
    pub fn opacity(self, opacity: f32) -> Color {
        let Color([r, g, b, a]) = self;
        Color([r, g, b, (f32::from(a) * opacity.clamp(0.0, 1.0)).round() as u8])
    }

    /// The color between two others. `blend` goes from 0 to 1.
    pub fn mix(self, other: Color, blend: f32) -> Color {
        let (from, to) = (self.0, other.0);
        Color([0, 1, 2, 3].map(|part| {
            let [from, to] = [from[part], to[part]].map(f32::from);
            (from + (to - from) * blend.clamp(0.0, 1.0)).round() as u8
        }))
    }

    /// From 0 for black to 1 for white, as the eye sees it.
    pub fn brightness(self) -> f32 {
        let [r, g, b] = [self.0[0], self.0[1], self.0[2]].map(f32::from);
        (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
    }
}
