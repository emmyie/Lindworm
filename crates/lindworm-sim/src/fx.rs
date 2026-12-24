use core::fmt;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use core::str::FromStr;

/// A fixed-point number: 32 bits, 16 of them after the point.
///
/// Covers about -32,768 to 32,768 in steps of 1/65,536, and gives the same
/// results on every platform.
///
/// # Panics
///
/// Arithmetic panics on overflow and on division by zero. It does so in
/// release builds too, because wrapping around would hide a bug.
///
/// The `saturating_` methods stop at the ends instead. They are for places
/// that must go on with any numbers, such as drawing.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Fx(i32);

impl Fx {
    pub const ZERO: Fx = Fx(0);
    pub const ONE: Fx = Fx(1 << 16);
    pub const MIN: Fx = Fx(i32::MIN);
    pub const MAX: Fx = Fx(i32::MAX);

    /// Converts a whole number.
    ///
    /// # Panics
    ///
    /// If `value` is outside -32,768 to 32,767.
    #[track_caller]
    pub const fn int(value: i32) -> Fx {
        Fx::ratio(value, 1)
    }

    /// `numerator / denominator`, rounded toward zero.
    ///
    /// Use it for constants, where a value that does not fit fails the build:
    ///
    /// ```
    /// use lindworm_sim::Fx;
    ///
    /// const DRAG: Fx = Fx::ratio(3, 4);
    /// assert_eq!(DRAG.to_string(), "0.75000");
    /// ```
    ///
    /// # Panics
    ///
    /// If the result does not fit, or if `denominator` is 0.
    #[track_caller]
    pub const fn ratio(numerator: i32, denominator: i32) -> Fx {
        let raw = ((numerator as i64) << 16) / denominator as i64;
        if raw < i32::MIN as i64 || raw > i32::MAX as i64 {
            panic!("this number does not fit in Fx, which covers -32768 to 32768");
        }
        Fx(raw as i32)
    }

    /// The value in units of 1/65,536.
    pub const fn raw(self) -> i32 {
        self.0
    }

    pub const fn from_raw(raw: i32) -> Fx {
        Fx(raw)
    }

    #[track_caller]
    pub fn abs(self) -> Fx {
        if self.0 < 0 { -self } else { self }
    }

    /// `self + other`, stopping at [`Fx::MAX`] and `-Fx::MAX`.
    ///
    /// The other end is left out, so that [`Fx::abs`] and `-` work on every
    /// result. This holds for all `saturating_` methods.
    pub fn saturating_add(self, other: Fx) -> Fx {
        saturate(self.sum(other))
    }

    /// `self - other`, stopping at the ends as [`Fx::saturating_add`] does.
    pub fn saturating_sub(self, other: Fx) -> Fx {
        saturate(self.difference(other))
    }

    /// `self * other`, rounded as `*` does, stopping at the ends.
    pub fn saturating_mul(self, other: Fx) -> Fx {
        saturate(self.product(other))
    }

    /// `self / other`, rounded as `/` does, stopping at the ends.
    ///
    /// # Panics
    ///
    /// If `other` is 0.
    #[track_caller]
    pub fn saturating_div(self, other: Fx) -> Fx {
        saturate(self.quotient(other))
    }

    // The results in units of 1/65,536, before they are fitted into 32 bits.

    fn sum(self, other: Fx) -> i64 {
        i64::from(self.0) + i64::from(other.0)
    }

    fn difference(self, other: Fx) -> i64 {
        i64::from(self.0) - i64::from(other.0)
    }

    /// Rounds to nearest, with ties toward positive infinity.
    fn product(self, other: Fx) -> i64 {
        (i64::from(self.0) * i64::from(other.0) + (1 << 15)) >> 16
    }

    /// Rounds toward zero.
    #[track_caller]
    fn quotient(self, other: Fx) -> i64 {
        if other.0 == 0 {
            panic!("Fx division by zero. Check the divisor before dividing.");
        }
        (i64::from(self.0) << 16) / i64::from(other.0)
    }
}

fn saturate(raw: i64) -> Fx {
    let most = i64::from(i32::MAX);
    Fx(raw.clamp(-most, most) as i32)
}

/// Fits a 64-bit intermediate result back into 32 bits.
#[track_caller]
pub(crate) fn narrow(raw: i64, operation: &str) -> Fx {
    match i32::try_from(raw) {
        Ok(raw) => Fx(raw),
        Err(_) => panic!(
            "Fx overflow in {operation}: the result is outside -32768 to 32768. \
             Clamp the inputs, or measure the world in larger units."
        ),
    }
}

impl Add for Fx {
    type Output = Fx;
    #[track_caller]
    fn add(self, other: Fx) -> Fx {
        narrow(self.sum(other), "addition")
    }
}

impl Sub for Fx {
    type Output = Fx;
    #[track_caller]
    fn sub(self, other: Fx) -> Fx {
        narrow(self.difference(other), "subtraction")
    }
}

impl Mul for Fx {
    type Output = Fx;
    /// Rounds to nearest, with ties toward positive infinity.
    #[track_caller]
    fn mul(self, other: Fx) -> Fx {
        narrow(self.product(other), "multiplication")
    }
}

impl Div for Fx {
    type Output = Fx;
    /// Rounds toward zero.
    #[track_caller]
    fn div(self, other: Fx) -> Fx {
        narrow(self.quotient(other), "division")
    }
}

impl Neg for Fx {
    type Output = Fx;
    #[track_caller]
    fn neg(self) -> Fx {
        narrow(-i64::from(self.0), "negation")
    }
}

impl AddAssign for Fx {
    #[track_caller]
    fn add_assign(&mut self, other: Fx) {
        *self = *self + other;
    }
}

impl SubAssign for Fx {
    #[track_caller]
    fn sub_assign(&mut self, other: Fx) {
        *self = *self - other;
    }
}

impl Fx {
    /// Reads a decimal number such as `-1.25`. Reading what [`Fx`] prints gives
    /// exactly the same value.
    pub const fn parse(text: &str) -> Option<Fx> {
        let bytes = text.as_bytes();
        let negative = !bytes.is_empty() && bytes[0] == b'-';
        let mut at = if negative { 1 } else { 0 };
        let (mut whole, mut whole_digits) = (0_i64, 0);
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            whole = whole * 10 + (bytes[at] - b'0') as i64;
            whole_digits += 1;
            // Far outside the range, and close to more than `whole` can hold.
            if whole > 1_000_000 {
                return None;
            }
            at += 1;
        }
        let (mut fraction, mut digits, mut place) = (0_i64, 0, 10_000);
        if at < bytes.len() && bytes[at] == b'.' {
            at += 1;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                // A sixth digit would change nothing.
                fraction += (bytes[at] - b'0') as i64 * place;
                place /= 10;
                digits += 1;
                at += 1;
            }
            if digits == 0 {
                return None;
            }
        }
        if whole_digits == 0 || at < bytes.len() {
            return None;
        }
        // Printing rounds down, so reading rounds up.
        let raw = (whole << 16) + ((fraction << 16) + 99_999) / 100_000;
        let raw = if negative { -raw } else { raw };
        if raw < i32::MIN as i64 || raw > i32::MAX as i64 {
            return None;
        }
        Some(Fx(raw as i32))
    }

    /// Rounds toward negative infinity.
    pub const fn floor(self) -> i32 {
        self.0 >> 16
    }
}

/// A constant number. One that does not fit fails the build.
///
/// ```
/// use lindworm_sim::{Fx, fx};
///
/// const SPEED: Fx = fx!(4.5);
/// assert_eq!(SPEED * fx!(-2), Fx::int(-9));
/// ```
#[macro_export]
macro_rules! fx {
    // Apart, because `stringify` puts a space after a minus that another macro wrote.
    (-$number:literal) => {
        $crate::fx!(@ concat!("-", stringify!($number)))
    };
    ($number:literal) => {
        $crate::fx!(@ stringify!($number))
    };
    (@ $text:expr) => {
        const {
            match $crate::Fx::parse($text) {
                Some(value) => value,
                None => panic!("fx! needs a number from -32768 to 32767, such as 4.5"),
            }
        }
    };
}

impl fmt::Display for Fx {
    /// Decimal with five digits, computed without floats.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let raw = u64::from(self.0.unsigned_abs());
        let fraction = ((raw & 0xFFFF) * 100_000) >> 16;
        write!(f, "{sign}{}.{fraction:05}", raw >> 16)
    }
}

impl FromStr for Fx {
    type Err = &'static str;

    /// Like [`Fx::parse`].
    fn from_str(text: &str) -> Result<Fx, &'static str> {
        Fx::parse(text).ok_or("expected a decimal number")
    }
}

impl fmt::Debug for Fx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// The smallest step, 1/65,536.
    const STEP: Fx = Fx(1);

    #[test]
    fn whole_numbers_and_ratios() {
        assert_eq!(Fx::int(-3).raw(), -3 * 65_536);
        assert_eq!(Fx::ratio(3, 4).raw(), 49_152);
        assert_eq!(Fx::ratio(-1, 3).raw(), -21_845, "rounds toward zero");
    }

    #[test]
    fn multiplication_rounds_to_nearest_with_ties_up() {
        let half = Fx::ratio(1, 2);
        assert_eq!(Fx::ratio(3, 2) * Fx::int(-2), Fx::int(-3));
        assert_eq!((STEP * half).raw(), 1);
        assert_eq!((-STEP * half).raw(), 0);
        assert_eq!((STEP * Fx::ratio(1, 4)).raw(), 0);
        assert_eq!((-STEP * Fx::ratio(3, 4)).raw(), -1);
    }

    #[test]
    fn division_rounds_toward_zero() {
        assert_eq!(Fx::ONE / Fx::int(3), Fx::ratio(1, 3));
        assert_eq!(-Fx::ONE / Fx::int(3), Fx::ratio(-1, 3));
    }

    #[test]
    fn printing() {
        assert_eq!(Fx::ratio(-5, 4).to_string(), "-1.25000");
        assert_eq!(Fx::MIN.to_string(), "-32768.00000");
    }

    #[test]
    #[should_panic(expected = "does not fit in Fx")]
    fn a_whole_number_that_is_too_large_panics() {
        let _ = Fx::int(32_768);
    }

    #[test]
    #[should_panic(expected = "Fx overflow in addition")]
    fn addition_overflow_panics() {
        let _ = Fx::MAX + STEP;
    }

    #[test]
    #[should_panic(expected = "Fx overflow in multiplication")]
    fn multiplication_overflow_panics() {
        let _ = Fx::int(200) * Fx::int(200);
    }

    #[test]
    #[should_panic(expected = "Fx overflow in negation")]
    fn negating_the_minimum_panics() {
        let _ = -Fx::MIN;
    }

    #[test]
    #[should_panic(expected = "Fx division by zero")]
    fn division_by_zero_panics() {
        let _ = Fx::ONE / Fx::ZERO;
    }

    #[test]
    fn saturating_methods_stop_at_both_ends() {
        let two = Fx::int(2);
        assert_eq!(Fx::MAX.saturating_add(STEP), Fx::MAX);
        assert_eq!(Fx::MIN.saturating_add(Fx::MIN), -Fx::MAX);
        assert_eq!(Fx::MIN.saturating_sub(STEP), -Fx::MAX);
        assert_eq!(Fx::ZERO.saturating_sub(Fx::MIN), Fx::MAX);
        assert_eq!(Fx::MIN.saturating_mul(Fx::ONE), -Fx::MAX);
        assert_eq!(Fx::MIN.saturating_mul(Fx::MIN), Fx::MAX);
        assert_eq!(Fx::MAX.saturating_mul(-two), -Fx::MAX);
        assert_eq!(Fx::MIN.saturating_div(-Fx::ONE), Fx::MAX);
        assert_eq!(Fx::MAX.saturating_div(-STEP), -Fx::MAX);
    }

    #[test]
    #[should_panic(expected = "Fx division by zero")]
    fn saturating_division_by_zero_panics() {
        let _ = Fx::ONE.saturating_div(Fx::ZERO);
    }

    #[test]
    fn saturating_methods_match_the_operators_in_range() {
        let in_range = |raw: i64| raw.unsigned_abs() <= u64::from(i32::MAX.unsigned_abs());
        let mut random = crate::Rng::new(1, 0);
        // How often each operation was compared.
        let mut compared = [0; 4];
        for _ in 0..100_000 {
            // Numbers of every size, so that many results fit.
            let mut number = || {
                let shift = random.below(32);
                Fx::from_raw(random.next_u32().cast_signed() >> shift)
            };
            let (a, b) = (number(), number());
            if in_range(a.sum(b)) {
                assert_eq!(a.saturating_add(b), a + b);
                compared[0] += 1;
            }
            if in_range(a.difference(b)) {
                assert_eq!(a.saturating_sub(b), a - b);
                compared[1] += 1;
            }
            if in_range(a.product(b)) {
                assert_eq!(a.saturating_mul(b), a * b);
                compared[2] += 1;
            }
            if b != Fx::ZERO && in_range(a.quotient(b)) {
                assert_eq!(a.saturating_div(b), a / b);
                compared[3] += 1;
            }
        }
        assert!(compared.iter().all(|count| *count > 50_000), "{compared:?}");
    }

    #[test]
    fn printed_numbers_read_back_exactly() {
        for raw in (-70_000..70_000).chain([i32::MIN, i32::MAX]) {
            let value = Fx::from_raw(raw);
            assert_eq!(Fx::parse(&value.to_string()), Some(value));
        }
        assert_eq!(Fx::parse("2.5"), Some(Fx::ratio(5, 2)));
        assert_eq!(Fx::parse("-3"), Some(Fx::int(-3)));
        for text in ["", "-", "1.", ".5", "1,5", "1e3", "+1", "40000"] {
            assert_eq!(Fx::parse(text), None, "{text}");
        }
    }
}
