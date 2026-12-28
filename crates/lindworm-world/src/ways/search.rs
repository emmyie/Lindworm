//! Finds ways in a [`Graph`]. A search goes over the largest blocks that hold neither end of
//! it, so that how long it takes hardly depends on how far apart the ends are.
//!
//! What it finds only depends on the walls, not on what was looked at before, and so it is the
//! same on every computer.

#![expect(clippy::disallowed_types, reason = "turns places in a list into usize")]

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};
use alloc::vec::Vec;
use core::cmp::Reverse;

use lindworm_sim::Fx;

use super::chunk::{ACROSS, Gate, NOWHERE, POINTS, flood, place_of, point};
use super::graph::{Gid, Graph, block_of};
use super::lattice::{DIAGONAL, Lattice, Node};
use super::walls::{Bits, Key, PARTS, SIDE, Walls, is_clear, key_of, start_of};

/// A goal in a wall is replaced by the nearest point that is free, up to this many cells away.
const NEAR_GOAL: i32 = 24;
/// How many chunks apart two points can be for a search over their cells.
const NEAR_CHUNKS: u32 = 4;
/// Where nothing leads to the goal, so many gates are still looked at to get near it.
const NEARER: u32 = 256;

/// How a way ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum End {
    /// At the goal.
    #[default]
    Goal,
    /// Beside it, because a wall is there.
    NearGoal,
    /// As near as it gets, because nothing leads there.
    NoWay,
}

/// Points to walk to, one after the other. Each of them is at most one chunk from the one before.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Found {
    pub points: Vec<Node>,
    pub end: End,
}

/// What a search needs: the graph, and the grid to say which way is shorter.
#[derive(Clone, Copy)]
pub struct Search<'a> {
    pub graph: &'a Graph,
    pub lattice: &'a Lattice,
}

/// What many ways to one goal have in common: the rest of the way from a gate, and the points
/// of each stretch of it, so that none is worked out twice.
#[derive(Default)]
struct Tails {
    from: BTreeMap<Gid, Vec<Node>>,
    stretches: BTreeMap<(Gid, Gid), Vec<Node>>,
    /// For those who are shut out, by the first gate that they can get to.
    shut_out: BTreeMap<Gid, Found>,
    /// How many walkers stand in each chunk.
    crowds: BTreeMap<Key, usize>,
    /// From each gate of a crowded chunk, how far it is to each of its points.
    from_gates: BTreeMap<Key, Vec<(Gid, Far)>>,
    /// The same from the goal, in its own chunk.
    from_goal: Option<Box<Far>>,
}

/// How far it is to each point of a chunk, from one of them.
type Far = [u32; POINTS];

/// A search from the gates of a part of a chunk, for [`Search::shared`].
struct Behind {
    gates: Vec<Gid>,
    queue: VecDeque<Gid>,
    seen: BTreeSet<Gid>,
}

enum Back {
    Unknown,
    Meets,
    ClosedOff,
}

/// The blocks of each level that hold an end of a search.
struct Ends(Vec<BTreeSet<Key>>);

impl Ends {
    fn new(graph: &Graph, chunks: impl Iterator<Item = Key>) -> Ends {
        let chunks: Vec<Key> = chunks.collect();
        let levels = 1..=graph.height();
        Ends(levels.map(|level| chunks.iter().map(|key| block_of(level, *key)).collect()).collect())
    }

    /// The highest level whose block around a chunk holds no end.
    fn level(&self, key: Key) -> u32 {
        let free =
            (1..).zip(&self.0).take_while(|(level, ends)| !ends.contains(&block_of(*level, key)));
        free.count() as u32
    }
}

/// The walls of a part of the land, one after the other, to look at them quickly.
struct Window {
    low: Node,
    wide: usize,
    walls: Vec<bool>,
}

impl Window {
    /// From `low` up to before `high`.
    fn new(walls: &Walls, low: Node, high: Node) -> Window {
        let [wide, tall] = [0, 1].map(|axis| (high[axis] - low[axis]) as usize);
        let mut all = Vec::new();
        all.resize(wide * tall, false);
        let mut window = Window { low, wide, walls: all };
        let [bottom, left] = key_of(low);
        let [top, right] = key_of([high[0] - 1, high[1] - 1]);
        for row in bottom..=top {
            for column in left..=right {
                if let Some(bits) = walls.get([row, column]) {
                    window.copy(start_of([row, column]), bits);
                }
            }
        }
        window
    }

    /// Takes over the walls of a chunk.
    fn copy(&mut self, [left, bottom]: Node, bits: &Bits) {
        for (up, row) in (0..).zip(bits) {
            let mut row = *row;
            while row != 0 {
                let right = row.trailing_zeros() as i32;
                if let Some(at) = self.index([left + right, bottom + up]) {
                    self.walls[at] = true;
                }
                row &= row - 1;
            }
        }
    }

    fn index(&self, [x, y]: Node) -> Option<usize> {
        let [x, y] = [x.checked_sub(self.low[0])?, y.checked_sub(self.low[1])?];
        let [x, y] = [usize::try_from(x).ok()?, usize::try_from(y).ok()?];
        (x < self.wide).then_some(y * self.wide + x).filter(|at| *at < self.walls.len())
    }

    fn node(&self, at: usize) -> Node {
        let [x, y] = [at % self.wide, at / self.wide];
        [self.low[0] + x as i32, self.low[1] + y as i32]
    }

    fn is_wall(&self, node: Node) -> bool {
        self.index(node).is_some_and(|at| self.walls[at])
    }
}

impl Search<'_> {
    pub fn is_wall(&self, node: Node) -> bool {
        self.graph.walls.is_wall(node)
    }

    pub fn is_clear(&self, from: Node, to: Node) -> bool {
        clear_between(&|node| self.is_wall(node), self.lattice, from, to)
    }

    /// The nearest point that is free, if one is near at all.
    pub fn free_near(&self, node: Node, most: i32) -> Option<Node> {
        if !self.is_wall(node) {
            return Some(node);
        }
        (1..=most).find_map(|ring| {
            let side =
                (-ring..=ring).flat_map(|at| [[at, -ring], [at, ring], [-ring, at], [ring, at]]);
            let around = side.map(|[x, y]| [node[0].saturating_add(x), node[1].saturating_add(y)]);
            let free = around.filter(|at| !self.is_wall(*at));
            free.min_by_key(|at| (self.lattice.far(node, *at), *at))
        })
    }

    /// Whether something can go straight between two places that are not the middles of cells,
    /// in [`PARTS`] of a step, as [`is_clear`] has it.
    pub fn is_clear_between(&self, from: [i64; 2], to: [i64; 2], aside: [i64; 2]) -> bool {
        is_clear(&|node| self.is_wall(node), from, to, aside, self.graph.is_hexagon)
    }

    /// The way from one point to another. `steps` goes up by how much work it was.
    pub fn way(&self, from: Node, to: Node, steps: &mut u32) -> Found {
        let Some(from) = self.free_near(from, 4) else {
            return Found { points: Vec::new(), end: End::NoWay };
        };
        let Some(goal) = self.free_near(to, NEAR_GOAL) else {
            return Found { points: Vec::new(), end: End::NoWay };
        };
        let end = if goal == to { End::Goal } else { End::NearGoal };
        if self.is_clear(from, goal) {
            return Found { points: Vec::from([goal]), end };
        }
        let [a, b] = [key_of(from), key_of(goal)];
        let is_close = (a[0] - b[0]).abs() <= 1 && (a[1] - b[1]).abs() <= 1;
        if is_close && let Some(points) = self.cells(from, goal, steps) {
            return Found { points, end };
        }
        self.over_gates(from, goal, end, steps)
    }

    /// The gates of the chunk of a point, and how far each of them is from it.
    fn gates_from(&self, from: Node) -> (Vec<(Gid, u32)>, [u32; POINTS]) {
        let key = key_of(from);
        let bits = self.graph.walls.get(key).copied().unwrap_or([0; 32]);
        let mut far = [NOWHERE; POINTS];
        flood(&bits, self.graph.is_hexagon, &mut [(0, place_of(from))], &mut far);
        let gates = self.graph.chunk(key).gates.iter().zip(0..);
        let reached = gates
            .map(|(gate, number)| ((key, number), far[usize::from(gate.at)]))
            .filter(|(_, far)| *far != NOWHERE)
            .collect();
        (reached, far)
    }

    pub fn point_of(&self, (key, gate): Gid) -> Node {
        point(key, self.graph.chunk(key).gates[usize::from(gate)])
    }

    /// Calls `go` for the gates that one can go to from a gate, with how far they are and
    /// over which level.
    fn neighbors(&self, ends: &Ends, at: Gid, mut go: impl FnMut(Gid, u32, u32)) {
        if let Some(to) = self.graph.partner(at) {
            // The border of a block is only crossed where that block has a gate.
            let border = (1..=self.graph.height())
                .take_while(|level| block_of(*level, at.0) != block_of(*level, to.0))
                .count() as u32;
            if border == 0 || self.graph.within(border, at, |_, _| {}) {
                go(to, ACROSS, 0);
            }
        }
        let mut level = ends.level(at.0);
        while !self.graph.within(level, at, |to, far| go(to, far, level)) {
            level -= 1;
        }
    }

    fn over_gates(&self, from: Node, goal: Node, end: End, steps: &mut u32) -> Found {
        let (first, _) = self.gates_from(from);
        let (last, _) = self.gates_from(goal);
        *steps += 128;
        let ends = Ends::new(self.graph, [key_of(from), key_of(goal)].into_iter());
        let to_goal: BTreeMap<Gid, u32> = last.iter().copied().collect();
        // How far each gate is, where from, and over which level.
        let mut known: BTreeMap<Gid, (u32, Option<Gid>, u32)> = BTreeMap::new();
        let mut open = BinaryHeap::new();
        for (gate, far) in first {
            known.insert(gate, (far, None, 0));
            open.push(Reverse((far + self.lattice.far(self.point_of(gate), goal), far, gate)));
        }
        // A second search from the goal notices early that nothing leads there. It only has
        // to know whether it runs out before it meets the first one.
        let mut behind: VecDeque<Gid> = last.iter().map(|(gate, _)| *gate).collect();
        let mut seen: BTreeSet<Gid> = behind.iter().copied().collect();
        let mut is_connected = false;
        let mut left_over = NEARER;
        let mut best: Option<(u32, Gid)> = None;
        let mut nearest = (self.lattice.far(from, goal), None);
        while let Some(Reverse((total, far, at))) = open.pop() {
            if best.is_some_and(|(length, _)| total >= length) {
                break;
            }
            if known.get(&at).is_some_and(|way| way.0 < far) {
                continue;
            }
            *steps += 1;
            if let Some(more) = to_goal.get(&at) {
                let length = far + more;
                if best.is_none_or(|(old, _)| length < old) {
                    best = Some((length, at));
                }
            }
            let left = self.lattice.far(self.point_of(at), goal);
            if left < nearest.0 {
                nearest = (left, Some(at));
            }
            self.neighbors(&ends, at, |to, more, level| {
                let far = far.saturating_add(more);
                if known.get(&to).is_none_or(|way| far < way.0) {
                    known.insert(to, (far, Some(at), level));
                    let total = far.saturating_add(self.lattice.far(self.point_of(to), goal));
                    open.push(Reverse((total, far, to)));
                }
            });
            if !is_connected {
                let Some(gate) = behind.pop_front() else {
                    // Nothing leads there. What is left only gets nearer to it.
                    if best.is_none() {
                        left_over -= 1;
                        if left_over == 0 {
                            break;
                        }
                    }
                    continue;
                };
                *steps += 1;
                self.neighbors(&ends, gate, |to, _, _| {
                    is_connected |= known.contains_key(&to);
                    if seen.insert(to) {
                        behind.push_back(to);
                    }
                });
            }
        }
        match best {
            Some((_, gate)) => {
                let mut points = self.path(&known, gate, steps);
                points.push(goal);
                Found { points, end }
            }
            None => {
                let points = nearest.1.map(|gate| self.path(&known, gate, steps));
                let points = self.nearer(from, goal, points.unwrap_or_default());
                Found { points, end: End::NoWay }
            }
        }
    }

    /// The way to a point that is nearer to the goal than the end of a way is, in the chunk
    /// of the start or of that end.
    fn nearer(&self, from: Node, goal: Node, way: Vec<Node>) -> Vec<Node> {
        let end = way.last().copied().unwrap_or(from);
        let closest = |start: Node| {
            let (_, far) = self.gates_from(start);
            let key = key_of(start);
            let [left, bottom] = start_of(key);
            let points = (0..).zip(&far).filter(|(_, far)| **far != NOWHERE);
            let points = points.map(|(at, _)| [left + at % SIDE, bottom + at / SIDE]);
            points.min_by_key(|point| (self.lattice.far(*point, goal), *point))
        };
        let own = closest(from).map(|point| (self.lattice.far(point, goal), point));
        let other = closest(end).map(|point| (self.lattice.far(point, goal), point));
        match (own, other) {
            (Some(own), Some(other)) if own.0 <= other.0 => Vec::from([own.1]),
            (_, Some(other)) => {
                let mut way = way;
                way.push(other.1);
                way
            }
            (Some(own), None) => Vec::from([own.1]),
            (None, None) => way,
        }
    }

    /// The gates of level 0 from the start to a gate, going by where each was found from.
    fn path(
        &self,
        known: &BTreeMap<Gid, (u32, Option<Gid>, u32)>,
        to: Gid,
        steps: &mut u32,
    ) -> Vec<Node> {
        let mut edges = Vec::new();
        let mut at = to;
        while let Some((_, Some(before), level)) = known.get(&at) {
            edges.push((*before, at, *level));
            at = *before;
        }
        let mut points = Vec::from([self.point_of(at)]);
        for (from, to, level) in edges.into_iter().rev() {
            self.spread(level, from, to, &mut points, steps);
        }
        points
    }

    /// Adds the points of the gates of level 0 from one gate of a block to another.
    fn spread(&self, level: u32, from: Gid, to: Gid, points: &mut Vec<Node>, steps: &mut u32) {
        if level == 0 {
            points.push(self.point_of(to));
            return;
        }
        let block = block_of(level, from.0);
        let goal = self.point_of(to);
        let left = |gate| self.lattice.far(self.point_of(gate), goal);
        let (way, seen) = self.graph.through(level, block, [from, to], left);
        *steps += seen;
        let mut at = from;
        for next in way {
            let is_across = self.graph.partner(at) == Some(next);
            self.spread(if is_across { 0 } else { level - 1 }, at, next, points, steps);
            at = next;
        }
    }

    /// The corners of a way, from the points that a search found: what can be seen from the one
    /// before is left out.
    pub fn corners(&self, from: Node, points: &[Node], steps: &mut u32) -> Vec<Node> {
        let mut corners = Vec::new();
        let [mut at, mut seen] = [from, from];
        for &next in points {
            if !self.is_clear(at, next) {
                if seen != at {
                    corners.push(seen);
                    at = seen;
                }
                if !self.is_clear(at, next) {
                    let local = self.cells(at, next, steps).unwrap_or_default();
                    let inner = local.len().saturating_sub(1);
                    corners.extend(local.into_iter().take(inner));
                    at = corners.last().copied().unwrap_or(at);
                }
            }
            seen = next;
        }
        if !points.is_empty() {
            corners.push(seen);
        }
        corners
    }

    /// The shortest way over the cells of the chunks around two points, if one stays in there.
    /// Only for points that are near: what it looks through grows with the square of how far
    /// apart they are, and a way over the gates reaches any distance.
    pub fn cells(&self, from: Node, to: Node, steps: &mut u32) -> Option<Vec<Node>> {
        let [a, b] = [key_of(from), key_of(to)];
        if a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1])) > NEAR_CHUNKS {
            return None;
        }
        let low = start_of([a[0].min(b[0]), a[1].min(b[1])]);
        let high = start_of([a[0].max(b[0]), a[1].max(b[1])]);
        let low = [low[0] - SIDE / 2, low[1] - SIDE / 2];
        let high = [high[0] + SIDE * 3 / 2, high[1] + SIDE * 3 / 2];
        let window = Window::new(&self.graph.walls, low, high);
        let mut known: Vec<(u32, u32)> = Vec::new();
        known.resize(window.walls.len(), (NOWHERE, 0));
        let start = window.index(from)?;
        known[start] = (0, start as u32);
        let mut open = BinaryHeap::from([Reverse((self.lattice.far(from, to), 0, start))]);
        let mut expanded = 0_u32;
        while let Some(Reverse((_, far, at))) = open.pop() {
            if known[at].0 < far {
                continue;
            }
            expanded += 1;
            let here = window.node(at);
            if here == to {
                *steps += expanded / 8;
                let mut path = Vec::from([here]);
                let mut at = at;
                while at != start {
                    at = known[at].1 as usize;
                    path.push(window.node(at));
                }
                path.reverse();
                return Some(self.pulled(&window, &path));
            }
            for ([right, up], cost) in self.lattice.steps() {
                let there = [here[0] + right, here[1] + up];
                let Some(place) = window.index(there) else { continue };
                let cuts = *cost == DIAGONAL
                    && !self.graph.is_hexagon
                    && (window.is_wall([there[0], here[1]]) || window.is_wall([here[0], there[1]]));
                if cuts || window.walls[place] {
                    continue;
                }
                let far = far + cost;
                if far < known[place].0 {
                    known[place] = (far, at as u32);
                    open.push(Reverse((far + self.lattice.far(there, to), far, place)));
                }
            }
        }
        *steps += expanded / 8;
        None
    }

    /// The corners of a path: what can be seen from the one before is left out. The first
    /// point is not in the result.
    fn pulled(&self, window: &Window, path: &[Node]) -> Vec<Node> {
        let is_wall = |node| window.is_wall(node);
        let mut corners = Vec::new();
        let mut from = 0;
        while from + 1 < path.len() {
            let mut to = from + 1;
            while to + 1 < path.len()
                && clear_between(&is_wall, self.lattice, path[from], path[to + 1])
            {
                to += 1;
            }
            corners.push(path[to]);
            from = to;
        }
        corners
    }

    /// One search from a goal for many who want to go there. What it returns says for each of
    /// them where to walk.
    pub fn shared(&self, goal: Node, froms: &[Node], steps: &mut u32) -> Vec<Found> {
        let Some(free) = self.free_near(goal, NEAR_GOAL) else {
            return froms.iter().map(|_| Found { points: Vec::new(), end: End::NoWay }).collect();
        };
        let end = if free == goal { End::Goal } else { End::NearGoal };
        let (last, _) = self.gates_from(free);
        let chunks = froms.iter().map(|from| key_of(*from)).chain([key_of(free)]);
        let ends = Ends::new(self.graph, chunks);
        // The gates that the walkers can get to are waited for.
        let mut behind: VecDeque<Behind> = self.parts_of(froms, steps);
        let mut waited: BTreeSet<Gid> =
            behind.iter().flat_map(|part| part.gates.iter().copied()).collect();
        // How far each gate is from the goal, the next one toward it, and over which level.
        let mut known: BTreeMap<Gid, (u32, Option<Gid>, u32)> = BTreeMap::new();
        let mut open = BinaryHeap::new();
        for (gate, far) in last {
            known.insert(gate, (far, None, 0));
            open.push(Reverse((far, gate)));
        }
        while !waited.is_empty() {
            let Some(Reverse((far, at))) = open.pop() else { break };
            if known.get(&at).is_some_and(|way| way.0 < far) {
                continue;
            }
            *steps += 1;
            waited.remove(&at);
            self.neighbors(&ends, at, |to, more, level| {
                let far = far.saturating_add(more);
                if known.get(&to).is_none_or(|way| far < way.0) {
                    known.insert(to, (far, Some(at), level));
                    open.push(Reverse((far, to)));
                }
            });
            // One step of one of the searches that look for walkers who are closed off. Without
            // them, this search would go on over all the open land to get to those.
            let Some(mut part) = behind.pop_front() else { continue };
            match self.look_behind(&ends, &mut part, &known, steps) {
                Back::Unknown => behind.push_back(part),
                Back::Meets => {}
                Back::ClosedOff => part.gates.iter().for_each(|gate| {
                    waited.remove(gate);
                }),
            }
        }
        // Those in one chunk share what is found from its gates. They are counted from where
        // the search starts, as one_of moves it out of a wall, which near an edge can be
        // another chunk; one that is walled in on all sides searches nowhere.
        let mut tails = Tails::default();
        for from in froms {
            if let Some(from) = self.free_near(*from, 4) {
                *tails.crowds.entry(key_of(from)).or_default() += 1;
            }
        }
        let ways =
            froms.iter().map(|from| self.one_of(*from, free, end, &known, &mut tails, steps));
        ways.collect()
    }

    /// The gates that walkers can get to within their chunks, one group for each part of a
    /// chunk that any of them is in.
    fn parts_of(&self, froms: &[Node], steps: &mut u32) -> VecDeque<Behind> {
        let mut floods: BTreeMap<Key, Vec<[u32; POINTS]>> = BTreeMap::new();
        let mut parts = VecDeque::new();
        for from in froms.iter().filter_map(|from| self.free_near(*from, 4)) {
            let floods = floods.entry(key_of(from)).or_default();
            if floods.iter().any(|far| far[usize::from(place_of(from))] != NOWHERE) {
                continue;
            }
            let (gates, far) = self.gates_from(from);
            *steps += 16;
            floods.push(far);
            let gates: Vec<Gid> = gates.into_iter().map(|(gate, _)| gate).collect();
            let queue = gates.iter().copied().collect();
            let seen = gates.iter().copied().collect();
            parts.push_back(Behind { gates, queue, seen });
        }
        parts
    }

    /// Goes on from the gates of a part, to find out whether anything leads out of it to where
    /// the search from the goal has been.
    fn look_behind(
        &self,
        ends: &Ends,
        part: &mut Behind,
        known: &BTreeMap<Gid, (u32, Option<Gid>, u32)>,
        steps: &mut u32,
    ) -> Back {
        if part.gates.iter().any(|gate| known.contains_key(gate)) {
            return Back::Meets;
        }
        let Some(gate) = part.queue.pop_front() else { return Back::ClosedOff };
        *steps += 1;
        let mut meets = false;
        self.neighbors(ends, gate, |to, _, _| {
            meets |= known.contains_key(&to);
            if part.seen.insert(to) {
                part.queue.push_back(to);
            }
        });
        if meets { Back::Meets } else { Back::Unknown }
    }

    /// One way of many that lead to the same goal.
    fn one_of(
        &self,
        from: Node,
        goal: Node,
        end: End,
        known: &BTreeMap<Gid, (u32, Option<Gid>, u32)>,
        tails: &mut Tails,
        steps: &mut u32,
    ) -> Found {
        if self.is_clear(from, goal) {
            return Found { points: Vec::from([goal]), end };
        }
        let Some(from) = self.free_near(from, 4) else {
            return Found { points: Vec::new(), end: End::NoWay };
        };
        let (gates, direct) = self.reach_from(from, goal, tails);
        *steps += 16;
        let best = gates
            .iter()
            .filter_map(|(gate, far)| Some((far.saturating_add(known.get(gate)?.0), *gate)))
            .min();
        let over_gate = best.map_or(NOWHERE, |best| best.0);
        if direct.is_some_and(|far| far <= over_gate && far != NOWHERE) {
            return Found { points: Vec::from([goal]), end };
        }
        let Some((_, gate)) = best else {
            // Nothing leads there from here, and a search has to say how near one gets. Those
            // who can get to the same gates of a chunk share one, or a crowd in front of a
            // closed gate would search once for each of them in the same tick. The shared way
            // starts at the gate and not at whoever asked first, or it would depend on the
            // order of the walkers.
            let Some((first, _)) = gates.first() else { return self.way(from, goal, steps) };
            let shared = tails.shut_out.entry(*first);
            return shared.or_insert_with(|| self.way(self.point_of(*first), goal, steps)).clone();
        };
        let tail = tails.from.entry(gate).or_insert_with(|| {
            let mut points = Vec::from([self.point_of(gate)]);
            let mut at = gate;
            while let Some((_, Some(next), level)) = known.get(&at) {
                let stretch = tails.stretches.entry((at, *next)).or_insert_with(|| {
                    let mut between = Vec::new();
                    self.spread(*level, at, *next, &mut between, steps);
                    between
                });
                points.extend_from_slice(stretch);
                at = *next;
            }
            points.push(goal);
            points
        });
        Found { points: tail.clone(), end }
    }
}

impl Search<'_> {
    /// The gates that one can get to from a point within its chunk and how far they are, and
    /// how far the goal is if it is in that chunk. Where many set off from one chunk, it is
    /// looked at once from each of its gates and from the goal, which says the same as looking
    /// from each of them, at a fraction of the work.
    fn reach_from(
        &self,
        from: Node,
        goal: Node,
        tails: &mut Tails,
    ) -> (Vec<(Gid, u32)>, Option<u32>) {
        let key = key_of(from);
        let is_near = key == key_of(goal);
        let gates = &self.graph.chunk(key).gates;
        if tails.crowds.get(&key).is_none_or(|crowd| *crowd <= gates.len() + 1) {
            let (reached, far) = self.gates_from(from);
            return (reached, is_near.then(|| far[usize::from(place_of(goal))]));
        }
        let from_gates = tails.from_gates.entry(key).or_insert_with(|| {
            let of_gate =
                |(gate, number): (&Gate, u16)| ((key, number), self.far_from(key, gate.at));
            gates.iter().zip(0..).map(of_gate).collect()
        });
        let place = usize::from(place_of(from));
        let reached = from_gates.iter().filter(|(_, far)| far[place] != NOWHERE);
        let reached = reached.map(|(gate, far)| (*gate, far[place])).collect();
        let direct = is_near.then(|| {
            let from_goal =
                tails.from_goal.get_or_insert_with(|| Box::new(self.far_from(key, place_of(goal))));
            from_goal[place]
        });
        (reached, direct)
    }

    /// How far it is to each point of a chunk from one of them.
    fn far_from(&self, key: Key, place: u16) -> Far {
        let bits = self.graph.walls.get(key).copied().unwrap_or([0; 32]);
        let mut far = [NOWHERE; POINTS];
        flood(&bits, self.graph.is_hexagon, &mut [(0, place)], &mut far);
        far
    }
}

/// Whether the widest walker that a cell has room for can go straight from one point to
/// another.
fn clear_between(walls: &impl Fn(Node) -> bool, lattice: &Lattice, from: Node, to: Node) -> bool {
    // A little less than half, so that it fits through a gap of one cell.
    let widest = lattice.narrowest() * Fx::ratio(15, 32);
    let aside = lattice.aside(lattice.middle(to) - lattice.middle(from), widest);
    let [start, end] = [from, to].map(|node| node.map(|at| i64::from(at) * PARTS));
    is_clear(walls, start, end, aside, lattice.is_hexagon())
}

#[cfg(test)]
mod tests {
    use alloc::sync::Arc;

    use super::*;
    use crate::Cell;

    /// Open land with a closed ring of walls in it.
    fn land_with_a_shut_room() -> Graph {
        let mut chunks: BTreeMap<Key, Bits> = BTreeMap::new();
        for at in 0..=16 {
            for [x, y] in [[at, 0], [at, 16], [0, at], [16, at]] {
                let [x, y] = [x + 200, y + 200];
                let bits = chunks.entry(key_of([x, y])).or_insert([0; 32]);
                bits[y.rem_euclid(SIDE) as usize] |= 1 << x.rem_euclid(SIDE);
            }
        }
        let mut walls = Walls::default();
        let changed: BTreeSet<Key> = chunks.keys().copied().collect();
        for (key, bits) in chunks {
            walls.set(key, bits);
        }
        let mut graph = Graph::new(false);
        graph.update(Arc::new(walls), &changed);
        graph
    }

    #[test]
    fn those_who_stand_together_and_are_shut_out_share_one_search() {
        let graph = land_with_a_shut_room();
        let lattice = Lattice::of_squares(Fx::ONE);
        let search = Search { graph: &graph, lattice: &lattice };
        let goal = [208, 208];
        let froms: Vec<Node> = (0..20)
            .flat_map(|x| (0..10).map(move |y| Cell::new(x, y)))
            .map(|c| [c.x, c.y])
            .collect();

        let mut alone = 0;
        let one = search.way(froms[0], goal, &mut alone);
        assert_eq!(one.end, End::NoWay);
        let mut steps = 0;
        let found = search.shared(goal, &froms, &mut steps);
        assert!(found.iter().all(|way| way.end == End::NoWay && !way.points.is_empty()));
        // Each of them costs a little by itself, but not a search of its own.
        assert!(steps < 200 * 20 + 4 * alone, "{steps} steps for 200 walkers, and {alone} for one");
    }

    #[test]
    fn a_shut_out_way_does_not_depend_on_which_walker_asked_first() {
        let graph = land_with_a_shut_room();
        let lattice = Lattice::of_squares(Fx::ONE);
        let search = Search { graph: &graph, lattice: &lattice };
        let goal = [208, 208];
        let froms: Vec<Node> = (0..20)
            .flat_map(|x| (0..10).map(move |y| Cell::new(x, y)))
            .map(|c| [c.x, c.y])
            .collect();
        let mut steps = 0;
        let first = search.shared(goal, &froms, &mut steps);
        let mut steps = 0;
        let reversed: Vec<Node> = froms.iter().rev().copied().collect();
        let second = search.shared(goal, &reversed, &mut steps);
        // Each walker gets the same way, whatever the order of the walkers is.
        for (one, other) in first.iter().zip(second.iter().rev()) {
            assert_eq!(one.end, other.end);
            assert_eq!(one.points, other.points);
        }
    }

    #[test]
    fn what_is_looked_at_once_for_a_crowd_is_what_each_would_find() {
        let graph = land_with_a_shut_room();
        let lattice = Lattice::of_squares(Fx::ONE);
        let search = Search { graph: &graph, lattice: &lattice };
        // The chunk with a corner of the room in it.
        let key = key_of([200, 200]);
        let [left, bottom] = start_of(key);
        let goal = [left + 5, bottom + 5];
        let mut tails = Tails::default();
        tails.crowds.insert(key, 1000);
        for (x, y) in (0..SIDE).flat_map(|x| (0..SIDE).map(move |y| (x, y))) {
            let from = [left + x, bottom + y];
            if search.is_wall(from) {
                continue;
            }
            let (gates, far) = search.gates_from(from);
            let direct = Some(far[usize::from(place_of(goal))]);
            assert_eq!(search.reach_from(from, goal, &mut tails), (gates, direct), "{from:?}");
        }
    }
}
