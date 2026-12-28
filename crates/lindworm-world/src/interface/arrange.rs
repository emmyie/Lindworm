#![expect(clippy::disallowed_types, reason = "turns places in a line into usize")]

//! Where things go that stand in lines, and what holds on to an edge. The game and the
//! editor both use it, so that they show the same.

use alloc::vec;
use alloc::vec::Vec;

use lindworm_sim::{Fx, Vec2, fx};

use super::Side;

const HALF: Fx = Fx::ratio(1, 2);

/// Things in lines, as measured from the middle of all of them.
#[derive(Clone, PartialEq, Debug)]
pub struct Arranged {
    pub size: Vec2,
    /// The place of each thing, and how much space it has.
    pub places: Vec<Place>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub middle: Vec2,
    pub size: Vec2,
}

/// How many things are in a line, for [`Stack::columns`](super::Stack::columns).
fn in_a_line(columns: i32, count: i32) -> i32 {
    if columns <= 0 { count.max(1) } else { columns }
}

/// Puts things of these sizes into lines, from left to right and from top to bottom. A
/// column is as wide as the widest thing in it, and a line as high as the highest.
pub fn arrange(sizes: &[Vec2], columns: i32, gap: Fx) -> Arranged {
    let count = (0..).zip(sizes).last().map_or(0, |(last, _): (i32, _)| last + 1);
    let columns = in_a_line(columns, count);
    let cell = |at: i32| (at % columns, at / columns);
    let lines = if count == 0 { 0 } else { cell(count - 1).1 + 1 };
    // The widest thing in each column and the highest in each line, in one pass over the
    // things. Every column and line in these lists holds at least one thing, so starting
    // from the smallest number leaves every maximum as it is.
    let mut wide = vec![Fx::MIN; columns.min(count) as usize];
    let mut high = vec![Fx::MIN; lines as usize];
    for (at, size) in (0..).zip(sizes) {
        let (column, line) = cell(at);
        wide[column as usize] = wide[column as usize].max(size.x);
        high[line as usize] = high[line as usize].max(size.y);
    }
    let (width, across) = in_line(wide.into_iter(), gap);
    let (height, down) = in_line(high.into_iter(), gap);
    let places = (0..).zip(sizes).map(|(at, _)| {
        let (column, line) = cell(at);
        let (x, w) = across[column as usize];
        let (y, h) = down[line as usize];
        Place { middle: Vec2::new(x, y.saturating_mul(-Fx::ONE)), size: Vec2::new(w, h) }
    });
    Arranged { size: Vec2::new(width, height), places: places.collect() }
}

/// How long some parts are together, and where the middle of each is and how long it is.
fn in_line(lengths: impl Iterator<Item = Fx>, gap: Fx) -> (Fx, Vec<(Fx, Fx)>) {
    let mut end = Fx::ZERO;
    let mut parts = Vec::new();
    for length in lengths {
        let start = if parts.is_empty() { Fx::ZERO } else { end.saturating_add(gap) };
        parts.push((start.saturating_add(length.saturating_mul(HALF)), length));
        end = start.saturating_add(length);
    }
    let middle = end.saturating_mul(HALF);
    parts.iter_mut().for_each(|(at, _)| *at = at.saturating_sub(middle));
    (end, parts)
}

/// Where the middle of something is that has `own` size and holds on to the edge of a
/// rectangle of the size `around`, `away` to the inside of it.
pub fn pinned(to: Side, away: Vec2, around: Vec2, own: Vec2) -> Vec2 {
    let along = |way: Fx, around: Fx, own: Fx, away: Fx| {
        let space = around.saturating_sub(own).saturating_mul(HALF).saturating_sub(away);
        if way == Fx::ZERO { away } else { way.saturating_mul(space) }
    };
    let [x, y] = to.way();
    Vec2::new(along(x, around.x, own.x, away.x), along(y, around.y, own.y, away.y))
}

/// Where the middle of something is whose edge or corner is in one place.
pub fn held_by(holds: Side, size: Vec2) -> Vec2 {
    let [x, y] = holds.way();
    let half = |way: Fx, size: Fx| way.saturating_mul(size.saturating_mul(-HALF));
    Vec2::new(half(x, size.x), half(y, size.y))
}

/// In which order things of these sizes come that somebody put there by hand: line by
/// line from the top, and from left to right.
pub fn order_by_place(places: &[(Vec2, Vec2)], columns: i32) -> Vec<i32> {
    let mut order: Vec<(i32, Vec2, Vec2)> =
        (0..).zip(places).map(|(at, (place, size))| (at, *place, *size)).collect();
    if columns <= 0 {
        order.sort_by_key(|(_, place, _)| place.x);
        return order.into_iter().map(|(at, ..)| at).collect();
    }
    order.sort_by_key(|(_, place, _)| place.y.saturating_mul(-Fx::ONE));
    let mut lines: Vec<Vec<(i32, Vec2, Vec2)>> = Vec::new();
    for item in order {
        // Nobody puts things into a line exactly.
        let is_in_line = |first: &(i32, Vec2, Vec2)| {
            let below = first.1.y.saturating_sub(item.1.y);
            below < first.2.y.max(item.2.y).saturating_mul(fx!(0.5)) || below == Fx::ZERO
        };
        match lines.last_mut() {
            Some(line) if columns > 1 && line.first().is_some_and(is_in_line) => line.push(item),
            _ => lines.push([item].into()),
        }
    }
    for line in &mut lines {
        line.sort_by_key(|(_, place, _)| place.x);
    }
    lines.into_iter().flatten().map(|(at, ..)| at).collect()
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::*;

    /// How arrange worked before the columns and lines were counted in one pass: every
    /// column and every line looked through all of the things, and every place searched
    /// the lists of columns and lines again. Kept to check that the fast way is the same.
    fn slowly(sizes: &[Vec2], columns: i32, gap: Fx) -> Arranged {
        let count = (0..).zip(sizes).last().map_or(0, |(last, _): (i32, _)| last + 1);
        let columns = in_a_line(columns, count);
        let cell = |at: i32| (at % columns, at / columns);
        let widest = |column: i32| {
            let inside = (0..).zip(sizes).filter(|(at, _)| cell(*at).0 == column);
            inside.map(|(_, size)| size.x).max().unwrap_or(Fx::ZERO)
        };
        let highest = |line: i32| {
            let inside = (0..).zip(sizes).filter(|(at, _)| cell(*at).1 == line);
            inside.map(|(_, size)| size.y).max().unwrap_or(Fx::ZERO)
        };
        let lines = if count == 0 { 0 } else { cell(count - 1).1 + 1 };
        let (width, across) = in_line((0..columns.min(count)).map(widest), gap);
        let (height, down) = in_line((0..lines).map(highest), gap);
        let find = |all: &[(Fx, Fx)], wanted: i32| {
            let found = (0..).zip(all).find(|(at, _): &(i32, _)| *at == wanted);
            found.map_or((Fx::ZERO, Fx::ZERO), |(_, place)| *place)
        };
        let places = (0..).zip(sizes).map(|(at, _)| {
            let (column, line) = cell(at);
            let ((x, width), (y, height)) = (find(&across, column), find(&down, line));
            Place {
                middle: Vec2::new(x, y.saturating_mul(-Fx::ONE)),
                size: Vec2::new(width, height),
            }
        });
        Arranged { size: Vec2::new(width, height), places: places.collect() }
    }

    #[test]
    fn arranging_is_the_same_as_it_was() {
        let fixed: &[(&[Vec2], i32)] = &[
            (&[], 0),
            (&[], 3),
            (&[Vec2::new(Fx::ONE, Fx::ONE)], 1),
            (&[Vec2::new(Fx::ONE, Fx::ONE)], 5),
            (&[Vec2::ZERO, Vec2::ZERO, Vec2::ZERO], 2),
            (&[Vec2::new(Fx::MIN, Fx::MIN), Vec2::new(Fx::ONE, Fx::ONE)], 1),
            (&[Vec2::new(Fx::ONE, Fx::MIN), Vec2::new(Fx::MIN, Fx::ONE)], 2),
        ];
        for (sizes, columns) in fixed {
            for gap in [Fx::ZERO, Fx::ONE, Fx::ratio(-1, 2)] {
                assert_eq!(arrange(sizes, *columns, gap), slowly(sizes, *columns, gap));
            }
        }
        let mut rng = Rng::new(19, 0);
        for _ in 0..200 {
            let count = rng.below(30);
            let sizes: Vec<Vec2> = (0..count)
                .map(|_| {
                    let side = |rng: &mut Rng| Fx::ratio(rng.below(41) as i32 - 20, 8);
                    Vec2::new(side(&mut rng), side(&mut rng))
                })
                .collect();
            let columns = rng.below(12) as i32 - 3;
            let gap = Fx::ratio(rng.below(9) as i32 - 4, 2);
            assert_eq!(arrange(&sizes, columns, gap), slowly(&sizes, columns, gap));
        }
    }
}
