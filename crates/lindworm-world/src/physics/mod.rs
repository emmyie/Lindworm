mod area;
mod block;
mod colors;
mod convex;
mod driven;
pub(crate) mod fine;
mod hung;
mod index;
mod inside;
mod line;
mod list;
mod lists;
mod live;
mod near;
mod one_way;
mod shapes;
mod sleep;
mod solid;
mod solver;
mod squares;
mod steps;
mod still;
mod sweep;
mod touches;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, StateHash, StateHasher, Table, Vec2, fx};

use crate::blocks::{distance, moved};
use crate::layers::Meets;
use crate::sprite::sheet_of;
use crate::{
    Body, Cell, Collider, Form, Grid, Hinge, Log, Objects, Place, Project, Sheet, Tile, TileForm,
    Tiles,
};
use area::Area;
use block::Block;
use convex::{Convex, Weight, split};
use fine::{Fine, Fine2};
use hung::Hung;
pub use index::{Index, Indexed};
use line::tile_outline;
pub use line::{Hit, on_line};
use list::List;
pub use near::near;
use one_way::lies_on;
use shapes::Shapes;
use solid::Solid;
use solver::{Grip, Mover, Pair, Part, Pin, STEPS, Solver};
use still::Known;
use sweep::overlaps;
use touches::{Exact, Hold, Met};
pub use touches::{Touch, Touches};

/// Bodies stop this far from the middle of the world. Up to here, two of their
/// positions can always be subtracted. The length of the difference can still be
/// too large for an `Fx`.
const EDGE: Fx = fx!(1000000000);

const LIGHTEST: Fx = fx!(0.01);

/// Two directions with an angle of less than about 14 degrees between them count as one.
const SAME_WAY: Fine = Fine::ratio(97, 100);

/// What [`physics`] reads and changes.
pub struct Moving<'a> {
    pub objects: &'a mut Objects,
    pub place: &'a mut Table<Place>,
    pub body: &'a mut Table<Body>,
    pub collider: &'a mut Table<Collider>,
    pub hinge: &'a mut Table<Hinge>,
    pub tiles: &'a Table<Tiles>,
    pub sheets: &'a [Sheet],
    pub touches: &'a mut Touches,
    pub index: &'a mut Index,
    pub log: &'a mut Log,
}

/// Moves every [`Body`], keeps solid colliders apart, holds hinges together, and
/// finds out what touches what. Put it into the list of systems, after those that
/// set velocities.
pub fn physics(world: &mut impl Project) {
    // This function is generic, so it is compiled as a part of the game. `advance`
    // is not, so it is compiled with the engine, which is optimized even while the
    // game is worked on.
    advance(world.moving());
}

/// The maps that bodies can meet. Without solid tiles, a map only is something to look at.
fn maps<'a>(moving: &Moving<'a>) -> Vec<Map<'a>> {
    let Moving { objects, place, collider, tiles, sheets, .. } = moving;
    let maps = tiles.iter().map(|(id, tiles)| {
        let map = Map::new(id, tiles, sheet_of(sheets, &tiles.picture), &objects.place(place, id));
        Map { is_solid: is_solid(collider, id), ..map }
    });
    maps.filter(|map| map.sheet.is_some_and(|sheet| !sheet.forms.is_empty())).collect()
}

fn advance(mut moving: Moving) {
    let maps = maps(&moving);
    let mut still = core::mem::take(&mut moving.index.still);
    let solid_maps: Vec<EntityId> = maps.iter().map(|map| map.object).collect();
    let (known, looked) = still.begin(&mut moving, &solid_maps);
    let Moving { objects, place, body, collider, hinge, touches, index, log, .. } = moving;
    let around = Around { objects, place, body, collider, hinge, maps: &maps };

    for index in looked.marks.iter() {
        let now = collider.at_index(index).map(|(id, _)| id);
        if let Some(gone) = known.at_index(index).filter(|old| now != Some(*old)) {
            known.forget(gone);
        }
    }
    let (mut moving, drives) = around.settle(known, touches, &looked);
    known.follow_maps(&around.walls());
    let woken = sleep::wake_changed(&around, touches, known, &looked, &moving);
    around.join(&mut moving, woken);
    around.lay_down(&mut moving, known, touches);

    let (mut solver, bodies, movers, holds) = loop {
        let mut group = Group::new(&around, touches, &drives);
        group.gather(known, &moving, &maps);
        group.spread(body, &maps);
        let holds = group.hang(hinge, place, &touches.holds);
        let hit = group.find_pairs(&holds, &maps, &touches.grips, known);
        if hit.is_empty() {
            let Group { solver, bodies, movers, .. } = group;
            break (solver, bodies, movers, holds);
        }
        // Once more, as if these had been awake from the start. What just woke has no speed, so
        // it wakes nothing else.
        let hit = hit.into_iter().filter_map(|body| touches.group_of(body)).collect();
        let woken = sleep::wake(touches, known, &hit);
        around.join(&mut moving, woken);
        around.lay_down(&mut moving, known, touches);
    };

    solver.notice_still();
    for drive in touches.driven.iter() {
        if let Some(mover) = movers.get(drive.object) {
            drive.go_back(&mut solver.movers[*mover]);
        }
    }
    let grips = core::mem::take(&mut touches.grips);
    let (mut solver, grips) = steps::advance(solver, grips);
    touches.grips = grips;
    touches.holds = holds;
    for (hold, pin) in touches.holds.iter_mut().zip(solver.pins.iter()) {
        hold.push = pin.push;
    }
    let is_calm = sleep::count_calm(&mut solver, &bodies, &around);
    let numbers = is_calm.then(|| sleep::groups(&solver, &bodies, &movers, &around));
    let exact = bodies.iter().map(|(id, mover)| {
        let Mover { position, turn, calm, .. } = solver.movers[*mover];
        Exact { object: *id, position, turn, calm }
    });
    touches.exact = exact.collect();
    touches.exact.sort_by_key(|exact| exact.object);
    take_touches(&solver, touches, known);
    let moving: Vec<EntityId> = moving.iter().map(|own| own.id).collect();
    for (id, mover) in &bodies {
        if write_back(&solver.movers[*mover], *id, objects, place, body) {
            log.write(format!(
                "{} stops a billion units away from the middle of the world. No body gets further.",
                objects.name(*id)
            ));
        }
    }
    let hit = solver.pairs.iter().filter_map(|pair| solver.wakes(pair));
    let hit = hit.filter_map(|body| touches.group_of(body)).collect();
    for id in sleep::wake(touches, known, &hit) {
        known.look_again_at(id);
    }
    if let Some((numbers, count)) = numbers.filter(|(_, count)| *count > 0) {
        for (id, _) in bodies.iter().filter(|(_, mover)| numbers[*mover].is_some()) {
            (body[*id].velocity, body[*id].spin) = (Vec2::ZERO, Fx::ZERO);
        }
        let around = Around { objects, place, body, collider, hinge, maps: &maps };
        sleep::fall_asleep(&around, touches, known, (&solver, &movers), &moving, (numbers, count));
    }
    index.still = still;
}

/// Notes everything that touched in this tick.
fn take_touches(solver: &Solver, touches: &mut Touches, known: &mut Known) {
    let (mut found, mut found_still): (Vec<Met>, Vec<Met>) = (Vec::new(), Vec::new());
    for pair in solver.pairs.iter() {
        let Some(away) = pair.touch else { continue };
        let is_still = pair.parts.iter().all(|part| solver.parts[*part].mover == 0);
        let found = if is_still { &mut found_still } else { &mut found };
        let [object, other] = pair.parts.map(|part| solver.parts[part].object);
        if pair.is_convex && is_known(found, [object, other], away, pair.is_solid) {
            continue;
        }
        let is_new = touches.between(object, other).is_none();
        let away = away.to_vec();
        let cell = solver.parts[pair.parts[1]].block.as_ref().map(|block| block.cell);
        let is_held = pair.is_solid;
        found.push(Met { touch: Touch { object, other, away, is_new, cell }, is_held });
        let (object, other, away) = (other, object, -away);
        found.push(Met { touch: Touch { object, other, away, is_new, cell }, is_held });
    }
    if known.is_first {
        touches.forget_still();
    } else {
        touches.age(&known.first_touched);
        touches.take_out(&known.gone);
    }
    let new = found_still.iter().filter(|met| met.touch.is_new);
    known.first_touched = new.map(|met| met.touch.object).collect();
    touches.put_in(found_still);
    touches.set_moving(found);
}

/// What physics reads about the world.
struct Around<'a> {
    objects: &'a Objects,
    place: &'a Table<Place>,
    body: &'a Table<Body>,
    collider: &'a Table<Collider>,
    hinge: &'a Table<Hinge>,
    maps: &'a [Map<'a>],
}

/// A collider that a tick looks at.
struct Own<'a> {
    id: EntityId,
    collider: &'a Collider,
    place: Place,
    /// The object whose body it belongs to.
    body: Option<EntityId>,
}

impl<'a> Around<'a> {
    /// The object with the body that something belongs to: itself, or the closest one around it.
    fn body_of(&self, id: EntityId) -> Option<EntityId> {
        let mut around = core::iter::once(id).chain(self.objects.parents(id));
        around.find(|id| self.body.has(*id) && self.place.has(*id))
    }

    /// The maps that have no body.
    fn walls(&self) -> Vec<&'a Map<'a>> {
        let is_wall = |map: &&Map| map.is_solid && self.body_of(map.object).is_none();
        self.maps.iter().filter(is_wall).collect()
    }

    fn own(&self, id: EntityId) -> Option<Own<'a>> {
        let collider = self.collider.get(id)?;
        let place = self.objects.place(self.place, id);
        Some(Own { id, collider, place, body: self.body_of(id) })
    }

    /// Remembers what stands still, and forgets what does not any more, before anybody asks what
    /// sleeps on it. Returns all other colliders that a tick has to look at, and
    /// the movers of everything without a body that a tween or a rule moved.
    fn settle(
        &self,
        known: &mut Known,
        touches: &mut Touches,
        looked: &still::Looked,
    ) -> (Vec<Own<'a>>, Vec<(EntityId, Mover)>) {
        let ids = looked.marks.iter().filter_map(|index| self.collider.at_index(index));
        let colliders: Vec<Own> = ids.filter_map(|(id, _)| self.own(id)).collect();
        let is_free = |own: &&Own| own.collider.solid && own.body.is_none();
        let free = colliders.iter().filter(is_free).map(|own| (own.id, &own.place));
        let free = free.chain(self.walls().into_iter().map(|map| (map.object, &map.place)));
        let free: BTreeMap<EntityId, &Place> = free.collect();
        touches.driven.go_on(&free, (!looked.is_all).then_some(&looked.marks));
        let drives = touches.driven.iter().filter_map(|drive| {
            let place = free.get(&drive.object)?;
            Some((drive.object, drive.mover(place.position.into(), turn(place.angle))))
        });
        let drives: Vec<(EntityId, Mover)> = drives.collect();
        let mut group = Group::empty(self.objects);
        group.drive(&drives);
        let mut moving = Vec::new();
        for own in colliders {
            if own.body.is_some() {
                known.forget_wall(own.id);
                moving.push(own);
                continue;
            }
            let parts = group.parts(own.id, own.collider, &own.place);
            let is_driven = parts.iter().any(|part| part.mover != 0);
            if is_driven || self.is_in_ring(own.id) {
                known.look_again_at(own.id);
            }
            if is_driven {
                known.forget_wall(own.id);
                moving.push(own);
            } else {
                known.keep(own.id, parts);
            }
        }
        (moving, drives)
    }

    /// Adds the colliders of what just woke. One whose body is gone stands still, and has been
    /// looked at because of that.
    fn join(&self, moving: &mut Vec<Own<'a>>, woken: Vec<EntityId>) {
        let is_new = |id: &EntityId| moving.binary_search_by_key(id, |own| own.id).is_err();
        let new = woken.into_iter().filter(is_new).filter_map(|id| self.own(id));
        let new: Vec<Own> = new.filter(|own| own.body.is_some()).collect();
        if !new.is_empty() {
            moving.extend(new);
            moving.sort_by_key(|own| own.id);
        }
    }

    /// Keeps only what moves in `moving`. All that belongs to a sleeping body stands still.
    fn lay_down(&self, moving: &mut Vec<Own<'a>>, known: &mut Known, touches: &Touches) {
        let group = Group::empty(self.objects);
        moving.retain(|own| {
            let sleeper = own.body.filter(|body| touches.is_asleep(*body));
            if sleeper.is_none() || self.is_in_ring(own.id) {
                known.look_again_at(own.id);
            }
            if sleeper.is_some() {
                let mut parts = group.parts(own.id, own.collider, &own.place);
                parts.iter_mut().for_each(|part| part.sleeper = sleeper);
                known.keep(own.id, parts);
            } else {
                known.forget(own.id);
            }
            sleeper.is_none()
        });
    }

    /// Whether an object is inside of itself or of something that is gone. It can then be
    /// somewhere else without a change of any object around it.
    fn is_in_ring(&self, id: EntityId) -> bool {
        let outermost = self.objects.parents(id).last().unwrap_or(id);
        self.objects.get(outermost).is_none_or(|object| object.parent.is_some())
    }
}

/// Whether a collider or a map stops bodies. A map needs no collider, but one that is not solid
/// also counts for its tiles.
pub fn is_solid(collider: &Table<Collider>, id: EntityId) -> bool {
    collider.get(id).is_none_or(|collider| collider.solid)
}

/// Whether another part of the same two objects touched already, in about the same
/// direction. If they do not stop each other, the direction does not matter.
fn is_known(found: &[Met], objects: [EntityId; 2], away: Fine2, is_solid: bool) -> bool {
    let same = |touch: &&Touch| {
        [touch.object, touch.other] == objects || [touch.other, touch.object] == objects
    };
    // Each touch is there in both directions, the later one with the other sign.
    let found = found.iter().rev().map(|met| &met.touch);
    let mut before = found.take_while(same).filter(|touch| touch.object == objects[0]);
    before.any(|touch| !is_solid || away.dot(touch.away.into()) > SAME_WAY)
}

/// A map with solid tiles.
struct Map<'a> {
    object: EntityId,
    tiles: &'a Tiles,
    sheet: Option<&'a Sheet>,
    /// Both are those of its [`Tiles::grid`].
    place: Place,
    size: Vec2,
    is_solid: bool,
    meets: Meets,
}

impl<'a> Map<'a> {
    fn new(object: EntityId, tiles: &'a Tiles, sheet: Option<&'a Sheet>, place: &Place) -> Map<'a> {
        let (place, size) = tiles.grid(place);
        let meets = Meets { layers: tiles.layers.clone(), meets: tiles.meets.clone() };
        Map { object, tiles, sheet, place, size, is_solid: true, meets }
    }

    /// Width and height of a tile in the world.
    fn size(&self) -> Fine2 {
        let (size, scale) = (Fine2::from(self.size), Fine2::from(self.place.scale));
        Fine2::new(size.x * scale.x, size.y * scale.y)
    }

    fn along(&self) -> Fine2 {
        Fine2::from_turn(turn(self.place.angle))
    }

    /// Sums up all about it except of its cells.
    fn look(&self) -> u64 {
        let Tiles { picture, friction, layers, meets, .. } = self.tiles;
        let mut hasher = StateHasher::new();
        self.object.hash_into(&mut hasher);
        picture.hash_into(&mut hasher);
        friction.hash_into(&mut hasher);
        layers.hash_into(&mut hasher);
        meets.hash_into(&mut hasher);
        self.place.hash_into(&mut hasher);
        self.size.hash_into(&mut hasher);
        self.is_solid.hash_into(&mut hasher);
        hasher.finish()
    }

    fn grid(&self) -> Grid {
        self.sheet.map_or(Grid::Square, |sheet| sheet.grid)
    }

    /// The tiles that a box around `center` reaches, which goes this far to all sides.
    fn cells_near(&self, center: Fine2, reach: Fine2) -> impl Iterator<Item = (Cell, Tile)> {
        let (size, along) = (self.size(), self.along());
        let middle = (center - self.place.position.into()).turned_back(along);
        // An upright box around it, as the map sees it.
        let (x, y) = (along.x.abs(), along.y.abs());
        let reach = Fine2::new(reach.x * x + reach.y * y, reach.x * y + reach.y * x);
        let cell = |at: Fine2| Cell::new(at.x.over(size.x).floor(), at.y.over(size.y).floor());
        let quarters = |at: Fine2| {
            let quarters = |at: Fine, size: Fine| (at.over(size) * Fine::ratio(4, 1)).floor();
            [quarters(at.x, size.x), quarters(at.y, size.y)].map(i64::from)
        };
        let grid = self.grid();
        let (low, high) = (middle - reach, middle + reach);
        let ends = [quarters(low), quarters(high)];
        let is_square = grid == Grid::Square;
        let [low, high] =
            if is_square { [cell(low), cell(high)] } else { grid.around(ends[0], ends[1]) };
        let has_size = size.x > Fine::ZERO && size.y > Fine::ZERO;
        let tiles = has_size.then(|| self.tiles.cells.within(low, high));
        let is_near = move |cell: Cell| is_square || grid.reaches(cell, ends[0], ends[1]);
        tiles.into_iter().flatten().filter(move |(cell, _)| is_near(*cell))
    }

    /// Around all of its tiles, with room for how far its mover can get in a tick.
    fn area(&self, mover: &Mover) -> Option<Area> {
        let [low, high] = self.tiles.cells.bounds()?;
        Some(self.area_of(low, high, mover))
    }

    /// The same for the tiles from one cell to another one.
    fn area_of(&self, low: Cell, high: Cell, mover: &Mover) -> Area {
        // In some grids, the first cell is not the one that is furthest to the left or down.
        let ends = [low, high, Cell::new(low.x, high.y), Cell::new(high.x, low.y)];
        let [first, others @ ..] =
            ends.map(|cell| self.middle(cell)).map(|at| Area::between(at, at));
        let Area { low, high } = others.into_iter().fold(first, Area::with);
        // Tiles can reach further than their cell, but never as far as two of them.
        let room = self.size() + self.size();
        let half = (high - low) * Fine::ratio(1, 2) + room;
        let along = self.along();
        let middle = (low + high) * Fine::ratio(1, 2);
        let center = Fine2::from(self.place.position) + middle.turned(along);
        let solid = Solid { center, along, half, is_round: false };
        let reach = (center - mover.position).length() + half.length();
        let haste = haste_of(mover, reach);
        let reach = solid.reach() + Fine2::new(haste, haste);
        Area::between(center - reach, center + reach)
    }

    /// Where the middle of a cell is, seen from the place of the map, but not turned.
    fn middle(&self, cell: Cell) -> Fine2 {
        let (size, [x, y]) = (self.size(), self.grid().middle(cell));
        Fine2::new(size.x * Fine::ratio(x, 4), size.y * Fine::ratio(y, 4))
    }
}

/// The world, the way the solver sees it.
struct Group<'a> {
    objects: &'a Objects,
    solver: Solver,
    /// Around each of the parts of the solver, before those of tiles.
    areas: List<Area>,
    /// Each body and its mover, outer objects first.
    bodies: Vec<(EntityId, u32)>,
    /// The movers of bodies, and of everything else that moves.
    movers: Table<u32>,
    /// All bodies that sleep. They belong to what never moves.
    asleep: Option<&'a Touches>,
}

impl<'a> Group<'a> {
    /// All bodies that are awake and what else moves, without their colliders.
    fn new(around: &Around<'a>, touches: &'a Touches, drives: &[(EntityId, Mover)]) -> Group<'a> {
        let Around { objects, place, body, .. } = *around;
        let mut group = Group { asleep: Some(touches), ..Group::empty(objects) };
        let is_awake = |id: EntityId| place.has(id) && !touches.is_asleep(id);
        for (id, body) in body.iter().filter(|(id, _)| is_awake(*id)) {
            let place = objects.place(place, id);
            let exact = &touches.exact;
            let known = exact.binary_search_by_key(&id, |exact| exact.object).ok();
            let known = known.and_then(|known| exact.get(known));
            // Rules may have moved it since.
            let known = known.filter(|exact| {
                exact.position.to_vec() == place.position && angle(exact.turn) == place.angle
            });
            let (position, turn, calm) = known
                .map_or((place.position.into(), turn(place.angle), 0), |it| {
                    (it.position, it.turn, it.calm)
                });
            let mover = Mover { calm, ..mover(body, position, turn) };
            let index = group.solver.movers.push(mover);
            group.bodies.push((id, index));
            group.movers.set(id, index);
        }
        group.bodies.sort_by_key(|(id, _)| (depth(objects, *id), *id));
        group.drive(drives);
        group
    }

    /// Adds what moves without a body.
    fn drive(&mut self, drives: &[(EntityId, Mover)]) {
        for (id, mover) in drives {
            self.movers.set(*id, self.solver.movers.push(mover.clone()));
        }
    }

    /// Makes the parts of everything that moves, and of what stands still close to it. All parts
    /// are in the order of their objects.
    fn gather(&mut self, known: &Known, moving: &[Own], maps: &[Map]) {
        for own in moving {
            for part in self.parts(own.id, own.collider, &own.place) {
                self.add((part.area(&self.solver.movers[part.mover]), part));
            }
        }
        let of_maps = maps.iter().map(|map| (map, self.mover_of(map.object)));
        let of_maps = of_maps.filter(|(_, mover)| *mover != 0);
        let of_maps = of_maps.filter_map(|(map, mover)| map.area(&self.solver.movers[mover]));
        let areas: Vec<Area> = self.areas.iter().copied().chain(of_maps).collect();
        let mut still = known.parts_near(&areas).peekable();
        if still.peek().is_none() {
            return;
        }
        let mut moving = self.areas.take().zip(self.solver.parts.take()).peekable();
        for (area, part) in still {
            while let Some(own) = moving.next_if(|(_, own)| own.object < part.object) {
                self.add(own);
            }
            self.add((*area, part.clone()));
        }
        moving.for_each(|part| self.add(part));
    }

    fn add(&mut self, (area, part): (Area, Part)) {
        self.areas.push(area);
        self.solver.parts.push(part);
    }

    /// Works out how easily each body turns, from all that belongs to it.
    fn spread(&mut self, body: &Table<Body>, maps: &[Map]) {
        // All bodies at once, so that the parts are only gone through once.
        let mut spreads = List::new();
        for _ in self.solver.movers.iter() {
            spreads.push(Spread::default());
        }
        // What has no body is never turned.
        for part in self.solver.parts.iter().filter(|part| part.is_solid && part.mover != 0) {
            spreads[part.mover].add(part);
        }
        let is_loose = |map: &&Map| self.solver.movers[self.mover_of(map.object)].is_loose();
        for map in maps.iter().filter(is_loose) {
            for (cell, tile) in map.tiles.cells.iter() {
                let form = map.sheet.and_then(|sheet| sheet.form(tile.number));
                if form.is_some() {
                    // As if all of it were solid, which is close enough for turning.
                    let part = self.tile(map, cell, form, None);
                    spreads[part.mover].add(&part);
                }
            }
        }
        for (id, index) in &self.bodies {
            if !body[*id].upright {
                let mover = &mut self.solver.movers[*index];
                mover.turn_lightness = mover.lightness.over(spreads[*index].value());
            }
        }
    }

    /// Without anything but the mover that stands still.
    fn empty(objects: &'a Objects) -> Group<'a> {
        let mut movers = List::new();
        movers.push(Mover::still());
        let solver = Solver { movers, parts: List::new(), pairs: List::new(), pins: List::new() };
        let (areas, bodies, movers) = (List::new(), Vec::new(), Table::new());
        Group { objects, solver, areas, bodies, movers, asleep: None }
    }

    /// The mover that an object is a part of: its own, or that of the closest
    /// object around it. 0 if there is none.
    fn mover_of(&self, id: EntityId) -> u32 {
        let mut around = core::iter::once(id).chain(self.objects.parents(id));
        let mover = around.find_map(|id| {
            let sleeps = self.asleep.is_some_and(|touches| touches.is_asleep(id));
            if sleeps { Some(0) } else { self.movers.get(id).copied() }
        });
        mover.unwrap_or(0)
    }

    /// The sleeping body that an object belongs to.
    fn sleeper_of(&self, id: EntityId) -> Option<EntityId> {
        let touches = self.asleep.filter(|touches| touches.asleep_in.places() > 0)?;
        core::iter::once(id).chain(self.objects.parents(id)).find(|id| touches.is_asleep(*id))
    }

    /// What a collider is made of: usually one part, and nothing if it has no size.
    fn parts(&self, id: EntityId, collider: &Collider, place: &Place) -> Vec<Part> {
        let scale = Fine2::from(place.scale);
        let half = half_of(collider, place);
        let is_flipped = (scale.x < Fine::ZERO) != (scale.y < Fine::ZERO);
        let forms = match collider.form {
            Form::Box | Form::Round => {
                return Vec::from_iter(self.part(id, collider, place, half, None));
            }
            Form::Capsule => Vec::from([Convex::capsule(half)]),
            Form::Triangle | Form::Ramp | Form::Diamond | Form::Hexagon => {
                let half = half.signed_as(scale);
                split(&stretched(&collider.form.corners(), half), &[], is_flipped)
            }
            Form::Free => {
                let corners = stretched(collider.points.corners(), scale);
                split(&corners, collider.points.parts(), is_flipped)
            }
        };
        let part = |form: Convex| {
            let [low, high] = form.bounds();
            let half = (high - low) * Fine::ratio(1, 2);
            self.part(id, collider, place, half, Some((low + half, form)))
        };
        forms.into_iter().filter_map(part).collect()
    }

    /// Nothing, if it has no size. A form that is not a box comes with the middle of the box
    /// around it, both seen from the object.
    fn part(
        &self,
        id: EntityId,
        collider: &Collider,
        place: &Place,
        half: Fine2,
        form: Option<(Fine2, Convex)>,
    ) -> Option<Part> {
        if half.x == Fine::ZERO || half.y == Fine::ZERO {
            return None;
        }
        let is_round = collider.form == Form::Round;
        let half = if is_round { half.widened() } else { half };
        let mover = match self.mover_of(id) {
            // Something that only notices touches is where it is now, and pushes nothing.
            mover if !collider.solid && self.solver.movers[mover].is_driven => 0,
            mover => mover,
        };
        let around = &self.solver.movers[mover];
        let mut offset = around.inner(place.position.into());
        let turn = turn(place.angle).wrapping_sub(around.turn);
        let convex = form.map(|(middle, form)| {
            offset += middle.turned(Fine2::from_turn(turn));
            form.moved(-middle)
        });
        Some(Part {
            object: id,
            mover,
            offset,
            reach: offset.length() + half.length(),
            turn,
            half,
            is_round,
            is_solid: collider.solid,
            is_platform: collider.one_way,
            meets: Meets { layers: collider.layers.clone(), meets: collider.meets.clone() },
            grip: Fine::from(collider.friction).root(),
            block: None,
            convex,
            sleeper: None,
        })
    }

    /// `form` is that of the tile.
    fn tile(&self, map: &Map, cell: Cell, form: Option<TileForm>, block: Option<Block>) -> Part {
        let mover = self.mover_of(map.object);
        let around = &self.solver.movers[mover];
        let half = map.size() * Fine::ratio(1, 2);
        let center = Fine2::from(map.place.position) + map.middle(cell).turned(map.along());
        let offset = around.inner(center);
        Part {
            object: map.object,
            mover,
            offset,
            reach: offset.length() + half.length(),
            turn: turn(map.place.angle).wrapping_sub(around.turn),
            half,
            is_round: false,
            is_solid: map.is_solid,
            is_platform: form.is_some_and(TileForm::is_platform),
            meets: map.meets.clone(),
            grip: Fine::from(map.tiles.friction).root(),
            block,
            convex: None,
            sleeper: self.sleeper_of(map.object),
        }
    }

    /// Adds the hinges. The first tick with a hinge decides where it holds.
    fn hang(&mut self, hinge: &Table<Hinge>, place: &Table<Place>, before: &[Hold]) -> Vec<Hold> {
        let mut holds = Vec::new();
        for (object, hinge) in hinge.iter() {
            let Hinge { to, at, spring } = *hinge;
            // Once the other object is gone, the hinge holds nothing.
            if to.is_some_and(|to| to == object || self.objects.get(to).is_none()) {
                continue;
            }
            let own = self.objects.place(place, object);
            let other = to.map(|to| self.objects.place(place, to)).unwrap_or_default();
            let hold = hung::kept(before, object, to, at).cloned().unwrap_or_else(|| {
                let point = other.inner_point(own.point(at));
                let angle = own.angle - other.angle;
                Hold { object, to, at, point, angle, push: Fine2::ZERO }
            });
            let movers = [self.mover_of(object), to.map_or(0, |to| self.mover_of(to))];
            if movers[0] == movers[1] {
                continue;
            }
            let [a, b] = movers.map(|mover| &self.solver.movers[mover]);
            let points = [a.inner(own.point(at).into()), b.inner(other.point(hold.point).into())];
            // The spring is about the objects, and the solver about the movers.
            let own_turn = turn(own.angle).wrapping_sub(a.turn);
            let other_turn = turn(other.angle).wrapping_sub(b.turn);
            let rest = turn(hold.angle).wrapping_add(other_turn).wrapping_sub(own_turn);
            let (spring, push) = (spring.into(), hold.push);
            self.solver.pins.push(Pin { movers, points, rest, spring, push });
            holds.push(hold);
        }
        holds
    }

    /// Collects everything that could touch during this tick. Returns the sleeping bodies that
    /// something gets to.
    fn find_pairs(
        &mut self,
        holds: &[Hold],
        maps: &[Map],
        grips: &[Grip],
        known: &Known,
    ) -> BTreeSet<EntityId> {
        let mut hit = BTreeSet::new();
        let parts = &self.solver.parts;
        let parts = (0..).zip(parts.iter());
        let boxes = self.areas.iter().copied().zip(parts).collect();
        let mut found: Vec<[u32; 2]> = Vec::new();
        overlaps(boxes, |(index, part): (u32, &Part), (other_index, other)| {
            let is_same =
                part.object == other.object || part.mover == other.mover && part.mover != 0;
            if !is_same && !known.is_known([part, other]) && part.meets.agree(&other.meets) {
                found.push([index.min(other_index), index.max(other_index)]);
            }
        });
        for (index, tile) in self.near_tiles(maps, grips) {
            let tile = self.solver.parts.push(tile);
            found.push([index, tile]);
        }
        // The grips have to be in the order of their objects. Without maps, that is the
        // same as the order of the parts. No two pairs are equal, so the order in which
        // they were found does not matter.
        let parts = &self.solver.parts;
        found.sort_by_key(|pair| (pair.map(|part| parts[part].object), *pair));
        // Whatever meets a form with corners of its own has to be one as well.
        let is_convex = |pair: &[u32; 2]| pair.iter().any(|part| parts[*part].convex.is_some());
        let convex: Vec<bool> = found.iter().map(is_convex).collect();
        for part in found.iter().zip(&convex).filter(|(_, is)| **is).flat_map(|(pair, _)| pair) {
            let part = &mut self.solver.parts[*part];
            if part.convex.is_none() {
                part.convex = Some(part.as_convex());
            }
        }
        let hung = Hung::new(holds, &self.movers, &self.solver.movers);
        let hangs = |a: &Part, b: &Part| hung.on(a.mover, b.object, b.mover);
        for (parts_of_pair, is_convex) in found.into_iter().zip(convex) {
            let [a, b] = parts_of_pair.map(|part| &self.solver.parts[part]);
            let can_move = [a, b].iter().any(|part| self.solver.movers[part.mover].is_loose());
            let is_solid = a.is_solid && b.is_solid && can_move && !hangs(a, b) && !hangs(b, a);
            if is_solid && !self.is_stopped(a, b, grips) {
                continue;
            }
            hit.extend(self.gets_to_sleeper(a, b).filter(|_| is_solid));
            let up = is_solid.then(|| self.up_of(a, b)).flatten();
            let parts = parts_of_pair;
            let (touch, is_held) = (None, false);
            let pair = Pair { parts, is_solid, is_convex, can_move, up, touch, is_held };
            self.solver.pairs.push(pair);
        }
        hit
    }

    /// The sleeping body in a pair, if the other one is quick enough to get there in this tick.
    /// What is calm wakes nothing before it touches it, or two neighbors would keep each other
    /// awake forever.
    fn gets_to_sleeper(&self, a: &Part, b: &Part) -> Option<EntityId> {
        let (sleeper, own, other) = match (a.sleeper, b.sleeper) {
            (Some(sleeper), None) => (sleeper, b, a),
            (None, Some(sleeper)) => (sleeper, a, b),
            _ => return None,
        };
        let movers = &self.solver.movers;
        let mover = &movers[own.mover];
        if own.mover == 0 || mover.is_slower(sleep::CALM, own.reach) {
            return None;
        }
        let area = |part: &Part, room: Fine| {
            let solid = part.solid(movers);
            let reach = solid.reach() + Fine2::new(room, room);
            Area::between(solid.center - reach, solid.center + reach)
        };
        let way = mover.haste(own.reach) * Fine::ratio(i64::from(STEPS) + 1, 1);
        area(own, way + solver::NEAR).meets(&area(other, Fine::ZERO)).then_some(sleeper)
    }

    /// Where the first of two parts has to be pushed if they meet, or nothing if that can be
    /// anywhere.
    fn up_of(&self, a: &Part, b: &Part) -> Option<Fine2> {
        let up = |part: &Part| part.solid(&self.solver.movers).along.left();
        match (a.is_platform, b.is_platform) {
            (_, true) => Some(up(b)),
            (true, false) => Some(-up(a)),
            (false, false) => None,
        }
    }

    /// Whether two solid parts stop each other, which a platform only does with what is above
    /// it. Tiles have been asked before.
    fn is_stopped(&self, a: &Part, b: &Part, grips: &[Grip]) -> bool {
        let is_held = Grip::is_any(grips, [a.object, b.object]);
        let is_over = |platform: &Part, other: &Part| {
            let is_open = !platform.is_platform || platform.block.is_some();
            is_open || self.lies_on(platform, &platform.outline(), other, is_held)
        };
        is_over(a, b) && is_over(b, a)
    }

    /// `form` is that of the platform, seen from its middle.
    fn lies_on(&self, platform: &Part, form: &Convex, other: &Part, is_held: bool) -> bool {
        let movers = &self.solver.movers;
        let (own, its) = (&movers[platform.mover], &movers[other.mover]);
        if its.falls_through {
            return false;
        }
        let (solid, other) = (platform.solid(movers), other.outline().placed(&other.solid(movers)));
        lies_on((&form.placed(&solid), own), solid.along.left(), (&other, its), is_held)
    }

    /// The tiles that parts could touch, each with the index of the part. A tile that
    /// is close to several parts is there for each of them. Maps do not touch each
    /// other.
    fn near_tiles(&self, maps: &[Map], grips: &[Grip]) -> Vec<(u32, Part)> {
        let Solver { movers, parts, .. } = &self.solver;
        let mut near = Vec::new();
        for map in maps {
            let Some(sheet) = map.sheet else { continue };
            let mut shapes = Shapes::new(map.tiles, sheet, map.size());
            let mover = self.mover_of(map.object);
            let has_platforms = sheet.forms.values().any(|form| form.is_platform());
            for (index, part) in (0..).zip(parts.iter()) {
                if part.mover == mover || !part.meets.agree(&map.meets) {
                    continue;
                }
                let solid = part.solid(movers);
                let way = solid.center - movers[mover].position;
                let haste = haste_of(&movers[part.mover], part.reach)
                    + haste_of(&movers[mover], way.length() + part.half.length());
                let reach = solid.reach() + Fine2::new(haste, haste);
                // What passes through a platform has to meet the tiles next to it as if there
                // were nothing in its cell.
                let is_loose = movers[part.mover].is_loose() || movers[mover].is_loose();
                let is_picky = has_platforms && part.is_solid && map.is_solid && is_loose;
                let is_held = is_picky && Grip::is_any(grips, [part.object, map.object]);
                let mut known = BTreeMap::new();
                let mut is_there = |cell: Cell| {
                    !is_picky
                        || *known
                            .entry(cell)
                            .or_insert_with(|| self.holds_at(map, cell, part, is_held))
                };
                for (cell, tile) in map.cells_near(solid.center, reach) {
                    if !is_there(cell) {
                        continue;
                    }
                    if let Some(block) = shapes.block(cell, tile, &mut is_there) {
                        let form = sheet.form(tile.number);
                        near.push((index, self.tile(map, cell, form, Some(block))));
                    }
                }
            }
        }
        near
    }

    /// Whether the tile in a cell stops this part. Only platforms can let it through.
    fn holds_at(&self, map: &Map, cell: Cell, part: &Part, is_held: bool) -> bool {
        let Some(tile) = map.tiles.cells.get(cell) else { return true };
        let form = map.sheet.and_then(|sheet| sheet.form(tile.number));
        if !form.is_some_and(TileForm::is_platform) {
            return true;
        }
        let Some(outline) = tile_outline(map, tile) else { return true };
        self.lies_on(&self.tile(map, cell, form, None), &outline, part, is_held)
    }
}

/// How far a mover can get in the small steps of a tick, for something that reaches
/// this far out, and in one more step, for what speeds up meanwhile. 1/10 is for what
/// stands still at first.
fn haste_of(mover: &Mover, reach: Fine) -> Fine {
    mover.haste(reach) * Fine::ratio(i64::from(STEPS) + 1, 1) + Fine::ratio(1, 10)
}

impl Part {
    /// Around all places where it can be in this tick, if it belongs to this mover.
    fn area(&self, mover: &Mover) -> Area {
        let solid = self.solid_of(mover);
        let haste = haste_of(mover, self.reach);
        let reach = solid.reach() + Fine2::new(haste, haste);
        Area::between(solid.center - reach, solid.center + reach)
    }
}

fn depth(objects: &Objects, id: EntityId) -> u32 {
    objects.parents(id).fold(0, |depth, _| depth + 1)
}

/// Half of the width and height of a collider with a form of its own.
fn half_of(collider: &Collider, place: &Place) -> Fine2 {
    let side = |size: Fx, scale: Fx| (Fine::from(size) * scale.into()).abs() * Fine::ratio(1, 2);
    Fine2::new(side(collider.size.x, place.scale.x), side(collider.size.y, place.scale.y))
}

/// Points, further away from the middle or closer to it.
fn stretched(points: &[Vec2], scale: Fine2) -> Vec<Fine2> {
    let point = |at: &Vec2| Fine2::new(Fine::from(at.x) * scale.x, Fine::from(at.y) * scale.y);
    points.iter().map(point).collect()
}

fn turn(angle: Angle) -> u32 {
    u32::from(angle.raw()) << 16
}

/// The closest angle.
fn angle(turn: u32) -> Angle {
    Angle::from_raw((turn.wrapping_add(1 << 15) >> 16) as u16)
}

fn mover(body: &Body, position: Fine2, turn: u32) -> Mover {
    Mover {
        position,
        turn,
        velocity: body.velocity.into(),
        spin: Fine::from(body.spin) * Fine::TURN * Fine::ratio(1, 360),
        lightness: Fine::ONE.over(body.weight.max(LIGHTEST).into()),
        turn_lightness: Fine::ZERO,
        gravity: body.gravity.into(),
        drag: body.drag.into(),
        bounce: body.bounce.clamp(Fx::ZERO, Fx::ONE).into(),
        along: Fine2::from_turn(turn),
        is_driven: false,
        falls_through: body.falls_through,
        calm: 0,
    }
}

/// How much further a body is to turn than to move, for each unit of weight.
/// It grows with the distance of its parts from the middle.
#[derive(Default)]
struct Spread {
    sum: Fine,
    /// The area of all parts.
    whole: Fine,
}

impl Spread {
    fn add(&mut self, part: &Part) {
        if let Some(form) = &part.convex {
            return self.add_form(part, form);
        }
        let area = part.half.x * part.half.y;
        let own = if part.is_round {
            part.half.x * part.half.x * Fine::ratio(1, 2)
        } else {
            part.half.dot(part.half) * Fine::ratio(1, 3)
        };
        self.sum += (own + part.offset.dot(part.offset)) * area;
        self.whole += area;
    }

    fn add_form(&mut self, part: &Part, form: &Convex) {
        // Like the areas of boxes, which are worked out from half of their sides.
        let quarter = Fine::ratio(1, 4);
        let Weight { area, lean, spread } = form.weight();
        let lean = lean.turned(Fine2::from_turn(part.turn));
        let further = part.offset.dot(part.offset) * area + part.offset.dot(lean + lean);
        self.sum += (spread + further) * quarter;
        self.whole += area * quarter;
    }

    fn value(&self) -> Fine {
        if self.sum == Fine::ZERO {
            // As if it were a box with sides of 1.
            return Fine::ratio(1, 6);
        }
        self.sum.over(self.whole)
    }
}

/// Returns whether it was stopped at the edge of the world just now.
fn write_back(
    mover: &Mover,
    id: EntityId,
    objects: &Objects,
    places: &mut Table<Place>,
    bodies: &mut Table<Body>,
) -> bool {
    let wanted = mover.position.to_vec();
    let position = Vec2::new(wanted.x.clamp(-EDGE, EDGE), wanted.y.clamp(-EDGE, EDGE));
    let angle = angle(mover.turn);
    // Objects around it may have moved as well, but it does not go with them.
    let now = objects.place(places, id);
    let outer = objects.parents(id).next().map(|parent| objects.place(places, parent));
    if let Some(place) = places.get_mut(id) {
        place.position = match outer {
            None => position,
            Some(outer) => {
                moved(place.position, outer.inner_distance(distance(now.position, position)))
            }
        };
        place.angle += angle - now.angle;
    }
    if let Some(body) = bodies.get_mut(id) {
        body.velocity = mover.velocity.to_vec();
        body.spin = (mover.spin * Fine::ratio(360, 1)).over(Fine::TURN).to_fx();
    }
    // One that lies there and pushes on was stopped before.
    let is_stopped = |wanted: Fx, stop: Fx, before: Fx| {
        wanted != stop && before.saturating_sub(stop).abs() > fx!(0.001)
    };
    is_stopped(wanted.x, position.x, now.position.x)
        || is_stopped(wanted.y, position.y, now.position.y)
}
