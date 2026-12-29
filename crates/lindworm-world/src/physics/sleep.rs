//! Bodies that lie still sleep, and cost no time until something happens to them.
//!
//! All that hold each other up sleep and wake together. While they sleep, they are like walls.
//! What wakes them follows from the state alone, so that it is the same on every computer:
//!
//! - Something about them, or about what they lie on, is not the same as when they fell asleep.
//!   That is what the seal is for.
//! - Something that moves reaches them in this tick, or touched them in the last one.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table, Vec2};

use super::fine::Fine;
use super::list::List;
use super::parts::still_parts;
use super::solver::{Grip, Mover, Part, Solver};
use super::still::{Known, Looked};
use super::tick::Tick;
use super::touches::{Exact, Hold, HoldKind, Met, Touches};
use super::world::World;
use crate::Resting;
use crate::layers::Meets;

/// For how many ticks everything has to be calm before it falls asleep, which is half of a
/// second. This and the next number are what Box2D has.
pub const PATIENCE: u8 = 30;

/// Slower than this is calm, in units per second.
pub const CALM: Fine = Fine::ratio(1, 20);

/// The same for what touches nothing. It may be meant to drift slowly, and nothing stops it.
const CALM_ALONE: Fine = Fine::ratio(1, 1000);

/// Bodies that sleep together, with all that is needed to go on when they wake.
#[derive(Clone)]
pub struct Asleep {
    /// The bodies, in the order of the objects.
    pub exact: Vec<Exact>,
    /// The colliders and maps that belong to them, in the same order.
    pub colliders: Vec<EntityId>,
    pub grips: Vec<Grip>,
    pub holds: Vec<Hold>,
    /// The ropes that they hang on, by their objects, with what each is tied to.
    ropes: Vec<(EntityId, Option<EntityId>)>,
    /// Sums up all that keeps them where they are.
    seal: u64,
    /// Whether they sleep because they are far from all players. They keep their speed, and
    /// wake as soon as they are near again.
    rested: bool,
}

// By hand instead of hash_fields!, so that old hashes keep (see the notes below). The macro
// cannot guard this impl: a new field must be added here by hand, and the order must not
// change.
impl StateHash for Asleep {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Asleep { exact, colliders, grips, holds, ropes, seal, rested } = self;
        exact.hash_into(hasher);
        colliders.hash_into(hasher);
        grips.hash_into(hasher);
        holds.hash_into(hasher);
        seal.hash_into(hasher);
        // So that games without ropes, and those in which nothing rests, keep their hashes.
        for (object, to) in ropes {
            object.hash_into(hasher);
            to.hash_into(hasher);
        }
        if *rested {
            rested.hash_into(hasher);
        }
    }
}

impl Asleep {
    fn has_collider(&self, id: EntityId) -> bool {
        self.colliders.binary_search(&id).is_ok()
    }

    fn has_joint(&self, object: EntityId, kind: HoldKind) -> bool {
        let wanted = (object, kind);
        self.holds.binary_search_by_key(&wanted, |hold| (hold.object, hold.kind)).is_ok()
    }
}

/// Wakes everything that something was done to since the last tick, and returns the colliders
/// of all that.
pub fn wake_changed(tick: &mut Tick, looked: &Looked, resting: &Resting) -> Vec<EntityId> {
    let Tick { world, touches, known, moving, .. } = tick;
    if touches.asleep.places() == 0 {
        return Vec::new();
    }
    if known.is_first {
        touches.asleep.iter().for_each(|(group, asleep)| known.tie(group, asleep));
    }
    let sleeping = |id: EntityId| touches.group_of(world.body_of(id)?);
    // Those to have a closer look at, and those that wake for sure.
    let (mut doubtful, mut woken) = (BTreeSet::new(), BTreeSet::new());
    if known.is_first {
        doubtful.extend(touches.asleep.iter().map(|(group, _)| group));
    }
    for index in looked.marks.iter() {
        doubtful.extend(touches.asleep_in.at_index(index).map(|(_, group)| *group));
        doubtful.extend(known.groups_at(index));
        let hinge = world.hinge.at_index(index).filter(|(_, hinge)| !hinge.broken);
        let hinge = hinge.map(|(object, hinge)| (object, HoldKind::Hinge, hinge.to));
        let rail = world.rail.at_index(index).filter(|(_, rail)| !rail.broken);
        let rail = rail.map(|(object, rail)| (object, HoldKind::Rail, rail.to));
        for (object, kind, to) in hinge.into_iter().chain(rail) {
            for group in world.ends(object, to).into_iter().flatten().filter_map(sleeping) {
                if !touches.asleep[group].has_joint(object, kind) {
                    woken.insert(group);
                }
            }
        }
    }
    for id in moving.iter().map(|own| own.id).chain(world.with_maps()) {
        let Some(group) = sleeping(id) else { continue };
        if touches.asleep[group].has_collider(id) {
            doubtful.insert(group);
        } else {
            woken.insert(group);
        }
    }
    // A rope that moves pulls what it is tied to, which has to be awake for that.
    for (object, rope) in world.rope.iter() {
        if resting.rests_rope(object, rope.to) {
            continue;
        }
        let ends = [Some(object), rope.to].into_iter().flatten().filter_map(sleeping);
        let mut ends = ends.peekable();
        if ends.peek().is_none() {
            continue;
        }
        let is_moving = touches.cords.get(object).is_none_or(|cord| {
            cord.calm < PATIENCE || cord.seal != world.tied(object, rope, Some(cord.start)).seal
        });
        if is_moving {
            woken.extend(ends);
        }
    }
    // What hung on a rope falls once that is gone, or tied to something else.
    for (group, asleep) in touches.asleep.iter() {
        let is_gone = |(object, to): &(EntityId, Option<EntityId>)| {
            world.rope.get(*object).is_none_or(|rope| rope.to != *to)
        };
        if asleep.ropes.iter().any(is_gone) {
            woken.insert(group);
        }
    }
    for index in resting.woken() {
        let group = touches.asleep_in.at_index(index).map(|(_, group)| *group);
        woken.extend(group.filter(|group| touches.asleep[*group].rested));
    }
    for area in &known.disturbed {
        known.sleepers_near(area, |body| doubtful.extend(touches.group_of(body)));
    }
    let is_broken = |group: &EntityId| {
        let asleep = &touches.asleep[*group];
        world.seal(asleep, known) != asleep.seal
    };
    woken.extend(doubtful.into_iter().filter(is_broken));
    wake(touches, known, &woken)
}

/// Something hit these groups. Those that rest far away go on until they lie still.
pub fn rouse(touches: &Touches, resting: &mut Resting, groups: &BTreeSet<EntityId>) {
    let rested = groups.iter().filter_map(|group| touches.asleep.get(*group));
    for asleep in rested.filter(|asleep| asleep.rested) {
        let far = asleep.exact.iter().map(|exact| exact.object).filter(|id| resting.is_far(*id));
        let far: Vec<EntityId> = far.collect();
        resting.rouse(&far);
    }
}

/// Wakes these groups, and returns their colliders.
pub fn wake(
    touches: &mut Touches,
    known: &mut Known,
    groups: &BTreeSet<EntityId>,
) -> Vec<EntityId> {
    let mut colliders = Vec::new();
    for (group, asleep) in touches.wake(groups) {
        known.untie(group, &asleep);
        colliders.extend(asleep.colliders);
    }
    colliders
}

/// The hash of something that may not be there.
fn seal_one(value: Option<&impl StateHash>, hasher: &mut StateHasher) {
    value.is_some().hash_into(hasher);
    value.into_iter().for_each(|value| value.hash_into(hasher));
}

impl World {
    /// What a hinge or a rail holds together, if it holds anything.
    fn ends(&self, object: EntityId, to: Option<EntityId>) -> Option<[EntityId; 2]> {
        let other = to.filter(|to| self.objects.get(*to).is_some());
        let is_held = to.is_none() || other.is_some();
        let other = other.unwrap_or(object);
        let is_loose = to.is_none() || self.body_of(object) != self.body_of(other);
        (is_held && is_loose).then_some([object, other])
    }

    /// Sums up all that has to stay the same for these bodies to go on sleeping.
    fn seal(&self, asleep: &Asleep, known: &Known) -> u64 {
        let mut hasher = StateHasher::new();
        for Exact { object, .. } in &asleep.exact {
            object.hash_into(&mut hasher);
            seal_one(self.body.get(*object), &mut hasher);
            let outer = self.objects.parents(*object).find_map(|id| self.body_of(id));
            outer.hash_into(&mut hasher);
            self.objects.place(&self.place, *object).hash_into(&mut hasher);
        }
        for Hold { object, to, kind, .. } in &asleep.holds {
            match kind {
                HoldKind::Hinge => seal_one(self.hinge.get(*object), &mut hasher),
                HoldKind::Rail => seal_one(self.rail.get(*object), &mut hasher),
            }
            for end in core::iter::once(*object).chain(*to) {
                self.objects.get(end).is_some().hash_into(&mut hasher);
                self.body_of(end).hash_into(&mut hasher);
                self.objects.place(&self.place, end).hash_into(&mut hasher);
            }
        }
        let mut near = Vec::new();
        for id in &asleep.colliders {
            self.body_of(*id).hash_into(&mut hasher);
            self.seal_collider(*id, &mut hasher);
            if let Some(collider) = self.collider.get(*id) {
                let place = self.objects.place(&self.place, *id);
                let parts = still_parts(*id, collider, &place);
                for part in parts.iter().filter(|part| part.is_solid) {
                    known.walls_near(part, collider.meets(), |wall| near.push(wall));
                    self.seal_tiles_near(part, collider.meets(), &mut hasher);
                }
            }
            let map = self.maps().find(|map| map.object == *id);
            // Not the whole component: the age of its moving tiles goes up in every tick.
            seal_one(map.as_ref().map(|map| map.cells()), &mut hasher);
            if let Some(map) = map {
                map.look().hash_into(&mut hasher);
            }
        }
        near.sort();
        near.dedup();
        for wall in near {
            wall.hash_into(&mut hasher);
            self.seal_collider(wall, &mut hasher);
        }
        hasher.finish()
    }

    fn seal_collider(&self, id: EntityId, hasher: &mut StateHasher) {
        seal_one(self.collider.get(id), hasher);
        self.objects.place(&self.place, id).hash_into(hasher);
    }

    fn seal_tiles_near(&self, part: &Part, meets: Meets, hasher: &mut StateHasher) {
        let area = part.area(&Mover::still());
        let half = Fine::ratio(1, 2);
        let (center, reach) = ((area.low + area.high) * half, (area.high - area.low) * half);
        for map in self.walls().filter(|map| meets.agree(map.meets())) {
            for (number, (cell, _)) in (0_u32..).zip(map.cells_near(center, reach)) {
                if number == 0 {
                    map.look().hash_into(hasher);
                }
                cell.hash_into(hasher);
                map.cells().bits(cell).hash_into(hasher);
            }
        }
    }
}

/// Which movers belong together, each with another one of its group. The one that leads to
/// itself stands for all of them.
struct Unions(List<u32>);

impl Unions {
    fn new<T>(movers: &List<T>) -> Unions {
        Unions((0..).zip(movers.iter()).map(|(index, _)| index).collect())
    }

    fn find(&mut self, mut index: u32) -> u32 {
        while self.0[index] != index {
            // Each search makes the way shorter for the next one.
            self.0[index] = self.0[self.0[index]];
            index = self.0[index];
        }
        index
    }

    fn join(&mut self, one: u32, other: u32) {
        let (one, other) = (self.find(one), self.find(other));
        self.0[one.max(other)] = one.min(other);
    }
}

/// Counts for how long each body has been calm. Returns whether one has been for long enough.
/// A body that is far from all players counts as calm at once.
pub fn count_calm(tick: &mut Tick, resting: &Resting) -> bool {
    let Tick { world, solver, bodies, .. } = tick;
    let Solver { movers, parts, pairs, pins, ropes, .. } = solver;
    let (mut reach, mut is_held) = (List::new(), List::new());
    for _ in movers.iter() {
        reach.push(Fine::ZERO);
        is_held.push(false);
    }
    for part in parts.iter() {
        reach[part.mover] = reach[part.mover].max(part.reach);
    }
    for pair in pairs.iter().filter(|pair| pair.is_held) {
        pair.parts.iter().for_each(|part| is_held[parts[*part].mover] = true);
    }
    for pin in pins.iter() {
        pin.movers.iter().for_each(|mover| is_held[*mover] = true);
    }
    for line in ropes.iter() {
        line.movers().iter().for_each(|mover| is_held[*mover] = true);
    }
    let mut is_any = false;
    let is_on = world.scenes.game.sleeping;
    for (id, index) in bodies {
        let mover = &mut movers[*index];
        let slow = if is_held[*index] { CALM } else { CALM_ALONE };
        // What something hit while it was far has to be able to rest again.
        let may_sleep = is_on && world.body[*id].sleeps || resting.is_roused(*id);
        let is_calm = may_sleep && mover.is_slower(slow, reach[*index]);
        mover.calm = if is_calm { (mover.calm + 1).min(PATIENCE) } else { 0 };
        if resting.is_far(*id) {
            mover.calm = PATIENCE;
        }
        is_any |= mover.calm == PATIENCE;
    }
    is_any
}

/// The number of a group for each mover that can fall asleep now, and how many groups there are.
pub fn groups(tick: &Tick) -> (List<Option<u32>>, u32) {
    let Tick { world, solver, bodies, movers, .. } = tick;
    let mut unions = Unions::new(&solver.movers);
    let mut restless = Vec::new();
    let mut join = |[one, other]: [u32; 2]| {
        match [one, other].map(|mover| &solver.movers[mover]) {
            [a, b] if a.is_loose() && b.is_loose() => unions.join(one, other),
            // Whatever a lift carries stays awake.
            [a, b] if a.is_driven || b.is_driven => restless.extend([one, other]),
            _ => {}
        }
    };
    for pair in solver.pairs.iter().filter(|pair| pair.is_held) {
        join(pair.parts.map(|part| solver.parts[part].mover));
    }
    // What touches something that wakes now goes to sleep together with it.
    let waking = solver.pairs.iter().filter_map(|pair| Some((pair, solver.wakes(pair)?)));
    let waking: Vec<u32> =
        waking.flat_map(|(pair, _)| pair.parts.map(|part| solver.parts[part].mover)).collect();
    for pin in solver.pins.iter() {
        join(pin.movers);
    }
    let mut swinging = Vec::new();
    for line in solver.ropes.iter() {
        join(line.movers());
        // What hangs on a rope that still moves goes on moving too, and so does all that
        // touches a solid one, which is computed all the time.
        if line.cord.calm < PATIENCE || line.is_solid {
            swinging.extend(line.movers());
            swinging.extend(line.links.iter().copied().filter(|mover| *mover != 0));
        }
    }
    for (id, index) in bodies {
        // A body inside of another one is moved with it.
        let outer = world.objects.parents(*id).find_map(|id| movers.get(id));
        outer.into_iter().for_each(|outer| join([*index, *outer]));
    }
    let mut is_awake: List<bool> = solver.movers.iter().map(|_| false).collect();
    let still_moving = bodies.iter().map(|(_, index)| *index);
    let still_moving = still_moving.filter(|index| solver.movers[*index].calm < PATIENCE);
    // What a motor moves stays awake, however slowly it goes.
    let driven = solver.pins.iter().filter(|pin| pin.is_driving()).flat_map(|pin| pin.movers);
    for index in still_moving.chain(restless).chain(waking).chain(driven).chain(swinging) {
        is_awake[unions.find(index)] = true;
    }
    let mut numbers: List<Option<u32>> = solver.movers.iter().map(|_| None).collect();
    let mut count = 0;
    for (_, index) in bodies {
        let first = unions.find(*index);
        if is_awake[first] {
            continue;
        }
        if numbers[first].is_none() {
            numbers[first] = Some(count);
            count += 1;
        }
        numbers[*index] = numbers[first];
    }
    (numbers, count)
}

/// Puts everything to sleep that has a number in [`groups`]. The `pin_holds` are the holds that
/// the solver's pins were made from, captured before waking added more and re-sorted them.
pub fn fall_asleep(
    tick: &mut Tick,
    (numbers, count): (List<Option<u32>>, u32),
    resting: &mut Resting,
    pin_holds: Vec<Hold>,
) {
    let Tick { world, touches, known, moving, solver, bodies, movers, .. } = tick;
    let mut rested: List<bool> = (0..count).map(|_| false).collect();
    for (id, mover) in bodies.iter() {
        let Some(number) = numbers[*mover] else { continue };
        resting.calm_down(*id);
        if resting.is_far(*id) {
            rested[number] = true;
        } else {
            (world.body[*id].velocity, world.body[*id].spin) = (Vec2::ZERO, Fx::ZERO);
        }
    }
    let new = || Asleep {
        exact: Vec::new(),
        colliders: Vec::new(),
        grips: Vec::new(),
        holds: Vec::new(),
        ropes: Vec::new(),
        seal: 0,
        rested: false,
    };
    let mut groups: List<Asleep> = (0..count).map(|_| new()).collect();
    let maps: BTreeSet<EntityId> = world.with_maps().collect();
    // The number of the group for each collider in one.
    let mut inside: Table<u32> = Table::new();
    for id in moving.iter().map(|own| own.id).chain(world.with_maps()) {
        let mover = world.body_of(id).and_then(|body| movers.get(body));
        if let Some(number) = mover.and_then(|mover| numbers[*mover]) {
            inside.set(id, number);
        }
    }
    for (id, number) in inside.iter() {
        groups[*number].colliders.push(id);
    }
    let of_pair = |[one, other]: [EntityId; 2]| inside.get(one).or(inside.get(other)).copied();
    for exact in core::mem::take(&mut touches.exact) {
        match movers.get(exact.object).and_then(|mover| numbers[*mover]) {
            Some(number) => groups[number].exact.push(exact),
            None => touches.exact.push(exact),
        }
    }
    for grip in core::mem::take(&mut touches.grips) {
        match of_pair(grip.objects()) {
            Some(number) => groups[number].grips.push(grip),
            None => touches.grips.push(grip),
        }
    }
    // Match the holds that the pins were made from by position. Holds that waking added are
    // already in touches.holds and stay there.
    for (hold, pin) in pin_holds.into_iter().zip(solver.pins.iter()) {
        match pin.movers.iter().find_map(|mover| numbers[*mover]) {
            Some(number) => groups[number].holds.push(hold),
            None => touches.holds.push(hold),
        }
    }
    // Awake holds were pushed after what waking added and sorted, so sort again by the same key.
    touches.holds.sort_by_key(|hold| (hold.object, hold.kind));
    for (object, rope) in world.rope.iter() {
        for end in [Some(object), rope.to].into_iter().flatten() {
            let mover = world.body_of(end).and_then(|body| movers.get(body));
            let Some(number) = mover.and_then(|mover| numbers[*mover]) else { continue };
            let ropes = &mut groups[number].ropes;
            if ropes.last() != Some(&(object, rope.to)) {
                ropes.push((object, rope.to));
            }
        }
    }
    let is_inside = |met: &Met| of_pair([met.touch.object, met.touch.other]).is_some();
    let held = touches.take_held(is_inside);
    let new = held.iter().filter(|met| met.touch.is_new);
    known.first_touched.extend(new.map(|met| met.touch.object));
    touches.put_in(held);
    for (number, mut asleep) in (0..).zip(groups.take()) {
        asleep.seal = world.seal(&asleep, known);
        asleep.rested = rested[number];
        if let Some(group) = asleep.exact.first().map(|exact| exact.object) {
            known.tie(group, &asleep);
            let maps = asleep.colliders.iter().filter(|id| maps.contains(id));
            known.laid.extend(maps);
            touches.lay_down(group, asleep);
        }
    }
}
