//! Remembers the colliders that stand still from one tick to the next.
//!
//! Most of what is in a level never moves. So physics only looks at a still collider if something
//! about it changed, or if something comes close to it. This saves time and nothing else: it is
//! no part of the state, a copy of a world begins without it, and each tick has the same result
//! with it and without it.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Table, Watch};

use super::areas::Area;
use super::inside::Inside;
use super::list::Marks;
use super::solver::{Mover, Part};
use super::squares::Squares;
use super::{Moving, Touch};
use crate::Objects;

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
    /// The touches of still colliders with each other, in the order of the two objects.
    pub touches: Vec<Touch>,
    /// What has to be looked at in the next tick even if nothing about it changes.
    restless: Vec<EntityId>,
    /// The maps with solid tiles.
    maps: Vec<EntityId>,
    /// What this tick changed: the places in the pool of all that is new here, and of all that
    /// is not here any more or was replaced.
    pub fresh: Marks,
    gone: Marks,
}

/// A collider that stands still.
struct Kept {
    /// Around all of its parts, with some room.
    area: Area,
    /// Each with the area around it alone.
    parts: Vec<(Area, Part)>,
}

/// The places in the pool that a tick has to look at.
pub struct Looked {
    pub marks: Marks,
    /// Whether these are all that have a collider.
    pub is_all: bool,
}

impl Still {
    /// What has to be looked at in this tick. Whatever changes from now on counts for the next
    /// one.
    pub fn begin(&mut self, world: &mut Moving, maps: Vec<EntityId>) -> (&mut Known, Looked) {
        let looked = self.known.as_mut().and_then(|known| known.looked(world, &maps));
        if looked.is_none() {
            self.known = None;
        }
        let known = self.known.get_or_insert_with(|| Known::new(world.objects));
        let looked = looked.unwrap_or_else(|| known.all(world));
        known.maps = maps;
        known.restless.clear();
        (known.fresh, known.gone) = (Marks::default(), Marks::default());
        known.watch(world);
        (known, looked)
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
            touches: Vec::new(),
            restless: Vec::new(),
            maps: Vec::new(),
            fresh: Marks::default(),
            gone: Marks::default(),
        }
    }

    fn watch(&self, world: &mut Moving) {
        world.objects.watch(&self.watch);
        world.place.watch(&self.watch);
        world.body.watch(&self.watch);
        world.collider.watch(&self.watch);
        world.touches.watch(&self.watch);
    }

    fn all(&self, world: &Moving) -> Looked {
        let colliders = world.collider.iter().map(|(id, _)| id);
        let mut marks = Marks::default();
        for id in colliders.chain(self.kept.iter().map(|(id, _)| id)) {
            marks.add(id.index());
        }
        Looked { marks, is_all: true }
    }

    /// Nothing, if what is known here may have nothing to do with this world.
    fn looked(&mut self, world: &Moving, maps: &[EntityId]) -> Option<Looked> {
        world.touches.changes(&self.watch)?;
        let mut marks = Marks::default();
        // A map can also lose its solid tiles, which is no change of anything asked for below.
        let lost_maps = self.maps.iter().filter(|map| !maps.contains(map));
        for id in self.restless.iter().chain(lost_maps) {
            marks.add(id.index());
        }
        let changes = [
            world.place.changes(&self.watch),
            world.collider.changes(&self.watch),
            world.body.changes(&self.watch),
        ];
        changes.iter().flatten().for_each(|changes| marks.add_all(changes));
        let marks = self.inside.follow(world.objects, &self.watch, marks)?;
        // A rule that goes through a whole table can change everything in it.
        let is_all = changes.iter().any(Option::is_none);
        Some(if is_all { self.all(world) } else { Looked { marks, is_all } })
    }

    /// The collider that was known at a place in the pool.
    pub fn at_index(&self, index: u32) -> Option<EntityId> {
        self.kept.at_index(index).map(|(id, _)| id)
    }

    /// Remembers a collider that stands still. Nothing happens if it is known the same way.
    pub fn keep(&mut self, id: EntityId, parts: Vec<Part>) {
        let is_same = |kept: &Kept| kept.parts.iter().map(|(_, part)| part).eq(&parts);
        if self.kept.get(id).is_some_and(is_same) {
            return;
        }
        self.forget(id);
        let mover = Mover::still();
        let parts: Vec<_> = parts.into_iter().map(|part| (part.area(&mover), part)).collect();
        let Some(area) = parts.iter().map(|(area, _)| *area).reduce(Area::with) else { return };
        self.squares.add(id, area);
        self.kept.set(id, Kept { area, parts });
        self.count += 1;
        self.fresh.add(id.index());
    }

    pub fn forget(&mut self, id: EntityId) {
        if let Some(Kept { area, .. }) = self.kept.remove(id) {
            self.squares.remove(id, &area);
            self.count -= 1;
            self.gone.add(id.index());
        }
    }

    /// Looks at a collider in the next tick too, whatever happens to it.
    pub fn look_again_at(&mut self, id: EntityId) {
        self.restless.push(id);
    }

    /// The parts of what stands still in one of these areas or close to what is fresh, in the
    /// order of the objects.
    pub fn parts_near(&self, areas: &[Area]) -> impl Iterator<Item = &(Area, Part)> {
        let mut near = Marks::default();
        let fresh = self.fresh.iter().filter_map(|index| self.kept.at_index(index));
        let fresh: Vec<&Area> = fresh.map(|(_, kept)| &kept.area).collect();
        // A question takes about as long as one more part to compare with.
        let is_quicker = (fresh.len() + areas.len()) as u32 > self.count;
        if is_quicker {
            self.kept.iter().for_each(|(id, _)| _ = near.add(id.index()));
        } else {
            // What is fresh is found in its own area.
            for area in fresh.into_iter().chain(areas) {
                self.squares.meeting(area, |id| _ = near.add(id.index()));
            }
        }
        let near: Vec<u32> = near.iter().collect();
        near.into_iter().filter_map(|index| self.kept.at_index(index)).flat_map(|(_, it)| &it.parts)
    }

    /// Whether somebody worked out before whether these two parts touch.
    pub fn is_known(&self, parts: [&Part; 2]) -> bool {
        parts.iter().all(|part| part.mover == 0 && !self.fresh.has(part.object.index()))
    }

    /// Takes over the new touches between what stands still. They are in the right order.
    pub fn take_over(&mut self, new: Vec<Touch>) {
        for touch in &mut self.touches {
            touch.is_new = false;
        }
        if !self.gone.is_empty() {
            let is_gone = |id: EntityId| self.gone.has(id.index());
            self.touches.retain(|touch| !is_gone(touch.object) && !is_gone(touch.other));
        }
        if !new.is_empty() {
            self.touches.extend(new);
            self.touches.sort_by_key(Touch::order);
        }
    }
}
