use core::fmt;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use core::str::FromStr;

/// A fixed-point number with 16 bits after the point.
///
/// Covers about -2,147,483,648 to 2,147,483,648 in steps of 1/65,536, and gives the same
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
pub struct Fx(i64);

/// The first number that is too large, in units of 1/65,536. The 16 bits above it stay free, so
/// that a number still fits after it was moved by 16 bits, for a division or for the finer
/// numbers of the physics.
const END: i64 = 1 << 47;

impl Fx {
    pub const ZERO: Fx = Fx(0);
    pub const ONE: Fx = Fx(1 << 16);
    pub const MIN: Fx = Fx(-END);
    pub const MAX: Fx = Fx(END - 1);

    /// Converts a whole number. All of them fit.
    pub const fn int(value: i32) -> Fx {
        Fx((value as i64) << 16)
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
    /// If `denominator` is 0, or for `i32::MIN / -1`, which is too large by one step.
    #[track_caller]
    pub const fn ratio(numerator: i32, denominator: i32) -> Fx {
        let raw = ((numerator as i64) << 16) / denominator as i64;
        if raw >= END {
            panic!("this number does not fit in Fx, which ends before 2147483648");
        }
        Fx(raw)
    }

    /// The value in units of 1/65,536.
    pub const fn raw(self) -> i64 {
        self.0
    }

    /// The reverse of [`Fx::raw`].
    ///
    /// # Panics
    ///
    /// If it is outside of [`Fx::MIN`] to [`Fx::MAX`].
    #[track_caller]
    pub const fn from_raw(raw: i64) -> Fx {
        if raw < -END || raw >= END {
            panic!("these units of 1/65536 do not fit in Fx");
        }
        Fx(raw)
    }

    /// The same number without a sign.
    ///
    /// # Panics
    ///
    /// If the number is [`Fx::MIN`], because `-Fx::MIN` is too large to fit.
    #[track_caller]
    pub fn abs(self) -> Fx {
        if self.0 < 0 { -self } else { self }
    }

    /// The reverse of [`Fx::raw`], stopping at the ends as [`Fx::saturating_add`] does.
    pub fn saturating_from_raw(raw: i64) -> Fx {
        saturate(raw)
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

    // The results in units of 1/65,536, before it is known whether they fit.

    fn sum(self, other: Fx) -> i64 {
        self.0 + other.0
    }

    fn difference(self, other: Fx) -> i64 {
        self.0 - other.0
    }

    /// Rounds to nearest, with ties toward positive infinity. What is far too large stops at
    /// the ends of 64 bits.
    fn product(self, other: Fx) -> i64 {
        const HALF: i64 = 1 << 15;
        // Almost all products fit, and 128 bits take longer, above all in a browser.
        let small = self.0.checked_mul(other.0).and_then(|product| product.checked_add(HALF));
        small.map_or_else(|| self.wide_product(other), |product| product >> 16)
    }

    #[cold]
    fn wide_product(self, other: Fx) -> i64 {
        let product = (i128::from(self.0) * i128::from(other.0) + (1 << 15)) >> 16;
        product.clamp(i64::MIN.into(), i64::MAX.into()) as i64
    }

    /// Rounds toward zero.
    #[track_caller]
    fn quotient(self, other: Fx) -> i64 {
        if other.0 == 0 {
            panic!("Fx division by zero. Check the divisor before dividing.");
        }
        // Only the lowest number by minus one step is too large for 64 bits.
        (self.0 << 16).checked_div(other.0).unwrap_or(i64::MAX)
    }
}

fn saturate(raw: i64) -> Fx {
    Fx(raw.clamp(1 - END, END - 1))
}

/// Makes sure that a result fits.
#[track_caller]
pub(crate) fn narrow(raw: i64, operation: &str) -> Fx {
    if !(-END..END).contains(&raw) {
        panic!(
            "Fx overflow in {operation}: the result is outside -2147483648 to 2147483648. \
             Look for a number that grows in every tick, or clamp the inputs."
        );
    }
    Fx(raw)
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
        narrow(-self.0, "negation")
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
            if whole > 1_000_000_000_000 {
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
        // Printing rounds down, so reading rounds up. The range is checked before
        // rounding, because rounding up can push a value at an end one step out of
        // range. It stops at the end then, instead of being rejected.
        let down = (fraction << 16) / 100_000;
        let raw = (whole << 16) + down;
        let raw = if negative { -raw } else { raw };
        if raw < -END || raw >= END {
            return None;
        }
        let up = ((fraction << 16) + 99_999) / 100_000 - down;
        let raw = if negative { raw - up } else { raw + up };
        let raw = if raw < -END {
            -END
        } else if raw >= END {
            END - 1
        } else {
            raw
        };
        Some(Fx(raw))
    }

    /// Rounds toward negative infinity.
    pub const fn floor(self) -> i32 {
        (self.0 >> 16) as i32
    }

    /// Rounds to the nearest whole number, and halves away from zero.
    pub const fn round(self) -> i32 {
        let up = (self.0.abs() + (1 << 15)) >> 16;
        let whole = if self.0 < 0 { -up } else { up };
        // The largest numbers round up to one more than fits.
        if whole > i32::MAX as i64 { i32::MAX } else { whole as i32 }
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
                None => panic!("fx! needs a number such as 4.5, from -2147483648 to 2147483647"),
            }
        }
    };
}

impl fmt::Display for Fx {
    /// Decimal with five digits, computed without floats.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let raw = self.0.unsigned_abs();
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
        assert_eq!(Fx::MIN.to_string(), "-2147483648.00000");
        assert_eq!(Fx::MAX.to_string(), "2147483647.99998");
    }

    #[test]
    fn every_whole_number_fits() {
        assert_eq!(Fx::int(i32::MIN), Fx::MIN);
        assert_eq!(Fx::int(i32::MAX).floor(), i32::MAX);
        assert_eq!((Fx::MIN.floor(), Fx::MAX.floor()), (i32::MIN, i32::MAX));
    }

    #[test]
    fn halves_are_rounded_away_from_zero() {
        let all = [fx!(2.5), fx!(2.25), fx!(-2.5), fx!(-2.25), fx!(-0.75), Fx::ZERO];
        assert_eq!(all.map(Fx::round), [3, 2, -3, -2, -1, 0]);
        assert_eq!((Fx::MIN.round(), Fx::MAX.round()), (i32::MIN, i32::MAX));
    }

    #[test]
    #[should_panic(expected = "does not fit in Fx")]
    fn a_ratio_that_is_too_large_panics() {
        let _ = Fx::ratio(i32::MIN, -1);
    }

    #[test]
    #[should_panic(expected = "do not fit in Fx")]
    fn units_that_are_too_many_panic() {
        let _ = Fx::from_raw(Fx::MAX.raw() + 1);
    }

    /// The quick way and the one with 128 bits meet where products stop to fit into 64 bits.
    #[test]
    fn large_products_are_as_exact_as_small_ones() {
        let mut random = crate::Rng::new(2, 0);
        let mut wide = 0;
        for _ in 0..100_000 {
            let mut number = || {
                let raw = i64::from(random.next_u32()) << 16 | i64::from(random.next_u32() >> 16);
                Fx::from_raw((raw - Fx::MAX.raw()) >> random.below(47))
            };
            let (a, b) = (number(), number());
            let exact = (i128::from(a.0) * i128::from(b.0) + (1 << 15)) >> 16;
            let kept = exact.clamp((1 - END).into(), (END - 1).into());
            assert_eq!(i128::from(a.saturating_mul(b).0), kept, "{a} * {b}");
            wide += u32::from(a.0.checked_mul(b.0).is_none());
        }
        // Enough of both.
        assert!((10_000..90_000).contains(&wide), "{wide}");
    }

    #[test]
    #[should_panic(expected = "Fx overflow in addition")]
    fn addition_overflow_panics() {
        let _ = Fx::MAX + STEP;
    }

    #[test]
    #[should_panic(expected = "Fx overflow in multiplication")]
    fn multiplication_overflow_panics() {
        let _ = Fx::int(50_000) * Fx::int(50_000);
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
        assert_eq!(Fx::MIN.saturating_div(-STEP), Fx::MAX);
        assert_eq!(Fx::saturating_from_raw(i64::MIN), -Fx::MAX);
        assert_eq!(Fx::MAX.saturating_div(-STEP), -Fx::MAX);
    }

    #[test]
    #[should_panic(expected = "Fx division by zero")]
    fn saturating_division_by_zero_panics() {
        let _ = Fx::ONE.saturating_div(Fx::ZERO);
    }

    #[test]
    fn saturating_methods_match_the_operators_in_range() {
        let in_range = |raw: i64| raw.unsigned_abs() < END.unsigned_abs();
        let mut random = crate::Rng::new(1, 0);
        // How often each operation was compared.
        let mut compared = [0; 4];
        for _ in 0..100_000 {
            // Numbers of every size, so that many results fit.
            let mut number = || {
                let shift = random.below(47);
                let raw = i64::from(random.next_u32()) << 16 | i64::from(random.next_u32() >> 16);
                Fx::from_raw((raw - Fx::MAX.raw()) >> shift)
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
        for raw in (-70_000..70_000).chain([-END, END - 1]) {
            let value = Fx::from_raw(raw);
            assert_eq!(Fx::parse(&value.to_string()), Some(value));
        }
        assert_eq!(Fx::parse("2.5"), Some(Fx::ratio(5, 2)));
        assert_eq!(Fx::parse("-3"), Some(Fx::int(-3)));
        for text in ["", "-", "1.", ".5", "1,5", "1e3", "+1", "2147483648"] {
            assert_eq!(Fx::parse(text), None, "{text}");
        }
        // Rounding up at an end stops at the end instead of failing.
        assert_eq!(Fx::parse("2147483647.99999"), Some(Fx::MAX));
        assert_eq!(Fx::parse("-2147483648.00001"), Some(Fx::MIN));
    }
}
