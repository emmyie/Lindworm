//! What touched what in the last tick, and what the next one goes on from.

use alloc::vec::Vec;

use lindworm_sim::{
    Angle, Changes, EntityId, Fx, StateHash, StateHasher, Table, Vec2, Watch, hash_fields,
};

use super::driven::{Drive, Driven};
use super::fine::Fine2;
use super::list::Marks;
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

/// Which objects touched during the last [`physics`](super::physics). Both need a collider, or
/// solid tiles.
///
/// Two objects touch once. Only if one of them is a map or has a free form, they can touch
/// in several directions, such as a player who stands on it and leans on its wall. There is
/// one touch for each of them then.
#[derive(Clone, Default)]
pub struct Touches {
    /// Those in which something moves, in the order of [`Touch::order`].
    moving: Vec<Touch>,
    /// All others, for each object in the same order. There can be a lot of them, and hardly any
    /// of them change in a tick.
    still: Table<Vec<Touch>>,
    // What the next tick goes on from.
    pub(super) grips: Vec<Grip>,
    pub(super) holds: Vec<Hold>,
    pub(super) exact: Vec<Exact>,
    pub(super) driven: Driven,
}

impl StateHash for Touches {
    /// Where a touch is kept makes no difference.
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Touches { moving: _, still: _, grips, holds, exact, driven } = self;
        self.iter().fold(0_u32, |count, _| count + 1).hash_into(hasher);
        self.iter().for_each(|touch| touch.hash_into(hasher));
        grips.hash_into(hasher);
        holds.hash_into(hasher);
        exact.hash_into(hasher);
        driven.hash_into(hasher);
    }
}

impl Rebuild for Touches {
    fn rebuilt(&self) -> Touches {
        let Touches { moving, still, grips, holds, exact, driven } = self;
        Touches {
            moving: moving.clone(),
            still: still.without_shortcuts(),
            grips: grips.clone(),
            holds: holds.clone(),
            exact: exact.clone(),
            driven: driven.rebuilt(),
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
}
hash_fields!(Exact { object, position, turn });

/// Where a hinge got hold of the other object.
#[derive(Clone)]
pub(super) struct Hold {
    pub object: EntityId,
    pub to: Option<EntityId>,
    pub at: Vec2,
    /// Seen from the other object, like its `Place` sees it.
    pub point: Vec2,
    /// How far the object was turned, seen from the other one.
    pub angle: Angle,
    pub push: Fine2,
}
hash_fields!(Hold { object, to, at, point, angle, push });

impl Touches {
    pub fn of(&self, id: EntityId) -> impl Iterator<Item = &Touch> {
        let start = self.moving.partition_point(|touch| touch.object < id);
        let moving = self.moving.iter().skip(start).take_while(move |touch| touch.object == id);
        merged(moving, self.still.get(id).into_iter().flatten())
    }

    /// Every pair, once for each of the two objects.
    pub fn iter(&self) -> impl Iterator<Item = &Touch> {
        merged(self.moving.iter(), self.still.iter().flat_map(|(_, touches)| touches))
    }

    pub fn between(&self, object: EntityId, other: EntityId) -> Option<&Touch> {
        let find = |touches: &'_ [Touch]| {
            let place = touches.partition_point(|touch| touch.objects() < (object, other));
            let is_there = |touch: &&Touch| touch.objects() == (object, other);
            touches.get(place).filter(is_there).map(|_| place)
        };
        if let Some(place) = find(&self.moving) {
            return self.moving.get(place);
        }
        let still = self.still.get(object)?;
        still.get(find(still)?)
    }

    /// Puts what a tick found in the place of what moved in the last one.
    pub(super) fn set_moving(&mut self, mut found: Vec<Touch>) {
        found.sort_by_key(Touch::order);
        // Several tiles that hold something in the same way are one touch.
        found.dedup_by(|next, touch| {
            let is_same = next.objects() == touch.objects() && next.away == touch.away;
            is_same && next.cell.is_some() && touch.cell.is_some()
        });
        self.moving = found;
    }

    /// Notes that these objects, which stand still, touched for the first time in the last tick.
    pub(super) fn age(&mut self, objects: &[EntityId]) {
        for id in objects {
            let touches = self.still.get_mut(*id).into_iter().flatten();
            touches.for_each(|touch| touch.is_new = false);
        }
    }

    /// Forgets all touches between things that stand still.
    pub(super) fn forget_still(&mut self) {
        self.still.retain(|_| false);
    }

    /// Forgets those of everything at these places in the pool.
    pub(super) fn take_out(&mut self, gone: &Marks) {
        let mut others = Marks::default();
        for index in gone.iter() {
            let Some((id, _)) = self.still.at_index(index) else { continue };
            for touch in self.still.remove(id).into_iter().flatten() {
                others.add(touch.other.index());
            }
        }
        for index in others.iter() {
            let Some((id, _)) = self.still.at_index(index) else { continue };
            let Some(touches) = self.still.get_mut(id) else { continue };
            touches.retain(|touch| !gone.has(touch.other.index()));
            if touches.is_empty() {
                self.still.remove(id);
            }
        }
    }

    /// Adds new touches between things that stand still.
    pub(super) fn put_in(&mut self, mut new: Vec<Touch>) {
        new.sort_by_key(Touch::order);
        for touches in new.chunk_by(|touch, next| touch.object == next.object) {
            let Some(id) = touches.first().map(|touch| touch.object) else { continue };
            if !self.still.has(id) {
                self.still.set(id, Vec::new());
            }
            if let Some(known) = self.still.get_mut(id) {
                known.extend(touches);
                known.sort_by_key(Touch::order);
            }
        }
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
        let Touches { moving, still, grips, holds, exact, driven } = now;
        self.moving.clone_from(moving);
        self.still.follow(still, watch);
        self.grips.clone_from(grips);
        self.holds.clone_from(holds);
        self.exact.clone_from(exact);
        self.driven.follow(driven, watch);
    }

    /// How far something without a body came in the last [`physics`](super::physics).
    pub(crate) fn drive(&self, object: EntityId) -> Option<&Drive> {
        self.driven.of(object)
    }
}

/// Both in one order, if each of them already is.
fn merged<'a>(
    one: impl Iterator<Item = &'a Touch>,
    other: impl Iterator<Item = &'a Touch>,
) -> impl Iterator<Item = &'a Touch> {
    let (mut one, mut other) = (one.peekable(), other.peekable());
    core::iter::from_fn(move || match (one.peek(), other.peek()) {
        (Some(next), Some(later)) if next.order() > later.order() => other.next(),
        (Some(_), _) => one.next(),
        (None, _) => other.next(),
    })
}
