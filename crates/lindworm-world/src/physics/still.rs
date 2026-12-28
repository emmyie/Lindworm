//! Remembers the colliders that stand still from one tick to the next.
//!
//! Most of what is in a level never moves. So physics only looks at a still collider if something
//! about it changed, or if something comes close to it. This saves time and nothing else: it is
//! no part of the state, a copy of a world begins without it, and each tick has the same result
//! with it and without it.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Table, Watch};

use super::area::Area;
use super::inside::Inside;
use super::list::Marks;
use super::sleep::Asleep;
use super::solver::{Mover, Part};
use super::squares::Squares;
use super::tick::Memory;
use super::touches::Touches;
use super::world::World;
use crate::layers::Meets;
use crate::{Cells, Layers, Objects};

#[derive(Default)]
pub struct Still {
    /// Nothing before the first tick, and after something that nobody noted.
    known: Option<Known>,
}

pub struct Known {
    watch: Watch,
    inside: Inside,
    kept: Table<Kept>,
    /// How many of them there are.
    count: u32,
    squares: Squares,
    /// Whether this is the first tick, so that nothing was known before.
    pub is_first: bool,
    /// What stands still and touched something else like that for the first time in the last
    /// tick.
    pub first_touched: Vec<EntityId>,
    /// What has to be looked at in the next tick even if nothing about it changes.
    restless: Vec<EntityId>,
    /// The maps with solid tiles.
    maps: Vec<Land>,
    /// Where something solid came, went or changed in this tick.
    pub disturbed: Vec<Area>,
    /// The groups of sleeping bodies that hang on something, for all that a hinge of theirs
    /// belongs to or leads to.
    tied: Table<Vec<EntityId>>,
    /// The group of each collider and map that belongs to a sleeping body.
    inner: Table<EntityId>,
    /// Maps that fell asleep, whose touches are looked at once more in the next tick.
    pub laid: Vec<EntityId>,
    /// What this tick changed: the places in the pool of all that is new here, and of all that
    /// is not here any more or was replaced.
    pub fresh: Marks,
    pub gone: Marks,
    /// Not about what stands still, but it stays for as long.
    pub memory: Memory,
}

/// A map, the way it was in the last tick.
struct Land {
    object: EntityId,
    look: u64,
    cells: Cells,
    area: Option<Area>,
}

/// A collider that stands still, or belongs to a body that sleeps.
struct Kept {
    /// Around all of its parts, with some room.
    area: Area,
    /// Each with the area around it alone.
    parts: Vec<(Area, Part)>,
    /// Those of the collider.
    layers: Layers,
    meets: Layers,
}

impl Kept {
    fn meets(&self) -> Meets<'_> {
        Meets { layers: &self.layers, meets: &self.meets }
    }
}

/// The places in the pool that a tick has to look at.
pub struct Looked {
    pub marks: Marks,
    /// Whether these are all that physics has to do with.
    pub is_all: bool,
}

impl Still {
    /// Everything that is known, and what has to be looked at in this tick. Whatever changes from
    /// now on counts for the next one. A tick ends with [`Still::end`].
    pub fn begin(&mut self, world: &mut World, touches: &mut Touches) -> (Known, Looked) {
        let mut before = self.known.take();
        let looked = before.as_mut().and_then(|known| known.looked(world, touches));
        let mut known = match before.filter(|_| looked.is_some()) {
            Some(known) => Known { is_first: false, ..known },
            None => Known::new(&world.objects),
        };
        let looked = looked.unwrap_or_else(|| known.all(world, touches));
        known.restless.clear();
        known.disturbed.clear();
        (known.fresh, known.gone) = (Marks::default(), Marks::default());
        for id in core::mem::take(&mut known.laid) {
            known.fresh.add(id.index());
        }
        known.watch(world, touches);
        (known, looked)
    }

    pub fn end(&mut self, known: Known) {
        self.known = Some(known);
    }

    #[cfg(test)]
    pub(crate) fn retained(&self) -> Option<&Known> {
        self.known.as_ref()
    }
}

impl Known {
    fn new(objects: &Objects) -> Known {
        Known {
            watch: Watch::default(),
            inside: Inside::new(objects),
            kept: Table::new(),
            count: 0,
            squares: Squares::default(),
            is_first: true,
            first_touched: Vec::new(),
            restless: Vec::new(),
            maps: Vec::new(),
            disturbed: Vec::new(),
            tied: Table::new(),
            inner: Table::new(),
            laid: Vec::new(),
            fresh: Marks::default(),
            gone: Marks::default(),
            memory: Memory::default(),
        }
    }

    fn watch(&self, world: &mut World, touches: &mut Touches) {
        world.objects.watch(&self.watch);
        world.place.watch(&self.watch);
        world.body.watch(&self.watch);
        world.collider.watch(&self.watch);
        world.hinge.watch(&self.watch);
        world.rail.watch(&self.watch);
        touches.watch(&self.watch);
    }

    fn all(&self, world: &World, touches: &Touches) -> Looked {
        let mut marks = Marks::default();
        world.collider.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        world.hinge.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        world.rail.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        touches.asleep_in.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        self.kept.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        self.tied.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        self.inner.iter().for_each(|(id, _)| _ = marks.add(id.index()));
        Looked { marks, is_all: true }
    }

    /// Nothing, if what is known here may have nothing to do with this world.
    fn looked(&mut self, world: &World, touches: &Touches) -> Option<Looked> {
        touches.changes(&self.watch)?;
        let mut marks = Marks::default();
        // A map can also lose its solid tiles, which is no change of anything asked for below.
        let of_maps = self.maps.iter().map(|map| &map.object);
        let lost_maps = of_maps.filter(|map| !world.with_maps().any(|id| id == **map));
        for id in self.restless.iter().chain(lost_maps) {
            marks.add(id.index());
        }
        let changes = [
            world.place.changes(&self.watch),
            world.collider.changes(&self.watch),
            world.body.changes(&self.watch),
            world.hinge.changes(&self.watch),
            world.rail.changes(&self.watch),
        ];
        changes.iter().flatten().for_each(|changes| marks.add_all(changes));
        let marks = self.inside.follow(&world.objects, &self.watch, marks)?;
        // A rule that goes through a whole table can change everything in it.
        let is_all = changes.iter().any(Option::is_none);
        Some(if is_all { self.all(world, touches) } else { Looked { marks, is_all } })
    }

    /// The collider that was known at a place in the pool.
    pub fn at_index(&self, index: u32) -> Option<EntityId> {
        self.kept.at_index(index).map(|(id, _)| id)
    }

    /// Remembers a collider that stands still. Nothing happens if it is known the same way.
    pub fn keep(&mut self, id: EntityId, parts: Vec<Part>, meets: Meets) {
        let is_same = |kept: &Kept| {
            kept.meets() == meets && kept.parts.iter().map(|(_, part)| part).eq(&parts)
        };
        if self.kept.get(id).is_some_and(is_same) {
            return;
        }
        self.forget(id);
        let mover = Mover::still();
        let parts: Vec<_> = parts.into_iter().map(|part| (part.area(&mover), part)).collect();
        let Some(area) = parts.iter().map(|(area, _)| *area).reduce(Area::with) else { return };
        self.squares.add(id, area);
        self.disturb(area, &parts);
        let (layers, meets) = (meets.layers.clone(), meets.meets.clone());
        self.kept.set(id, Kept { area, parts, layers, meets });
        self.count += 1;
        self.fresh.add(id.index());
    }

    pub fn forget(&mut self, id: EntityId) {
        if let Some(Kept { area, parts, .. }) = self.kept.remove(id) {
            self.disturb(area, &parts);
            self.squares.remove(id, &area);
            self.count -= 1;
            self.gone.add(id.index());
        }
    }

    /// Forgets something that is no wall any more. What belongs to a sleeping body stays.
    pub fn forget_wall(&mut self, id: EntityId) {
        let mut parts = self.kept.get(id).into_iter().flat_map(|kept| &kept.parts);
        if parts.any(|(_, part)| part.sleeper.is_none()) {
            self.forget(id);
        }
    }

    /// Only walls can keep something asleep.
    fn disturb(&mut self, area: Area, parts: &[(Area, Part)]) {
        if parts.iter().any(|(_, part)| part.is_wall()) {
            self.disturbed.push(area);
        }
    }

    /// Finds out where maps are not what they were in the last tick.
    pub fn follow_maps(&mut self, world: &World) {
        let mut old = core::mem::take(&mut self.maps);
        for map in world.walls() {
            let (object, look) = (map.object, map.look());
            let known = old.iter().position(|land| land.object == object && land.look == look);
            let known = known.map(|place| old.swap_remove(place));
            let cells = map.cells();
            match &known {
                Some(land) => {
                    let changed = cells.differing(&land.cells);
                    let areas = changed.map(|[low, high]| map.area_of(low, high, &Mover::still()));
                    self.disturbed.extend(areas);
                }
                None => self.disturbed.extend(map.area(&Mover::still())),
            }
            // It is only needed once the map is gone, and can then be larger than the map.
            let area = map.wide_area(&Mover::still());
            self.maps.push(Land { object, look, cells: cells.clone(), area });
        }
        self.disturbed.extend(old.iter().filter_map(|land| land.area));
    }

    /// Calls `found` for the body of each sleeping collider in this area, some of them several
    /// times.
    pub fn sleepers_near(&self, area: &Area, mut found: impl FnMut(EntityId)) {
        self.squares.meeting(area, |id| {
            let parts = self.kept.get(id).into_iter().flat_map(|kept| &kept.parts);
            parts.filter_map(|(_, part)| part.sleeper).take(1).for_each(&mut found);
        });
    }

    /// Calls `found` for everything without a body that could hold this part.
    /// `meets` is that of its collider.
    pub fn walls_near(&self, part: &Part, meets: Meets, mut found: impl FnMut(EntityId)) {
        let area = part.area(&Mover::still());
        self.squares.meeting(&area, |id| {
            let Some(kept) = self.kept.get(id) else { return };
            let is_near = |(its, wall): &(Area, Part)| wall.is_wall() && its.meets(&area);
            if kept.parts.iter().any(is_near) && kept.meets().agree(meets) {
                found(id);
            }
        });
    }

    /// Notes what a group of sleeping bodies hangs on, and what belongs to it.
    pub fn tie(&mut self, group: EntityId, asleep: &Asleep) {
        for id in ends(asleep) {
            let mut groups = self.tied.remove(id).unwrap_or_default();
            groups.push(group);
            self.tied.set(id, groups);
        }
        asleep.colliders.iter().for_each(|id| self.inner.set(*id, group));
    }

    pub fn untie(&mut self, group: EntityId, asleep: &Asleep) {
        for id in ends(asleep) {
            let Some(mut groups) = self.tied.remove(id) else { continue };
            groups.retain(|other| *other != group);
            if !groups.is_empty() {
                self.tied.set(id, groups);
            }
        }
        asleep.colliders.iter().for_each(|id| _ = self.inner.remove(*id));
    }

    /// The groups to have a look at if something about this place in the pool changed.
    pub fn groups_at(&self, index: u32) -> impl Iterator<Item = EntityId> {
        let tied = self.tied.at_index(index).into_iter().flat_map(|(_, groups)| groups);
        tied.chain(self.inner.at_index(index).map(|(_, group)| group)).copied()
    }

    /// Looks at a collider in the next tick too, whatever happens to it.
    pub fn look_again_at(&mut self, id: EntityId) {
        self.restless.push(id);
    }

    /// Whether it is quicker to take everything than to ask so many times what is near.
    pub fn is_quicker_to_take_all(&self, times: u32) -> bool {
        // What has to be asked about is often close together, and each answer then names all
        // of the crowd. A quarter of everything in questions costs more than everything once.
        let questions = self.fresh.iter().count() as u32 + times;
        questions.saturating_mul(4) >= self.count
    }

    /// Calls `found` for the places in the pool of all that stands still in an area, some of them
    /// several times.
    pub fn places_near(&self, area: &Area, mut found: impl FnMut(u32)) {
        self.squares.meeting(area, |id| found(id.index()));
    }

    /// The places of all that stands still close to what is fresh, or of all there is.
    pub fn fresh_places(&self, is_all: bool) -> Marks {
        let mut near = Marks::default();
        if is_all {
            self.kept.iter().for_each(|(id, _)| _ = near.add(id.index()));
        } else {
            // What is fresh is found in its own area.
            let fresh = self.fresh.iter().filter_map(|index| self.kept.at_index(index));
            fresh.for_each(|(_, kept)| self.places_near(&kept.area, |place| _ = near.add(place)));
        }
        near
    }

    /// The parts of what stands still at these places, in the order of the objects.
    pub fn parts_at(&self, places: &Marks) -> impl Iterator<Item = &(Area, Part)> {
        places.iter().filter_map(|index| self.kept.at_index(index)).flat_map(|(_, it)| &it.parts)
    }

    /// Whether it is new among what stands still, or other than it was.
    pub fn is_fresh(&self, id: EntityId) -> bool {
        self.fresh.has(id.index())
    }

    /// Whether somebody worked out before whether these two parts touch.
    pub fn is_known(&self, parts: [&Part; 2]) -> bool {
        // What holds a sleeping body is a part of its sleep. If it is something new, it wakes.
        let is_held = parts.iter().all(|part| part.is_solid)
            && parts.iter().any(|part| part.sleeper.is_some());
        let is_old = |part: &Part| is_held || !self.fresh.has(part.object.index());
        parts.iter().all(|part| part.mover == 0 && is_old(part))
    }
}

/// What the hinges of a group belong to and lead to.
fn ends(asleep: &Asleep) -> impl Iterator<Item = EntityId> {
    asleep.holds.iter().flat_map(|hold| core::iter::once(hold.object).chain(hold.to))
}

#[cfg(test)]
mod tests {
    extern crate self as lindworm;

    use lindworm_sim::{Fx, Game, Tick, Vec2, fx, vec2};

    use super::*;
    use crate::{Body, Collider, Pad, Place};

    lindworm::project! {
        components {}
        systems { lindworm::physics }
    }

    fn add(world: &mut World, place: Vec2, size: Vec2) -> EntityId {
        let id = world.objects.add("it");
        world.place.set(id, Place::at(place));
        world.collider.set(id, Collider { size, ..Collider::default() });
        id
    }

    /// Runs a tick. Returns whether the next one looks at something even if nothing changes.
    fn is_restless(world: &mut World) -> bool {
        let tick = Tick { number: world.tick, inputs: &[Pad::default()] };
        World::SYSTEMS.iter().for_each(|system| (system.run)(world, &tick));
        !world.__index.still.known.as_ref().unwrap().restless.is_empty()
    }

    /// Nobody would notice otherwise, because looking at too much only takes time.
    #[test]
    fn nobody_looks_at_what_sleeps() {
        let mut world = World::empty(0);
        add(&mut world, vec2!(0, -1), vec2!(900, 2));
        for number in 0..50 {
            let id = add(&mut world, Vec2::new(Fx::int(2 * number), fx!(0.5)), vec2!(1, 1));
            world.body.set(id, Body::default());
        }
        assert!(is_restless(&mut world));
        (0..60).for_each(|_| _ = is_restless(&mut world));
        assert!(!is_restless(&mut world));
    }
}
