//! Which points of ways are walls. They are kept in chunks of 32 x 32, and only those with a
//! wall in them.

#![expect(clippy::disallowed_types, reason = "turns places in a chunk into usize")]

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cmp::Ordering;

use super::lattice::Node;

/// Width and height of a chunk in points.
pub const SIDE: i32 = 32;
/// The row and the column of a chunk.
pub type Key = [i32; 2];
/// The walls of a chunk, a row in each number, the lowest bit on the left.
pub type Bits = [u32; 32];

pub fn key_of([x, y]: Node) -> Key {
    [y.div_euclid(SIDE), x.div_euclid(SIDE)]
}

/// The point at the lower left of a chunk.
pub fn start_of([row, column]: Key) -> Node {
    [column.saturating_mul(SIDE), row.saturating_mul(SIDE)]
}

/// Which row and which bit of its chunk a point is.
pub fn in_chunk([x, y]: Node) -> [u32; 2] {
    [x.rem_euclid(SIDE), y.rem_euclid(SIDE)].map(i32::cast_unsigned)
}

/// Copies share the chunks.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Walls {
    chunks: BTreeMap<Key, Arc<Bits>>,
}

impl Walls {
    pub fn get(&self, key: Key) -> Option<&Bits> {
        self.chunks.get(&key).map(|bits| &**bits)
    }

    /// Returns whether it is another chunk than before.
    pub fn set(&mut self, key: Key, bits: Bits) -> bool {
        if bits == [0; 32] {
            return self.chunks.remove(&key).is_some();
        }
        if self.get(key) == Some(&bits) {
            return false;
        }
        self.chunks.insert(key, Arc::new(bits));
        true
    }

    /// The lowest and the highest row of points of all chunks with a wall in them.
    pub fn rows(&self) -> Option<[i32; 2]> {
        let first = self.chunks.keys().next()?;
        let last = self.chunks.keys().next_back()?;
        Some([start_of(*first)[1], start_of(*last)[1].saturating_add(SIDE - 1)])
    }

    pub fn keys(&self) -> impl Iterator<Item = Key> {
        self.chunks.keys().copied()
    }

    pub fn is_wall(&self, node: Node) -> bool {
        let [x, y] = in_chunk(node);
        self.get(key_of(node)).is_some_and(|bits| bits[y as usize] >> x & 1 == 1)
    }

    /// The walls of 32 points from this one to the right, the lowest bit first.
    pub fn row(&self, [x, y]: Node) -> u32 {
        let word = |x: i32| {
            let row = in_chunk([x, y])[1] as usize;
            self.get(key_of([x, y])).map_or(0, |bits| bits[row])
        };
        let shift = in_chunk([x, y])[0];
        if shift == 0 {
            return word(x);
        }
        let both = u64::from(word(x)) | u64::from(word(x.saturating_add(SIDE))) << 32;
        (both >> shift) as u32
    }

    /// The walls of a chunk for a walker that takes up more than one cell, from the walls of
    /// single cells: a point is one if any cell that the walker takes up there is.
    pub fn widened(&self, taken: &[Node], key: Key) -> Bits {
        let [left, bottom] = start_of(key);
        let mut bits = [0; 32];
        for (y, row) in (0..).zip(&mut bits) {
            for [right, up] in taken {
                *row |= self.row([left.saturating_add(*right), bottom.saturating_add(y + up)]);
            }
        }
        bits
    }
}

/// The cells that a walker of this size takes up, seen from the point where it is.
pub fn taken(size: u32, is_hexagon: bool) -> Vec<Node> {
    let size = size.clamp(1, SIDE.unsigned_abs()).cast_signed();
    if !is_hexagon {
        return (0..size).flat_map(|up| (0..size).map(move |right| [right, up])).collect();
    }
    if size == 2 {
        return Vec::from([[0, 0], [1, 0], [0, 1]]);
    }
    let around = size / 2;
    let all = (-around..=around).flat_map(|up| (-around..=around).map(move |right| [right, up]));
    all.filter(|[right, up]| (right + up).abs() <= around).collect()
}

/// Numbers of places between the points of a lattice are in so many parts of a step.
pub const PARTS: i64 = 1024;

/// Whether something with a width can go straight from one place to another: the line between
/// them, and one a step `aside` to each side of it, lead over no wall. So it can not go past a
/// corner of a wall that it would graze.
pub fn is_clear(
    walls: &impl Fn(Node) -> bool,
    from: [i64; 2],
    to: [i64; 2],
    aside: [i64; 2],
    is_hexagon: bool,
) -> bool {
    let cell = |at| if is_hexagon { hexagon_of(at) } else { square_of(at) };
    if walls(cell(from)) || walls(cell(to)) {
        return false;
    }
    [0, 1, -1].into_iter().all(|side| {
        // A side that would be in a wall at an end of the line starts or ends in the middle.
        let [start, end] = [from, to].map(|at| {
            let beside = [0, 1].map(|axis| at[axis] + side * aside[axis]);
            if walls(cell(beside)) { at } else { beside }
        });
        if is_hexagon {
            across_hexagons(walls, start, end)
        } else {
            across_squares(walls, start, end)
        }
    })
}

/// The square that a place is in.
fn square_of(at: [i64; 2]) -> Node {
    at.map(|at| (at + PARTS / 2).div_euclid(PARTS) as i32)
}

/// Goes from square to square along a line. Its ends are in parts of a cell, from the middle of
/// the cell 0, 0.
fn across_squares(walls: &impl Fn(Node) -> bool, from: [i64; 2], to: [i64; 2]) -> bool {
    let [mut x, mut y] = square_of(from);
    let [end_x, end_y] = square_of(to);
    let way = [to[0] - from[0], to[1] - from[1]];
    let [right, above] = way.map(|way| way.signum() as i32);
    let [across, up] = way.map(|way| i128::from(way.unsigned_abs()));
    // How far along each direction the next side of a cell is.
    let side = |cell: i32, toward: i32, from: i64| {
        let at = i64::from(cell) * PARTS + i64::from(toward) * PARTS / 2;
        i128::from((at - from) * i64::from(toward))
    };
    let mut next_x = side(x, right, from[0]);
    let mut next_y = side(y, above, from[1]);
    if walls([x, y]) {
        return false;
    }
    while x != end_x || y != end_y {
        // Which side of a cell the line reaches first.
        let order = match (x == end_x, y == end_y) {
            (true, _) => Ordering::Greater,
            (_, true) => Ordering::Less,
            _ => (next_x * up).cmp(&(next_y * across)),
        };
        if order.is_eq() && (walls([x + right, y]) || walls([x, y + above])) {
            return false;
        }
        if order.is_le() {
            (x, next_x) = (x + right, next_x + i128::from(PARTS));
        }
        if order.is_ge() {
            (y, next_y) = (y + above, next_y + i128::from(PARTS));
        }
        if walls([x, y]) {
            return false;
        }
    }
    true
}

/// Goes from hexagon to hexagon along a line, a little beside it on either hand, so that a
/// line along the side of two hexagons looks at both.
fn across_hexagons(walls: &impl Fn(Node) -> bool, from: [i64; 2], to: [i64; 2]) -> bool {
    [1, -1].into_iter().all(|side| {
        let beside = |at: [i64; 2]| [at[0] + side, at[1] - side];
        along_hexagons(walls, beside(from), beside(to))
    })
}

/// Which step leads over each side of a hexagon, with what grows toward it: the first and the
/// second of the three directions of hexagons that are named here, one less the other.
const OVER: [(Node, usize, usize); 6] = [
    ([1, -1], 0, 1),
    ([0, 1], 1, 2),
    ([-1, 0], 2, 0),
    ([-1, 1], 1, 0),
    ([0, -1], 2, 1),
    ([1, 0], 0, 2),
];

/// The hexagon that a place is in.
fn hexagon_of([x, y]: [i64; 2]) -> Node {
    let three = [x, y, -x - y];
    let near = three.map(|part| (part + PARTS / 2).div_euclid(PARTS));
    let off = [0, 1, 2].map(|axis| (near[axis] * PARTS - three[axis]).abs());
    // They add up to nothing, so the one that was rounded the most follows from the others.
    let [x, y] = if off[0] > off[1] && off[0] > off[2] {
        [-near[1] - near[2], near[1]]
    } else if off[1] > off[2] {
        [near[0], -near[0] - near[2]]
    } else {
        [near[0], near[1]]
    };
    [x as i32, y as i32]
}

fn along_hexagons(walls: &impl Fn(Node) -> bool, from: [i64; 2], to: [i64; 2]) -> bool {
    let way = [0, 1].map(|axis| to[axis] - from[axis]);
    // The third direction makes the three add up to nothing.
    let way = [way[0], way[1], -way[0] - way[1]];
    let mut cell = hexagon_of(from);
    if walls(cell) {
        return false;
    }
    // More steps than any line takes, so that a mistake does not go on for ever.
    let most = 4 + (way[0].abs() + way[1].abs() + way[2].abs()) / PARTS;
    for _ in 0..most {
        let inside = [0, 1].map(|axis| from[axis] - i64::from(cell[axis]) * PARTS);
        let inside = [inside[0], inside[1], -inside[0] - inside[1]];
        // The sides that the line reaches first, as parts of its length.
        let mut first: Option<(i64, i64)> = None;
        let mut next = None;
        for (step, one, other) in OVER {
            let grows = way[one] - way[other];
            if grows <= 0 {
                continue;
            }
            let left = PARTS - (inside[one] - inside[other]);
            let there = [cell[0] + step[0], cell[1] + step[1]];
            let order = first.map(|(left_first, grows_first)| {
                (i128::from(left) * i128::from(grows_first))
                    .cmp(&(i128::from(left_first) * i128::from(grows)))
            });
            match order {
                None | Some(Ordering::Less) => {
                    first = Some((left, grows));
                    next = Some(there);
                }
                // Exactly through a corner.
                Some(Ordering::Equal) if walls(there) => return false,
                Some(_) => {}
            }
        }
        // The line ends before it gets to another side.
        if first.is_none_or(|(left, grows)| left >= grows) {
            return true;
        }
        match next {
            Some(there) if !walls(there) => cell = there,
            _ => return false,
        }
    }
    false
}
