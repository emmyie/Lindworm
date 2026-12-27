//! The gates of a chunk: where one can go from it into the chunks beside it, and how far it is
//! from each gate to each other one.

#![expect(clippy::disallowed_types, reason = "turns places in a list into usize")]

use alloc::vec::Vec;

use super::lattice::{DIAGONAL, HEXAGON, Node, SQUARE, STRAIGHT};
use super::walls::{Bits, Key, SIDE, Walls, key_of, start_of};

const WIDE: usize = SIDE as usize;
/// How many points a chunk has.
pub const POINTS: usize = WIDE * WIDE;
/// No way leads there.
pub const NOWHERE: u32 = u32::MAX;

/// Where the chunks beside one with squares are, counterclockwise from the right.
const SQUARE_SIDES: [Key; 4] = [[0, 1], [1, 0], [0, -1], [-1, 0]];
/// The same with hexagons.
const HEXAGON_SIDES: [Key; 6] = [[0, 1], [1, 0], [1, -1], [0, -1], [-1, 0], [-1, 1]];

/// From a gate to the one on the other side of its border.
pub const ACROSS: u32 = STRAIGHT;

/// A point on the border of a chunk from which one can go into the chunk beside it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Gate {
    /// Its row and column in the chunk, as the bit `y * 32 + x`.
    pub at: u16,
    /// Toward which chunk it leads, one of [`sides`].
    pub side: u8,
}

#[derive(PartialEq, Debug)]
pub struct Chunk {
    /// Those of each side after each other, from one end of the border to the other.
    pub gates: Vec<Gate>,
    /// Where the gates of each side begin, and where the last ones end.
    starts: [u16; 7],
    /// From each gate to each gate, row by row. `u16::MAX` if no way inside leads there.
    between: Vec<u16>,
}

pub fn sides(is_hexagon: bool) -> &'static [Key] {
    if is_hexagon { &HEXAGON_SIDES } else { &SQUARE_SIDES }
}

/// The side of the other chunk that leads back.
fn opposite(side: u8, is_hexagon: bool) -> u8 {
    let count = sides(is_hexagon).len() as u8;
    (side + count / 2) % count
}

/// The point of a gate of a chunk.
pub fn point(key: Key, gate: Gate) -> Node {
    let [left, bottom] = start_of(key);
    let at = i32::from(gate.at);
    [left.saturating_add(at % SIDE), bottom.saturating_add(at / SIDE)]
}

/// The bit of a point in its chunk, as [`Gate::at`].
pub fn place_of(node: Node) -> u16 {
    (node[1].rem_euclid(SIDE) * SIDE + node[0].rem_euclid(SIDE)) as u16
}

impl Chunk {
    pub fn new(walls: &Walls, key: Key, is_hexagon: bool) -> Chunk {
        let mut gates = Vec::new();
        let mut starts = [0; 7];
        for (side, offset) in (0..).zip(sides(is_hexagon)) {
            starts[usize::from(side)] = gates.len() as u16;
            let found = gates_toward(walls, key, *offset, is_hexagon);
            gates.extend(found.into_iter().map(|at| Gate { at, side }));
        }
        for start in starts.iter_mut().skip(sides(is_hexagon).len()) {
            *start = gates.len() as u16;
        }
        let bits = walls.get(key).copied().unwrap_or([0; 32]);
        let mut chunk = Chunk { gates, starts, between: Vec::new() };
        chunk.between = chunk.distances(&bits, is_hexagon);
        chunk
    }

    /// From a gate to another one, without leaving the chunk.
    pub fn between(&self, from: u16, to: u16) -> Option<u32> {
        let place = usize::from(from) * self.gates.len() + usize::from(to);
        let far = *self.between.get(place)?;
        (far != u16::MAX).then_some(far.into())
    }

    /// The chunk and the gate on the other side of a gate. `key` is that of this chunk.
    /// The other chunk has the gates of its side of the border in the same order.
    pub fn across(&self, key: Key, gate: u16, is_hexagon: bool) -> (Key, u8, u16) {
        let side = self.gates.get(usize::from(gate)).map_or(0, |gate| gate.side);
        let [row, column] = sides(is_hexagon)[usize::from(side)];
        let other = [key[0].saturating_add(row), key[1].saturating_add(column)];
        (other, opposite(side, is_hexagon), gate - self.starts[usize::from(side)])
    }

    /// The gate with this number among those of a side.
    pub fn gate_of(&self, side: u8, number: u16) -> Option<u16> {
        let start = self.starts.get(usize::from(side))?;
        let end = self.starts.get(usize::from(side) + 1)?;
        (start + number < *end).then_some(start + number)
    }

    fn distances(&self, bits: &Bits, is_hexagon: bool) -> Vec<u16> {
        let count = self.gates.len();
        let mut all = Vec::with_capacity(count * count);
        if *bits == [0; 32] {
            // Nothing is in the way, so the way is as long as it looks.
            let lattice = |at: u16| [i32::from(at) % SIDE, i32::from(at) / SIDE];
            for from in &self.gates {
                let each = self
                    .gates
                    .iter()
                    .map(|to| straight(lattice(from.at), lattice(to.at), is_hexagon));
                all.extend(each);
            }
            return all;
        }
        let mut far = [NOWHERE; POINTS];
        for from in &self.gates {
            flood(bits, is_hexagon, &mut [(0, from.at)], &mut far);
            let each =
                self.gates.iter().map(|to| far[usize::from(to.at)].try_into().unwrap_or(u16::MAX));
            all.extend(each);
        }
        all
    }
}

/// How far it is in an empty chunk.
fn straight(from: Node, to: Node, is_hexagon: bool) -> u16 {
    let [x, y] = [to[0] - from[0], to[1] - from[1]];
    let far = if is_hexagon {
        STRAIGHT as i32 * x.abs().max(y.abs()).max((x + y).abs())
    } else {
        STRAIGHT as i32 * x.abs().max(y.abs()) + (DIAGONAL - STRAIGHT) as i32 * x.abs().min(y.abs())
    };
    far as u16
}

/// Where the gates of one side of a chunk are. Every opening of the border has one in its
/// middle, and a wide one two.
fn gates_toward(walls: &Walls, key: Key, [row, column]: Key, is_hexagon: bool) -> Vec<u16> {
    let other = [key[0].saturating_add(row), key[1].saturating_add(column)];
    let steps = if is_hexagon { &HEXAGON[..] } else { &SQUARE[..4] };
    // Each pair of points on the two sides of the border, with the one in the chunk with the
    // lower key first. So both chunks list them in the same order.
    let is_low = key < other;
    let mut pairs: Vec<[[i32; 2]; 2]> = Vec::new();
    let [left, bottom] = start_of(key);
    for place in border() {
        let own = [left.saturating_add(place[0]), bottom.saturating_add(place[1])];
        if walls.is_wall(own) {
            continue;
        }
        for (step, _) in steps {
            let there = [own[0].saturating_add(step[0]), own[1].saturating_add(step[1])];
            if key_of(there) == other && !walls.is_wall(there) {
                let flipped = |[x, y]: Node| [y, x];
                let [low, high] = if is_low { [own, there] } else { [there, own] };
                pairs.push([flipped(low), flipped(high)]);
            }
        }
    }
    pairs.sort();
    let beside = |one: [i32; 2], next: [i32; 2]| {
        let [y, x] = [next[0] - one[0], next[1] - one[1]];
        if is_hexagon {
            x.abs().max(y.abs()).max((x + y).abs()) <= 1
        } else {
            x.abs() + y.abs() <= 1
        }
    };
    let openings = pairs.chunk_by(|one, next| beside(one[0], next[0]) && beside(one[1], next[1]));
    let mut gates = Vec::new();
    for opening in openings {
        let count = opening.len();
        let picked = if count > 12 { [count / 4, count * 3 / 4] } else { [count / 2, count / 2] };
        let picked = if picked[0] == picked[1] { &picked[..1] } else { &picked[..] };
        for place in picked {
            let pair = opening[*place];
            let [y, x] = if is_low { pair[0] } else { pair[1] };
            gates.push(place_of([x, y]));
        }
    }
    gates
}

/// The points on the border of a chunk, seen from its lower left.
fn border() -> impl Iterator<Item = [i32; 2]> {
    let rows = (0..SIDE).map(|x| [x, 0]).chain((0..SIDE).map(|x| [x, SIDE - 1]));
    let columns = (1..SIDE - 1).map(|y| [0, y]).chain((1..SIDE - 1).map(|y| [SIDE - 1, y]));
    rows.chain(columns)
}

/// How far each point of a chunk is from the nearest seed, without leaving the chunk. A seed
/// is a point and how far it is there already.
pub fn flood(bits: &Bits, is_hexagon: bool, seeds: &mut [(u32, u16)], far: &mut [u32; POINTS]) {
    far.fill(NOWHERE);
    seeds.sort();
    let steps: &[(Node, u32)] = if is_hexagon { &HEXAGON } else { &SQUARE };
    let free = |x: i32, y: i32| {
        (0..SIDE).contains(&x) && (0..SIDE).contains(&y) && bits[y as usize] >> x & 1 == 0
    };
    // Those that are this far, in one of 16 lists by their distance. No step is that long.
    let mut queue: [Vec<u16>; 16] = Default::default();
    let (mut next, mut waiting) = (0, 0_u32);
    let mut now = seeds.first().map_or(0, |seed| seed.0);
    while waiting > 0 || next < seeds.len() {
        if waiting == 0 {
            now = now.max(seeds[next].0);
        }
        while let Some(&(start, at)) = seeds.get(next).filter(|seed| seed.0 <= now) {
            next += 1;
            if start < far[usize::from(at)] {
                far[usize::from(at)] = start;
                queue[(start % 16) as usize].push(at);
                waiting += 1;
            }
        }
        let list = (now % 16) as usize;
        while let Some(at) = queue[list].pop() {
            waiting -= 1;
            if far[usize::from(at)] != now {
                continue;
            }
            let (x, y) = (i32::from(at) % SIDE, i32::from(at) / SIDE);
            for ([right, up], cost) in steps {
                let (there_x, there_y) = (x + right, y + up);
                let cuts = *cost == DIAGONAL && !(free(x + right, y) && free(x, y + up));
                if cuts || !free(there_x, there_y) {
                    continue;
                }
                let to = (there_y * SIDE + there_x) as u16;
                if now + cost < far[usize::from(to)] {
                    far[usize::from(to)] = now + cost;
                    queue[((now + cost) % 16) as usize].push(to);
                    waiting += 1;
                }
            }
        }
        now += 1;
    }
}
