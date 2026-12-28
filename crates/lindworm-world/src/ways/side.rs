//! Ways in a game that is seen from the side: over the cells of a map, by walking, falling,
//! dropping through platforms and jumping, along the [links](super::links) that lead from cell
//! to cell.

use alloc::collections::{BTreeMap, BTreeSet, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2};

use super::arcs::{Flight, Profile, covered};
use super::lattice::Node;
use super::links::Links;
use super::search::End;
use super::walls::Walls;
use crate::TICKS_PER_SECOND;
use crate::physics::fine::Fine;

/// How one gets from one cell of a way to the next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    Walk,
    /// Walking over a ledge.
    Fall,
    /// Falling through the platform it stands on.
    Drop,
    /// The jump with this number.
    Jump(u32),
}

/// A part of a way: where it leads to, and how.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hop {
    pub to: Node,
    pub how: How,
}

impl StateHash for Hop {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.to.hash_into(hasher);
        let how = match self.how {
            How::Walk => 0,
            How::Fall => 1,
            How::Drop => 2,
            How::Jump(flight) => 3 + flight,
        };
        how.hash_into(hasher);
    }
}

/// The cells that one kind of jumper finds its way over.
#[derive(Clone, Copy)]
pub struct Side<'a> {
    pub walls: &'a Walls,
    pub platforms: &'a Walls,
    pub profile: &'a Profile,
    /// Width and height of a cell.
    pub cell: Vec2,
    pub flights: &'a [Flight],
    /// The lowest and the highest row with a wall or a platform, so that nothing falls or is
    /// looked for without end.
    pub rows: [i32; 2],
}

fn moved([x, y]: Node, [right, up]: Node) -> Node {
    [x.saturating_add(right), y.saturating_add(up)]
}

/// How long it takes to walk from one cell to the next. What rules have stopped takes very
/// long, without dividing by nothing.
pub fn walk_ticks(cell: Vec2, speed: Fx) -> u32 {
    let seconds = cell.x.saturating_div(speed.max(Fx::ratio(1, 256)));
    (seconds * Fx::int(TICKS_PER_SECOND as i32)).floor().max(1) as u32
}

impl Side<'_> {
    /// The cells that it takes up when it stands in a cell.
    fn body(&self, node: Node) -> impl Iterator<Item = Node> {
        covered(self.profile, self.cell, Vec2::ZERO).map(move |cell| moved(node, cell))
    }

    pub fn is_free(&self, node: Node) -> bool {
        self.body(node).all(|cell| !self.walls.is_wall(cell))
    }

    /// The cells right under it, when it stands in a cell.
    fn under(&self, node: Node) -> impl Iterator<Item = Node> {
        let feet = self.body(node).filter(move |cell| cell[1] == node[1]);
        feet.map(|cell| moved(cell, [0, -1]))
    }

    pub fn is_standable(&self, node: Node) -> bool {
        let holds = |cell: Node| self.walls.is_wall(cell) || self.platforms.is_wall(cell);
        self.is_free(node) && self.under(node).any(holds)
    }

    /// Whether it can walk from one cell to the one beside it: it can stand there, and has
    /// ground under it all the way. One that is wider than a cell can stand on both sides of a
    /// gap and still fall in between.
    pub fn can_walk(&self, from: Node, to: Node) -> bool {
        if !self.is_standable(to) {
            return false;
        }
        let width = self.cell.x;
        let half = self.profile.half - width * Fx::ratio(1, 64);
        // Its middle goes from the middle of the left cell to that of the right one.
        let left = from[0].min(to[0]);
        let [first, last] = [width * Fx::ratio(1, 2), width * Fx::ratio(3, 2)];
        let column = |x: Fx| x.saturating_div(width).floor();
        let holds = |right: i32| {
            let cell = [left.saturating_add(right), from[1].saturating_sub(1)];
            self.walls.is_wall(cell) || self.platforms.is_wall(cell)
        };
        // The stretches without ground, none of which it may fit into anywhere on the way.
        let mut start = None;
        for right in column(first - half)..=column(last + half).saturating_add(1) {
            let is_open = right <= column(last + half) && !holds(right);
            match start {
                None if is_open => start = Some(right),
                Some(open) if !is_open => {
                    let from = (width * Fx::int(open) + half).max(first);
                    let to = (width * Fx::int(right) - half).min(last);
                    if from <= to {
                        return false;
                    }
                    start = None;
                }
                _ => {}
            }
        }
        true
    }

    /// Whether it stands on platforms alone, so that it can drop through them.
    pub fn is_on_platforms(&self, node: Node) -> bool {
        self.under(node).all(|cell| !self.walls.is_wall(cell))
            && self.under(node).any(|cell| self.platforms.is_wall(cell))
    }

    /// The first cell from this one downward that it can stand in.
    pub fn ground(&self, mut node: Node) -> Option<Node> {
        while node[1] >= self.rows[0] {
            if !self.is_free(node) {
                return None;
            }
            if self.is_standable(node) {
                return Some(node);
            }
            node = moved(node, [0, -1]);
        }
        None
    }

    /// Whether a jump from a cell meets nothing on its way, and has ground where it lands.
    pub fn can_fly(&self, from: Node, flight: &Flight) -> bool {
        let holds = |cell: &Node| {
            let cell = moved(from, *cell);
            self.walls.is_wall(cell) || self.platforms.is_wall(cell)
        };
        self.is_standable(moved(from, flight.to))
            && flight.ground.iter().any(holds)
            && flight.cells.iter().all(|&cell| !self.walls.is_wall(moved(from, cell)))
            && flight.ledges.iter().all(|&cell| !self.platforms.is_wall(moved(from, cell)))
    }

    pub fn walk_ticks(&self) -> u32 {
        walk_ticks(self.cell, self.profile.speed)
    }

    /// How long a fall over this many rows takes.
    pub fn fall_ticks(&self, rows: u32) -> u32 {
        let far = Fine::from(self.cell.y * Fx::int(2)).times(Fine::from(Fx::int(rows as i32)));
        let seconds = far.over(Fine::from(self.profile.gravity.max(Fx::ONE))).root().to_fx();
        (seconds * Fx::int(TICKS_PER_SECOND as i32)).floor().max(1) as u32
    }

    /// The cell that one who wants to be at a point would stand in.
    pub fn goal_of(&self, node: Node) -> Option<Node> {
        let near = [[0, 0], [0, 1], [-1, 0], [1, 0]];
        near.into_iter().find_map(|step| self.ground(moved(node, step)))
    }

    /// How long it takes at least, going by how far it is to the side.
    fn least(&self, from: Node, to: Node) -> u32 {
        from[0].abs_diff(to[0]).saturating_mul(self.walk_ticks())
    }

    /// The quickest way from one cell that it stands in to another. If none leads there, the
    /// way to the cell that is nearest to it. `steps` goes up by how much work it was, and it
    /// gives up after `most` of that, if that is not 0.
    pub fn way(
        &self,
        links: &Links,
        from: Node,
        goal: Node,
        most: u32,
        steps: &mut u32,
    ) -> (Vec<Hop>, End) {
        let mut search = Search::new(from, self.least(from, goal));
        let off = |node: Node| {
            u64::from(node[0].abs_diff(goal[0])) + u64::from(node[1].abs_diff(goal[1]))
        };
        // The nearest cell to the goal so far, and the cell that it was walked to from.
        let mut nearest = (off(from), from, from);
        let mut expanded = 0_u32;
        while let Some((far, at)) = search.pop() {
            if at == goal {
                *steps = steps.saturating_add(expanded);
                return (trace(&search.known, from, goal), End::Goal);
            }
            let close = links.nearest_on_floor(at, goal[0]);
            nearest = nearest.min((off(close), close, at));
            expanded += 1;
            if most > 0 && expanded >= most {
                break;
            }
            let mut add = |to: Node, ticks: u32, how: How| {
                search.add(far.saturating_add(ticks), to, at, how, self.least(to, goal));
            };
            for link in links.from(at) {
                add(link.to, link.ticks, link.how);
            }
            for side in [-1, 1] {
                if let Some((to, cells)) = links.next(at, side, goal) {
                    add(to, cells.saturating_mul(self.walk_ticks()), How::Walk);
                }
            }
        }
        *steps = steps.saturating_add(expanded);
        let (_, close, at) = nearest;
        let mut hops = trace(&search.known, from, at);
        if close != at {
            push(&mut hops, Hop { to: close, how: How::Walk });
        }
        (hops, End::NoWay)
    }

    /// One search from a goal for all who want to go there. `None` for those that it does not
    /// reach.
    pub fn shared(
        &self,
        links: &Links,
        goal: Node,
        froms: &[Node],
        steps: &mut u32,
    ) -> Vec<Option<Vec<Hop>>> {
        // Where one can go from each start: to the goal, or to a cell where ways lead on.
        let entries: Vec<Vec<(Node, u32)>> = froms
            .iter()
            .map(|&from| {
                if from == goal || !links.from(from).is_empty() {
                    return Vec::from([(from, 0)]);
                }
                let beside = [-1, 1].into_iter().filter_map(|side| links.next(from, side, goal));
                beside.collect()
            })
            .collect();
        let mut waiting: BTreeSet<Node> = entries.iter().flatten().map(|entry| entry.0).collect();
        let mut search = Search::new(goal, 0);
        let mut expanded = 0_u32;
        while !waiting.is_empty()
            && let Some((far, at)) = search.pop()
        {
            waiting.remove(&at);
            expanded += 1;
            let mut add = |from: Node, ticks: u32, how: How| {
                search.add(far.saturating_add(ticks), from, at, how, 0);
            };
            for link in links.into(at) {
                add(link.from, link.ticks, link.how);
            }
            for side in [-1, 1] {
                if let Some((from, cells)) = links.next(at, side, goal) {
                    add(from, cells.saturating_mul(self.walk_ticks()), How::Walk);
                }
            }
        }
        *steps = steps.saturating_add(expanded);
        let ways = froms.iter().zip(&entries).map(|(&from, entries)| {
            let cost = |(entry, cells): &(Node, u32)| {
                let way = search.known.get(entry)?;
                Some((way.0.saturating_add(cells.saturating_mul(self.walk_ticks())), *entry))
            };
            let (_, entry) = entries.iter().filter_map(cost).min()?;
            let mut hops = Vec::new();
            if entry != from {
                push(&mut hops, Hop { to: entry, how: How::Walk });
            }
            let mut at = entry;
            while at != goal {
                let &(_, next, how) = search.known.get(&at)?;
                push(&mut hops, Hop { to: next, how });
                at = next;
            }
            Some(hops)
        });
        ways.collect()
    }
}

/// Cells that a search has come to, and those that it looks at next.
struct Search {
    /// How far each is from where it began, the cell before it, and how one gets on from there.
    known: BTreeMap<Node, (u32, Node, How)>,
    open: BinaryHeap<Reverse<(u32, u32, Node)>>,
}

impl Search {
    fn new(from: Node, least: u32) -> Search {
        let known = BTreeMap::from([(from, (0, from, How::Walk))]);
        Search { known, open: BinaryHeap::from([Reverse((least, 0, from))]) }
    }

    /// The next cell to look at, with how far it is.
    fn pop(&mut self) -> Option<(u32, Node)> {
        while let Some(Reverse((_, far, at))) = self.open.pop() {
            if self.known.get(&at).is_none_or(|way| way.0 >= far) {
                return Some((far, at));
            }
        }
        None
    }

    fn add(&mut self, far: u32, to: Node, before: Node, how: How, least: u32) {
        if self.known.get(&to).is_none_or(|way| far < way.0) {
            self.known.insert(to, (far, before, how));
            self.open.push(Reverse((far.saturating_add(least), far, to)));
        }
    }
}

/// What a jump costs: its time, and a little for leaving the ground, so that nothing hops
/// along where it can walk as fast. `walk` is how long a step to the side takes.
pub fn jump_ticks(flight: &Flight, walk: u32) -> u32 {
    flight.ticks + walk / 2
}

/// Adds a part to a way. Walking on in the same row is one part.
pub fn push(hops: &mut Vec<Hop>, hop: Hop) {
    if let Some(last) = hops.last_mut()
        && last.how == How::Walk
        && hop.how == How::Walk
        && last.to[1] == hop.to[1]
    {
        last.to = hop.to;
        return;
    }
    hops.push(hop);
}

/// The way to a cell, from the cells that each was reached from.
fn trace(known: &BTreeMap<Node, (u32, Node, How)>, from: Node, to: Node) -> Vec<Hop> {
    let mut back = Vec::new();
    let mut at = to;
    while at != from {
        let Some(&(_, before, how)) = known.get(&at) else { break };
        back.push(Hop { to: at, how });
        at = before;
    }
    let mut hops = Vec::new();
    for hop in back.into_iter().rev() {
        push(&mut hops, hop);
    }
    hops
}
