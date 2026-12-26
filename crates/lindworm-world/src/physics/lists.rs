//! Finds the boxes that meet another one, for boxes that move all the time.
//!
//! Each box is in one square, as in [`Squares`](super::squares::Squares). But the squares are not
//! kept in any order: a number made from each square says in which of many lists its boxes are.
//! Each box knows the ones before and after it in its list. So it takes the same short time for
//! any number of boxes to move one, and nothing has to grow for that. This is why it can happen
//! in a world that is only shared: every number here is atomic.
//!
//! Measured with 100,000 boxes, moving one takes a tenth of the time that it takes in `Squares`,
//! and making it from nothing a twentieth. Finding is about as quick, but up to three times
//! slower where very many boxes are in the same place.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, AtomicU32, Ordering::Relaxed};

use super::area::Area;
use super::fine::{Fine, Fine2};
use super::list::List;
use super::squares::{LARGEST, SMALLEST, Square, around, square_of};

/// Stands for no box and no list.
pub const NONE: u32 = u32::MAX;

pub struct Lists {
    /// The first box of each list. The last list has those that may be anywhere.
    heads: List<AtomicU32>,
    /// Which list a square belongs to is some of the bits of a number, which are these.
    mask: u32,
    items: List<Item>,
    /// How many boxes are in squares of each size.
    sizes: List<AtomicU32>,
}

/// What is known about a box, by its place in the pool.
struct Item {
    head: AtomicU32,
    before: AtomicU32,
    after: AtomicU32,
    /// The left, lower, right and upper end.
    ends: [AtomicI64; 4],
}

impl Lists {
    /// Has room for boxes with a number below `room`.
    pub fn new(room: u32) -> Lists {
        let none = || AtomicU32::new(NONE);
        let lists = room.max(1).next_power_of_two();
        let item =
            || Item { head: none(), before: none(), after: none(), ends: Default::default() };
        Lists {
            heads: (0..=lists).map(|_| none()).collect(),
            mask: lists - 1,
            items: (0..room).map(|_| item()).collect(),
            sizes: (0..=LARGEST).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    /// Puts a box where it is now. Without an area, it may be anywhere, and is always found.
    pub fn put(&self, index: u32, area: Option<&Area>) {
        let item = &self.items[index];
        let head = area.map_or(self.mask + 1, |area| self.head_of(square_of(area)));
        let old = item.head.load(Relaxed);
        // It is in the same list for other squares too, so their sizes have to be the same.
        let is_there = old == head && area.is_none_or(|area| item.square().0 == square_of(area).0);
        if !is_there {
            self.take_out(index);
        }
        if let Some(area) = area {
            item.set_area(area);
        }
        if is_there {
            return;
        }
        let first = self.heads[head].swap(index, Relaxed);
        item.head.store(head, Relaxed);
        item.before.store(NONE, Relaxed);
        item.after.store(first, Relaxed);
        if first != NONE {
            self.items[first].before.store(index, Relaxed);
        }
        if area.is_some() {
            self.sizes[item.square().0].fetch_add(1, Relaxed);
        }
    }

    pub fn take_out(&self, index: u32) {
        let item = &self.items[index];
        let head = item.head.swap(NONE, Relaxed);
        if head == NONE {
            return;
        }
        let (before, after) = (item.before.load(Relaxed), item.after.load(Relaxed));
        match before {
            NONE => self.heads[head].store(after, Relaxed),
            _ => self.items[before].after.store(after, Relaxed),
        }
        if after != NONE {
            self.items[after].before.store(before, Relaxed);
        }
        if head <= self.mask {
            self.sizes[item.square().0].fetch_sub(1, Relaxed);
        }
    }

    /// Calls `found` once for everything whose area meets this one, and for what may be anywhere.
    /// Returns false if it is quicker to look at all boxes, which can also happen after some
    /// calls.
    pub fn meeting(&self, area: &Area, mut found: impl FnMut(u32)) -> bool {
        for size in SMALLEST..=LARGEST {
            if self.sizes[size].load(Relaxed) == 0 {
                continue;
            }
            let [[left, low], [right, high]] = around(area, size);
            let squares = (right - left + 1).saturating_mul(high - low + 1);
            if squares > i64::from(self.mask / 4) {
                return false;
            }
            for (y, x) in (low..=high).flat_map(|y| (left..=right).map(move |x| (y, x))) {
                let square = (size, y, x);
                for (index, item) in self.items_of(self.head_of(square)) {
                    let own = item.area();
                    // Boxes of other squares can be in the same list.
                    if own.meets(area) && square_of(&own) == square {
                        found(index);
                    }
                }
            }
        }
        self.items_of(self.mask + 1).for_each(|(index, _)| found(index));
        true
    }

    fn items_of(&self, head: u32) -> impl Iterator<Item = (u32, &Item)> {
        let first = one(&self.heads[head]);
        let all = core::iter::successors(first, |index| one(&self.items[*index].after));
        all.map(|index| (index, &self.items[index]))
    }

    fn head_of(&self, (size, y, x): Square) -> u32 {
        // Large odd numbers, which spread squares that are close over all lists.
        let x = x.cast_unsigned().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let y = y.cast_unsigned().wrapping_mul(0xC2B2_AE3D_27D4_EB4F).rotate_left(31);
        let mixed = (x ^ y ^ u64::from(size) << 57).wrapping_mul(0x9FB2_1C65_1E98_DF25);
        (mixed >> 32) as u32 & self.mask
    }
}

impl Item {
    fn area(&self) -> Area {
        let [left, low, right, high] = &self.ends;
        let at = |x: &AtomicI64, y: &AtomicI64| {
            Fine2::new(Fine::from_raw(x.load(Relaxed)), Fine::from_raw(y.load(Relaxed)))
        };
        Area { low: at(left, low), high: at(right, high) }
    }

    fn set_area(&self, area: &Area) {
        let [low, high] = area.corners();
        for (own, end) in self.ends.iter().zip([low, high].as_flattened()) {
            own.store(*end, Relaxed);
        }
    }

    fn square(&self) -> Square {
        square_of(&self.area())
    }
}

/// What is inside of what, by places in the pool. It is made like [`Lists`], and for the same
/// reason.
pub struct Family {
    relatives: List<Relatives>,
}

struct Relatives {
    outer: AtomicU32,
    /// The first one inside of it, and the ones before and after it inside of the same one.
    inner: AtomicU32,
    before: AtomicU32,
    after: AtomicU32,
}

impl Family {
    pub fn new(room: u32) -> Family {
        let none = || AtomicU32::new(NONE);
        let alone = || Relatives { outer: none(), inner: none(), before: none(), after: none() };
        Family { relatives: (0..room).map(|_| alone()).collect() }
    }

    /// Puts something into something else, or takes it out.
    pub fn put(&self, index: u32, outer: Option<u32>) {
        let own = &self.relatives[index];
        let outer = outer.unwrap_or(NONE);
        let old = own.outer.swap(outer, Relaxed);
        if old == outer {
            return;
        }
        if old != NONE {
            let (before, after) = (own.before.load(Relaxed), own.after.load(Relaxed));
            match before {
                NONE => self.relatives[old].inner.store(after, Relaxed),
                _ => self.relatives[before].after.store(after, Relaxed),
            }
            if after != NONE {
                self.relatives[after].before.store(before, Relaxed);
            }
        }
        if outer != NONE {
            let first = self.relatives[outer].inner.swap(index, Relaxed);
            own.before.store(NONE, Relaxed);
            own.after.store(first, Relaxed);
            if first != NONE {
                self.relatives[first].before.store(index, Relaxed);
            }
        }
    }

    /// Calls `found` once for something and for each thing inside of it, however deep.
    pub fn with_inner(&self, index: u32, mut found: impl FnMut(u32)) {
        found(index);
        let mut open: Vec<u32> = one(&self.relatives[index].inner).into_iter().collect();
        while let Some(inner) = open.pop() {
            let relatives = &self.relatives[inner];
            open.extend(one(&relatives.after));
            // Each has only one around it. So only what is inside of itself is found again, and
            // it is where this began.
            if inner != index {
                found(inner);
                open.extend(one(&relatives.inner));
            }
        }
    }
}

fn one(index: &AtomicU32) -> Option<u32> {
    Some(index.load(Relaxed)).filter(|index| *index != NONE)
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Fx, Rng, Vec2};

    use super::super::list::one_of;
    use super::*;

    const COUNT: u32 = 300;

    fn some_area(random: &mut Rng) -> Area {
        let far = one_of(random, &[Fx::int(20), Fx::int(20), Fx::int(900), Fx::MAX]).unwrap();
        let most = one_of(random, &[Fx::ONE, Fx::ONE, Fx::int(20), Fx::MAX]).unwrap();
        let mut some = |low, high| {
            Fine2::from(Vec2::new(random.between(low, high), random.between(low, high)))
        };
        let (at, reach) = (some(-far, far), some(Fx::ZERO, most));
        Area::between(at - reach, at + reach)
    }

    #[test]
    fn they_find_exactly_what_meets() {
        let mut random = Rng::new(5, 0);
        let lists = Lists::new(COUNT);
        // Where each one is, if it is anywhere at all.
        let mut all: List<Option<Option<Area>>> = (0..COUNT).map(|_| None).collect();
        let (mut asked, mut most) = (0, 0);
        for number in 0..6000 {
            let index = random.below(COUNT);
            let new = match random.below(12) {
                0..3 => None,
                3 => Some(None),
                _ => Some(Some(some_area(&mut random))),
            };
            match &new {
                Some(area) => lists.put(index, area.as_ref()),
                None => lists.take_out(index),
            }
            all[index] = new;

            let area = some_area(&mut random);
            let mut found = Vec::new();
            if !lists.meeting(&area, |index| found.push(index)) {
                continue;
            }
            found.sort();
            let meets = |own: &Option<Option<Area>>| {
                own.is_some_and(|own| own.is_none_or(|own| own.meets(&area)))
            };
            let expected =
                (0..).zip(all.iter()).filter(|(_, own)| meets(own)).map(|(index, _)| index);
            assert_eq!(found, expected.collect::<Vec<u32>>(), "{number}");
            asked += 1;
            most = most.max(found.len());
        }
        assert!(asked > 2000 && most > 100, "{asked} {most}");
    }

    #[test]
    fn they_know_all_that_is_inside() {
        // So few that some are often inside of themselves.
        const FEW: u32 = 40;
        let mut random = Rng::new(6, 0);
        let family = Family::new(FEW);
        let mut outer: List<Option<u32>> = (0..FEW).map(|_| None).collect();
        let mut rings = 0;
        for _ in 0..3000 {
            // Not all of them, so that some are deep inside. Some are inside of themselves.
            let index = random.below(FEW);
            let new = (random.below(3) > 0).then(|| random.below(FEW));
            family.put(index, new);
            outer[index] = new;

            let start = random.below(FEW);
            let mut found = Vec::new();
            family.with_inner(start, |index| found.push(index));
            found.sort();
            let around = |index: u32| {
                let outer = |index: &u32| outer[*index];
                core::iter::successors(Some(index), outer).take(FEW as _)
            };
            rings += u32::from(around(start).skip(1).any(|index| index == start));
            let expected = (0..FEW).filter(|index| around(*index).any(|outer| outer == start));
            assert_eq!(found, expected.collect::<Vec<u32>>());
        }
        assert!(rings > 50, "{rings}");
    }
}
