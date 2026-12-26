//! Finds the boxes that overlap, however many there are.
//!
//! The world is cut into strips. In each of them, the boxes are sorted from left to right, and
//! each is compared with those that start before it ends. Strips do not depend on each other, so
//! several threads can look at them. A box that reaches into several strips is in each of them.

use alloc::vec::Vec;
use core::ops::Range;

use super::area::Area;
use super::fine::{Fine, Fine2};
use super::list::List;

/// At least so many boxes are looked at together, or it takes longer to wake a thread for them.
const TOGETHER: u32 = 256;

/// A box that reaches into more strips than this is compared with all others instead.
const REACHES: u64 = 16;

/// This many of those are quick to compare.
const FEW: u32 = 16;

/// The lowest strips are 2^30 of the steps that a number has, a quarter of a unit.
const LOWEST: u32 = 30;

/// Two of these are as high as numbers get.
const HIGHEST: u32 = i64::BITS - 2;

/// The strips, and which boxes are in each.
pub struct Sweep {
    /// A strip is 2^height of the smallest steps high.
    height: u32,
    /// Boxes with their strips. Those of a strip are next to each other or close together.
    inside: List<InStrip>,
    /// Which of them to look at together.
    blocks: List<Range<u32>>,
    /// The boxes that reach into very many strips.
    large: List<u32>,
}

#[derive(Clone, Copy, Default)]
struct InStrip {
    strip: i64,
    number: u32,
}

/// A box, and what it is sorted by.
struct Sorted {
    strip: i64,
    low: Fine2,
    high: Fine2,
    number: u32,
}

/// The strip at a height in the world. The borders are a third of a strip away from 0, because
/// many levels stand on 0, and everything on a border is in two strips.
fn strip_of(at: Fine, height: u32) -> i64 {
    at.raw().saturating_add((1_u64 << height).cast_signed() / 3) >> height
}

/// The first and the last strip of a box.
fn strips(area: &Area, height: u32) -> [i64; 2] {
    [area.low.y, area.high.y].map(|at| strip_of(at, height))
}

/// How many strips a box is in.
fn count_of([first, last]: [i64; 2]) -> u64 {
    last.abs_diff(first).saturating_add(1)
}

impl Sweep {
    pub fn new(areas: &List<Area>) -> Sweep {
        let height = height_for(areas);
        let mut large = List::new();
        // Strips can be very far apart, so each goes to one of a few places.
        let places = (areas.count() / 8).next_power_of_two();
        let place_of = |strip: i64| (strip & i64::from(places - 1)) as u32;
        let mut ends: List<u32> = (0..places).map(|_| 0).collect();
        for (number, area) in (0..).zip(areas.iter()) {
            let [first, last] = strips(area, height);
            if count_of([first, last]) > REACHES {
                large.push(number);
            } else {
                (first..=last).for_each(|strip| ends[place_of(strip)] += 1);
            }
        }
        let mut count = 0;
        for end in ends.iter_mut() {
            // Where the place starts, for now.
            count += core::mem::replace(end, count);
        }
        let mut inside: List<InStrip> = (0..count).map(|_| InStrip::default()).collect();
        for (number, area) in (0..).zip(areas.iter()) {
            let [first, last] = strips(area, height);
            if count_of([first, last]) <= REACHES {
                for strip in first..=last {
                    let next = &mut ends[place_of(strip)];
                    inside[*next] = InStrip { strip, number };
                    *next += 1;
                }
            }
        }
        let (mut blocks, mut start) = (List::new(), 0);
        for end in ends.iter().copied().filter(|end| *end > 0) {
            if end - start >= TOGETHER || end == count && end > start {
                blocks.push(start..end);
                start = end;
            }
        }
        Sweep { height, inside, blocks, large }
    }

    /// How many blocks there are to look at. They do not depend on each other.
    pub fn blocks(&self) -> u32 {
        self.blocks.count() + self.large.count()
    }

    /// Calls `found` for every two boxes that overlap or touch. Over all of the blocks, this is
    /// once for each two, in no order that means anything.
    pub fn look_in(&self, block: u32, areas: &List<Area>, mut found: impl FnMut(u32, u32)) {
        match self.blocks.get(block) {
            Some(range) => self.look_in_strips(range.clone(), areas, found),
            None => {
                let own = self.large[block - self.blocks.count()];
                let area = areas[own];
                let is_large = |other: &Area| count_of(strips(other, self.height)) > REACHES;
                for (other, its) in (0..).zip(areas.iter()) {
                    // Two of the large ones find each other twice.
                    if area.meets(its) && other != own && (other > own || !is_large(its)) {
                        found(own, other);
                    }
                }
            }
        }
    }

    fn look_in_strips(
        &self,
        range: Range<u32>,
        areas: &List<Area>,
        mut found: impl FnMut(u32, u32),
    ) {
        let boxes = range.map(|place| {
            let InStrip { strip, number } = self.inside[place];
            let Area { low, high } = areas[number];
            Sorted { strip, low, high, number }
        });
        let mut boxes: Vec<Sorted> = boxes.collect();
        boxes.sort_by_key(|own| (own.strip, own.low.x));
        let mut rest = boxes.as_slice();
        while let Some((own, after)) = rest.split_first() {
            rest = after;
            let is_near = |other: &&Sorted| other.strip == own.strip && other.low.x <= own.high.x;
            for other in after.iter().take_while(is_near) {
                let is_over = other.low.y <= own.high.y && other.high.y >= own.low.y;
                // Both can be in several strips. The lowest one of those counts.
                if is_over && strip_of(own.low.y.max(other.low.y), self.height) == own.strip {
                    found(own.number, other.number);
                }
            }
        }
    }
}

/// The lowest strips in which few boxes are more than once. In lower ones, there would be less
/// to compare, but more to sort.
fn height_for(areas: &List<Area>) -> u32 {
    let most = u64::from(areas.count()) * 3 / 2 + u64::from(FEW);
    let is_enough = |height: &u32| {
        let (mut count, mut large) = (0, 0);
        for area in areas.iter() {
            let own = count_of(strips(area, *height));
            if own > REACHES {
                large += 1;
            } else {
                count += own;
            }
            if count > most || large > FEW {
                return false;
            }
        }
        true
    };
    (LOWEST..HIGHEST).find(is_enough).unwrap_or(HIGHEST)
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::super::list::one_of;
    use super::*;

    fn boxed(x: i64, y: i64, half: [i64; 2]) -> Area {
        let at = |x: i64, y: i64| Fine2::new(Fine::ratio(x, 4), Fine::ratio(y, 4));
        Area { low: at(x - half[0], y - half[1]), high: at(x + half[0], y + half[1]) }
    }

    /// Boxes of different sizes in an area of this size, on a grid coarse enough
    /// that many start at the same place or just touch.
    fn random(rng: &mut Rng, count: u32, width: u32, height: u32) -> List<Area> {
        let mut at = |size: u32| i64::from(rng.below(size)) - i64::from(size / 2);
        let mut own = || boxed(at(width), at(height), [1 + at(8).abs(), 1 + at(8).abs()]);
        (0..count).map(|_| own()).collect()
    }

    fn found(boxes: &List<Area>) -> Vec<[u32; 2]> {
        let sweep = Sweep::new(boxes);
        let mut found = Vec::new();
        for block in 0..sweep.blocks() {
            sweep.look_in(block, boxes, |a, b| found.push([a.min(b), a.max(b)]));
        }
        found.sort();
        found
    }

    /// What comparing everything with everything finds.
    fn all(boxes: &List<Area>) -> Vec<[u32; 2]> {
        let mut all = Vec::new();
        for (a, area) in (0..).zip(boxes.iter()) {
            let others = (0..).zip(boxes.iter()).skip_while(|(b, _)| *b <= a);
            all.extend(others.filter(|(_, other)| area.meets(other)).map(|(b, _)| [a, b]));
        }
        all
    }

    #[test]
    fn finds_what_comparing_everything_finds() {
        let mut rng = Rng::new(1, 1);
        // Wide, high and square, sparse and dense.
        for (width, height) in [(4000, 40), (40, 4000), (300, 300), (40, 40), (1, 2000), (2000, 1)]
        {
            for count in [0, 1, 2, 30, 700] {
                let mut boxes = random(&mut rng, count, width, height);
                assert_eq!(found(&boxes), all(&boxes), "{count} in {width} x {height}");
                // Some far away, some very long ones, and more and more of those.
                for round in 1..40 {
                    let far = one_of(&mut rng, &[-60_000, 60_000, 3_000_000]).unwrap();
                    let half = one_of(&mut rng, &[[3, 3], [60_000, 1], [1, 60_000]]).unwrap();
                    boxes.push(boxed(far, -far, half));
                    boxes.push(boxed(0, i64::from(round) * 7, half));
                    if [1, 5, 20, 39].contains(&round) {
                        assert_eq!(found(&boxes), all(&boxes), "{round} others, {count} boxes");
                    }
                }
                let end = Fine2::new(Fine::MAX, Fine::MAX);
                boxes.push(Area { low: -end, high: end });
                boxes.push(Area { low: end, high: end });
                assert_eq!(found(&boxes), all(&boxes), "up to the last number, {count} boxes");
            }
        }
    }

    /// How many times two boxes are compared, for each of the boxes.
    fn compared(boxes: &List<Area>) -> u32 {
        let sweep = Sweep::new(boxes);
        let mut inside: Vec<(i64, Fine, Fine)> = sweep
            .inside
            .iter()
            .map(|own| (own.strip, boxes[own.number].low.x, boxes[own.number].high.x))
            .collect();
        inside.sort();
        // Few boxes are in more than one strip, or sorting them would take longer.
        assert!(sweep.inside.count() <= boxes.count() * 3 / 2 + FEW);
        let mut count = sweep.large.count() * boxes.count();
        let mut rest = inside.as_slice();
        while let Some(((strip, _, high), after)) = rest.split_first() {
            let near = after.iter().take_while(|(other, low, _)| other == strip && low <= high);
            count += near.count() as u32;
            rest = after;
        }
        count / boxes.count()
    }

    /// However they lie, a box is only compared with a few others.
    #[test]
    fn it_stays_quick_wherever_the_boxes_are() {
        const COUNT: i64 = 5000;
        let small = |x: i64, y: i64| boxed(x, y, [2, 2]);
        let side = 71;
        let ways: [&dyn Fn(i64) -> Area; 4] = [
            &|at| small(6 * at, 0),
            &|at| small(0, 6 * at),
            &|at| small(6 * (at % side), 6 * (at / side)),
            // Half of them small and half of them large.
            &|at| {
                boxed(
                    40 * (at % side),
                    40 * (at / side),
                    if at % 2 == 0 { [2, 2] } else { [18, 18] },
                )
            },
        ];
        for (number, way) in (0..).zip(ways) {
            let mut boxes: List<Area> = (0..COUNT).map(way).collect();
            assert!(compared(&boxes) <= 8, "{number}: {}", compared(&boxes));
            // A few large ones do not change that, nor does something far away.
            for at in 0..4 {
                boxes.push(boxed(0, at, [500_000, 500_000]));
                boxes.push(small(at, 1 << 30));
            }
            assert!(compared(&boxes) <= 16, "{number}, with others: {}", compared(&boxes));
        }
    }
}
