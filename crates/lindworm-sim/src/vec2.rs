use core::fmt;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

use crate::fx::narrow;
use crate::{Angle, Fx};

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
    ///
    /// A vector that is shorter than about a thousandth comes out longer than 1,
    /// by up to 41 percent for the shortest, because its own length is rounded down.
    #[track_caller]
    pub fn normalized_or(self, fallback: Vec2) -> Vec2 {
        let length = self.length();
        if length == Fx::ZERO {
            return fallback;
        }
        Vec2::new(self.x / length, self.y / length)
    }

    /// How far this vector goes in the direction of `other`, times the length of
    /// `other`.
    #[track_caller]
    pub fn dot(self, other: Vec2) -> Fx {
        self.x * other.x + self.y * other.y
    }

    /// Turned counterclockwise around the origin.
    #[track_caller]
    pub fn turned_by(self, angle: Angle) -> Vec2 {
        let direction = angle.direction();
        Vec2::new(
            self.x * direction.x - self.y * direction.y,
            self.x * direction.y + self.y * direction.x,
        )
    }

    /// The direction it points in. A zero vector points along positive `x`.
    pub fn angle(self) -> Angle {
        let (x, y) = (i64::from(self.x.raw()), i64::from(self.y.raw()));
        // Turn it into the first quarter, then halve the range that is left.
        let (quarter, along, up) = if x > 0 && y >= 0 {
            (0, x, y)
        } else if y > 0 {
            (1, y, -x)
        } else if x < 0 {
            (2, -x, -y)
        } else if y < 0 {
            (3, -y, x)
        } else {
            return Angle::default();
        };
        let mut angle = 0_u16;
        for bit in (0..14).rev() {
            let further = angle | 1 << bit;
            let direction = Angle::from_raw(further).direction();
            if up * i64::from(direction.x.raw()) >= along * i64::from(direction.y.raw()) {
                angle = further;
            }
        }
        Angle::from_raw(angle | quarter << 14)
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

impl Div<Fx> for Vec2 {
    type Output = Vec2;
    #[track_caller]
    fn div(self, divisor: Fx) -> Vec2 {
        Vec2::new(self.x / divisor, self.y / divisor)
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

/// A constant position, offset or velocity.
///
/// ```
/// use lindworm_sim::{Fx, Vec2, vec2};
///
/// assert_eq!(vec2!(1, -0.5), Vec2::new(Fx::ONE, Fx::ratio(-1, 2)));
/// ```
#[macro_export]
macro_rules! vec2 {
    ($x:literal, $y:literal) => {
        $crate::Vec2::new($crate::fx!($x), $crate::fx!($y))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec2(x: i32, y: i32) -> Vec2 {
        Vec2::new(Fx::int(x), Fx::int(y))
    }

    #[test]
    fn operators_work_on_both_parts() {
        let (a, b) = (vec2(7, -2), vec2(3, 5));
        assert_eq!((a + b, a - b, -a), (vec2(10, 3), vec2(4, -7), vec2(-7, 2)));
        assert_eq!((a * Fx::int(3), vec2(8, -6) / Fx::int(2)), (vec2(21, -6), vec2(4, -3)));
        let mut sum = a;
        sum += b;
        assert_eq!(sum, a + b);
        sum -= b;
        assert_eq!(sum, a);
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
    fn normalizing() {
        let direction = Vec2::new(Fx::ratio(3, 5), Fx::ratio(4, 5));
        assert_eq!(vec2(30, 40).normalized_or(Vec2::ZERO), direction);
        assert_eq!(Vec2::ZERO.normalized_or(vec2(1, 0)), vec2(1, 0));
        let shortest = Vec2::new(Fx::from_raw(1), Fx::from_raw(1));
        assert_eq!(shortest.normalized_or(Vec2::ZERO), vec2(1, 1));
    }

    #[test]
    fn angles_point_where_the_vector_points() {
        let at = |x, y| Vec2::new(Fx::int(x), Fx::int(y)).angle().raw();
        assert_eq!([at(5, 0), at(0, 3), at(-2, 0), at(0, -9)], [0, 0x4000, 0x8000, 0xC000]);
        assert_eq!([at(1, 1), at(-1, 1), at(-1, -1), at(1, -1)], [0x2000, 0x6000, 0xA000, 0xE000]);
        assert_eq!(at(0, 0), 0);
        for raw in (0..=u16::MAX).step_by(97) {
            let long = Angle::from_raw(raw).direction() * Fx::int(200);
            let off = long.angle().raw().wrapping_sub(raw) as i16;
            assert!(off.abs() <= 3, "{raw} came back as {}", long.angle().raw());
        }
    }

    #[test]
    fn a_quarter_turn_is_exact() {
        let quarter = Angle::from_raw(0x4000);
        assert_eq!(
            Vec2::new(Fx::int(3), Fx::ONE).turned_by(quarter),
            Vec2::new(-Fx::ONE, Fx::int(3))
        );
    }
}
