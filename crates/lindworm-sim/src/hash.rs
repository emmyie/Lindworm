use crate::{Angle, Fx, Rng, Vec2};

// The starting value and multiplier that define 64-bit FNV-1a.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
// An odd number with about as many ones as zeros, which spreads a change far. It is 2 to the
// power of 64 divided by the golden ratio.
const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;

/// Sums up a game state in 64 bits, using FNV-1a.
///
/// It detects accidental differences between two runs. It does not protect
/// against cheating.
pub struct StateHasher(u64);

impl StateHasher {
    pub fn new() -> StateHasher {
        StateHasher(FNV_OFFSET_BASIS)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
    }

    /// Takes many numbers eight bytes at a time, which is several times faster than
    /// [`write`](StateHasher::write). The cells of a large map would take too long one byte at a
    /// time.
    pub fn write_many(&mut self, numbers: &[u32]) {
        for pair in numbers.chunks(2) {
            let both = pair.iter().rev().fold(0, |word, number| word << 32 | u64::from(*number));
            // Multiplying only carries upward. So the upper half goes down in between, or two
            // changes to high bits could cancel each other out.
            let mixed = (self.0 ^ both).wrapping_mul(SPREAD).rotate_left(32);
            self.0 = mixed.wrapping_mul(SPREAD);
        }
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

impl Default for StateHasher {
    fn default() -> Self {
        StateHasher::new()
    }
}

/// Anything stored in the game state. Implement it for structs with
/// [`hash_fields!`](crate::hash_fields).
pub trait StateHash {
    fn hash_into(&self, hasher: &mut StateHasher);
}

/// Implements [`StateHash`] for a struct.
///
/// Leaving out a field is a compile error, so new state cannot be forgotten.
/// The fields must be listed in the order they are declared, because they are
/// hashed in that order.
///
/// ```
/// struct Player { health: u8, score: u32 }
/// lindworm_sim::hash_fields!(Player { health, score });
/// ```
///
/// ```compile_fail
/// struct Player { health: u8, score: u32 }
/// lindworm_sim::hash_fields!(Player { health });
/// ```
#[macro_export]
macro_rules! hash_fields {
    ($type:ident { $($field:ident),+ $(,)? }) => {
        impl $crate::StateHash for $type {
            fn hash_into(&self, hasher: &mut $crate::StateHasher) {
                let $type { $($field),+ } = self;
                $( $crate::StateHash::hash_into($field, hasher); )+
            }
        }
    };
}

macro_rules! hash_integers {
    ($($type:ty),+) => {
        $(impl StateHash for $type {
            fn hash_into(&self, hasher: &mut StateHasher) {
                hasher.write(&self.to_le_bytes());
            }
        })+
    };
}

hash_integers!(u8, i8, u16, i16, u32, i32, u64, i64, u128);

impl StateHash for bool {
    fn hash_into(&self, hasher: &mut StateHasher) {
        u8::from(*self).hash_into(hasher);
    }
}

impl StateHash for Fx {
    /// What fits into 32 bits is written with 32, as all numbers were in the first versions.
    /// So the runs that were recorded then still match, and most games have less to sum up.
    fn hash_into(&self, hasher: &mut StateHasher) {
        let raw = self.raw();
        match i32::try_from(raw) {
            Ok(short) => short.hash_into(hasher),
            // One byte more than a number has, so that it does not look like two short ones.
            Err(_) => {
                raw.hash_into(hasher);
                true.hash_into(hasher);
            }
        }
    }
}

impl StateHash for Angle {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.raw().hash_into(hasher);
    }
}

hash_fields!(Vec2 { x, y });
hash_fields!(Rng { state, increment });

impl<T: StateHash> StateHash for Option<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.is_some().hash_into(hasher);
        if let Some(value) = self {
            value.hash_into(hasher);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn hash(value: &impl StateHash) -> u64 {
        let mut hasher = StateHasher::new();
        value.hash_into(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn matches_the_published_fnv_1a_values() {
        let of = |text: &str| {
            let mut hasher = StateHasher::new();
            hasher.write(text.as_bytes());
            hasher.finish()
        };
        assert_eq!(of(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(of("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(of("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn numbers_beyond_32_bits_count_with_all_of_them() {
        let of = |raw: i64| hash(&Fx::from_raw(raw));
        assert_eq!(of(i32::MAX.into()), hash(&i32::MAX));
        assert_eq!(of(i32::MIN.into()), hash(&i32::MIN));
        let far = [1 << 31, 1 << 32, 3 << 32, (1 << 32) + 1, -(1 << 31) - 1, -1 << 32];
        for (place, raw) in far.iter().enumerate() {
            // Not the same as the number that is left if the upper bits are cut off.
            assert_ne!(of(*raw), of(i64::from(*raw as i32)));
            assert!(far.iter().take(place).all(|other| of(*other) != of(*raw)));
        }
    }

    #[test]
    fn many_numbers_at_once_tell_every_change_apart() {
        let of = |numbers: &[u32]| {
            let mut hasher = StateHasher::new();
            hasher.write_many(numbers);
            hasher.finish()
        };
        let plain = [0_u32; 17];
        let changed = |places: &[i32], bit: u32| {
            let mut numbers = plain;
            let is_changed = |place: i32| places.contains(&place);
            (0..).zip(&mut numbers).filter(|(at, _)| is_changed(*at)).for_each(|(_, number)| {
                *number ^= 1 << bit;
            });
            of(&numbers)
        };
        let mut all = Vec::from([of(&plain), of(&plain[1..])]);
        for bit in 0..32 {
            all.extend((0..17).map(|place| changed(&[place], bit)));
            // The same change twice must not cancel itself out.
            for way in [1, 2, 4] {
                all.extend((0..17 - way).map(|place| changed(&[place, place + way], bit)));
            }
        }
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    #[test]
    fn neighbouring_lists_do_not_blur_together() {
        let split_early: [Vec<u8>; 2] = [Vec::from([1]), Vec::from([2, 3])];
        let split_late: [Vec<u8>; 2] = [Vec::from([1, 2]), Vec::from([3])];
        assert_ne!(hash(&split_early), hash(&split_late));
        assert_ne!(hash(&None::<u8>), hash(&Some(0_u8)));
    }
}
