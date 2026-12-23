use core::fmt;
use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use crate::Fx;
use crate::fx::narrow;

/// A 2D position, offset or velocity. Positive `y` points up.
///
/// Arithmetic panics on overflow, as it does for [`Fx`].
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Vec2 {
    pub x: Fx,
    pub y: Fx,
}

impl fmt::Debug for Vec2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.x, self.y)
    }
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2::new(Fx::ZERO, Fx::ZERO);

    pub const fn new(x: Fx, y: Fx) -> Vec2 {
        Vec2 { x, y }
    }

    /// Squared length with 32 bits after the point. It is kept in 64 bits
    /// because it overflows `Fx` once the length passes 181.
    pub fn length_squared(self) -> u64 {
        let x = u64::from(self.x.raw().unsigned_abs());
        let y = u64::from(self.y.raw().unsigned_abs());
        x * x + y * y
    }

    /// Length, rounded down.
    #[track_caller]
    pub fn length(self) -> Fx {
        // The root of a u64 is below 2^32, so the cast cannot lose anything.
        narrow(self.length_squared().isqrt() as i64, "vector length")
    }

    /// True if the two points are at most `distance` apart.
    #[track_caller]
    pub fn is_within(self, distance: Fx, other: Vec2) -> bool {
        let distance = u64::from(distance.raw().unsigned_abs());
        (self - other).length_squared() <= distance * distance
    }

    /// The same direction with length 1, or `fallback` for a zero vector.
    #[track_caller]
    pub fn normalized_or(self, fallback: Vec2) -> Vec2 {
        let length = self.length();
        if length == Fx::ZERO {
            return fallback;
        }
        Vec2::new(self.x / length, self.y / length)
    }

    /// The same direction, at most `limit` long.
    #[track_caller]
    pub fn clamp_length(self, limit: Fx) -> Vec2 {
        if self.is_within(limit, Vec2::ZERO) {
            self
        } else {
            self.normalized_or(Vec2::ZERO) * limit
        }
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    #[track_caller]
    fn add(self, other: Vec2) -> Vec2 {
        Vec2::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    #[track_caller]
    fn sub(self, other: Vec2) -> Vec2 {
        Vec2::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<Fx> for Vec2 {
    type Output = Vec2;
    #[track_caller]
    fn mul(self, scale: Fx) -> Vec2 {
        Vec2::new(self.x * scale, self.y * scale)
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    #[track_caller]
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

impl AddAssign for Vec2 {
    #[track_caller]
    fn add_assign(&mut self, other: Vec2) {
        *self = *self + other;
    }
}

impl SubAssign for Vec2 {
    #[track_caller]
    fn sub_assign(&mut self, other: Vec2) {
        *self = *self - other;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec2(x: i32, y: i32) -> Vec2 {
        Vec2::new(Fx::int(x), Fx::int(y))
    }

    #[test]
    fn length_works_far_beyond_the_range_of_a_squared_fx() {
        assert_eq!(vec2(3, -4).length(), Fx::int(5));
        assert_eq!(vec2(12_000, 16_000).length(), Fx::int(20_000));
        assert_eq!(Vec2::new(Fx::MIN, Fx::MIN).length_squared(), 1 << 63);
    }

    #[test]
    fn within_includes_the_edge() {
        assert!(vec2(3, 4).is_within(Fx::int(5), Vec2::ZERO));
        assert!(!vec2(3, 4).is_within(Fx::from_raw(Fx::int(5).raw() - 1), Vec2::ZERO));
    }

    #[test]
    fn normalizing_and_clamping() {
        let direction = Vec2::new(Fx::ratio(3, 5), Fx::ratio(4, 5));
        assert_eq!(vec2(30, 40).normalized_or(Vec2::ZERO), direction);
        assert_eq!(Vec2::ZERO.normalized_or(vec2(1, 0)), vec2(1, 0));
        assert_eq!(vec2(1, 1).clamp_length(Fx::int(2)), vec2(1, 1));
        assert_eq!(vec2(0, -9).clamp_length(Fx::int(2)), vec2(0, -2));
    }
}
