use core::fmt;

use crate::sine_table::QUARTER_SINE;
use crate::storage::at;
use crate::{Fx, Vec2};

/// A direction, where 65,536 is a full turn. Zero points along positive `x`
/// and angles grow counterclockwise. Adding past a full turn wraps around.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Angle(u16);

impl fmt::Debug for Angle {
    /// Degrees with one decimal, computed without floats.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tenths = (u32::from(self.0) * 3600) >> 16;
        write!(f, "{}.{} deg", tenths / 10, tenths % 10)
    }
}

impl Angle {
    pub const fn from_raw(raw: u16) -> Angle {
        Angle(raw)
    }

    pub const fn raw(self) -> u16 {
        self.0
    }

    pub const fn turned_by(self, raw: i16) -> Angle {
        Angle(self.0.wrapping_add_signed(raw))
    }

    pub fn sin(self) -> Fx {
        let quarter = self.0 >> 14;
        let into_quarter = u32::from(self.0 & 0x3FFF);
        // Quarters 1 and 3 read the table backwards, 2 and 3 are negative.
        let position = if quarter & 1 == 1 { 0x4000 - into_quarter } else { into_quarter };
        let value = quarter_sine(position);
        Fx::from_raw(if quarter & 2 == 2 { -value } else { value })
    }

    pub fn cos(self) -> Fx {
        self.turned_by(0x4000).sin()
    }

    /// A vector of length 1 in this direction.
    pub fn direction(self) -> Vec2 {
        Vec2::new(self.cos(), self.sin())
    }
}

/// Sine of 0 to a quarter turn (0x4000), blending between table entries that
/// are 64 apart.
fn quarter_sine(position: u32) -> i32 {
    let index = position / 64;
    let blend = (position % 64) as i32;
    let low = *at(&QUARTER_SINE, index);
    if blend == 0 {
        return low;
    }
    let high = *at(&QUARTER_SINE, index + 1);
    low + ((high - low) * blend + 32) / 64
}

#[cfg(test)]
#[allow(clippy::float_arithmetic, clippy::disallowed_types)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_are_exact() {
        let turns = [0, 0x4000, 0x8000, 0xC000].map(|raw| Angle::from_raw(raw).direction());
        let (one, zero) = (Fx::ONE, Fx::ZERO);
        assert_eq!(
            turns,
            [
                Vec2::new(one, zero),
                Vec2::new(zero, one),
                Vec2::new(-one, zero),
                Vec2::new(zero, -one)
            ]
        );
    }

    #[test]
    fn every_angle_is_close_to_the_real_sine() {
        for raw in 0..=u16::MAX {
            let expected = (f64::from(raw) / 65_536.0 * std::f64::consts::TAU).sin();
            let actual = f64::from(Angle::from_raw(raw).sin().raw()) / 65_536.0;
            assert!(
                (expected - actual).abs() < 0.000_03,
                "angle {raw}: {actual}, expected {expected}"
            );
        }
    }
}
