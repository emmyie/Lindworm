use crate::Fx;

/// The multiplier from the reference implementation of PCG32.
const MULTIPLIER: u64 = 6_364_136_223_846_793_005;

/// A random number generator: PCG32, the XSH-RR 64/32 variant from
/// <https://www.pcg-random.org>.
///
/// Two with the same seed and another `stream` give unrelated numbers. So give
/// each purpose, such as spawning or loot, its own: drawing one more number for loot
/// then leaves spawning unchanged. A world made with `project!` has one as
/// `world.random`, on stream 0.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rng {
    pub(crate) state: u64,
    pub(crate) increment: u64,
}

impl Rng {
    pub fn new(seed: u64, stream: u64) -> Rng {
        let mut rng = Rng { state: 0, increment: (stream << 1) | 1 };
        rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        rng.next_u32();
        rng
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
        let mixed = (((old >> 18) ^ old) >> 27) as u32;
        mixed.rotate_right((old >> 59) as u32)
    }

    /// A number from 0 up to, but not including, `limit`.
    ///
    /// It always draws exactly one number. Avoiding the tiny bias this causes
    /// would sometimes need a second draw.
    ///
    /// # Panics
    ///
    /// If `limit` is 0.
    #[track_caller]
    pub fn below(&mut self, limit: u32) -> u32 {
        assert!(
            limit > 0,
            "Rng::below(0) has no possible result. Check that the list is not empty."
        );
        ((u64::from(self.next_u32()) * u64::from(limit)) >> 32) as u32
    }

    /// A number from `low` up to, but not including, `high`.
    ///
    /// # Panics
    ///
    /// If `low` is not less than `high`.
    #[track_caller]
    pub fn between(&mut self, low: Fx, high: Fx) -> Fx {
        assert!(low < high, "Rng::between needs low < high, but got {low} and {high}");
        // One draw has 32 bits, so a range of more than 65,536 has gaps between its numbers.
        let span = u128::from((high.raw() - low.raw()).unsigned_abs());
        let further = (u128::from(self.next_u32()) * span) >> 32;
        Fx::from_raw(low.raw() + further as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_reference_output() {
        // From pcg32-demo in the author's C implementation: seed 42, stream 54.
        let mut rng = Rng::new(42, 54);
        let expected =
            [0xa15c_02b7, 0x7b47_f409, 0xba1d_3330, 0x83d2_f293, 0xbfa4_784b, 0xcbed_606e];
        assert_eq!(expected.map(|_| rng.next_u32()), expected);
    }

    /// The planted fault `numbers-from-a-range-come-from-the-low-bits` is noticed here:
    /// a range is mapped from the high bits of the draw, not the low ones.
    #[test]
    fn a_range_comes_from_the_high_bits() {
        let mut rng = Rng::new(42, 54);
        let drawn = [(); 6].map(|()| rng.below(100));
        assert_eq!(drawn, [63, 48, 72, 51, 74, 79]);
    }

    #[test]
    fn ranges_stay_in_bounds_and_cost_one_draw() {
        let mut rng = Rng::new(1, 1);
        let mut plain = rng.clone();
        for _ in 0..1_000 {
            assert!(rng.below(6) < 6);
            let value = rng.between(Fx::int(-2), Fx::int(3));
            assert!(value >= Fx::int(-2) && value < Fx::int(3));
            plain.next_u32();
            plain.next_u32();
        }
        // Also where there is nothing to choose, and for the widest range there is.
        assert_eq!(rng.below(1), 0);
        rng.below(u32::MAX);
        rng.between(Fx::MIN, Fx::MAX);
        (0..3).for_each(|_| _ = plain.next_u32());
        assert_eq!(rng, plain);
    }

    /// The same numbers on every computer, however wide its addresses are.
    #[test]
    fn choices_are_the_same_everywhere() {
        let mut rng = Rng::new(42, 54);
        assert_eq!(
            [6, 6, 6, 1000, 1000, u32::MAX].map(|limit| rng.below(limit)),
            [3, 2, 4, 514, 748, 3_421_331_565]
        );
        let range = |low, high| (Fx::int(low), Fx::int(high));
        let raw = |raw: i32| Fx::from_raw(raw.into());
        let between =
            [range(0, 1), range(-2, 3), (raw(i32::MIN), raw(i32::MAX)), (Fx::MIN, Fx::MAX)];
        assert_eq!(
            between.map(|(low, high)| rng.between(low, high).raw()),
            [49_094, 34_287, 1_713_320_025, 133_282_692_857_855]
        );
    }
}
