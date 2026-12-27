//! The graph that ways of one kind of walker are searched in: the chunks with their gates, and
//! above them blocks of 4 x 4, 16 x 16 and more chunks, which have only some of those gates.
//!
//! Only what is near a wall is stored. All other chunks and blocks are the same, so one of
//! each size stands for them.

#![expect(clippy::disallowed_types, reason = "turns places in a list into usize")]

use alloc::collections::{BTreeMap, BTreeSet, BinaryHeap};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cmp::Reverse;

use lindworm_crew::each_block;

use super::chunk::{ACROSS, Chunk, NOWHERE, edge, sides};
use super::walls::{Key, Walls};

/// A gate: the chunk that it is in, and its number there.
pub type Gid = (Key, u16);

/// What the gates on a border of a block are sorted into: the block on the other side, the two
/// blocks below that touch, and the connected parts on both sides.
type Kind = (Key, [Key; 2], [u16; 2]);

/// How many blocks of the level below are next to each other in a block.
const WIDE: i32 = 4;
/// So many chunks or blocks are built by one thread at a time.
const AT_ONCE: u32 = 8;

#[derive(Clone)]
pub struct Graph {
    /// Those of this size of walker.
    pub walls: Arc<Walls>,
    pub is_hexagon: bool,
    chunks: BTreeMap<Key, Arc<Chunk>>,
    open: Arc<Chunk>,
    levels: Vec<Level>,
    /// The lowest and highest row and column of the chunks that are not open.
    pub area: Option<[Key; 2]>,
}

#[derive(Clone)]
struct Level {
    blocks: BTreeMap<Key, Arc<Block>>,
    /// Stands for all blocks without a wall in them or beside them.
    open: Arc<Block>,
    /// How many chunks with walls each block has.
    walled: BTreeMap<Key, u32>,
}

/// A block of chunks. Its gates are given as seen from its first chunk.
#[derive(Default, PartialEq)]
pub struct Block {
    /// Sorted.
    gates: Vec<Gid>,
    /// From each gate to each gate, row by row.
    between: Vec<u32>,
    /// Which connected part of the block each gate of the level below is in that leads out.
    joined: BTreeMap<Gid, u16>,
}

impl Default for Graph {
    fn default() -> Graph {
        Graph::new(false)
    }
}

/// How many chunks wide a block of a level is. Level 0 is a chunk.
pub fn span(level: u32) -> i32 {
    WIDE.pow(level)
}

/// The block of a level that a chunk is in.
pub fn block_of(level: u32, key: Key) -> Key {
    key.map(|at| at.div_euclid(span(level)))
}

fn added(one: Key, other: Key) -> Key {
    [one[0].saturating_add(other[0]), one[1].saturating_add(other[1])]
}

impl Graph {
    pub fn new(is_hexagon: bool) -> Graph {
        let walls = Arc::new(Walls::default());
        let open = Arc::new(Chunk::new(&walls, [0, 0], is_hexagon));
        Graph { walls, is_hexagon, chunks: BTreeMap::new(), open, levels: Vec::new(), area: None }
    }

    pub fn chunk(&self, key: Key) -> &Chunk {
        self.chunks.get(&key).map_or(&self.open, |chunk| chunk)
    }

    fn block(&self, level: u32, key: Key) -> &Block {
        let level = &self.levels[level as usize - 1];
        level.blocks.get(&key).map_or(&level.open, |block| block)
    }

    /// How many levels of blocks there are above the chunks.
    pub fn height(&self) -> u32 {
        self.levels.len() as u32
    }

    /// The gate on the other side of a gate.
    pub fn partner(&self, (key, gate): Gid) -> Option<Gid> {
        let (other, side, number) = self.chunk(key).across(key, gate, self.is_hexagon);
        Some((other, self.chunk(other).gate_of(side, number)?))
    }

    /// The gates that one can go to from a gate without leaving the block of a level that
    /// both are in. Returns false if it is no gate of that block.
    pub fn within(&self, level: u32, (key, gate): Gid, mut go: impl FnMut(Gid, u32)) -> bool {
        if level == 0 {
            let chunk = self.chunk(key);
            for to in 0..chunk.gates.len() as u16 {
                if let Some(far) = chunk.between(gate, to).filter(|_| to != gate) {
                    go((key, to), far);
                }
            }
            return true;
        }
        let at = block_of(level, key);
        let block = self.block(level, at);
        let first = at.map(|at| at.saturating_mul(span(level)));
        let own = ([key[0] - first[0], key[1] - first[1]], gate);
        let Ok(place) = block.gates.binary_search(&own) else { return false };
        let count = block.gates.len();
        for (to, (offset, gate)) in block.gates.iter().enumerate() {
            let far = block.between[place * count + to];
            if far != NOWHERE && to != place {
                go((added(first, *offset), *gate), far);
            }
        }
        true
    }

    /// The gates of a block of a level, or of a chunk.
    fn gates_in(&self, level: u32, key: Key) -> Vec<Gid> {
        if level == 0 {
            return (0..self.chunk(key).gates.len() as u16).map(|gate| (key, gate)).collect();
        }
        let first = key.map(|at| at.saturating_mul(span(level)));
        let gates = self.block(level, key).gates.iter();
        gates.map(|(offset, gate)| (added(first, *offset), *gate)).collect()
    }

    /// How far gates are from one of them, without leaving a block of `level`. Goes over the
    /// gates of the level below.
    fn inside(&self, level: u32, block: Key, from: Gid) -> BTreeMap<Gid, u32> {
        let mut known = BTreeMap::from([(from, 0_u32)]);
        let mut open = BinaryHeap::from([Reverse((0_u32, from))]);
        while let Some(Reverse((far, at))) = open.pop() {
            if known.get(&at).is_some_and(|best| *best < far) {
                continue;
            }
            self.steps_from(level, block, at, |to, more| {
                let far = far.saturating_add(more);
                if known.get(&to).is_none_or(|best| far < *best) {
                    known.insert(to, far);
                    open.push(Reverse((far, to)));
                }
            });
        }
        known
    }

    /// The gates of the level below that the shortest way from one gate of a block to another
    /// goes over. It looks toward the goal first, and so sees only a part of the block. `left`
    /// says how far it is at least from a gate to the goal.
    pub fn through(
        &self,
        level: u32,
        block: Key,
        [from, to]: [Gid; 2],
        left: impl Fn(Gid) -> u32,
    ) -> (Vec<Gid>, u32) {
        let mut known = BTreeMap::from([(from, (0_u32, from))]);
        let mut open = BinaryHeap::from([Reverse((left(from), 0_u32, from))]);
        while let Some(Reverse((_, far, at))) = open.pop() {
            if at == to {
                break;
            }
            if known.get(&at).is_some_and(|(best, _)| *best < far) {
                continue;
            }
            self.steps_from(level, block, at, |next, more| {
                let far = far.saturating_add(more);
                if known.get(&next).is_none_or(|(best, _)| far < *best) {
                    known.insert(next, (far, at));
                    open.push(Reverse((far.saturating_add(left(next)), far, next)));
                }
            });
        }
        let seen = known.len() as u32;
        let mut way = Vec::new();
        let mut at = to;
        while at != from {
            let Some((_, before)) = known.get(&at) else { return (Vec::new(), seen) };
            way.push(at);
            at = *before;
        }
        way.reverse();
        (way, seen)
    }

    /// The gates of the level below that one can go to from a gate without leaving a block.
    fn steps_from(&self, level: u32, block: Key, at: Gid, mut go: impl FnMut(Gid, u32)) {
        self.within(level - 1, at, &mut go);
        if let Some(to) = self.partner(at).filter(|to| block_of(level, to.0) == block) {
            go(to, ACROSS);
        }
    }

    /// The gates of the level below that lead out of a block.
    fn border(&self, level: u32, block: Key) -> Vec<(Gid, Gid)> {
        let first = block.map(|at| at.saturating_mul(WIDE));
        let mut found = Vec::new();
        for row in 0..WIDE {
            for column in 0..WIDE {
                let child = added(first, [row, column]);
                let is_outer = |at: i32| at == 0 || at == WIDE - 1;
                if !is_outer(row) && !is_outer(column) {
                    continue;
                }
                for gate in self.gates_in(level - 1, child) {
                    let out = self.partner(gate).filter(|to| block_of(level, to.0) != block);
                    found.extend(out.map(|to| (gate, to)));
                }
            }
        }
        found
    }

    /// Which connected part of a block each gate of the level below is in that leads out.
    fn joined(&self, level: u32, block: Key) -> BTreeMap<Gid, u16> {
        let first = block.map(|at| at.saturating_mul(span(level)));
        let offset = |(key, gate): Gid| ([key[0] - first[0], key[1] - first[1]], gate);
        let border = self.border(level, block);
        let mut joined: BTreeMap<Gid, u16> = BTreeMap::new();
        let mut parts = 0;
        for (gate, _) in &border {
            if joined.contains_key(&offset(*gate)) {
                continue;
            }
            let reached = self.inside(level, block, *gate);
            for (other, _) in &border {
                if reached.contains_key(other) {
                    joined.insert(offset(*other), parts);
                }
            }
            parts += 1;
        }
        joined
    }

    /// The part of its own block that a gate of the level below is in.
    fn part_of(&self, level: u32, joined: &BTreeMap<Key, BTreeMap<Gid, u16>>, gate: Gid) -> u16 {
        let block = block_of(level, gate.0);
        let first = block.map(|at| at.saturating_mul(span(level)));
        let own = ([gate.0[0] - first[0], gate.0[1] - first[1]], gate.1);
        let known = joined.get(&block).unwrap_or_else(|| &self.block(level, block).joined);
        known.get(&own).copied().unwrap_or(0)
    }

    /// The gates of a block, and how far it is between them. Both blocks that have a border
    /// in common choose the same gates on it: one for each pair of blocks below that touch,
    /// and of connected parts.
    fn build(&self, level: u32, block: Key, joined: &BTreeMap<Key, BTreeMap<Gid, u16>>) -> Block {
        let mut pairs: Vec<(Kind, [Gid; 2], Gid)> = Vec::new();
        for (gate, to) in self.border(level, block) {
            let parts = [self.part_of(level, joined, gate), self.part_of(level, joined, to)];
            // Everything in the order of the two gates, so that both sides agree.
            let is_first = gate < to;
            let order = if is_first { [gate, to] } else { [to, gate] };
            let parts = if is_first { parts } else { [parts[1], parts[0]] };
            let below = order.map(|gate| block_of(level - 1, gate.0));
            pairs.push(((block_of(level, to.0), below, parts), order, gate));
        }
        pairs.sort();
        let first = block.map(|at| at.saturating_mul(span(level)));
        let mut gates: Vec<Gid> = pairs
            .chunk_by(|one, next| one.0 == next.0)
            .map(|same| same[same.len() / 2].2)
            .collect();
        gates.sort();
        let mut between = Vec::with_capacity(gates.len() * gates.len());
        for from in &gates {
            let reached = self.inside(level, block, *from);
            between.extend(gates.iter().map(|to| reached.get(to).copied().unwrap_or(NOWHERE)));
        }
        let gates = gates.iter().map(|(key, gate)| ([key[0] - first[0], key[1] - first[1]], *gate));
        let own = joined.get(&block).cloned().unwrap_or_default();
        Block { gates: gates.collect(), between, joined: own }
    }

    /// Takes over walls. `changed` are the chunks whose walls are others than before.
    pub fn update(&mut self, walls: Arc<Walls>, changed: &BTreeSet<Key>) {
        let old = core::mem::replace(&mut self.walls, walls);
        // The gates of a chunk also depend on those beside it, but only on what is at the
        // border and how that is connected.
        let mut stale = changed.clone();
        for key in changed {
            let hex = self.is_hexagon;
            if edge(&old, *key, hex) != edge(&self.walls, *key, hex) {
                stale.extend(sides(hex).iter().map(|side| added(*key, *side)));
            }
        }
        let mut new = self.build_chunks(stale);
        self.count(&old, changed);
        self.find_area();
        let height = self.wanted_height();
        self.levels.truncate(height as usize);
        for level in 1..=self.height() {
            new = self.build_level(level, &new);
        }
        while self.height() < height {
            self.add_level();
        }
    }

    /// Builds these chunks again and says which of them are other ones now.
    fn build_chunks(&mut self, stale: BTreeSet<Key>) -> BTreeSet<Key> {
        let walls = self.walls.clone();
        let is_hexagon = self.is_hexagon;
        let is_near_wall = |key: &Key| {
            walls.get(*key).is_some()
                || sides(is_hexagon).iter().any(|side| walls.get(added(*key, *side)).is_some())
        };
        let (near, open): (Vec<Key>, Vec<Key>) = stale.into_iter().partition(is_near_wall);
        let mut changed = BTreeSet::new();
        for key in open {
            if self.chunks.remove(&key).is_some() {
                changed.insert(key);
            }
        }
        let count = near.len() as u32;
        let ((_, near), built) =
            each_block((walls, near), count, AT_ONCE, move |(walls, near), some| {
                some.map(|at| Chunk::new(walls, near[at as usize], is_hexagon)).collect::<Vec<_>>()
            });
        for (key, chunk) in near.into_iter().zip(built.into_iter().flatten()) {
            if self.chunks.get(&key).is_none_or(|old| **old != chunk) {
                self.chunks.insert(key, Arc::new(chunk));
                changed.insert(key);
            }
        }
        changed
    }

    /// Keeps the counts of walled chunks in all blocks.
    fn count(&mut self, old: &Walls, changed: &BTreeSet<Key>) {
        for key in changed {
            let (was, is) = (old.get(*key).is_some(), self.walls.get(*key).is_some());
            if was == is {
                continue;
            }
            for (level, number) in self.levels.iter_mut().zip(1..) {
                let block = block_of(number, *key);
                let count = level.walled.entry(block).or_default();
                *count = if is { *count + 1 } else { count.saturating_sub(1) };
                if *count == 0 {
                    level.walled.remove(&block);
                }
            }
        }
    }

    fn find_area(&mut self) {
        let mut area: Option<[Key; 2]> = None;
        for key in self.walls.keys() {
            let [low, high] = area.unwrap_or([key, key]);
            area = Some([
                [low[0].min(key[0]), low[1].min(key[1])],
                [high[0].max(key[0]), high[1].max(key[1])],
            ]);
        }
        self.area = area.map(|[low, high]| [added(low, [-1, -1]), added(high, [1, 1])]);
    }

    /// Enough levels that a few blocks of the highest one cover the whole area.
    fn wanted_height(&self) -> u32 {
        let Some([low, high]) = self.area else { return 0 };
        let wide = i64::from(high[0]) - i64::from(low[0]);
        let wide = wide.max(i64::from(high[1]) - i64::from(low[1])) + 1;
        // Blocks of more than a million chunks would not fit into the numbers.
        (1..=10).take_while(|level| i64::from(span(*level)) * 2 <= wide).count() as u32
    }

    fn is_near_wall(&self, level: u32, block: Key) -> bool {
        let walled = &self.levels[level as usize - 1].walled;
        walled.contains_key(&block)
            || sides(self.is_hexagon).iter().any(|side| walled.contains_key(&added(block, *side)))
    }

    /// Builds the blocks of a level around these of the level below again, and says which of
    /// them are other ones now.
    fn build_level(&mut self, level: u32, below: &BTreeSet<Key>) -> BTreeSet<Key> {
        let mut stale = BTreeSet::new();
        for key in below {
            let block = key.map(|at| at.div_euclid(WIDE));
            stale.insert(block);
            stale.extend(sides(self.is_hexagon).iter().map(|side| added(block, *side)));
        }
        let (near, open): (Vec<Key>, Vec<Key>) =
            stale.into_iter().partition(|block| self.is_near_wall(level, *block));
        let mut changed = BTreeSet::new();
        for block in open {
            if self.levels[level as usize - 1].blocks.remove(&block).is_some() {
                changed.insert(block);
            }
        }
        let count = near.len() as u32;
        let graph = core::mem::take(self);
        let ((graph, near), parts) =
            each_block((graph, near), count, 1, move |(graph, near), some| {
                some.map(|at| graph.joined(level, near[at as usize])).collect::<Vec<_>>()
            });
        let joined: BTreeMap<Key, BTreeMap<Gid, u16>> =
            near.iter().copied().zip(parts.into_iter().flatten()).collect();
        let ((graph, near, _), built) =
            each_block((graph, near, joined), count, 1, move |(graph, near, joined), some| {
                some.map(|at| graph.build(level, near[at as usize], joined)).collect::<Vec<_>>()
            });
        *self = graph;
        for (key, block) in near.into_iter().zip(built.into_iter().flatten()) {
            let blocks = &mut self.levels[level as usize - 1].blocks;
            if blocks.get(&key).is_none_or(|old| **old != block) {
                blocks.insert(key, Arc::new(block));
                changed.insert(key);
            }
        }
        changed
    }

    /// Puts one more level on top.
    fn add_level(&mut self) {
        let level = self.height() + 1;
        let open = self.open_block(level);
        let mut walled = BTreeMap::new();
        for key in self.walls.keys() {
            *walled.entry(block_of(level, key)).or_default() += 1;
        }
        let below: BTreeSet<Key> = walled.keys().map(|block| block.map(|at| at * WIDE)).collect();
        self.levels.push(Level { blocks: BTreeMap::new(), open: Arc::new(open), walled });
        self.build_level(level, &below);
    }

    /// A block of a level without any wall in it or around it.
    fn open_block(&self, level: u32) -> Block {
        let mut empty = Graph::new(self.is_hexagon);
        for below in 1..level {
            let open = self.levels[below as usize - 1].open.clone();
            empty.levels.push(Level { blocks: BTreeMap::new(), open, walled: BTreeMap::new() });
        }
        let pending =
            Level { blocks: BTreeMap::new(), open: Arc::default(), walled: BTreeMap::new() };
        empty.levels.push(pending);
        let joined = empty.joined(level, [0, 0]);
        let around = sides(self.is_hexagon).iter().copied();
        let all = around.chain([[0, 0]]).map(|block| (block, joined.clone())).collect();
        empty.build(level, [0, 0], &all)
    }
}
