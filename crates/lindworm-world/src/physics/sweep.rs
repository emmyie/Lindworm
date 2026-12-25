//! Finds the boxes that overlap: it sorts them along one axis, and compares each with
//! those that start before it ends.

use alloc::vec::Vec;

use super::fine::{Fine, Fine2};

/// From this many comparisons for each box along x on, it is worth counting along y.
/// Below, there is not much to save.
const CROWDED: u64 = 64;

/// Only every so many boxes are counted, so that asking costs next to nothing in the
/// worlds where x stays.
const SAMPLE: u32 = 16;

/// Calls `found` once for every two boxes that overlap or touch. Each box goes from
/// its lower to its upper corner. In which order the pairs come depends on the axis,
/// so the caller has to sort them.
pub fn overlaps<T: Copy>(mut boxes: Vec<(Fine2, Fine2, T)>, mut found: impl FnMut(T, T)) {
    boxes.sort_by_key(|(low, ..)| low.x);
    if is_better_along_y(&boxes) {
        for (low, high, _) in &mut boxes {
            (low.x, low.y) = (low.y, low.x);
            (high.x, high.y) = (high.y, high.x);
        }
        boxes.sort_by_key(|(low, ..)| low.x);
    }
    let mut rest = boxes.as_slice();
    while let Some(((low, high, own), after)) = rest.split_first() {
        rest = after;
        for (other_low, other_high, other) in after {
            if other_low.x > high.x {
                break;
            }
            if other_low.y <= high.y && other_high.y >= low.y {
                found(*own, *other);
            }
        }
    }
}

/// Whether sorting along y leaves much less to compare. It counts the comparisons
/// among some of the boxes, because a single box far away misleads every guess from
/// how far the boxes are spread.
fn is_better_along_y<T>(by_x: &[(Fine2, Fine2, T)]) -> bool {
    let some = || by_x.iter().step_by(SAMPLE as _);
    let lows = some().map(|(low, ..)| low.x).collect();
    let along_x = comparisons(lows, some().map(|(_, high, _)| high.x));
    // Each of them has this many times fewer of them to meet than of all boxes.
    if along_x * u64::from(SAMPLE) <= CROWDED * some().count() as u64 {
        return false;
    }
    let lows = some().map(|(low, ..)| low.y).collect();
    comparisons(lows, some().map(|(_, high, _)| high.y)) < along_x / 2
}

/// How many pairs a sweep compares along an axis on which boxes start at `lows` and
/// end at `highs`.
fn comparisons(mut lows: Vec<Fine>, highs: impl Iterator<Item = Fine>) -> u64 {
    lows.sort();
    let started = highs.map(|high| lows.partition_point(|low| *low <= high) as u64);
    // Of all that start before a box ends, it is not compared with itself, and not
    // with those before it, which compare themselves with it.
    let count = lows.len() as u64;
    started.sum::<u64>().saturating_sub(count * (count + 1) / 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lindworm_sim::Rng;

    type Boxes = Vec<(Fine2, Fine2, u32)>;

    fn boxed(number: u32, x: i64, y: i64, half: i64) -> (Fine2, Fine2, u32) {
        let at = |x: i64, y: i64| Fine2::new(Fine::ratio(x, 4), Fine::ratio(y, 4));
        (at(x - half, y - half), at(x + half, y + half), number)
    }

    /// Boxes of different sizes in an area of this size, on a grid coarse enough
    /// that many start at the same place or just touch.
    fn random(rng: &mut Rng, count: u32, width: u32, height: u32) -> Boxes {
        let mut at = |size: u32| i64::from(rng.below(size)) - i64::from(size / 2);
        (0..count).map(|number| boxed(number, at(width), at(height), 1 + at(8).abs())).collect()
    }

    fn found(boxes: &Boxes) -> Vec<[u32; 2]> {
        let mut found = Vec::new();
        overlaps(boxes.clone(), |a, b| found.push([a.min(b), a.max(b)]));
        found.sort();
        found
    }

    /// What comparing everything with everything finds.
    fn all(boxes: &Boxes) -> Vec<[u32; 2]> {
        let mut all = Vec::new();
        for (low, high, a) in boxes {
            for (other_low, other_high, b) in boxes.iter().filter(|other| other.2 > *a) {
                let x = low.x <= other_high.x && other_low.x <= high.x;
                if x && low.y <= other_high.y && other_low.y <= high.y {
                    all.push([*a, *b]);
                }
            }
        }
        all.sort();
        all
    }

    fn is_swapped(boxes: &Boxes) -> bool {
        let mut by_x = boxes.clone();
        by_x.sort_by_key(|(low, ..)| low.x);
        is_better_along_y(&by_x)
    }

    #[test]
    fn finds_what_comparing_everything_finds() {
        let mut rng = Rng::new(1, 1);
        let mut swapped = 0;
        // Wide, high and square, sparse and dense.
        let areas = [(4000, 40), (40, 4000), (300, 300), (40, 40), (1, 2000), (2000, 1)];
        for (width, height) in areas {
            for count in [0, 1, 2, 30, 400] {
                let mut boxes = random(&mut rng, count, width, height);
                assert_eq!(found(&boxes), all(&boxes), "{count} in {width} x {height}");
                swapped += u32::from(is_swapped(&boxes));
                // Some far away, and some very long ones.
                for (number, far) in (count..).zip([-60_000, 60_000]) {
                    boxes.push(boxed(number, far, -far, 3));
                    boxes.push(boxed(number + 2, 0, far, 3));
                    boxes.push(boxed(number + 4, 0, 0, far.abs()));
                }
                assert_eq!(found(&boxes), all(&boxes), "outliers, {count} in {width} x {height}");
                swapped += u32::from(is_swapped(&boxes));
            }
        }
        assert!(swapped > 0, "the sweep along y was not checked");
    }

    #[test]
    fn sweeps_along_the_axis_with_less_to_compare() {
        let column: Boxes = (0..500).map(|i| boxed(i, 0, 16 * i64::from(i), 4)).collect();
        assert!(is_swapped(&column));
        let mut row: Boxes = (0..500).map(|i| boxed(i, 16 * i64::from(i), 0, 4)).collect();
        assert!(!is_swapped(&row));
        // One far above does not make the row a high one.
        row.push(boxed(500, 0, 60_000, 4));
        assert!(!is_swapped(&row));
        // Nor does one far to the side make a column a wide one.
        let mut column = column;
        column.push(boxed(500, 60_000, 0, 4));
        assert!(is_swapped(&column));
    }
}
