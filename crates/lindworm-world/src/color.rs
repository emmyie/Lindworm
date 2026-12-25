use lindworm_sim::{Fx, StateHash, StateHasher};

/// Red, green, blue and opacity, each from 0 to 255.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const WHITE: Color = Color::hex(0xFF_FF_FF);
    pub const BLACK: Color = Color::hex(0);

    /// A color as it is written on the web, such as `0xFFDF9A`.
    pub const fn hex(rgb: u32) -> Color {
        Color([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
    }

    /// The same with eight digits. The last two are the opacity, such as `0xFFDF9A80`.
    pub const fn hexa(rgba: u32) -> Color {
        Color(rgba.to_be_bytes())
    }

    /// From 0 for invisible to 1.
    pub fn with_opacity(self, opacity: Fx) -> Color {
        let [red, green, blue, _] = self.0;
        Color([red, green, blue, to_byte(opacity * Fx::int(255))])
    }

    /// Lets through more of what is behind it.
    pub(crate) fn dim(&mut self) {
        self.0[3] = (u32::from(self.0[3]) * 2 / 5) as u8;
    }

    /// This color at 0, `other` at 1, and a mix in between.
    pub fn mix(self, other: Color, part: Fx) -> Color {
        let part = part.clamp(Fx::ZERO, Fx::ONE);
        let mut mixed = self.0;
        for (channel, to) in mixed.iter_mut().zip(other.0) {
            let from = Fx::int(i32::from(*channel));
            *channel = to_byte(from + (Fx::int(i32::from(to)) - from) * part);
        }
        Color(mixed)
    }

    /// Reads six hex digits, or eight with the opacity.
    pub fn parse(text: &str) -> Option<Color> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        let is_hex = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
        let number = u32::from_str_radix(digits, 16).ok().filter(|_| is_hex)?;
        match digits.len() {
            6 => Some(Color::hex(number)),
            8 => Some(Color(number.to_be_bytes())),
            _ => None,
        }
    }
}

fn to_byte(value: Fx) -> u8 {
    (value + Fx::ratio(1, 2)).floor().clamp(0, 255) as u8
}

impl Default for Color {
    fn default() -> Color {
        Color::WHITE
    }
}

impl core::fmt::Display for Color {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let [red, green, blue, opacity] = self.0;
        write!(f, "{red:02x}{green:02x}{blue:02x}")?;
        if opacity < 255 { write!(f, "{opacity:02x}") } else { Ok(()) }
    }
}

impl StateHash for Color {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}
