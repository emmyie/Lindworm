//! One tick, from the tables of the world and back to them.
//!
//! Each step looks at many things that do not depend on each other. They are cut into blocks of a
//! fixed size, and several threads go through these. What comes out is put together in the order
//! of the blocks, so that it is the same with any number of threads.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec::Vec;
use core::mem::take;
use core::ops::Range;

use lindworm_crew::each_block;
use lindworm_sim::{Angle, EntityId, Fx, Table, Vec2, fx};

use super::area::Area;
use super::fine::{Fine, Fine2};
use super::hung;
use super::joint::{self, Limit, Motor, Pin};
use super::list::{List, Marks, at};
use super::map::Map;
use super::parts::{Owner, Spread, Tiling, each_part, still_parts};
use super::rope::{Cord, End, Line, Of};
use super::solver::{Mover, Part, Solver};
use super::still::{Known, Looked};
use super::touches::{Exact, Hold, HoldKind, Met, Touch, Touches};
use super::world::{Own, Tied, World};
use super::{Moving, angle, sleep, steps, turn};
use crate::blocks::{distance, moved};
use crate::resting::Resting;
use crate::think::some_of;
use crate::{Body, Hinge, Log, Objects, Place, Rail, Rope};

/// Bodies stop this far from the middle of the world. Up to here, two of their
/// positions can always be subtracted. The length of the difference can still be
/// too large for an `Fx`.
const EDGE: Fx = fx!(1000000000);

const LIGHTEST: Fx = fx!(0.01);

/// Two directions with an angle of less than about 14 degrees between them count as one.
const SAME_WAY: Fine = Fine::ratio(97, 100);

/// This many colliders are worth a thread of their own when they are looked up.
const COLLIDERS: u32 = 256;
/// The same for making their parts.
const FORMS: u32 = 128;
/// The same for places that can have a body.
const PLACES: u32 = 512;

fn radians(degrees: Fx) -> Fine {
    Fine::from(degrees) * Fine::TURN.over(Fine::ratio(360, 1))
}

/// Where a hinge stops. Ends a full turn apart are the same place, so a little is left between
/// them to tell them apart. A span wider than that is narrowed to it, also when a rule asks for
/// more than a full turn, which the editor cannot set.
fn hinge_ends(hinge: &Hinge) -> [Fine; 2] {
    let ends = [hinge.lowest, hinge.highest].map(radians);
    let [low, high] = [ends[0].min(ends[1]), ends[0].max(ends[1])];
    let too_wide = high - low - radians(fx!(356));
    let less = too_wide.max(Fine::ZERO) * Fine::ratio(1, 2);
    [low + less, high - less]
}

/// What a hinge or a rail asks for, in the same form.
struct Wanted {
    object: EntityId,
    kind: HoldKind,
    to: Option<EntityId>,
    at: Vec2,
    spring: Fx,
    /// Which way the line of a rail goes, in radians.
    line: Option<Fine>,
    /// The ends, in radians or units from where it started.
    limit: Option<[Fine; 2]>,
    /// Its speed, and the most that it pushes in a small step.
    motor: Option<[Fine; 2]>,
}

impl Wanted {
    fn hinge(object: EntityId, hinge: &Hinge) -> Wanted {
        let force = hinge.motor_force;
        let motor = [radians(hinge.motor_speed), joint::most_of(force)];
        Wanted {
            object,
            kind: HoldKind::Hinge,
            to: hinge.to,
            at: hinge.at,
            spring: hinge.spring,
            line: None,
            limit: hinge.limited.then(|| hinge_ends(hinge)),
            motor: (force > Fx::ZERO).then_some(motor),
        }
    }

    fn rail(object: EntityId, rail: &Rail) -> Wanted {
        let ends: [Fine; 2] = [rail.lowest, rail.highest].map(Fine::from);
        let motor = [rail.motor_speed.into(), joint::most_of(rail.motor_force)];
        Wanted {
            object,
            kind: HoldKind::Rail,
            to: rail.to,
            at: rail.at,
            spring: rail.spring,
            line: Some(radians(rail.direction)),
            limit: rail.limited.then_some([ends[0].min(ends[1]), ends[0].max(ends[1])]),
            motor: (rail.motor_force > Fx::ZERO).then_some(motor),
        }
    }
}

/// Everything that a tick works with. It borrows nothing, so that several threads can look at it.
pub struct Tick {
    pub world: World,
    pub touches: Touches,
    pub known: Known,
    /// What moves without a body.
    drives: Vec<(EntityId, Mover)>,
    /// The colliders of all that moves, in the order of the objects.
    pub moving: Vec<Own>,
    pub solver: Solver,
    /// Around each of the parts of the solver, before those of tiles.
    pub areas: List<Area>,
    /// Each body and its mover, outer objects first.
    pub bodies: Vec<(EntityId, u32)>,
    /// The movers of bodies, and of everything else that moves.
    pub movers: Table<u32>,
    /// The parts of the points of solid ropes, until the parts are gathered.
    links: Vec<(Area, Part)>,
}

pub fn advance(mut moving: Moving) {
    let mut world = World::take(&mut moving);
    let mut touches = take(moving.touches);
    let (mut known, looked) = moving.index.still.begin(&mut world, &mut touches);
    for index in looked.marks.iter() {
        let now = world.collider.at_index(index).map(|(id, _)| id);
        if let Some(gone) = known.at_index(index).filter(|old| now != Some(*old)) {
            known.forget(gone);
        }
    }
    let (world, colliders) = looked_up(world, &looked.marks);
    let mut tick = Tick::new(world, touches, known);
    tick.settle(colliders, &looked);
    tick.known.follow_maps(&tick.world);
    let woken = sleep::wake_changed(&mut tick, &looked, moving.resting);
    tick.join(woken);
    tick.lay_down();

    let (tick, holds, found) = loop {
        tick = tick.find_bodies();
        tick.string(moving.resting);
        tick = tick.gather();
        let holds = tick.hang();
        let (now, found, hit) = tick.find_overlaps(&holds);
        tick = now;
        if hit.is_empty() {
            break (tick, holds, found);
        }
        // Once more, as if these had been awake from the start. What just woke has no speed, so
        // it wakes nothing else.
        let hit = hit.into_iter().filter_map(|body| tick.touches.group_of(body)).collect();
        sleep::rouse(&tick.touches, moving.resting, &hit);
        let woken = sleep::wake(&mut tick.touches, &mut tick.known, &hit);
        tick.join(woken);
        tick.lay_down();
    };
    let mut tick = tick.spread().find_pairs(&holds, found);
    tick.brace_links();
    tick.solve(holds);

    let is_calm = sleep::count_calm(&mut tick, moving.resting);
    let groups = is_calm.then(|| sleep::groups(&tick)).filter(|(_, count)| *count > 0);
    tick.take_exact();
    tick.take_touches();
    let mut tick = tick.write_back(moving.log);
    // The holds that the pins were made from, before waking adds more and sorts them, so that
    // fall_asleep can match them up by position.
    let pin_holds = core::mem::take(&mut tick.touches.holds);
    tick.wake_touched();
    if let Some(groups) = groups {
        sleep::fall_asleep(&mut tick, groups, moving.resting, pin_holds);
    } else {
        // Nothing falls asleep, so the holds go on as they were, after what waking added.
        tick.touches.holds.extend(pin_holds);
        tick.touches.holds.sort_by_key(|hold| (hold.object, hold.kind));
    }
    tick.forget_movers();
    let Tick { world, touches, mut known, .. } = tick;
    known.memory = Memory {
        moving: emptied(tick.moving),
        solver: tick.solver.trimmed(),
        areas: tick.areas.trimmed(),
        bodies: tick.bodies,
        movers: tick.movers,
    };
    world.put_back(&mut moving);
    *moving.touches = touches;
    moving.index.still.end(known);
}

/// What a tick leaves for the next one: the shapes of tiles, and otherwise only memory. Getting it
/// anew in every tick takes longer than most of what is done with it.
#[derive(Default)]
pub struct Memory {
    moving: Vec<Own>,
    solver: Solver,
    areas: List<Area>,
    bodies: Vec<(EntityId, u32)>,
    movers: Table<u32>,
}

/// The colliders at some places in the pool, in blocks.
fn looked_up(world: World, marks: &Marks) -> (World, Vec<Vec<Own>>) {
    let ids = marks.iter().filter_map(|index| world.collider.at_index(index));
    let ids: List<EntityId> = ids.map(|(id, _)| id).collect();
    let count = ids.count();
    let ((world, _), found) = each_block((world, ids), count, COLLIDERS, |(world, ids), some| {
        some.map(|number| world.own(ids[number])).collect()
    });
    (world, found)
}

impl Tick {
    fn new(world: World, touches: Touches, mut known: Known) -> Tick {
        let Memory { moving, solver, areas, bodies, movers } = take(&mut known.memory);
        let (drives, links) = (Vec::new(), Vec::new());
        Tick { world, touches, known, drives, moving, solver, areas, bodies, movers, links }
    }

    /// The mover that an object is a part of: its own, or that of the closest
    /// object around it. 0 if there is none, or if it sleeps.
    pub fn mover_of(&self, id: EntityId) -> u32 {
        let mut around = core::iter::once(id).chain(self.world.objects.parents(id));
        let mover = around.find_map(|id| {
            if self.touches.is_asleep(id) { Some(0) } else { self.movers.get(id).copied() }
        });
        mover.unwrap_or(0)
    }

    /// The sleeping body that an object belongs to.
    pub fn sleeper_of(&self, id: EntityId) -> Option<EntityId> {
        if self.touches.asleep_in.places() == 0 {
            return None;
        }
        let mut around = core::iter::once(id).chain(self.world.objects.parents(id));
        around.find(|id| self.touches.is_asleep(*id))
    }

    /// Calls `found` for each part of a collider that belongs to this mover.
    fn each_part(&self, own: &Own, mover: u32, found: impl FnMut(Part)) {
        let collider = &self.world.collider[own.id];
        // Something that only notices touches is where it is now, and pushes nothing.
        let is_still = !collider.solid && self.solver.movers[mover].is_driven;
        let mover = if is_still { 0 } else { mover };
        let owner: Owner = (mover, &self.solver.movers[mover]);
        each_part(own.id, collider, &own.place, owner, found);
    }

    /// Remembers what stands still, and forgets what does not any more, before anybody asks what
    /// sleeps on it. Notes all other colliders that a tick has to look at, and the movers of
    /// everything without a body that a tween or a rule moved.
    fn settle(&mut self, colliders: Vec<Vec<Own>>, looked: &Looked) {
        let walls: Vec<Map> = self.world.walls().collect();
        let is_free = |own: &&Own| own.body.is_none() && self.world.collider[own.id].solid;
        let free = colliders.iter().flatten().filter(is_free).map(|own| (own.id, &own.place));
        let free = free.chain(walls.iter().map(|map| (map.object, &map.place)));
        let free: BTreeMap<EntityId, &Place> = free.collect();
        self.touches.driven.go_on(&free, (!looked.is_all).then_some(&looked.marks));
        let drives = self.touches.driven.iter().filter_map(|drive| {
            let place = free.get(&drive.object)?;
            Some((drive.object, drive.mover(place.position.into(), turn(place.angle))))
        });
        self.drives = drives.collect();
        // Shape numbers must stay valid through every phase of a tick. Forget last tick's
        // cache only now, before dropping the parts that contain its numbers.
        self.solver.shapes.begin(&self.world.scenes);
        self.solver.clear();
        self.add_drives();
        for own in colliders.into_iter().flatten() {
            if own.body.is_some() {
                self.known.forget_wall(own.id);
                self.moving.push(own);
                continue;
            }
            // Nothing that it is inside of has a body, so nothing sleeps either.
            let mut around = core::iter::once(own.id).chain(self.world.objects.parents(own.id));
            let mover = around.find_map(|id| self.movers.get(id).copied()).unwrap_or(0);
            let mut parts = Vec::new();
            self.each_part(&own, mover, |part| parts.push(part));
            let is_driven = parts.iter().any(|part| part.mover != 0);
            if is_driven || self.world.is_in_ring(own.id) {
                self.known.look_again_at(own.id);
            }
            if is_driven {
                self.known.forget_wall(own.id);
                self.moving.push(own);
            } else {
                self.known.keep(own.id, parts, self.world.collider[own.id].meets());
            }
        }
    }

    /// Adds what moves without a body.
    fn add_drives(&mut self) {
        for (id, mover) in &self.drives {
            self.movers.set(*id, self.solver.movers.push(mover.clone()));
        }
    }

    /// Adds the colliders of what just woke. One whose body is gone stands still, and has been
    /// looked at because of that.
    fn join(&mut self, woken: Vec<EntityId>) {
        let moving = &mut self.moving;
        let is_new = |id: &EntityId| moving.binary_search_by_key(id, |own| own.id).is_err();
        let is_there = |id: &EntityId| self.world.collider.has(*id);
        let new = woken.into_iter().filter(is_new).filter(is_there).map(|id| self.world.own(id));
        let new: Vec<Own> = new.filter(|own| own.body.is_some()).collect();
        if !new.is_empty() {
            moving.extend(new);
            moving.sort_by_key(|own| own.id);
        }
    }

    /// Keeps only what moves. All that belongs to a sleeping body stands still.
    fn lay_down(&mut self) {
        let Tick { world, touches, known, moving, .. } = self;
        moving.retain(|own| {
            let sleeper = own.body.filter(|body| touches.is_asleep(*body));
            if sleeper.is_none() || world.is_in_ring(own.id) {
                known.look_again_at(own.id);
            }
            if sleeper.is_some() {
                let collider = &world.collider[own.id];
                let mut parts = still_parts(own.id, collider, &own.place);
                parts.iter_mut().for_each(|part| part.sleeper = sleeper);
                known.keep(own.id, parts, collider.meets());
            } else {
                known.forget(own.id);
            }
            sleeper.is_none()
        });
    }

    /// All bodies that are awake and what else moves, without their colliders.
    fn find_bodies(self) -> Tick {
        let count = self.world.body.places();
        let (mut tick, found) = each_block(self, count, PLACES, Tick::bodies_at);
        tick.solver.clear();
        tick.forget_movers();
        let is_any_nested = found.iter().any(|(_, is_nested)| *is_nested);
        for (id, mover) in found.into_iter().flat_map(|(bodies, _)| bodies) {
            let number = tick.solver.movers.push(mover);
            tick.movers.set(id, number);
            tick.bodies.push((id, number));
        }
        if is_any_nested {
            let objects = &tick.world.objects;
            tick.bodies.sort_by_cached_key(|(id, _)| (depth(objects, *id), *id));
        }
        tick.add_drives();
        tick
    }

    /// The table keeps its memory.
    fn forget_movers(&mut self) {
        let drives = self.drives.iter().map(|(id, _)| *id);
        for id in self.bodies.drain(..).map(|(id, _)| id).chain(drives) {
            self.movers.remove(id);
        }
    }

    /// Those of them at some places in the pool, and whether any is inside of something.
    fn bodies_at(&self, places: Range<u32>) -> (Vec<(EntityId, Mover)>, bool) {
        let World { objects, place, body, .. } = &self.world;
        // Both are in the order of the objects.
        let exact = &self.touches.exact;
        let first = exact.partition_point(|exact| exact.object.index() < places.start);
        let mut exact = exact.iter().skip(first).peekable();
        let (mut found, mut is_nested) = (Vec::new(), false);
        for (id, body) in places.filter_map(|index| body.at_index(index)) {
            if !place.has(id) || self.touches.is_asleep(id) {
                continue;
            }
            let place = objects.place(place, id);
            while exact.next_if(|exact| exact.object < id).is_some() {}
            let known = exact.peek().filter(|exact| exact.object == id);
            // Rules may have moved it since.
            let known = known.filter(|exact| {
                exact.position.to_vec() == place.position && angle(exact.turn) == place.angle
            });
            let (position, turn, calm) = known
                .map_or((place.position.into(), turn(place.angle), 0), |it| {
                    (it.position, it.turn, it.calm)
                });
            found.push((id, Mover { calm, ..mover(body, position, turn) }));
            is_nested |= objects.parents(id).next().is_some();
        }
        (found, is_nested)
    }

    /// Makes the parts of everything that moves, and of what stands still close to it. All parts
    /// are in the order of their objects.
    fn gather(self) -> Tick {
        let count = self.moving.len() as u32;
        let is_all_near = self.known.is_quicker_to_take_all(count);
        let (mut tick, formed) = each_block(self, count, FORMS, move |tick, some| {
            let mut formed = Formed::with_room(some.end - some.start);
            for own in some_of(&tick.moving, some) {
                tick.each_part(own, tick.mover_of(own.id), |part| {
                    let area = part.area(&tick.solver.movers[part.mover]);
                    if !is_all_near {
                        tick.known.places_near(&area, |place| formed.near.push(place));
                    }
                    formed.areas.push(area);
                    formed.parts.push(part);
                });
            }
            formed
        });
        let mut near = tick.known.fresh_places(is_all_near);
        let of_maps = tick.world.maps().map(|map| (tick.mover_of(map.object), map));
        // Also what is around a map that just fell asleep.
        let is_looked_at = |mover: u32, map: EntityId| {
            mover != 0 || tick.known.is_fresh(map) && tick.sleeper_of(map).is_some()
        };
        for (mover, map) in of_maps.filter(|(mover, map)| is_looked_at(*mover, map.object)) {
            if let Some(area) = map.wide_area(&tick.solver.movers[mover]) {
                tick.known.places_near(&area, |place| _ = near.add(place));
            }
        }
        formed.iter().flat_map(|formed| &formed.near).for_each(|place| _ = near.add(*place));
        let links = take(&mut tick.links);
        for (area, _) in links.iter().filter(|_| !is_all_near) {
            tick.known.places_near(area, |place| _ = near.add(place));
        }
        let Tick { known, areas, solver, .. } = &mut tick;
        areas.clear();
        if near.is_empty() && links.is_empty() {
            // Nothing comes in between, so the parts go over as they are.
            for mut formed in formed {
                areas.append(&mut formed.areas);
                solver.parts.append(&mut formed.parts);
            }
            return tick;
        }
        let formed = formed.into_iter().flat_map(|it| it.areas.into_iter().zip(it.parts));
        let mut moving = by_object(formed, links).peekable();
        let mut add = |(area, part): (Area, Part)| {
            areas.push(area);
            solver.parts.push(part);
        };
        for (area, part) in known.parts_at(&near) {
            while let Some(own) = moving.next_if(|(_, own)| own.object < part.object) {
                add(own);
            }
            add((*area, part.clone()));
        }
        moving.for_each(add);
        tick
    }

    /// Works out how easily each body turns, from all that belongs to it.
    fn spread(self) -> Tick {
        let count = self.solver.parts.count();
        let (mut tick, found) = each_block(self, count, PLACES, |tick, some| {
            let parts = some.map(|number| &tick.solver.parts[number]);
            // What has no body is never turned.
            let turned = parts.filter(|part| part.is_solid && part.mover != 0);
            let spread = |part: &Part| {
                let mut spread = Spread::default();
                spread.add(part);
                (part.mover, spread)
            };
            turned.map(spread).collect::<Vec<_>>()
        });
        // All bodies at once, so that the parts are only gone through once.
        let mut spreads: List<Spread> =
            tick.solver.movers.iter().map(|_| Spread::default()).collect();
        for (mover, spread) in found.into_iter().flatten() {
            spreads[mover].join(&spread);
        }
        tick.spread_maps(&mut spreads);
        for (id, index) in &tick.bodies {
            if !tick.world.body[*id].upright {
                let mover = &mut tick.solver.movers[*index];
                mover.turn_lightness = mover.lightness.over(spreads[*index].value());
            }
        }
        tick
    }

    /// Adds the tiles of maps that have a body.
    fn spread_maps(&self, spreads: &mut List<Spread>) {
        for map in self.world.maps() {
            let number = self.mover_of(map.object);
            let mover = &self.solver.movers[number];
            let Some(sheet) = map.sheet.filter(|_| mover.is_loose()) else { continue };
            let tiling = Tiling::new(&map, (number, mover), None);
            for (cell, tile) in map.cells().iter() {
                let form = sheet.form(tile.number);
                if form.is_some() {
                    // As if all of it were solid, which is close enough for turning.
                    spreads[number].add(&tiling.part(cell, form, None));
                }
            }
        }
    }

    /// Adds the hinges and rails. The first tick with one decides where it holds.
    fn hang(&mut self) -> Vec<Hold> {
        let hinges = self.world.hinge.iter().filter(|(_, hinge)| !hinge.broken);
        let rails = self.world.rail.iter().filter(|(_, rail)| !rail.broken);
        let mut wanted: Vec<Wanted> = hinges.map(|(id, hinge)| Wanted::hinge(id, hinge)).collect();
        wanted.extend(rails.map(|(id, rail)| Wanted::rail(id, rail)));
        wanted.sort_by_key(|one| (one.object, one.kind));
        let mut holds = Vec::new();
        for one in wanted {
            holds.extend(self.hold(one));
        }
        holds
    }

    fn hold(&mut self, wanted: Wanted) -> Option<Hold> {
        let World { objects, place, .. } = &self.world;
        let Wanted { object, kind, to, at, .. } = wanted;
        // Once the other object is gone, it holds nothing.
        if to.is_some_and(|to| to == object || objects.get(to).is_none()) {
            return None;
        }
        let own = objects.place(place, object);
        let other = to.map(|to| objects.place(place, to)).unwrap_or_default();
        let hold = hung::kept(&self.touches.holds, object, kind, to, at).cloned();
        let hold = hold.unwrap_or_else(|| {
            let point = other.inner_point(own.point(at));
            let angle = own.angle - other.angle;
            let (push, others) = (Fine2::ZERO, [Fine::ZERO; 3]);
            Hold { object, kind, to, at, point, angle, push, others }
        });
        let movers = [self.mover_of(object), to.map_or(0, |to| self.mover_of(to))];
        if movers[0] == movers[1] {
            return None;
        }
        let [a, b] = movers.map(|mover| &self.solver.movers[mover]);
        let points = [a.inner(own.point(at).into()), b.inner(other.point(hold.point).into())];
        // Angles and the line are about the objects, and the solver about the movers.
        let own_turn = turn(own.angle).wrapping_sub(a.turn);
        let other_turn = turn(other.angle).wrapping_sub(b.turn);
        let rest = turn(hold.angle).wrapping_add(other_turn).wrapping_sub(own_turn);
        let line = wanted.line.map(|way| {
            let turned = turn(other.angle).wrapping_add(way.to_turn());
            Fine2::from_turn(turned.wrapping_sub(b.turn))
        });
        let [driven, low, high] = hold.others;
        let motor = wanted.motor.map(|[speed, most]| Motor { speed, most, push: driven });
        let limit = wanted.limit.map(|[low_end, high_end]| Limit {
            low: low_end,
            high: high_end,
            pushes: [low, high],
        });
        let (spring, push, load) = (wanted.spring.into(), hold.push, Fine::ZERO);
        self.solver.pins.push(Pin { movers, points, rest, spring, line, motor, limit, push, load });
        Some(hold)
    }

    /// Adds the ropes, but those that rest.
    fn string(&mut self, resting: &Resting) {
        let ropes = self.world.rope.iter();
        let ropes = ropes.filter(|(id, rope)| !resting.rests_rope(*id, rope.to));
        let lines = ropes.filter_map(|(id, rope)| self.line(id, rope));
        let mut lines: Vec<Line> = lines.collect();
        let mut parts = Vec::new();
        for line in lines.iter_mut().filter(|line| line.is_solid) {
            self.link(line, &mut parts);
        }
        self.solver.ropes.extend(lines);
        self.links = parts;
    }

    /// Makes movers for the points of a solid rope, with the parts that other things meet.
    fn link(&mut self, line: &mut Line, parts: &mut Vec<(Area, Part)>) {
        let Some(rope) = self.world.rope.get(line.object) else { return };
        let radius = (Fine::from(rope.width) * Fine::ratio(1, 2)).max(Fine::ratio(1, 8));
        let mut points = line.loose_points();
        if line.cord.is_odd {
            points.reverse();
        }
        for (point, is_met) in points {
            let number = self.solver.movers.push(line.mover(point));
            line.links[point] = number;
            if is_met {
                let part = Part::link(line.object, number, radius, point + 1);
                parts.push((part.area(&self.solver.movers[number]), part));
            }
        }
    }

    /// A point of a solid rope that something heavy may touch is as hard to push as an eighth
    /// of that thing, or it would sink through the rope. The point is not pulled down any more
    /// for it, so the rope does not hang lower.
    fn brace_links(&mut self) {
        let Solver { movers, parts, pairs, .. } = &mut self.solver;
        for pair in pairs.iter().filter(|pair| pair.is_solid) {
            let [a, b] = pair.parts.map(|part| &parts[part]);
            let (point, other) = match (a.link, b.link) {
                (0, 0) => continue,
                (0, _) => (b.mover, a.mover),
                _ => (a.mover, b.mover),
            };
            let braced = movers[other].lightness.times(Fine::ratio(8, 1));
            let point = &mut movers[point];
            if braced > Fine::ZERO && braced < point.lightness {
                point.gravity = point.gravity.times(braced.over(point.lightness));
                point.lightness = braced;
            }
        }
    }

    /// A rope as it goes into this tick. The first tick with one lays it out from end to end.
    fn line(&self, object: EntityId, rope: &Rope) -> Option<Line> {
        // A rope that was mended is laid out anew.
        let before = self.touches.cords.get(object);
        let before = before.filter(|cord| rope.torn || cord.torn.is_empty());
        let tied = self.world.tied(object, rope, before.map(|cord| cord.start));
        let Tied { start, near, far, target, seal } = tied;
        // What it was tied to is gone, so that end hangs free.
        let is_loose = rope.loose || (rope.to.is_some() && target.is_none());
        let of = |long| Of {
            long,
            is_solid: rope.solid,
            weight: rope.weight,
            gravity: rope.gravity,
            drag: rope.drag,
        };
        let mut cord = before.cloned().unwrap_or_else(|| {
            let apart = (Fine2::from(far) - Fine2::from(near)).length().to_fx();
            let long = if rope.length > Fx::ZERO { rope.length } else { apart.max(fx!(0.5)) };
            Cord::new(start, near.into(), far.into(), &of(long), is_loose)
        });
        cord.loose = is_loose;
        cord.is_odd = !cord.is_odd;
        let long = if rope.length > Fx::ZERO { rope.length } else { cord.long };
        cord.resize(long, rope.solid);
        let end = |of: EntityId, at: Vec2| {
            let mover = self.mover_of(of);
            End::On { mover, arm: self.solver.movers[mover].inner(at.into()) }
        };
        let far_end = match target {
            _ if is_loose => End::Free,
            Some(to) => end(to, far),
            None => End::On { mover: 0, arm: far.into() },
        };
        let ends = [end(object, near), far_end];
        if cord.seal != seal {
            (cord.seal, cord.calm) = (seal, 0);
        } else if cord.calm >= sleep::PATIENCE && ends.map(End::mover) == [0, 0] && !rope.solid {
            // A solid one is always computed, because anything may land on it.
            return None;
        }
        Some(Line::new(object, cord, ends, &of(long)))
    }

    /// Tears the piece of each rope that had to hold the most, if that is more than it can
    /// bear, and remembers where the ropes are now.
    fn keep_ropes(&mut self) {
        for line in self.solver.ropes.iter_mut() {
            let calm = if line.is_still() { line.cord.calm.saturating_add(1) } else { 0 };
            line.cord.calm = calm.min(sleep::PATIENCE);
            let Some(rope) = self.world.rope.get(line.object) else { continue };
            let most = (0..).zip(line.loads.iter()).max_by_key(|(_, load)| **load);
            let too_much = most.filter(|(_, load)| joint::is_too_much(**load, rope.breaks_at));
            if too_much.is_some_and(|(piece, _)| line.cord.tear(piece)) {
                self.world.rope[line.object].torn = true;
            }
            self.touches.cords.set(line.object, line.cord.clone());
        }
        let cords = self.touches.cords.iter().map(|(id, _)| id);
        let gone: Vec<EntityId> = cords.filter(|id| !self.world.rope.has(*id)).collect();
        for id in gone {
            self.touches.cords.remove(id);
        }
    }

    /// Takes off what had to hold more than it can bear.
    fn break_off(&mut self) {
        let count = self.solver.pins.count();
        debug_assert!(u32::try_from(self.touches.holds.len()).unwrap_or(u32::MAX) == count);
        let loads: Vec<(EntityId, HoldKind, Fine)> = (0..count)
            .map(|i| {
                let hold = at(&self.touches.holds, i).expect("holds and pins have equal length");
                let pin = &self.solver.pins[i];
                (hold.object, hold.kind, pin.load)
            })
            .collect();
        for (object, kind, load) in loads {
            let is_broken = match kind {
                HoldKind::Hinge => self
                    .world
                    .hinge
                    .get(object)
                    .is_some_and(|hinge| joint::is_too_much(load, hinge.breaks_at)),
                HoldKind::Rail => self
                    .world
                    .rail
                    .get(object)
                    .is_some_and(|rail| joint::is_too_much(load, rail.breaks_at)),
            };
            if is_broken {
                match kind {
                    HoldKind::Hinge => self.world.hinge[object].broken = true,
                    HoldKind::Rail => self.world.rail[object].broken = true,
                }
            }
        }
    }

    /// Moves everything.
    fn solve(&mut self, holds: Vec<Hold>) {
        self.solver.notice_still();
        for drive in self.touches.driven.iter() {
            if let Some(mover) = self.movers.get(drive.object) {
                drive.go_back(&mut self.solver.movers[*mover]);
            }
        }
        let touches = &mut self.touches;
        (self.solver, touches.grips) =
            steps::advance(take(&mut self.solver), take(&mut touches.grips));
        touches.holds = holds;
        let count = self.solver.pins.count();
        debug_assert!(u32::try_from(touches.holds.len()).unwrap_or(u32::MAX) == count);
        // What each hold takes from its pin, collected first so that holds can be
        // changed while the pins are read.
        let from_pins: Vec<(Fine2, Fine, [Fine; 2])> = (0..count)
            .map(|i| {
                let pin = &self.solver.pins[i];
                let driven = pin.motor.as_ref().map_or(Fine::ZERO, |motor| motor.push);
                let pushes = pin.limit.as_ref().map_or([Fine::ZERO; 2], |limit| limit.pushes);
                (pin.push, driven, pushes)
            })
            .collect();
        for (hold, (push, driven, pushes)) in touches.holds.iter_mut().zip(from_pins) {
            hold.push = push;
            hold.others = [driven, pushes[0], pushes[1]];
        }
        self.break_off();
        self.keep_ropes();
    }

    fn take_exact(&mut self) {
        let exact = self.bodies.iter().map(|(id, mover)| {
            let Mover { position, turn, calm, .. } = self.solver.movers[*mover];
            Exact { object: *id, position, turn, calm }
        });
        self.touches.exact = exact.collect();
        self.touches.exact.sort_by_key(|exact| exact.object);
    }

    /// Notes everything that touched in this tick.
    fn take_touches(&mut self) {
        let Tick { solver, touches, known, .. } = self;
        let (mut found, mut found_still): (Vec<Met>, Vec<Met>) = (Vec::new(), Vec::new());
        for pair in solver.pairs.iter() {
            let Some(away) = pair.touch else { continue };
            let is_still = pair.parts.iter().all(|part| solver.parts[*part].mover == 0);
            let found = if is_still { &mut found_still } else { &mut found };
            let [object, other] = pair.parts.map(|part| solver.parts[part].object);
            if pair.is_convex && is_known(found, [object, other], away, pair.is_solid) {
                continue;
            }
            // Most of these are looked at together below.
            let is_new = is_still && touches.between(object, other).is_none();
            let away = away.to_vec();
            let cell = solver.parts[pair.parts[1]].tile.map(|tile| tile.cell);
            let is_held = pair.is_solid;
            found.push(Met { touch: Touch { object, other, away, is_new, cell }, is_held });
            let (object, other, away) = (other, object, -away);
            found.push(Met { touch: Touch { object, other, away, is_new, cell }, is_held });
        }
        let found = touches.compared(&found);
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

    /// Writes where everything is now into the world.
    fn write_back(self, log: &mut Log) -> Tick {
        let count = self.bodies.len() as u32;
        // Working it out takes longer than writing it down, and several can do that.
        let (mut tick, found) = each_block(self, count, PLACES, |tick, some| {
            let bodies = some_of(&tick.bodies, some).filter(|(id, _)| !tick.is_inside(*id));
            bodies.map(|body| tick.moved(body)).collect::<Vec<_>>()
        });
        found.into_iter().flatten().for_each(|moved| tick.write(&moved, log));
        // What is inside of something comes after what is around it, and depends on it.
        let inner = tick.bodies.iter().copied().filter(|(id, _)| tick.is_inside(*id));
        for body in inner.collect::<Vec<_>>() {
            tick.write(&tick.moved(&body), log);
        }
        tick
    }

    fn is_inside(&self, id: EntityId) -> bool {
        self.world.objects.parents(id).next().is_some()
    }

    /// Where a body is after this tick.
    fn moved(&self, (id, mover): &(EntityId, u32)) -> Moved {
        let World { objects, place, .. } = &self.world;
        let (id, mover) = (*id, &self.solver.movers[*mover]);
        let wanted = mover.position.to_vec();
        let position = Vec2::new(wanted.x.clamp(-EDGE, EDGE), wanted.y.clamp(-EDGE, EDGE));
        // Objects around it may have moved as well, but it does not go with them.
        let now = objects.place(place, id);
        let outer = objects.parents(id).next().map(|parent| objects.place(place, parent));
        let place = place.get(id).map(|own| match outer {
            None => (position, angle(mover.turn) - now.angle),
            Some(outer) => {
                let way = outer.inner_distance(distance(now.position, position));
                (moved(own.position, way), angle(mover.turn) - now.angle)
            }
        });
        // One that lies there and pushes on was stopped before.
        let is_stopped = |wanted: Fx, stop: Fx, before: Fx| {
            wanted != stop && before.saturating_sub(stop).abs() > fx!(0.001)
        };
        Moved {
            id,
            place,
            velocity: mover.velocity.to_vec(),
            spin: (mover.spin * Fine::ratio(360, 1)).over(Fine::TURN).to_fx(),
            is_stopped: is_stopped(wanted.x, position.x, now.position.x)
                || is_stopped(wanted.y, position.y, now.position.y),
        }
    }

    fn write(&mut self, moved: &Moved, log: &mut Log) {
        let World { objects, place, body, .. } = &mut self.world;
        if let (Some(place), Some((position, turned))) = (place.get_mut(moved.id), moved.place) {
            place.position = position;
            place.angle += turned;
        }
        if let Some(body) = body.get_mut(moved.id) {
            (body.velocity, body.spin) = (moved.velocity, moved.spin);
        }
        if moved.is_stopped {
            log.write(format!(
                "{} stops a billion units away from the middle of the world. No body gets \
                 further.",
                objects.name(moved.id)
            ));
        }
    }

    /// Wakes what something touched that is awake.
    fn wake_touched(&mut self) {
        let hit = self.solver.pairs.iter().filter_map(|pair| self.solver.wakes(pair));
        let hit = hit.filter_map(|body| self.touches.group_of(body)).collect();
        for id in sleep::wake(&mut self.touches, &mut self.known, &hit) {
            self.known.look_again_at(id);
        }
    }
}

/// What a tick writes into the world about one body.
struct Moved {
    id: EntityId,
    /// Where it is inside of what it is in, and how far it turned.
    place: Option<(Vec2, Angle)>,
    velocity: Vec2,
    spin: Fx,
    /// Whether it was stopped at the edge of the world just now.
    is_stopped: bool,
}

/// Both in one go, with all parts of one object together, which putting pairs in order needs.
/// Each is in the order of its objects already.
fn by_object(
    colliders: impl Iterator<Item = (Area, Part)>,
    links: Vec<(Area, Part)>,
) -> impl Iterator<Item = (Area, Part)> {
    let mut colliders = colliders.peekable();
    let mut links = links.into_iter().peekable();
    core::iter::from_fn(move || match (colliders.peek(), links.peek()) {
        (Some((_, one)), Some((_, link))) if link.object < one.object => links.next(),
        (Some(_), _) => colliders.next(),
        (None, _) => links.next(),
    })
}

/// The parts of some colliders.
struct Formed {
    /// Around each of the parts.
    areas: Vec<Area>,
    parts: Vec<Part>,
    /// The places in the pool of what stands still near them.
    near: Vec<u32>,
}

impl Formed {
    fn with_room(colliders: u32) -> Formed {
        let count = colliders as _;
        let (areas, parts) = (Vec::with_capacity(count), Vec::with_capacity(count));
        Formed { areas, parts, near: Vec::new() }
    }
}

/// Takes everything out of a list, but keeps its memory for as much again.
fn emptied<T>(mut list: Vec<T>) -> Vec<T> {
    // Keep at least some memory, so that an empty list does not shrink to nothing.
    list.shrink_to((4 * list.len()).max(64));
    list.clear();
    list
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

/// How many objects something is inside of.
fn depth(objects: &Objects, id: EntityId) -> u32 {
    objects.parents(id).fold(0, |depth, _| depth + 1)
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

#[cfg(test)]
mod tests {
    extern crate self as lindworm;

    use alloc::sync::Arc;
    use alloc::vec;
    use alloc::vec::Vec;

    use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Vec2, vec2};

    use super::super::Convex;
    use super::super::map::Map;
    use super::super::shapes::{Nine, Shapes, TEST_MANY as MANY};
    use super::super::world::World as PhysicsWorld;
    use super::*;
    use crate::{Body, Cell, Collider, Grid, Place, Project, Scene, Sheet, Tile, TileForm, Tiles};

    lindworm::project! {
        components {}
        systems { lindworm::physics }
    }

    #[derive(Clone, Copy)]
    enum Cache {
        Empty,
        Cliff { actual_key: bool },
    }

    fn scene() -> Scene {
        let forms = (0..).zip(TileForm::all()).collect();
        let land = Sheet { forms, grid: Grid::Square, ..Sheet::new("land.png") };
        Scene { sheets: vec![land], ..Scene::default() }
    }

    fn map(world: &mut World, at: Vec2, size: i32, sleeps: bool, solid: bool) -> EntityId {
        let id = world.objects.add("Map");
        world.place.set(id, Place::at(at));
        let mut tiles = Tiles {
            picture: "land.png".into(),
            size: Vec2::new(Fx::int(size), Fx::ONE),
            ..Tiles::default()
        };
        tiles.cells.set(Cell::new(0, 0), Some(Tile::new(0)));
        world.tiles.set(id, tiles);
        world.body.set(id, Body { gravity: Fx::ZERO, sleeps, ..Body::default() });
        if !solid {
            world
                .collider
                .set(id, Collider { size: Vec2::ZERO, solid: false, ..Collider::default() });
        }
        id
    }

    fn loose_box(world: &mut World, at: Vec2, sleeps: bool, solid: bool) -> EntityId {
        let id = world.objects.add("Box");
        world.place.set(id, Place::at(at));
        world.collider.set(id, Collider { size: vec2!(2, 2), solid, ..Collider::default() });
        world.body.set(id, Body { gravity: Fx::ZERO, sleeps, ..Body::default() });
        id
    }

    fn make_case() -> (World, EntityId, EntityId, EntityId) {
        let (world, issues) = World::load(0, &scene());
        assert!(issues.is_empty(), "regression scene issues: {issues:?}");
        let mut world = world;
        let sleeping_map = map(&mut world, Vec2::ZERO, 1, true, true);
        let _moving_map = map(&mut world, Vec2::new(Fx::int(10), Fx::ZERO), 2, false, false);
        let awake_box = loose_box(&mut world, Vec2::ZERO, false, false);
        let sleeping_box = loose_box(&mut world, Vec2::new(Fx::int(10), Fx::ZERO), true, true);
        let _awake_moving_box =
            loose_box(&mut world, Vec2::new(Fx::int(10), Fx::ZERO), false, false);
        (world, sleeping_map, sleeping_box, awake_box)
    }

    fn run_tick(world: &mut World) {
        advance(world.moving());
    }

    fn warm_up(world: &mut World, sleeping_map: EntityId, sleeping_box: EntityId) {
        for _ in 0..40 {
            run_tick(world);
        }
        assert!(world.touches.asleep_in.has(sleeping_map));
        assert!(world.touches.asleep_in.has(sleeping_box));
    }

    fn tile(code: u32) -> Tile {
        Tile {
            number: (code % 24) as i32,
            flip: (code / 24) % 2 == 1,
            turns: ((code / 48) % 6) as u8,
        }
    }

    fn some_key(code: u32) -> Nine {
        let mut nine = [0; 9];
        nine[0] = tile(code % 288).to_bits();
        nine[4] = Tile::new(0).to_bits();
        nine[8] = tile((code / 288) % 288).to_bits();
        nine
    }

    fn warmed(scenes: &Arc<Scene>, map: &Map, actual_key: bool) -> Shapes {
        let mut shapes = Shapes::default();
        shapes.begin(scenes);
        let kind = shapes.kind_of(map);
        if actual_key {
            let mut nine = [0; 9];
            nine[4] = Tile::new(0).to_bits();
            assert_eq!(shapes.learn(kind, &nine), Some(0));
        }
        let mut code = 0;
        while shapes.count() < MANY {
            assert!(code < 288 * 288, "not enough distinct cache keys");
            shapes.learn(kind, &some_key(code));
            code += 1;
        }
        shapes
    }

    fn prepare(world: &mut World, sleeping_map: EntityId, cache: Cache) {
        let mut moving = world.moving();
        let mut own = PhysicsWorld::take(&mut moving);
        let mut touches = take(moving.touches);
        let mut still = take(&mut moving.index.still);
        let (mut known, _) = still.begin(&mut own, &mut touches);
        known.memory.solver.shapes = {
            let map = own.maps().find(|map| map.object == sleeping_map).expect("sleeping map");
            match cache {
                Cache::Empty => {
                    let mut shapes = Shapes::default();
                    shapes.begin(&own.scenes);
                    shapes
                }
                Cache::Cliff { actual_key } => warmed(&own.scenes, &map, actual_key),
            }
        };
        still.end(known);
        own.put_back(&mut moving);
        *moving.touches = touches;
        moving.index.still = still;
    }

    fn retained(world: &World) -> &Known {
        world.__index.still.retained().expect("retained tick memory")
    }

    fn cached(world: &World) -> u32 {
        retained(world).memory.solver.shapes.count()
    }

    fn geometry(world: &World) -> Vec<(EntityId, Cell, Convex)> {
        let solver = &retained(world).memory.solver;
        solver
            .parts
            .iter()
            .filter_map(|part| {
                let tile = part.tile?;
                Some((part.object, tile.cell, solver.shapes.block(tile).convex()))
            })
            .collect()
    }

    fn hash(world: &World) -> u64 {
        let mut hasher = StateHasher::new();
        world.hash_into(&mut hasher);
        hasher.finish()
    }

    fn start_source(world: &mut World, source: EntityId) {
        world.body.get_mut(source).expect("awake source").velocity = Vec2::new(Fx::ONE, Fx::ZERO);
    }

    fn check_cliff(actual_key: bool) {
        let (mut cliff, cliff_map, cliff_box, cliff_source) = make_case();
        let (mut control, control_map, control_box, control_source) = make_case();
        assert_eq!(hash(&cliff), hash(&control));
        warm_up(&mut cliff, cliff_map, cliff_box);
        warm_up(&mut control, control_map, control_box);
        prepare(&mut cliff, cliff_map, Cache::Cliff { actual_key });
        prepare(&mut control, control_map, Cache::Empty);
        assert_eq!(cached(&cliff), MANY);
        assert_eq!(cached(&control), 0);
        start_source(&mut cliff, cliff_source);
        start_source(&mut control, control_source);

        run_tick(&mut control);
        run_tick(&mut cliff);
        assert_eq!(geometry(&cliff), geometry(&control));
        assert_eq!(hash(&cliff), hash(&control));
        let expected = if actual_key { MANY + 1 } else { MANY + 2 };
        assert_eq!(cached(&cliff), expected);
        assert_eq!(cached(&control), 2);

        run_tick(&mut control);
        run_tick(&mut cliff);
        assert_eq!(geometry(&cliff), geometry(&control));
        assert_eq!(hash(&cliff), hash(&control));
        assert_eq!(cached(&cliff), 2, "the next tick must clear the cache first");
        assert_eq!(cached(&control), 2);
    }

    #[test]
    fn shape_cache_cliff_does_not_invalidate_between_phases() {
        check_cliff(false);
    }

    #[test]
    fn shape_cache_cliff_does_not_reresolve_retained_geometry() {
        check_cliff(true);
    }
}
