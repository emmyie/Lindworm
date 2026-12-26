//! Things without a body that a tween or a rule moves, such as a lift. They carry what
//! stands on them, and push away what is in their way.
//!
//! Nobody has to say how fast they are. It follows from where they were in the last tick.

use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, StateHash, StateHasher, Vec2, fx, hash_fields};

use super::fine::{Fine, Fine2};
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
    /// In the order of the objects. Copies share it, because in most levels nothing changes.
    seen: Arc<Vec<Seen>>,
    /// What came from another place in the last tick, in the same order.
    moving: Vec<Drive>,
}

#[derive(Clone, PartialEq, Eq)]
struct Seen {
    object: EntityId,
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
        Driven { seen: Arc::new(seen.to_vec()), moving: moving.clone() }
    }
}

impl Driven {
    /// The same a tick later, when everything solid without a body is at these places.
    pub fn next<'a>(&self, places: impl Iterator<Item = (EntityId, &'a Place)>) -> Driven {
        let seen = places.map(|(object, place)| {
            let Place { position, angle, .. } = *place;
            Seen { object, position, angle }
        });
        let mut seen: Vec<Seen> = seen.collect();
        seen.sort_by_key(|seen| seen.object);
        // A map can also have a collider.
        seen.dedup_by_key(|seen| seen.object);
        if *self.seen == seen {
            return Driven { seen: self.seen.clone(), moving: Vec::new() };
        }
        let moving = seen.iter().filter_map(|now| self.drive(now)).collect();
        Driven { seen: Arc::new(seen), moving }
    }

    /// Nothing for what stands still, is new, or was put somewhere else.
    fn drive(&self, now: &Seen) -> Option<Drive> {
        let before = self.seen.binary_search_by_key(&now.object, |seen| seen.object).ok()?;
        let before = self.seen.get(before).filter(|before| *before != now)?;
        let way = distance(before.position, now.position);
        let turn = now.angle - before.angle;
        let turned = turn.raw().min(turn.raw().wrapping_neg());
        let is_near = way.is_within(FURTHEST, Vec2::ZERO) && turned <= MOST_TURNED;
        is_near.then_some(Drive { object: now.object, way, turn })
    }

    pub fn iter(&self) -> impl Iterator<Item = &Drive> {
        self.moving.iter()
    }

    pub fn of(&self, object: EntityId) -> Option<&Drive> {
        let place = self.moving.binary_search_by_key(&object, |drive| drive.object).ok()?;
        self.moving.get(place)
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
