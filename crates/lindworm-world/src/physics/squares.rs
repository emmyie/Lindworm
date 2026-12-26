//! Finds the boxes that meet another one, however many there are and however far apart.
//!
//! Each box is in one square: the one that its middle is in, among squares that are at least as
//! large as the box. So no box gets further out of its square than half of it, and it is enough
//! to look at the squares around a place. There are squares of 4, 8, 16 units and so on, and only
//! those exist that have a box.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

use lindworm_sim::EntityId;

use super::area::Area;

/// The size of a square, its row, and its place in the row.
pub type Square = (u32, i64, i64);

/// The smallest squares. Smaller ones would only take more memory: measured with one thing on
/// each 0.5 to 1,000 square units.
pub const SMALLEST: u32 = 34;

/// There are only four of these, which end where the numbers do.
pub const LARGEST: u32 = i64::BITS - 1;

#[derive(Default)]
pub struct Squares {
    squares: BTreeMap<Square, Vec<(Area, EntityId)>>,
    /// How many boxes are in squares of each size.
    sizes: BTreeMap<u32, u32>,
}

impl Squares {
    pub fn add(&mut self, id: EntityId, area: Area) {
        let square = square_of(&area);
        self.squares.entry(square).or_default().push((area, id));
        *self.sizes.entry(square.0).or_default() += 1;
    }

    /// Takes out what was added with this area.
    pub fn remove(&mut self, id: EntityId, area: &Area) {
        let square = square_of(area);
        let Some(inside) = self.squares.get_mut(&square) else { return };
        let before = inside.len();
        inside.retain(|(_, other)| *other != id);
        let is_empty = inside.is_empty();
        if let Some(count) = self.sizes.get_mut(&square.0) {
            *count -= (before - inside.len()) as u32;
            if *count == 0 {
                self.sizes.remove(&square.0);
            }
        }
        if is_empty {
            self.squares.remove(&square);
        }
    }

    /// Calls `found` for everything whose area meets this one, in no order that means anything.
    pub fn meeting(&self, area: &Area, mut found: impl FnMut(EntityId)) {
        let mut look_in = |squares: RangeInclusive<Square>| {
            let inside = self.squares.range(squares).flat_map(|(_, inside)| inside);
            inside.filter(|(own, _)| own.meets(area)).for_each(|(_, id)| found(*id));
        };
        for (size, count) in &self.sizes {
            let [[left, low], [right, high]] = around(area, *size);
            // A large area can have millions of rows in a world with a few boxes.
            if high - low > i64::from(*count) {
                look_in((*size, low, left)..=(*size, high, right));
            } else {
                (low..=high).for_each(|row| look_in((*size, row, left)..=(*size, row, right)));
            }
        }
    }
}

pub fn square_of(area: &Area) -> Square {
    let [low, high] = area.corners();
    let side = (0..2).map(|axis| high[axis].saturating_sub(low[axis])).fold(0, i64::max);
    let size = (i64::BITS - side.leading_zeros()).clamp(SMALLEST, LARGEST);
    // Of the middle, which is half of the sum. The sum itself may not fit.
    let place = |low: i64, high: i64| (i128::from(low) + i128::from(high)) >> (size + 1);
    (size, place(low[1], high[1]) as i64, place(low[0], high[0]) as i64)
}

/// The first and the last square of this size, from the left and from below, that may have
/// something in this area.
pub fn around(area: &Area, size: u32) -> [[i64; 2]; 2] {
    if size == LARGEST {
        // Only here, a box can be larger than its square.
        return [[-1; 2], [0; 2]];
    }
    let half = 1 << (size - 1);
    let [low, high] = area.corners();
    [low.map(|at| at.saturating_sub(half) >> size), high.map(|at| at.saturating_add(half) >> size)]
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Fx, Rng, Vec2};

    use super::super::fine::Fine2;
    use super::super::list::one_of;
    use super::*;

    #[test]
    fn it_finds_exactly_what_meets() {
        let mut random = Rng::new(3, 0);
        let sizes = [Fx::ONE, Fx::int(20), Fx::int(3000), Fx::MAX];
        let mut some = || {
            let far = one_of(&mut random, &[Fx::int(30), Fx::int(1000), Fx::MAX]).unwrap();
            let at = Vec2::new(random.between(-far, far), random.between(-far, far));
            let most = one_of(&mut random, &sizes).unwrap();
            let reach = Vec2::new(random.between(Fx::ZERO, most), random.between(Fx::ZERO, most));
            let (at, reach) = (Fine2::from(at), Fine2::from(reach));
            Area::between(at - reach, at + reach)
        };
        let mut squares = Squares::default();
        let mut all: Vec<(EntityId, Area)> = Vec::new();
        for number in 0..3000 {
            // Grows for a while, and then shrinks.
            if number < 1500 {
                let (id, area) = (EntityId::from_bits(number), some());
                all.push((id, area));
                squares.add(id, area);
            } else {
                let (id, area) = all.pop().unwrap();
                squares.remove(id, &area);
                let third = all.len() / 3;
                all.rotate_left(third);
            }
            if number % 7 == 0 {
                let area = some();
                let mut found = Vec::new();
                squares.meeting(&area, |id| found.push(id));
                found.sort();
                let meets = all.iter().filter(|(_, own)| own.meets(&area)).map(|(id, _)| *id);
                let mut expected: Vec<EntityId> = meets.collect();
                expected.sort();
                assert_eq!(found, expected, "{number}");
            }
        }
        assert!(squares.squares.is_empty() && squares.sizes.is_empty(), "nothing is left behind");
    }
}
