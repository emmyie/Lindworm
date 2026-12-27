//! What changes about a mover in the small steps of a tick.
//!
//! Several threads work on the movers at the same time. No two of them ever have one that can be
//! pushed, because of the [colors](super::colors). So a mover needs no lock, and its numbers
//! only have to be atomic, because the compiler does not know about colors. Reading and writing
//! them like this takes about as long as with plain numbers.

use core::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use super::fine::{Fine, Fine2};
use super::solver::{FASTEST, Mover, STEP};

/// A place or a speed that everybody can read, and one thread changes.
#[derive(Default)]
pub struct Shared2([AtomicI64; 2]);

impl Shared2 {
    pub fn new(at: Fine2) -> Shared2 {
        Shared2([at.x, at.y].map(|side| AtomicI64::new(side.raw())))
    }

    pub fn get(&self) -> Fine2 {
        let [x, y] = &self.0;
        let get = |side: &AtomicI64| Fine::from_raw(side.load(Ordering::Relaxed));
        Fine2::new(get(x), get(y))
    }

    pub fn set(&self, at: Fine2) {
        for (side, new) in self.0.iter().zip([at.x, at.y]) {
            side.store(new.raw(), Ordering::Relaxed);
        }
    }
}

/// A [`Mover`] while it moves.
pub struct Live {
    position: Shared2,
    along: Shared2,
    velocity: Shared2,
    spin: AtomicI64,
    turn: AtomicU32,
    lightness: Fine,
    turn_lightness: Fine,
}

impl Live {
    pub fn new(mover: &Mover) -> Live {
        Live {
            position: Shared2::new(mover.position),
            along: Shared2::new(mover.along),
            velocity: Shared2::new(mover.velocity),
            spin: AtomicI64::new(mover.spin.raw()),
            turn: AtomicU32::new(mover.turn),
            lightness: mover.lightness,
            turn_lightness: mover.turn_lightness,
        }
    }

    pub fn write_back(&self, mover: &mut Mover) {
        mover.position = self.position();
        mover.along = self.along();
        mover.velocity = self.velocity.get();
        mover.spin = self.spin();
        mover.turn = self.turn();
    }

    pub fn position(&self) -> Fine2 {
        self.position.get()
    }

    /// Where its right side points.
    pub fn along(&self) -> Fine2 {
        self.along.get()
    }

    pub fn turn(&self) -> u32 {
        self.turn.load(Ordering::Relaxed)
    }

    pub fn lightness(&self) -> Fine {
        self.lightness
    }

    pub fn turn_lightness(&self) -> Fine {
        self.turn_lightness
    }

    pub fn spin(&self) -> Fine {
        Fine::from_raw(self.spin.load(Ordering::Relaxed))
    }

    pub fn turn_faster(&self, change: Fine) {
        // Whatever nothing can turn belongs to several colors.
        if self.turn_lightness > Fine::ZERO {
            self.spin.store((self.spin() + change).raw(), Ordering::Relaxed);
        }
    }

    /// See [`Mover::haste`].
    pub fn haste(&self, reach: Fine) -> Fine {
        let velocity = self.velocity.get();
        (velocity.x.abs() + velocity.y.abs() + self.spin().abs() * reach) * STEP
    }

    pub fn speed_at(&self, arm: Fine2) -> Fine2 {
        self.velocity.get() + arm.left() * self.spin()
    }

    pub fn nudge(&self, arm: Fine2, push: Fine2) {
        // Whatever nothing can push belongs to several colors.
        if self.lightness > Fine::ZERO {
            self.velocity.set(self.velocity.get() + push * self.lightness);
            self.turn_faster(arm.cross(push) * self.turn_lightness);
        }
    }

    /// How much its speed along `way` changes, for each unit of push.
    pub fn give(&self, arm: Fine2, way: Fine2) -> Fine {
        let turn = arm.cross(way);
        self.lightness + turn * turn * self.turn_lightness
    }

    /// How its speed at the end of `arm` changes, for a push of `way`.
    pub fn given(&self, arm: Fine2, way: Fine2) -> Fine2 {
        way * self.lightness + arm.left() * (arm.cross(way) * self.turn_lightness)
    }

    pub fn speed_up(&self, mover: &Mover) {
        let mut velocity = self.velocity.get();
        velocity.y -= mover.gravity * STEP;
        let kept = (Fine::ONE - mover.drag * STEP).max(Fine::ZERO);
        let limit = |speed: Fine| (speed * kept).clamp(-FASTEST, FASTEST);
        self.velocity.set(Fine2::new(limit(velocity.x), limit(velocity.y)));
        self.spin.store(limit(self.spin()).raw(), Ordering::Relaxed);
    }

    pub fn advance(&self) {
        self.position.set(self.position() + self.velocity.get() * STEP);
        let turn = self.turn().wrapping_add((self.spin() * STEP).to_turn());
        self.turn.store(turn, Ordering::Relaxed);
        self.along.set(Fine2::from_turn(turn));
    }
}
