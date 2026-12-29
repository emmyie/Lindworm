//! What touched what in the last tick, and what the next one goes on from.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use lindworm_sim::{
    Angle, Changes, EntityId, Fx, StateHash, StateHasher, Table, Vec2, Watch, hash_fields,
};

use super::driven::{Drive, Driven};
use super::fine::{Fine, Fine2};
use super::list::{Marks, sorted_by_number};
use super::rope::Cord;
use super::sleep::Asleep;
use super::solver::Grip;
use crate::Cell;
use crate::rebuild::Rebuild;

/// One object touching another.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Touch {
    pub object: EntityId,
    pub other: EntityId,
    /// From the other object toward this one, with length 1. An object that
    /// stands on another one has a direction that points up.
    pub away: Vec2,
    /// Whether they did not touch in the tick before.
    pub is_new: bool,
    /// Where they touched, if one of them is a map with [`Tiles`](crate::Tiles). What stands on
    /// many tiles touches the map only once, with one of them here. It has a second touch if
    /// it also leans on a wall of the same map.
    pub cell: Option<Cell>,
}
hash_fields!(Touch { object, other, away, is_new, cell });

impl Touch {
    /// In which order all of them are. With a map there can be several for the same two.
    pub(super) fn order(&self) -> (EntityId, EntityId, Option<(Fx, Fx)>) {
        (self.object, self.other, self.cell.map(|_| (self.away.x, self.away.y)))
    }

    fn objects(&self) -> (EntityId, EntityId) {
        (self.object, self.other)
    }
}

/// A touch, and what physics has to know about it.
#[derive(Clone, Copy)]
pub(super) struct Met {
    pub touch: Touch,
    /// Whether they stopped each other. If both lie still, nobody could find this out again.
    pub is_held: bool,
}

/// Which objects touched during the last [`physics`](super::physics). Both need a collider, or
/// solid tiles.
///
/// Two objects touch once. Only if one of them is a map or has a free form, they can touch
/// in several directions, such as a player who stands on it and leans on its wall. There is
/// one touch for each of them then.
#[derive(Clone, Default)]
pub struct Touches {
    /// Those in which something moves, in the order of [`Touch::order`].
    moving: Vec<Met>,
    /// All others, for each object in the same order. There can be a lot of them, and hardly any
    /// of them change in a tick.
    still: Table<Vec<Met>>,
    // What the next tick goes on from.
    pub(super) grips: Vec<Grip>,
    pub(super) holds: Vec<Hold>,
    pub(super) exact: Vec<Exact>,
    pub(super) driven: Driven,
    /// What sleeps together, at the first of its bodies.
    pub(super) asleep: Table<Asleep>,
    /// That first body for each one that sleeps.
    pub(super) asleep_in: Table<EntityId>,
    /// The ropes, at the object of each.
    pub(super) cords: Table<Cord>,
}

impl StateHash for Touches {
    /// Where a touch is kept makes no difference. Nothing is added while nobody sleeps, so that
    /// a game in which nobody ever does keeps its hashes.
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Touches { moving: _, still: _, grips, holds, exact, driven, asleep, cords, .. } = self;
        self.iter().fold(0_u32, |count, _| count + 1).hash_into(hasher);
        self.iter().for_each(|touch| touch.hash_into(hasher));
        grips.hash_into(hasher);
        holds.hash_into(hasher);
        exact.hash_into(hasher);
        driven.hash_into(hasher);
        for (group, asleep) in asleep.iter() {
            group.hash_into(hasher);
            asleep.hash_into(hasher);
        }
        // Nothing is added while there is no rope, so that games without keep their hashes.
        // The tag is four bytes at a fixed place in the order, so it needs no length before
        // it, unlike the names in regions, which have one.
        for (object, cord) in cords.iter() {
            hasher.write(b"rope");
            object.hash_into(hasher);
            cord.hash_into(hasher);
        }
    }
}

impl Rebuild for Touches {
    fn rebuilt(&self) -> Touches {
        let Touches { moving, still, grips, holds, exact, driven, asleep, asleep_in, cords } = self;
        Touches {
            moving: moving.clone(),
            still: still.without_shortcuts(),
            grips: grips.clone(),
            holds: holds.clone(),
            exact: exact.clone(),
            driven: driven.rebuilt(),
            asleep: asleep.without_shortcuts(),
            asleep_in: asleep_in.without_shortcuts(),
            cords: cords.without_shortcuts(),
        }
    }
}

/// Where a body is, before its place was rounded. Without it, slow movements
/// would get lost or pile up in one direction.
#[derive(Clone)]
pub(super) struct Exact {
    pub object: EntityId,
    pub position: Fine2,
    pub turn: u32,
    /// For how many ticks it has hardly moved.
    pub calm: u8,
}

impl StateHash for Exact {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Exact { object, position, turn, calm } = self;
        object.hash_into(hasher);
        position.hash_into(hasher);
        turn.hash_into(hasher);
        // So that a game in which nothing ever sleeps keeps its hashes.
        if *calm > 0 {
            calm.hash_into(hasher);
        }
    }
}

/// Where a hinge or a rail got hold of the other object.
#[derive(Clone)]
pub(super) struct Hold {
    pub object: EntityId,
    pub kind: HoldKind,
    pub to: Option<EntityId>,
    pub at: Vec2,
    /// Seen from the other object, like its `Place` sees it.
    pub point: Vec2,
    /// How far the object was turned, seen from the other one.
    pub angle: Angle,
    pub push: Fine2,
    /// What the motor, the low end and the high end pushed.
    pub others: [Fine; 3],
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum HoldKind {
    Hinge,
    Rail,
}

impl StateHash for Hold {
    /// What only rails, motors and limits have is added only where it is used, so that games
    /// with plain hinges keep their hashes.
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Hold { object, kind, to, at, point, angle, push, others } = self;
        object.hash_into(hasher);
        to.hash_into(hasher);
        at.hash_into(hasher);
        point.hash_into(hasher);
        angle.hash_into(hasher);
        push.hash_into(hasher);
        if *kind == HoldKind::Rail {
            // Four bytes at a fixed place in the order, so it needs no length before it,
            // like the `b"rope"` tag above.
            hasher.write(b"rail");
        }
        if *others != [Fine::ZERO; 3] {
            others.iter().for_each(|push| push.hash_into(hasher));
        }
    }
}

impl Touches {
    pub fn of(&self, id: EntityId) -> impl Iterator<Item = &Touch> {
        let start = self.moving.partition_point(|met| met.touch.object < id);
        let moving = self.moving.iter().skip(start).take_while(move |met| met.touch.object == id);
        merged(moving, self.still.get(id).into_iter().flatten())
    }

    /// Every pair, once for each of the two objects.
    pub fn iter(&self) -> impl Iterator<Item = &Touch> {
        merged(self.moving.iter(), self.still.iter().flat_map(|(_, touches)| touches))
    }

    pub fn between(&self, object: EntityId, other: EntityId) -> Option<&Touch> {
        let find = |touches: &[Met]| {
            let place = touches.partition_point(|met| met.touch.objects() < (object, other));
            let is_there = |met: &&Met| met.touch.objects() == (object, other);
            touches.get(place).filter(is_there).map(|_| place)
        };
        let met = match find(&self.moving) {
            Some(place) => self.moving.get(place),
            None => {
                let still = self.still.get(object)?;
                still.get(find(still)?)
            }
        };
        met.map(|met| &met.touch)
    }

    /// Whether physics rests a body, because it lies still and nothing happens to it. It wakes
    /// by itself.
    pub fn is_asleep(&self, id: EntityId) -> bool {
        self.asleep_in.has(id)
    }

    /// The first body of all that sleep together with this one.
    pub(super) fn group_of(&self, body: EntityId) -> Option<EntityId> {
        self.asleep_in.get(body).copied()
    }

    /// Puts what a tick found into its order, and finds out what of it is new. Nobody may have
    /// changed anything else since the last tick.
    pub(super) fn compared(&self, found: &[Met]) -> Vec<Met> {
        let end = found.iter().map(|met| met.touch.object.index() + 1).max().unwrap_or(0);
        let mut found = if u64::from(end) > 16 * found.len() as u64 {
            // It takes longer to go through all numbers than to compare a few touches.
            let mut found = found.to_vec();
            found.sort_by_key(|met| met.touch.order());
            found
        } else {
            sorted_by_number(found, end, |met| met.touch.object.index(), |met| met.touch.order())
        };
        let mut before = self.moving.iter().map(|met| met.touch.objects()).peekable();
        for met in &mut found {
            let objects = met.touch.objects();
            while before.next_if(|before| *before < objects).is_some() {}
            let (object, other) = objects;
            let is_known = before.peek() == Some(&objects);
            met.touch.is_new = !is_known && self.between(object, other).is_none();
        }
        found
    }

    /// Puts what a tick found in the place of what moved in the last one. It comes from
    /// [`Touches::compared`].
    pub(super) fn set_moving(&mut self, mut found: Vec<Met>) {
        // Several tiles that hold something in the same way are one touch.
        found.dedup_by(|next, met| {
            let (next, touch) = (&next.touch, &met.touch);
            let is_same = next.objects() == touch.objects() && next.away == touch.away;
            is_same && next.cell.is_some() && touch.cell.is_some()
        });
        self.moving = found;
    }

    /// Notes that these objects, which stand still, touched for the first time in the last tick.
    pub(super) fn age(&mut self, objects: &[EntityId]) {
        for id in objects {
            let touches = self.still.get_mut(*id).into_iter().flatten();
            touches.for_each(|met| met.touch.is_new = false);
        }
    }

    /// Forgets all touches between things that stand still, if a tick finds them again.
    pub(super) fn forget_still(&mut self) {
        for (_, touches) in self.still.iter_mut() {
            touches.retain(|met| met.is_held);
            touches.iter_mut().for_each(|met| met.touch.is_new = false);
        }
        self.drop_empty();
    }

    fn drop_empty(&mut self) {
        let is_empty = |id: &EntityId| self.still[*id].is_empty();
        let empty: Vec<EntityId> = self.still.ids().into_iter().filter(is_empty).collect();
        empty.into_iter().for_each(|id| _ = self.still.remove(id));
    }

    /// Forgets those of everything at these places in the pool.
    pub(super) fn take_out(&mut self, gone: &Marks) {
        let mut others = Marks::default();
        for index in gone.iter() {
            let Some((id, _)) = self.still.at_index(index) else { continue };
            for met in self.still.remove(id).into_iter().flatten() {
                others.add(met.touch.other.index());
            }
        }
        self.keep_only(&others, |met| !gone.has(met.touch.other.index()));
    }

    /// Keeps only some of the touches of everything at these places in the pool.
    fn keep_only(&mut self, places: &Marks, mut is_kept: impl FnMut(&Met) -> bool) {
        for index in places.iter() {
            let Some((id, _)) = self.still.at_index(index) else { continue };
            let Some(touches) = self.still.get_mut(id) else { continue };
            touches.retain(&mut is_kept);
            if touches.is_empty() {
                self.still.remove(id);
            }
        }
    }

    /// Adds new touches between things that stand still.
    pub(super) fn put_in(&mut self, mut new: Vec<Met>) {
        new.sort_by_key(|met| met.touch.order());
        let mut new = new.into_iter().peekable();
        while let Some(first) = new.next() {
            let id = first.touch.object;
            let mut touches = self.still.remove(id).unwrap_or_default();
            touches.push(first);
            touches.extend(core::iter::from_fn(|| new.next_if(|met| met.touch.object == id)));
            touches.sort_by_key(|met| met.touch.order());
            self.still.set(id, touches);
        }
    }

    /// Takes out some of the touches in which something moves, if they stopped each other.
    pub(super) fn take_held(&mut self, is_wanted: impl Fn(&Met) -> bool) -> Vec<Met> {
        let all = core::mem::take(&mut self.moving).into_iter();
        let (held, others) = all.partition(|met| met.is_held && is_wanted(met));
        self.moving = others;
        held
    }

    /// Keeps bodies that sleep together from now on. Their touches are taken care of.
    pub(super) fn lay_down(&mut self, group: EntityId, asleep: Asleep) {
        for exact in &asleep.exact {
            self.asleep_in.set(exact.object, group);
        }
        self.asleep.set(group, asleep);
    }

    /// Wakes groups of bodies, as if they had never slept.
    pub(super) fn wake(&mut self, groups: &BTreeSet<EntityId>) -> Vec<(EntityId, Asleep)> {
        let mut woken = Vec::new();
        for group in groups {
            woken.extend(self.asleep.remove(*group).map(|asleep| (*group, asleep)));
        }
        if woken.is_empty() {
            return woken;
        }
        let (mut colliders, mut others) = (Marks::default(), Marks::default());
        for (_, asleep) in &woken {
            for exact in &asleep.exact {
                self.asleep_in.remove(exact.object);
                self.exact.push(Exact { calm: 0, ..exact.clone() });
            }
            self.grips.extend(asleep.grips.iter().cloned());
            self.holds.extend(asleep.holds.iter().cloned());
            for id in &asleep.colliders {
                colliders.add(id.index());
                others.add(id.index());
                let touches = self.still.get(*id).into_iter().flatten().filter(|met| met.is_held);
                touches.for_each(|met| _ = others.add(met.touch.other.index()));
            }
        }
        let mut moving = core::mem::take(&mut self.moving);
        self.keep_only(&others, |met| {
            let ends = [met.touch.object, met.touch.other].map(EntityId::index);
            // Those of maps are only here while they sleep, so they go as what holds goes.
            let is_woken = met.is_held || met.touch.cell.is_some();
            let is_kept = !is_woken || !ends.iter().any(|index| colliders.has(*index));
            if !is_kept {
                moving.push(*met);
            }
            is_kept
        });
        moving.sort_by_key(|met| met.touch.order());
        self.moving = moving;
        self.exact.sort_by_key(|exact| exact.object);
        self.grips.sort_by_key(Grip::objects);
        // Found again by object and kind, as `hung::kept` does.
        self.holds.sort_by_key(|hold| (hold.object, hold.kind));
        woken
    }

    /// Notes from now on whether somebody puts other touches in the place of these.
    pub(super) fn watch(&mut self, watch: &Watch) {
        self.driven.watch(watch);
    }

    pub(super) fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.driven.changes(watch)
    }

    /// The same as [`Table::follow`].
    pub fn follow(&mut self, now: &mut Touches, watch: &Watch) {
        let Touches { moving, still, grips, holds, exact, driven, asleep, asleep_in, cords } = now;
        self.moving.clone_from(moving);
        self.still.follow(still, watch);
        self.grips.clone_from(grips);
        self.holds.clone_from(holds);
        self.exact.clone_from(exact);
        self.driven.follow(driven, watch);
        self.asleep.follow(asleep, watch);
        self.asleep_in.follow(asleep_in, watch);
        self.cords.follow(cords, watch);
    }

    /// The points of a rope from the end on the object to the far one.
    pub(crate) fn rope_points(&self, object: EntityId) -> Option<Vec<Vec2>> {
        let cord = self.cords.get(object)?;
        Some(cord.points.iter().map(|point| point.to_vec()).collect())
    }

    /// The pieces of a rope that are torn, counted from the object, in order.
    pub(crate) fn torn_pieces(&self, object: EntityId) -> &[u32] {
        self.cords.get(object).map_or(&[], |cord| &cord.torn)
    }

    /// Tears a rope at the piece closest to a place. False, if nothing was torn.
    pub(crate) fn cut_rope(&mut self, object: EntityId, near: Vec2) -> bool {
        self.cords.get_mut(object).is_some_and(|cord| cord.cut(near.into()))
    }

    /// How far something without a body came in the last [`physics`](super::physics).
    pub(crate) fn drive(&self, object: EntityId) -> Option<&Drive> {
        self.driven.of(object)
    }
}

/// Both in one order, if each of them already is.
fn merged<'a>(
    one: impl Iterator<Item = &'a Met>,
    other: impl Iterator<Item = &'a Met>,
) -> impl Iterator<Item = &'a Touch> {
    let mut one = one.map(|met| &met.touch).peekable();
    let mut other = other.map(|met| &met.touch).peekable();
    core::iter::from_fn(move || match (one.peek(), other.peek()) {
        (Some(next), Some(later)) if next.order() > later.order() => other.next(),
        (Some(_), _) => one.next(),
        (None, _) => other.next(),
    })
}
