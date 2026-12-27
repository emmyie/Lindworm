use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use lindworm_sim::{Angle, Fx, StateHash, StateHasher, Vec2};

/// A number with 32 bits after the point, for steps that are too small for
/// [`Fx`].
///
/// A result that does not fit becomes the closest number that does, because a
/// wild collision must not end the game.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub struct Fine(i64);

impl Fine {
    pub const ZERO: Fine = Fine(0);
    pub const ONE: Fine = Fine(1 << 32);
    pub const MAX: Fine = Fine(i64::MAX);
    /// How many radians a full turn has.
    pub const TURN: Fine = Fine(26_986_075_409);

    pub const fn ratio(numerator: i64, denominator: i64) -> Fine {
        Fine((numerator << 32) / denominator)
    }

    /// In steps of 1/2^32.
    pub const fn raw(self) -> i64 {
        self.0
    }

    pub const fn from_raw(raw: i64) -> Fine {
        Fine(raw)
    }

    /// The closest `Fx`.
    pub fn to_fx(self) -> Fx {
        // It always fits, because both cover the same numbers.
        Fx::from_raw(self.0.saturating_add(1 << 15) >> 16)
    }

    /// The next whole number below, or the closest one that fits.
    pub fn floor(self) -> i32 {
        (self.0 >> 32) as i32
    }

    pub const fn plus(self, other: Fine) -> Fine {
        Fine(self.0.saturating_add(other.0))
    }

    pub const fn times(self, other: Fine) -> Fine {
        let product = self.0 as i128 * other.0 as i128;
        narrow((product + (1 << 31)) >> 32)
    }

    /// Dividing by zero gives zero, which stands for no effect.
    pub const fn over(self, other: Fine) -> Fine {
        if other.0 == 0 {
            return Fine::ZERO;
        }
        // Small numbers fit in 64 bits, where dividing costs much less. The result is the same.
        if self.0 >> 31 == 0 || self.0 >> 31 == -1 {
            let quotient = (self.0 << 32).checked_div(other.0);
            if let Some(quotient) = quotient {
                return Fine(quotient);
            }
        }
        narrow(((self.0 as i128) << 32) / other.0 as i128)
    }

    pub fn abs(self) -> Fine {
        Fine(self.0.saturating_abs())
    }

    /// The square root. Numbers below zero have none, and give zero.
    pub fn root(self) -> Fine {
        let raw = u128::from(self.0.max(0).unsigned_abs()) << 32;
        narrow(raw.isqrt() as i128)
    }

    /// Radians as an angle, where 2^32 is a full turn.
    pub fn to_turn(self) -> u32 {
        self.over(Fine::TURN).0 as u32
    }

    /// The reverse of [`Fine::to_turn`], from minus half a turn to half a turn.
    pub fn from_turn(turn: u32) -> Fine {
        Fine(i64::from(turn.cast_signed())).times(Fine::TURN)
    }
}

const fn narrow(raw: i128) -> Fine {
    if raw > i64::MAX as i128 {
        Fine(i64::MAX)
    } else if raw < i64::MIN as i128 {
        Fine(i64::MIN)
    } else {
        Fine(raw as i64)
    }
}

impl From<Fx> for Fine {
    fn from(value: Fx) -> Fine {
        Fine(value.raw() << 16)
    }
}

impl StateHash for Fine {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}

impl Add for Fine {
    type Output = Fine;
    fn add(self, other: Fine) -> Fine {
        self.plus(other)
    }
}

impl Sub for Fine {
    type Output = Fine;
    fn sub(self, other: Fine) -> Fine {
        Fine(self.0.saturating_sub(other.0))
    }
}

impl Mul for Fine {
    type Output = Fine;
    fn mul(self, other: Fine) -> Fine {
        self.times(other)
    }
}

impl Neg for Fine {
    type Output = Fine;
    fn neg(self) -> Fine {
        Fine(self.0.saturating_neg())
    }
}

impl AddAssign for Fine {
    fn add_assign(&mut self, other: Fine) {
        *self = *self + other;
    }
}

impl SubAssign for Fine {
    fn sub_assign(&mut self, other: Fine) {
        *self = *self - other;
    }
}

/// A [`Vec2`] made of [`Fine`] numbers.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Fine2 {
    pub x: Fine,
    pub y: Fine,
}
lindworm_sim::hash_fields!(Fine2 { x, y });

impl Fine2 {
    pub const ZERO: Fine2 = Fine2::new(Fine::ZERO, Fine::ZERO);
    pub const RIGHT: Fine2 = Fine2::new(Fine::ONE, Fine::ZERO);
    pub const UP: Fine2 = Fine2::new(Fine::ZERO, Fine::ONE);

    pub const fn new(x: Fine, y: Fine) -> Fine2 {
        Fine2 { x, y }
    }

    /// Where a turned object points, if a full turn is 2^32.
    pub fn from_turn(turn: u32) -> Fine2 {
        let coarse = Fine2::from(Angle::from_raw((turn >> 16) as u16).direction());
        let rest = turn & 0xFFFF;
        if rest == 0 {
            return coarse;
        }
        // So small that the arc and the line next to it are the same.
        coarse + coarse.left() * Fine(i64::from(rest)).times(Fine::TURN)
    }

    /// The larger part for both.
    pub fn widened(self) -> Fine2 {
        Fine2::new(self.x.max(self.y), self.x.max(self.y))
    }

    /// With the signs of another one.
    pub fn signed_as(self, other: Fine2) -> Fine2 {
        let signed = |value: Fine, sign: Fine| if sign < Fine::ZERO { -value } else { value };
        Fine2::new(signed(self.x, other.x), signed(self.y, other.y))
    }

    pub fn to_vec(self) -> Vec2 {
        Vec2::new(self.x.to_fx(), self.y.to_fx())
    }

    pub fn dot(self, other: Fine2) -> Fine {
        self.x * other.x + self.y * other.y
    }

    /// How much a push along `other` turns something that it hits here.
    pub fn cross(self, other: Fine2) -> Fine {
        self.x * other.y - self.y * other.x
    }

    /// A quarter turn counterclockwise.
    pub fn left(self) -> Fine2 {
        Fine2::new(-self.y, self.x)
    }

    pub fn length(self) -> Fine {
        let square = self.square();
        // The same number, and much faster for what is shorter than a unit.
        let root = match u64::try_from(square) {
            Ok(square) => u128::from(square.isqrt()),
            Err(_) => square.isqrt(),
        };
        narrow(root as i128)
    }

    /// The square of the length, with 64 bits after the point.
    pub fn square(self) -> u128 {
        let square = |value: Fine| {
            let raw = u128::from(value.0.unsigned_abs());
            raw * raw
        };
        square(self.x) + square(self.y)
    }

    /// Turns it the way that `direction` is turned from the right.
    pub fn turned(self, direction: Fine2) -> Fine2 {
        direction * self.x + direction.left() * self.y
    }

    /// The reverse of [`Fine2::turned`].
    pub fn turned_back(self, direction: Fine2) -> Fine2 {
        Fine2::new(self.dot(direction), self.dot(direction.left()))
    }
}

impl From<Vec2> for Fine2 {
    fn from(value: Vec2) -> Fine2 {
        Fine2::new(value.x.into(), value.y.into())
    }
}

impl Add for Fine2 {
    type Output = Fine2;
    fn add(self, other: Fine2) -> Fine2 {
        Fine2::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Fine2 {
    type Output = Fine2;
    fn sub(self, other: Fine2) -> Fine2 {
        Fine2::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<Fine> for Fine2 {
    type Output = Fine2;
    fn mul(self, scale: Fine) -> Fine2 {
        Fine2::new(self.x * scale, self.y * scale)
    }
}

impl Neg for Fine2 {
    type Output = Fine2;
    fn neg(self) -> Fine2 {
        Fine2::new(-self.x, -self.y)
    }
}

impl AddAssign for Fine2 {
    fn add_assign(&mut self, other: Fine2) {
        *self = *self + other;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_are_below_also_left_of_zero() {
        let floors = [(7, 2, 3), (4, 2, 2), (0, 1, 0), (-1, 8, -1), (-4, 2, -2), (-5, 2, -3)];
        for (over, under, floor) in floors {
            assert_eq!(Fine::ratio(over, under).floor(), floor, "{over}/{under}");
        }
    }
}
