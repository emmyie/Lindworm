//! Which points of ways are walls. They are kept in chunks of 32 x 32, and only those with a
//! wall in them.

#![expect(clippy::disallowed_types, reason = "turns places in a chunk into usize")]

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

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

    pub fn keys(&self) -> impl Iterator<Item = Key> {
        self.chunks.keys().copied()
    }

    pub fn is_wall(&self, node: Node) -> bool {
        let [x, y] = in_chunk(node);
        self.get(key_of(node)).is_some_and(|bits| bits[y as usize] >> x & 1 == 1)
    }

    /// The walls of 32 points from this one to the right, the lowest bit first.
    fn row(&self, [x, y]: Node) -> u32 {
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

/// Whether a walker can go straight from one point to another: no cell that the line between
/// their middles goes through is a wall. Where it goes exactly through a corner, both cells
/// beside it have to be free as well.
pub fn is_clear(walls: &impl Fn(Node) -> bool, from: Node, to: Node, is_hexagon: bool) -> bool {
    if walls(from) || walls(to) {
        return false;
    }
    if is_hexagon { across_hexagons(walls, from, to) } else { across_squares(walls, from, to) }
}

fn across_squares(walls: &impl Fn(Node) -> bool, from: Node, to: Node) -> bool {
    let [across, up] = [0, 1].map(|axis| (i64::from(to[axis]) - i64::from(from[axis])).abs());
    let [right, above] = [0, 1].map(|axis| (to[axis] - from[axis]).signum());
    let [mut x, mut y] = from;
    let (mut crossed, mut risen) = (0, 0);
    while crossed < across || risen < up {
        // Which side of a cell the line reaches first.
        let order = ((1 + 2 * crossed) * up).cmp(&((1 + 2 * risen) * across));
        if order.is_eq() && (walls([x + right, y]) || walls([x, y + above])) {
            return false;
        }
        if order.is_le() {
            (x, crossed) = (x + right, crossed + 1);
        }
        if order.is_ge() {
            (y, risen) = (y + above, risen + 1);
        }
        if walls([x, y]) {
            return false;
        }
    }
    true
}

/// Goes from hexagon to hexagon along the line, a little beside it on either hand, so that a
/// line along the side of two hexagons looks at both.
fn across_hexagons(walls: &impl Fn(Node) -> bool, from: Node, to: Node) -> bool {
    [1, -1].into_iter().all(|side| along_hexagons(walls, from, to, side))
}

/// Numbers are in so many parts of a step of the grid.
const PARTS: i64 = 1024;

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

fn along_hexagons(walls: &impl Fn(Node) -> bool, from: Node, to: Node, side: i64) -> bool {
    let start = [i64::from(from[0]) * PARTS + side, i64::from(from[1]) * PARTS - side];
    let way = [0, 1].map(|axis| (i64::from(to[axis]) - i64::from(from[axis])) * PARTS);
    // The third direction makes the three add up to nothing.
    let way = [way[0], way[1], -way[0] - way[1]];
    let mut cell = from;
    // More steps than any line takes, so that a mistake does not go on for ever.
    let most = 4 + (way[0].abs() + way[1].abs() + way[2].abs()) / PARTS;
    for _ in 0..most {
        if cell == to {
            return true;
        }
        let inside = [0, 1].map(|axis| start[axis] - i64::from(cell[axis]) * PARTS);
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
            let order = first
                .map(|(left_first, grows_first)| (left * grows_first).cmp(&(left_first * grows)));
            match order {
                None | Some(core::cmp::Ordering::Less) => {
                    first = Some((left, grows));
                    next = Some(there);
                }
                // Exactly through a corner.
                Some(core::cmp::Ordering::Equal) if walls(there) => return false,
                Some(_) => {}
            }
        }
        match next {
            Some(there) if !walls(there) => cell = there,
            _ => return false,
        }
    }
    false
}
