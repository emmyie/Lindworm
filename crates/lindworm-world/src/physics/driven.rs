//! Things without a body that a tween or a rule moves, such as a lift. They carry what
//! stands on them, and push away what is in their way.
//!
//! Nobody has to say how fast they are. It follows from where they were in the last tick.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use lindworm_sim::{
    Angle, Changes, EntityId, Fx, StateHash, StateHasher, Table, Vec2, Watch, fx, hash_fields,
};

use super::fine::{Fine, Fine2};
use super::list::Marks;
use super::solver::Mover;
use crate::blocks::distance;
use crate::rebuild::Rebuild;
use crate::{Place, TICKS_PER_SECOND};

/// What gets further than this in one tick was put there by a rule and did not move. This
/// is 60 units per second.
const FURTHEST: Fx = fx!(1);

/// The same for turning: an eighth of a turn.
const MOST_TURNED: u16 = 1 << 13;

/// Where everything solid without a body was in the last physics.
#[derive(Clone, Default)]
pub struct Driven {
    seen: Table<Seen>,
    /// What came from another place in the last tick, in the order of the objects.
    moving: Vec<Drive>,
}

#[derive(Clone, PartialEq, Eq)]
struct Seen {
    position: Vec2,
    angle: Angle,
}

/// How far something moved in a tick.
#[derive(Clone)]
pub struct Drive {
    pub object: EntityId,
    pub way: Vec2,
    pub turn: Angle,
}
hash_fields!(Drive { object, way, turn });

impl StateHash for Driven {
    /// Places are left out. They are those of the objects, unless something moved, and a
    /// game in which nothing does keeps the hashes that it had before there was any of this.
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Driven { seen: _, moving } = self;
        if !moving.is_empty() {
            moving.hash_into(hasher);
        }
    }
}

impl Rebuild for Driven {
    fn rebuilt(&self) -> Driven {
        let Driven { seen, moving } = self;
        Driven { seen: seen.without_shortcuts(), moving: moving.clone() }
    }
}

impl Driven {
    /// Finds out what moved since the last tick. `solid` is everything solid without a body, or
    /// only that part of it that is at one of the `looked` at places in the pool, if nothing
    /// changed anywhere else.
    pub fn go_on(&mut self, solid: &BTreeMap<EntityId, &Place>, looked: Option<&Marks>) {
        let gone: Vec<EntityId> = match looked {
            Some(looked) => {
                let known = looked.iter().filter_map(|index| self.seen.at_index(index));
                known.map(|(id, _)| id).filter(|id| !solid.contains_key(id)).collect()
            }
            None => {
                let known = self.seen.iter().map(|(id, _)| id);
                known.filter(|id| !solid.contains_key(id)).collect()
            }
        };
        for id in gone {
            self.seen.remove(id);
        }
        self.moving.clear();
        for (id, place) in solid {
            let Place { position, angle, .. } = **place;
            let now = Seen { position, angle };
            let before = self.seen.get(*id);
            if before != Some(&now) {
                self.moving.extend(before.and_then(|before| before.way_to(&now, *id)));
                self.seen.set(*id, now);
            }
        }
    }

    /// Notes from now on whether somebody puts other places here, such as those of another run.
    pub fn watch(&mut self, watch: &Watch) {
        self.seen.watch(watch);
    }

    pub fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.seen.changes(watch)
    }

    /// The same as [`Table::follow`].
    pub fn follow(&mut self, now: &mut Driven, watch: &Watch) {
        let Driven { seen, moving } = now;
        self.seen.follow(seen, watch);
        self.moving.clone_from(moving);
    }

    pub fn iter(&self) -> impl Iterator<Item = &Drive> {
        self.moving.iter()
    }

    pub fn of(&self, object: EntityId) -> Option<&Drive> {
        let place = self.moving.binary_search_by_key(&object, |drive| drive.object).ok()?;
        self.moving.get(place)
    }
}

impl Seen {
    /// Nothing for what was put somewhere else.
    fn way_to(&self, now: &Seen, object: EntityId) -> Option<Drive> {
        let way = distance(self.position, now.position);
        let turn = now.angle - self.angle;
        let turned = turn.raw().min(turn.raw().wrapping_neg());
        let is_near = way.is_within(FURTHEST, Vec2::ZERO) && turned <= MOST_TURNED;
        is_near.then_some(Drive { object, way, turn })
    }
}

impl Drive {
    /// Units per second.
    pub fn velocity(&self) -> Vec2 {
        self.way * Fx::int(TICKS_PER_SECOND as i32)
    }

    /// How far it turned, where 2^32 is a full turn.
    fn turned(&self) -> u32 {
        u32::from(self.turn.raw()) << 16
    }

    /// What the solver sees: something that nothing can push. It is where it ends up, so that
    /// its parts can be put around it. [`Drive::go_back`] has to follow.
    pub fn mover(&self, position: Fine2, turn: u32) -> Mover {
        let rate = Fine::ratio(TICKS_PER_SECOND.into(), 1);
        Mover {
            position,
            turn,
            velocity: Fine2::from(self.way) * rate,
            spin: Fine::from_turn(self.turned()) * rate,
            along: Fine2::from_turn(turn),
            is_driven: true,
            ..Mover::default()
        }
    }

    /// To where it was at the start of the tick.
    pub fn go_back(&self, mover: &mut Mover) {
        mover.position = mover.position - self.way.into();
        mover.turn = mover.turn.wrapping_sub(self.turned());
        mover.along = Fine2::from_turn(mover.turn);
    }
}
