//! What is in the way: solid tiles and solid colliders that stand still. Each map and collider
//! is looked at once and again when it changes, and then only the chunks around it.

#![expect(clippy::disallowed_types, reason = "turns places in a chunk into usize")]

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use lindworm_crew::each_block;
use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table, Vec2};

use super::grounds::Ground;
use super::lattice::{Lattice, Node};
use super::walls::{Bits, Key, SIDE, Walls, in_chunk, key_of, start_of};
use crate::layers::Meets;
use crate::physics::fine::Fine2;
use crate::physics::{Convex, Marks, is_solid, outlines};
use crate::sprite::sheet_of;
use crate::tiles::{Grid, box_of, center_in};
use crate::{
    Body, Cell, Cells, Collider, Hinge, Layers, Objects, Overlay, Pin, Place, Rail, Sheet, Tiles,
};

use super::{Follower, Pathfinder};

/// A cell of the lattice is a wall if something reaches into this much of it, so that what only
/// touches its side does not block it.
const INSIDE: Fx = Fx::ratio(31, 32);

/// The parts of a world that say what is in the way.
#[derive(Clone, Copy)]
pub struct Land<'a> {
    pub objects: &'a Objects,
    pub place: &'a Table<Place>,
    pub collider: &'a Table<Collider>,
    pub body: &'a Table<Body>,
    pub hinge: &'a Table<Hinge>,
    pub rail: &'a Table<Rail>,
    pub tiles: &'a Table<Tiles>,
    pub sheets: &'a [Sheet],
    pub pathfinder: &'a Table<Pathfinder>,
    pub follower: &'a Table<Follower>,
    pub overlay: &'a Table<Overlay>,
    pub pin: &'a Table<Pin>,
}

/// Which walls there are: what a walker with a collider with these layers meets.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Class {
    pub layers: Layers,
    pub meets: Layers,
}

impl Class {
    fn meets(&self, other: Meets) -> bool {
        Meets { layers: &self.layers, meets: &self.meets }.agree(other)
    }
}

/// The walls that the walkers of one class have in their way.
/// So many chunks are worth a thread of their own.
const CHUNKS: u32 = 64;

#[derive(Clone, Default)]
pub struct Obstacles {
    /// Which grid these are on.
    pub ground: u32,
    pub class: Class,
    /// Whether these are the platforms, which only stop what falls on them, and not the walls.
    pub platforms: bool,
    /// Those of single cells.
    pub walls: Walls,
    maps: Vec<Solid>,
    /// The colliders, by the place of their object in the pool.
    colliders: BTreeMap<u32, Stamp>,
    /// The colliders that reach into a chunk.
    in_chunk: BTreeMap<Key, BTreeSet<u32>>,
}

/// A map with solid tiles, the way it was looked at.
#[derive(Clone, PartialEq)]
struct Solid {
    object: EntityId,
    grid: Grid,
    place: Place,
    size: Vec2,
    /// The numbers of the tiles that are walls.
    walls: BTreeSet<i32>,
    /// How far its points are from those of the lattice, if they are the same otherwise.
    shift: Option<[i64; 2]>,
    cells: Cells,
}

/// What a collider puts into the way.
#[derive(Clone)]
struct Stamp {
    /// Of what it was made from.
    look: u64,
    chunks: BTreeMap<Key, Bits>,
}

impl Obstacles {
    pub fn new(ground: u32, class: Class, platforms: bool) -> Obstacles {
        Obstacles { ground, class, platforms, ..Obstacles::default() }
    }

    /// Takes over what changed, and says which chunks have other walls now. `changed` marks
    /// the objects that may be different, if that is known.
    pub fn follow(
        &mut self,
        land: &Land,
        ground: &Ground,
        changed: Option<&Marks>,
    ) -> BTreeSet<Key> {
        let lattice = &ground.lattice;
        let mut stale = BTreeSet::new();
        self.follow_maps(land, ground, &mut stale);
        match changed {
            Some(changed) => {
                for index in changed.iter() {
                    self.follow_collider(land, lattice, index, &mut stale);
                }
            }
            None => self.look_at_all(land, lattice, &mut stale),
        }
        self.paint_anew(lattice, stale)
    }

    /// Paints the walls of these chunks, many of them on all cores, such as when a whole land is
    /// looked at. Says which of them have other walls now.
    fn paint_anew(&mut self, lattice: &Lattice, stale: BTreeSet<Key>) -> BTreeSet<Key> {
        let keys: Vec<Key> = stale.into_iter().collect();
        let count = keys.len() as u32;
        let data = (core::mem::take(self), lattice.clone(), keys);
        let ((own, _, keys), painted) =
            each_block(data, count, CHUNKS, |(own, lattice, keys), some| {
                some.map(|at| own.bits(lattice, keys[at as usize])).collect::<Vec<Bits>>()
            });
        *self = own;
        let painted = keys.into_iter().zip(painted.into_iter().flatten());
        let others = painted.filter(|(key, bits)| self.walls.set(*key, *bits));
        others.map(|(key, _)| key).collect()
    }

    fn look_at_all(&mut self, land: &Land, lattice: &Lattice, stale: &mut BTreeSet<Key>) {
        let mut all: BTreeSet<u32> = self.colliders.keys().copied().collect();
        all.extend(land.collider.iter_all().map(|(id, _)| id.index()));
        for index in all {
            self.follow_collider(land, lattice, index, stale);
        }
    }

    fn follow_maps(&mut self, land: &Land, ground: &Ground, stale: &mut BTreeSet<Key>) {
        let lattice = &ground.lattice;
        let maps: Vec<Solid> = land
            .tiles
            .iter_all()
            .filter_map(|(id, tiles)| {
                solid_map(land, lattice, (&self.class, self.platforms), id, tiles)
            })
            .filter_map(|map| within(ground, map))
            .collect();
        for old in &self.maps {
            let new = maps.iter().find(|map| map.object == old.object);
            match new {
                Some(new) if new.is_placed_as(old) => {
                    for [low, high] in new.cells.differing(&old.cells) {
                        stale.extend(new.chunks_of(lattice, [low, high]));
                    }
                }
                _ => stale.extend(old.all_chunks(lattice)),
            }
        }
        for new in &maps {
            let old = self.maps.iter().find(|map| map.object == new.object);
            if !old.is_some_and(|old| old.is_placed_as(new)) {
                stale.extend(new.all_chunks(lattice));
            }
        }
        self.maps = maps;
    }

    fn follow_collider(
        &mut self,
        land: &Land,
        lattice: &Lattice,
        index: u32,
        stale: &mut BTreeSet<Key>,
    ) {
        let found = still_collider(land, (&self.class, self.platforms), index);
        let look = found.as_ref().map(|(_, collider, place)| look_of(collider, place));
        if look == self.colliders.get(&index).map(|stamp| stamp.look) {
            return;
        }
        if let Some(old) = self.colliders.remove(&index) {
            for key in old.chunks.keys() {
                if let Some(there) = self.in_chunk.get_mut(key) {
                    there.remove(&index);
                }
                stale.insert(*key);
            }
        }
        let Some((id, collider, place)) = found else { return };
        let mut chunks: BTreeMap<Key, Bits> = BTreeMap::new();
        for shape in outlines(id, collider, &place) {
            for node in covered(lattice, &shape) {
                set(chunks.entry(key_of(node)).or_insert([0; 32]), node);
            }
        }
        for key in chunks.keys() {
            self.in_chunk.entry(*key).or_default().insert(index);
            stale.insert(*key);
        }
        let look = look_of(collider, &place);
        self.colliders.insert(index, Stamp { look, chunks });
    }

    /// The walls of a chunk, from all maps and colliders.
    fn bits(&self, lattice: &Lattice, key: Key) -> Bits {
        let mut bits = [0; 32];
        for map in &self.maps {
            map.paint(lattice, key, &mut bits);
        }
        for index in self.in_chunk.get(&key).into_iter().flatten() {
            let stamp = self.colliders.get(index).and_then(|stamp| stamp.chunks.get(&key));
            for (row, more) in bits.iter_mut().zip(stamp.into_iter().flatten()) {
                *row |= more;
            }
        }
        bits
    }
}

/// A map of another kind of grid only counts where the ground is, so that a large world is
/// not looked at again for a small level in it.
fn within(ground: &Ground, mut map: Solid) -> Option<Solid> {
    if ground.is_of(map.grid) {
        return Some(map);
    }
    let [low, high] = ground.overlap(map.grid, &map.place, map.size)?;
    map.cells = map.cells.only(low, high);
    (!map.cells.is_empty()).then_some(map)
}

fn set(bits: &mut Bits, node: Node) {
    let [x, y] = in_chunk(node);
    bits[y as usize] |= 1 << x;
}

/// The collider of an object, with its place, if it stands in the way.
fn still_collider<'a>(
    land: &Land<'a>,
    (class, platforms): (&Class, bool),
    index: u32,
) -> Option<(EntityId, &'a Collider, Place)> {
    let (id, _) = land.objects.at_index(index)?;
    let collider = land.collider.get(id)?;
    if !collider.solid || collider.one_way != platforms || !class.meets(collider.meets()) {
        return None;
    }
    if land.pathfinder.has(id) || land.follower.has(id) || !stands(land, id) {
        return None;
    }
    Some((id, collider, land.objects.place(land.place, id)))
}

/// Whether nothing moves an object with physics, and it is not a part of a menu. What a motor
/// holds counts too, such as a sliding gate: it goes where its motor says.
fn stands(land: &Land, id: EntityId) -> bool {
    core::iter::once(id).chain(land.objects.parents(id)).all(|id| {
        let is_loose = land.body.has(id) && !is_held_by_a_motor(land, id);
        !is_loose && !land.overlay.has(id) && !land.pin.has(id)
    })
}

/// Whether a motor holds a body on its hinge or its rail, which has not broken off.
fn is_held_by_a_motor(land: &Land, id: EntityId) -> bool {
    let holds = |force: Fx, is_broken: bool| force > Fx::ZERO && !is_broken;
    let hinge = land.hinge.get(id);
    let rail = land.rail.get(id);
    hinge.is_some_and(|hinge| holds(hinge.motor_force, hinge.is_broken()))
        || rail.is_some_and(|rail| holds(rail.motor_force, rail.is_broken()))
}

/// A number that is another one if the collider may cover other cells.
fn look_of(collider: &Collider, place: &Place) -> u64 {
    let mut hasher = StateHasher::new();
    place.hash_into(&mut hasher);
    collider.hash_into(&mut hasher);
    hasher.finish()
}

fn solid_map(
    land: &Land,
    lattice: &Lattice,
    (class, platforms): (&Class, bool),
    id: EntityId,
    tiles: &Tiles,
) -> Option<Solid> {
    let sheet = sheet_of(land.sheets, &tiles.picture)?;
    let walls: BTreeSet<i32> = sheet
        .forms
        .iter()
        .filter(|(_, form)| form.is_platform() == platforms)
        .map(|(number, _)| *number)
        .collect();
    let meets = Meets { layers: &tiles.layers, meets: &tiles.meets };
    if walls.is_empty() || !class.meets(meets) || !is_solid(land.collider, id) || !stands(land, id)
    {
        return None;
    }
    let (place, size) = tiles.grid(&land.objects.place(land.place, id));
    let grid = sheet.grid;
    let shift = shift_of(lattice, grid, &place, size);
    Some(Solid { object: id, grid, place, size, walls, shift, cells: tiles.cells.clone() })
}

/// How far the points of a map are from those of the lattice, if each of its cells is exactly
/// one of the lattice.
fn shift_of(lattice: &Lattice, grid: Grid, place: &Place, size: Vec2) -> Option<[i64; 2]> {
    let same = grid == lattice.grid
        && size == lattice.size
        && place.angle == lattice.place.angle
        && place.scale == lattice.place.scale;
    if !same {
        return None;
    }
    let first = center_in(grid, place, size, Cell::new(0, 0));
    let node = lattice.node(first);
    // Only if the middles are exactly on each other.
    if lattice.middle(node) != first {
        return None;
    }
    let own = grid.way_to(Cell::new(0, 0));
    Some([0, 1].map(|axis| i64::from(node[axis]) - own[axis]))
}

impl Solid {
    fn is_placed_as(&self, other: &Solid) -> bool {
        (self.grid, &self.place, self.size, &self.walls, self.shift)
            == (other.grid, &other.place, other.size, &other.walls, other.shift)
    }

    fn all_chunks(&self, lattice: &Lattice) -> BTreeSet<Key> {
        let chunks = self.cells.chunks();
        let areas = chunks.map(|(start, _)| [start, start.beside(15, 15)]);
        areas.flat_map(|area| self.chunks_of(lattice, area)).collect()
    }

    /// The chunks of the lattice that the cells of a box can be in.
    fn chunks_of(&self, lattice: &Lattice, [low, high]: [Cell; 2]) -> Vec<Key> {
        let corners =
            [low, high, Cell::new(low.x, high.y), Cell::new(high.x, low.y)].map(|cell| match self
                .shift
            {
                Some(shift) => {
                    let own = self.grid.way_to(cell);
                    [0, 1].map(|axis| (own[axis] + shift[axis]) as i32)
                }
                None => lattice.node(center_in(self.grid, &self.place, self.size, cell)),
            });
        let [first, last] = span(corners);
        // A little more, because rows that are shifted reach out. Cells that are not those of
        // the lattice also reach past their middles, as far as they are large.
        let past = match self.shift {
            Some(_) => 0,
            None => {
                let sides = [self.size.x * self.place.scale.x, self.size.y * self.place.scale.y];
                let longest = sides[0].max(-sides[0]).max(sides[1].max(-sides[1]));
                longest.saturating_div(lattice.narrowest()).floor() + 1
            }
        };
        let more = past.saturating_add(2);
        let [start, end] = [
            key_of([first[0].saturating_sub(more), first[1].saturating_sub(more)]),
            key_of([last[0].saturating_add(more), last[1].saturating_add(more)]),
        ];
        let rows = start[0]..=end[0];
        rows.flat_map(|row| (start[1]..=end[1]).map(move |column| [row, column])).collect()
    }

    /// Adds the walls of this map in a chunk to `bits`.
    fn paint(&self, lattice: &Lattice, key: Key, bits: &mut Bits) {
        let [left, bottom] = start_of(key);
        let corners = [[0, 0], [SIDE - 1, 0], [0, SIDE - 1], [SIDE - 1, SIDE - 1]]
            .map(|[right, up]| [left.saturating_add(right), bottom.saturating_add(up)]);
        match self.shift {
            Some(shift) => {
                let cells = corners.map(|node| {
                    self.grid.at_end_of([0, 1].map(|axis| i64::from(node[axis]) - shift[axis]))
                });
                let [low, high] = span_of(cells);
                for (cell, tile) in self.cells.within(low.beside(-1, -1), high.beside(1, 1)) {
                    if !self.walls.contains(&tile.number) {
                        continue;
                    }
                    let own = self.grid.way_to(cell);
                    let node = [0, 1].map(|axis| (own[axis] + shift[axis]) as i32);
                    if key_of(node) == key {
                        set(bits, node);
                    }
                }
            }
            None => self.paint_shapes(lattice, key, corners, bits),
        }
    }

    /// The same for a map whose cells lie otherwise than those of the lattice.
    fn paint_shapes(&self, lattice: &Lattice, key: Key, corners: [Node; 4], bits: &mut Bits) {
        let middles = corners.map(|node| lattice.middle(node));
        let [mut low, mut high] = [middles[0], middles[0]];
        for at in middles {
            (low.x, low.y) = (low.x.min(at.x), low.y.min(at.y));
            (high.x, high.y) = (high.x.max(at.x), high.y.max(at.y));
        }
        let room = Vec2::new(lattice.size.x, lattice.size.y);
        let [first, last] = box_of(self.grid, &self.place, self.size, [low - room, high + room]);
        for (cell, tile) in self.cells.within(first, last) {
            if !self.walls.contains(&tile.number) {
                continue;
            }
            let shape = shape_of(self.grid, &self.place, self.size, cell, Fx::ONE);
            for node in covered(lattice, &shape) {
                if key_of(node) == key {
                    set(bits, node);
                }
            }
        }
    }
}

/// The lowest and the highest numbers of these points.
fn span(nodes: [Node; 4]) -> [Node; 2] {
    let [first, others @ ..] = nodes;
    others.iter().fold([first, first], |[low, high], node| {
        [[low[0].min(node[0]), low[1].min(node[1])], [high[0].max(node[0]), high[1].max(node[1])]]
    })
}

fn span_of(cells: [Cell; 4]) -> [Cell; 2] {
    let [low, high] = span(cells.map(|cell| [cell.x, cell.y]));
    [Cell::new(low[0], low[1]), Cell::new(high[0], high[1])]
}

/// A cell of a grid as a shape in the world, a little smaller if `shrunk` is under 1.
fn shape_of(grid: Grid, place: &Place, size: Vec2, cell: Cell, shrunk: Fx) -> Convex {
    let middle = center_in(grid, place, size, cell);
    let corners = grid.sides().iter().zip(0..).map(|((corner, _), number)| {
        let [x, y] = corner.map(|quarters| Fx::ratio(i32::from(quarters), 4) * shrunk);
        let local = Vec2::new(x * size.x, y * size.y);
        let at = middle + (place.point(local) - place.position);
        (Fine2::from(at), number)
    });
    Convex::new(corners, crate::physics::fine::Fine::ZERO)
}

/// The points whose cell a shape reaches into.
fn covered(lattice: &Lattice, shape: &Convex) -> Vec<Node> {
    let [low, high] = shape.bounds().map(Fine2::to_vec);
    let [first, last] = box_of(lattice.grid, &lattice.place, lattice.size, [low, high]);
    let mut found = Vec::new();
    for y in first.y..=last.y {
        for x in first.x..=last.x {
            let cell = Cell::new(x, y);
            let own = shape_of(lattice.grid, &lattice.place, lattice.size, cell, INSIDE);
            if own.overlaps(shape) {
                found.push(lattice.node_of(cell));
            }
        }
    }
    found
}
