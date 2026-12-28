//! Where a jumper can get from each cell that it can stand in: by jumping, falling and dropping
//! through platforms. This is worked out once for each chunk of 32 x 32 cells, on all cores, and
//! again where walls change. A search then only goes from take-off to take-off, and walks
//! straight along the floor between them.

#![expect(clippy::disallowed_types, reason = "turns places in a chunk into usize")]

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_crew::each_block;

use super::arcs::{Flight, Profile};
use super::lattice::Node;
use super::side::{How, Side};
use super::walls::{Bits, Key, SIDE, Walls, key_of, start_of};

/// So many chunks are worked out by one thread at a time.
const AT_ONCE: u32 = 4;
/// Of the take-offs next to each other that lead to the same floor, one in this many is kept.
const SPACED: i32 = 4;

/// One way on from a cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link {
    pub from: Node,
    pub to: Node,
    pub ticks: u32,
    pub how: How,
}

/// The links of one kind of jumper.
#[derive(Clone, Default)]
pub struct Links {
    /// The cells that it can stand in.
    stand: Walls,
    /// The cells from which it can walk into the one on their right.
    walk: Walls,
    /// The cells where a link starts or ends.
    ports: Walls,
    /// Those that lead out of each chunk, sorted by where they start.
    out: BTreeMap<Key, Arc<Vec<Link>>>,
    /// Those that lead into each chunk, sorted by where they end.
    into: BTreeMap<Key, Arc<Vec<Link>>>,
}

/// What all jumps of a kind of jumper need of the cells around them, as bits of a window.
pub struct Reach {
    /// The lower left and the upper right cell of the window, seen from the one that is jumped
    /// from.
    low: Node,
    high: Node,
    /// How many numbers of 64 bits a row of the window takes, and how many rows it has.
    words: u32,
    rows: u32,
    jumps: Vec<Jump>,
    /// The jumps that land in each row of the window, the quickest first.
    by_row: Vec<Vec<u32>>,
}

/// One jump: where it lands in the window, and the bits of it that matter.
struct Jump {
    column: u32,
    ticks: u32,
    number: u32,
    to: Node,
    /// No wall may be here,
    clear: Vec<(u32, u64)>,
    /// no platform here,
    ledges: Vec<(u32, u64)>,
    /// and a wall or a platform must be somewhere here.
    ground: Vec<(u32, u64)>,
}

impl Reach {
    /// `jump_ticks` says what a flight costs.
    pub fn new(flights: &[Flight], jump_ticks: impl Fn(&Flight) -> u32) -> Reach {
        let cells = flights.iter().flat_map(|flight| {
            let all = flight.cells.iter().chain(&flight.ledges).chain(&flight.ground);
            all.copied().chain([flight.to])
        });
        let (low, high) = cells.fold(([0, 0], [0, 0]), |(low, high): (Node, Node), [x, y]| {
            ([low[0].min(x), low[1].min(y)], [high[0].max(x), high[1].max(y)])
        });
        let words = (high[0] - low[0] + 1).cast_unsigned().div_ceil(64);
        let rows = (high[1] - low[1] + 1).cast_unsigned();
        let bits = |cells: &[Node]| {
            let mut found: BTreeMap<u32, u64> = BTreeMap::new();
            for [x, y] in cells {
                let column = (x - low[0]).cast_unsigned();
                let row = (y - low[1]).cast_unsigned();
                *found.entry(row * words + column / 64).or_default() |= 1 << (column % 64);
            }
            found.into_iter().collect::<Vec<_>>()
        };
        let mut jumps = Vec::new();
        let mut by_row: Vec<Vec<u32>> = (0..rows).map(|_| Vec::new()).collect();
        for (flight, number) in flights.iter().zip(0..) {
            by_row[(flight.to[1] - low[1]) as usize].push(jumps.len() as u32);
            jumps.push(Jump {
                column: (flight.to[0] - low[0]).cast_unsigned(),
                ticks: jump_ticks(flight),
                number,
                to: flight.to,
                clear: bits(&flight.cells),
                ledges: bits(&flight.ledges),
                ground: bits(&flight.ground),
            });
        }
        for row in &mut by_row {
            row.sort_by_key(|jump| (jumps[*jump as usize].ticks, *jump));
        }
        Reach { low, high, words, rows, jumps, by_row }
    }

    /// How many chunks around its own a jump can get to: the lowest row and column, and the
    /// highest.
    fn chunks(&self) -> [Key; 2] {
        let low = [self.low[1].div_euclid(SIDE), self.low[0].div_euclid(SIDE)];
        // The cells of a chunk are up to one less than its side further on.
        let further = |far: i32| (far + SIDE - 1).div_euclid(SIDE);
        [low, [further(self.high[1]), further(self.high[0])]]
    }
}

/// The bits of a window of cells, row by row. `low` is its lower left cell.
fn window(walls: &Walls, low: Node, words: u32, rows: u32, into: &mut Vec<u64>) {
    into.clear();
    for row in 0..rows.cast_signed() {
        let y = low[1].saturating_add(row);
        for word in 0..words.cast_signed() {
            let x = low[0].saturating_add(word * 64);
            let lower = u64::from(walls.row([x, y]));
            let upper = u64::from(walls.row([x.saturating_add(SIDE), y]));
            into.push(lower | upper << 32);
        }
    }
}

fn is_set(bits: &[u64], column: u32) -> bool {
    bits[(column / 64) as usize] >> (column % 64) & 1 == 1
}

fn set(bits: &mut [u64], column: u32) {
    bits[(column / 64) as usize] |= 1 << (column % 64);
}

/// What one thread needs to work out the links of chunks.
#[derive(Default)]
struct Scratch {
    walls: Vec<u64>,
    floors: Vec<u64>,
    platforms: Vec<u64>,
    stand: Vec<u64>,
    walk: Vec<u64>,
    /// The columns of a row where a link is found already, or none is wanted.
    served: Vec<u64>,
}

impl Links {
    /// Those that start in a cell.
    pub fn from(&self, node: Node) -> &[Link] {
        of_cell(&self.out, node, |link| link.from)
    }

    /// Those that end in a cell.
    pub fn into(&self, node: Node) -> &[Link] {
        of_cell(&self.into, node, |link| link.to)
    }

    /// The next cell to one side that a way may go on from, walking: one with a link, or
    /// `goal`. With it, how many cells away it is.
    pub fn next(&self, from: Node, side: i32, goal: Node) -> Option<(Node, u32)> {
        let [mut x, y] = from;
        let mut passed = 0_u32;
        let toward = |at: i32| at.saturating_mul(side);
        loop {
            // The 32 cells beside this one, with the nearest one in the bit to look at first.
            let (walk, ports) = if side > 0 {
                let first = x.saturating_add(1);
                (self.walk.row([x, y]), self.ports.row([first, y]))
            } else {
                let first = x.saturating_sub(SIDE);
                (
                    self.walk.row([first, y]).reverse_bits(),
                    self.ports.row([first, y]).reverse_bits(),
                )
            };
            let open = walk.trailing_ones();
            let port = ports.trailing_zeros() + 1;
            let of_goal = (goal[1] == y)
                .then(|| toward(goal[0]).saturating_sub(toward(x)))
                .filter(|far| *far > 0 && far.unsigned_abs() <= open)
                .map(i32::unsigned_abs);
            let found = (port <= open).then_some(port).into_iter().chain(of_goal).min();
            if let Some(far) = found {
                let at = x.saturating_add(side.saturating_mul(far.cast_signed()));
                return Some(([at, y], passed + far));
            }
            if open < 32 {
                return None;
            }
            passed += 32;
            x = x.saturating_add(side.saturating_mul(SIDE));
        }
    }

    /// The cell of the floor that a cell is part of which is nearest to a column.
    pub fn nearest_on_floor(&self, from: Node, column: i32) -> Node {
        let [mut x, y] = from;
        while x < column && self.walk.is_wall([x, y]) {
            x += 1;
        }
        while x > column && self.walk.is_wall([x.saturating_sub(1), y]) {
            x -= 1;
        }
        [x, y]
    }

    /// Takes over what changed. `changed` are the chunks whose walls or platforms are others
    /// than before, or all of them at first.
    pub fn update(&mut self, land: &Land, changed: &BTreeSet<Key>) {
        let around = |key: &Key| {
            let [row, column] = *key;
            (-1..=1).flat_map(move |up| {
                (-1..=1).map(move |right| [row.saturating_add(up), column.saturating_add(right)])
            })
        };
        let stale: BTreeSet<Key> = changed.iter().flat_map(around).collect();
        let others = self.build_floors(land, stale.into_iter().collect());
        let [low, high] = land.reach.chunks();
        let mut from = BTreeSet::new();
        for key in changed.iter().chain(&others) {
            // Every chunk from which a jump can pass what changed,
            for up in low[0]..=high[0] {
                for right in low[1]..=high[1] {
                    from.insert([key[0].saturating_sub(up), key[1].saturating_sub(right)]);
                }
            }
            // and all above it, from which one can fall that far.
            for column in -1..=1 {
                let column = key[1].saturating_add(column);
                let above = self.stand.keys().filter(|own| own[1] == column && own[0] > key[0]);
                from.extend(above);
            }
        }
        from.retain(|key| self.stand.get(*key).is_some() || self.out.contains_key(key));
        self.build_out(land, from.into_iter().collect());
    }

    /// Works out where one can stand and walk in these chunks, and says which of them are
    /// other ones now.
    fn build_floors(&mut self, land: &Land, keys: Vec<Key>) -> BTreeSet<Key> {
        let count = keys.len() as u32;
        let ((_, keys), built) =
            each_block((land.clone(), keys), count, AT_ONCE, |(land, keys), some| {
                some.map(|at| land.floors(keys[at as usize])).collect::<Vec<_>>()
            });
        let mut others = BTreeSet::new();
        for (key, [stand, walk]) in keys.into_iter().zip(built.into_iter().flatten()) {
            let is_other = self.stand.set(key, stand) | self.walk.set(key, walk);
            if is_other {
                others.insert(key);
            }
        }
        others
    }

    /// Works out the links that start in these chunks again, and what leads into the chunks
    /// where they end.
    fn build_out(&mut self, land: &Land, keys: Vec<Key>) {
        let count = keys.len() as u32;
        let floors = (self.stand.clone(), self.walk.clone());
        let ((_, _, keys), built) = each_block(
            (land.clone(), floors, keys),
            count,
            AT_ONCE,
            |(land, floors, keys), some| {
                let mut scratch = Scratch::default();
                let links =
                    |at: u32| land.links(keys[at as usize], (&floors.0, &floors.1), &mut scratch);
                some.map(links).collect::<Vec<_>>()
            },
        );
        // What leads into each chunk that had or has a link from these, and what now does.
        let mut into: BTreeMap<Key, Vec<Link>> = BTreeMap::new();
        for (&key, links) in keys.iter().zip(built.into_iter().flatten()) {
            for old in self.out.get(&key).into_iter().flat_map(|links| links.iter()) {
                into.entry(key_of(old.to)).or_default();
            }
            for new in &links {
                into.entry(key_of(new.to)).or_default().push(*new);
            }
            if links.is_empty() {
                self.out.remove(&key);
            } else {
                self.out.insert(key, Arc::new(links));
            }
        }
        let rebuilt: BTreeSet<Key> = keys.iter().copied().collect();
        for (&key, links) in &mut into {
            let old = self.into.get(&key).into_iter().flat_map(|links| links.iter());
            links.extend(old.filter(|link| !rebuilt.contains(&key_of(link.from))));
            links.sort_by_key(|link| (link.to, link.from, link.ticks));
            if links.is_empty() {
                self.into.remove(&key);
            } else {
                self.into.insert(key, Arc::new(core::mem::take(links)));
            }
        }
        let ends: BTreeSet<Key> = into.keys().copied().chain(rebuilt).collect();
        ends.into_iter().for_each(|key| self.mark_ports(key));
    }

    /// Where links start and end, a way may go on.
    fn mark_ports(&mut self, key: Key) {
        let mut ports = [0; 32];
        let [left, bottom] = start_of(key);
        let mut mark = |[x, y]: Node| ports[(y - bottom) as usize] |= 1 << (x - left);
        let out = self.out.get(&key).into_iter().flat_map(|links| links.iter());
        out.for_each(|link| mark(link.from));
        let into = self.into.get(&key).into_iter().flat_map(|links| links.iter());
        into.for_each(|link| mark(link.to));
        self.ports.set(key, ports);
    }
}

fn of_cell(
    links: &BTreeMap<Key, Arc<Vec<Link>>>,
    node: Node,
    end: impl Fn(&Link) -> Node,
) -> &[Link] {
    let Some(links) = links.get(&key_of(node)) else { return &[] };
    let first = links.partition_point(|link| end(link) < node);
    let count = links[first..].partition_point(|link| end(link) == node);
    &links[first..first + count]
}

/// What the links of one kind of jumper are worked out from.
#[derive(Clone)]
pub struct Land {
    pub walls: Walls,
    pub platforms: Walls,
    pub profile: Profile,
    pub cell: lindworm_sim::Vec2,
    pub rows: [i32; 2],
    pub flights: Arc<Vec<Flight>>,
    pub reach: Arc<Reach>,
}

impl Land {
    pub fn side(&self) -> Side<'_> {
        Side {
            walls: &self.walls,
            platforms: &self.platforms,
            profile: &self.profile,
            cell: self.cell,
            flights: &self.flights,
            rows: self.rows,
        }
    }

    /// Where one can stand in a chunk, and walk to the right.
    fn floors(&self, key: Key) -> [Bits; 2] {
        let side = self.side();
        let [mut stand, mut walk] = [[0; 32]; 2];
        let [left, bottom] = start_of(key);
        for (up, (stand, walk)) in (0..).zip(stand.iter_mut().zip(&mut walk)) {
            for right in 0..SIDE {
                let node = [left.saturating_add(right), bottom.saturating_add(up)];
                if !side.is_standable(node) {
                    continue;
                }
                *stand |= 1 << right;
                if side.can_walk(node, [node[0].saturating_add(1), node[1]]) {
                    *walk |= 1 << right;
                }
            }
        }
        [stand, walk]
    }

    /// The links that start in a chunk.
    fn links(&self, key: Key, floors: (&Walls, &Walls), scratch: &mut Scratch) -> Vec<Link> {
        let mut found = Vec::new();
        let Some(stand) = floors.0.get(key) else { return found };
        let [left, bottom] = start_of(key);
        for (up, row) in (0..).zip(stand) {
            let mut rest = *row;
            while rest != 0 {
                let right = rest.trailing_zeros().cast_signed();
                rest &= rest - 1;
                let node = [left.saturating_add(right), bottom.saturating_add(up)];
                self.jumps(node, floors, scratch, &mut found);
                self.falls(node, floors.1, &mut found);
            }
        }
        let mut found = thinned(found, floors.1);
        found.sort_by_key(|link| (link.from, link.to, link.ticks));
        found
    }

    /// The quickest jump from a cell onto each floor that it can jump to.
    fn jumps(
        &self,
        from: Node,
        floors: (&Walls, &Walls),
        scratch: &mut Scratch,
        found: &mut Vec<Link>,
    ) {
        let reach = &*self.reach;
        if reach.jumps.is_empty() {
            return;
        }
        let low = [from[0].saturating_add(reach.low[0]), from[1].saturating_add(reach.low[1])];
        let Scratch { walls, floors: ground, platforms, stand, walk, served } = scratch;
        window(floors.0, low, reach.words, reach.rows, stand);
        if stand.iter().all(|bits| *bits == 0) {
            return;
        }
        window(&self.walls, low, reach.words, reach.rows, walls);
        window(&self.platforms, low, reach.words, reach.rows, platforms);
        window(floors.1, low, reach.words, reach.rows, walk);
        ground.clear();
        ground.extend(walls.iter().zip(platforms.iter()).map(|(wall, platform)| wall | platform));
        let words = reach.words as usize;
        for (row, jumps) in (0..).zip(&reach.by_row) {
            let row: u32 = row;
            let at = row as usize * words;
            let (stand, walk) = (&stand[at..at + words], &walk[at..at + words]);
            if stand.iter().all(|bits| *bits == 0) {
                continue;
            }
            served.clear();
            served.resize(words, 0);
            // One walks on its own floor.
            if row.cast_signed() == -reach.low[1] {
                serve(served, walk, (-reach.low[0]).cast_unsigned());
            }
            for &number in jumps {
                let jump = &reach.jumps[number as usize];
                if !is_set(stand, jump.column) || is_set(served, jump.column) {
                    continue;
                }
                let is_clear = jump.clear.iter().all(|&(at, bits)| walls[at as usize] & bits == 0)
                    && jump.ledges.iter().all(|&(at, bits)| platforms[at as usize] & bits == 0)
                    && jump.ground.iter().any(|&(at, bits)| ground[at as usize] & bits != 0);
                if !is_clear {
                    continue;
                }
                serve(served, walk, jump.column);
                let to = [from[0].saturating_add(jump.to[0]), from[1].saturating_add(jump.to[1])];
                found.push(Link { from, to, ticks: jump.ticks, how: How::Jump(jump.number) });
            }
        }
    }

    /// Walking over a ledge, and dropping through a platform.
    fn falls(&self, from: Node, walk: &Walls, found: &mut Vec<Link>) {
        let side = self.side();
        for right in [-1, 1] {
            let beside = [from[0].saturating_add(right), from[1]];
            let left = from[0].min(beside[0]);
            if walk.is_wall([left, from[1]]) || side.is_standable(beside) || !side.is_free(beside) {
                continue;
            }
            if let Some(to) = side.ground(beside) {
                let ticks = side.walk_ticks() + side.fall_ticks(from[1].abs_diff(to[1]));
                found.push(Link { from, to, ticks, how: How::Fall });
            }
        }
        if side.is_on_platforms(from)
            && let Some(to) = side.ground([from[0], from[1].saturating_sub(1)])
        {
            let ticks = side.fall_ticks(from[1].abs_diff(to[1]));
            found.push(Link { from, to, ticks, how: How::Drop });
        }
    }
}

/// Marks the floor that a column of a window is part of.
fn serve(served: &mut [u64], walk: &[u64], column: u32) {
    set(served, column);
    let width = walk.len() as u32 * 64;
    let mut right = column;
    while right + 1 < width && is_set(walk, right) {
        right += 1;
        set(served, right);
    }
    let mut left = column;
    while left > 0 && is_set(walk, left - 1) {
        left -= 1;
        set(served, left);
    }
}

/// Of the take-offs next to each other on one floor that lead to the same other one, only the
/// ends, the quickest and a few between them are needed: one walks to them in no time.
fn thinned(mut links: Vec<Link>, walk: &Walls) -> Vec<Link> {
    // The first cell of the floor that a cell is part of, as far as it is in the same chunk.
    let start = |[mut x, y]: Node| {
        while x.rem_euclid(SIDE) != 0 && walk.is_wall([x - 1, y]) {
            x -= 1;
        }
        [y, x]
    };
    let is_jump = |link: &Link| matches!(link.how, How::Jump(_));
    let mut groups: Vec<([Node; 2], i32, Link)> = Vec::new();
    links.retain(|link| {
        if is_jump(link) {
            groups.push(([start(link.from), start(link.to)], link.from[0], *link));
        }
        !is_jump(link)
    });
    groups.sort_by_key(|(floors, column, link)| (*floors, *column, link.ticks));
    for same in groups.chunk_by(|one, next| one.0 == next.0) {
        let quickest = same.iter().min_by_key(|(_, column, link)| (link.ticks, *column));
        for (place, (_, column, link)) in same.iter().enumerate() {
            let is_end = |other: Option<&([Node; 2], i32, Link)>| {
                other.is_none_or(|other| other.1.abs_diff(*column) > 1)
            };
            let before = place.checked_sub(1).and_then(|before| same.get(before));
            let is_kept = is_end(before)
                || is_end(same.get(place + 1))
                || column.rem_euclid(SPACED) == 0
                || quickest.is_some_and(|quickest| quickest.2 == *link);
            if is_kept {
                links.push(*link);
            }
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Fx, Rng, Vec2};

    use super::*;
    use crate::ways::arcs::flights;
    use crate::ways::side::jump_ticks;

    /// Random floors in some chunks, far apart in height, so that falls cross many of them.
    fn scattered(random: &mut Rng) -> Bits {
        let mut bits = [0; 32];
        // Often nothing, and else a few long floors with holes, some steps above each other.
        if random.below(2) == 0 {
            let lowest = random.below(8) * 3;
            for row in bits.iter_mut().skip(lowest as usize).step_by(3).take(3) {
                *row = random.next_u32() & (random.next_u32() | random.next_u32());
            }
        }
        bits
    }

    fn land(walls: &Walls, platforms: &Walls) -> Land {
        let profile = Profile {
            half: Fx::ratio(2, 5),
            tall: Fx::ratio(4, 5),
            speed: Fx::int(5),
            jump: Fx::int(11),
            gravity: Fx::int(20),
        };
        let cell = Vec2::new(Fx::ONE, Fx::ONE);
        let flights = Arc::new(flights(&profile, cell));
        let reach = Arc::new(Reach::new(&flights, |flight| jump_ticks(flight, 12)));
        let rows = [walls, platforms].into_iter().filter_map(Walls::rows);
        let rows = rows.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]).unwrap_or([0, 0]);
        let [walls, platforms] = [walls.clone(), platforms.clone()];
        Land { walls, platforms, profile, cell, rows, flights, reach }
    }

    fn assert_same(one: &Links, other: &Links, edit: u32) {
        assert!(one.stand == other.stand, "after edit {edit}: where one stands");
        assert!(one.walk == other.walk, "after edit {edit}: where one walks");
        assert!(one.ports == other.ports, "after edit {edit}: the ports");
        assert!(one.out == other.out, "after edit {edit}: what leads out");
        assert!(one.into == other.into, "after edit {edit}: what leads in");
    }

    #[test]
    fn links_that_are_updated_are_those_that_are_built_anew() {
        let mut random = Rng::new(9, 0);
        let [mut walls, mut platforms] = [Walls::default(), Walls::default()];
        let all: Vec<Key> =
            (-4..4).flat_map(|row| (-1..2).map(move |column| [row, column])).collect();
        for key in &all {
            walls.set(*key, scattered(&mut random));
            platforms.set(*key, scattered(&mut random));
        }
        let mut links = Links::default();
        links.update(&land(&walls, &platforms), &all.iter().copied().collect());
        let count = |links: &Links, how: fn(&Link) -> bool| {
            links.out.values().flat_map(|links| links.iter()).filter(|link| how(link)).count()
        };
        // Jumps and long falls, so that there is something to get wrong.
        assert!(count(&links, |link| matches!(link.how, How::Jump(_))) > 500);
        assert!(count(&links, |link| link.from[1] - link.to[1] > 64) > 10);
        for edit in 0..30 {
            let key = all[random.below(all.len() as u32) as usize];
            let layer = if random.below(2) == 0 { &mut walls } else { &mut platforms };
            let bits = if random.below(4) == 0 { [0; 32] } else { scattered(&mut random) };
            if !layer.set(key, bits) {
                continue;
            }
            let land = land(&walls, &platforms);
            links.update(&land, &BTreeSet::from([key]));
            let mut anew = Links::default();
            let keys = walls.keys().chain(platforms.keys()).collect();
            anew.update(&land, &keys);
            assert_same(&links, &anew, edit);
        }
    }
}
