//! Deterministic building blocks for game rules.
//!
//! The same seed and inputs must give the same state on every tick, on every
//! platform. `docs/DETERMINISM.md` lists the rules this crate enforces.
//!
//! The crate is `no_std`, so clocks, files, threads and hash maps are not
//! available here at all.
//!
//! # Example
//!
//! A game for one player, whose input adds to a total:
//!
//! ```
//! use lindworm_sim::{Game, Input, Sim, System, hash_fields};
//!
//! #[derive(Clone, Copy, Default)]
//! struct Points(u8);
//!
//! impl Input for Points {
//!     fn to_bits(self) -> u64 {
//!         self.0.into()
//!     }
//!     fn from_bits(bits: u64) -> Points {
//!         Points(bits as u8)
//!     }
//! }
//!
//! #[derive(Clone)]
//! struct Tally {
//!     total: u64,
//! }
//! hash_fields!(Tally { total });
//!
//! impl Game for Tally {
//!     type Input = Points;
//!     type Start = ();
//!     const NAME: &'static str = "tally";
//!     const PLAYERS: u32 = 1;
//!     const SYSTEMS: &'static [System<Tally>] =
//!         &[System { name: "add", run: |game, tick| game.total += u64::from(tick.inputs[0].0) }];
//!
//!     fn new(seed: u64, _: &()) -> Tally {
//!         Tally { total: seed }
//!     }
//! }
//!
//! let mut sim = Sim::<Tally>::new(0, &());
//! let snapshot = sim.clone();
//! sim.step(&[Points(5)]);
//! assert_eq!(sim.game().total, 5);
//!
//! // Going back and repeating the tick gives exactly the same state.
//! let mut again = snapshot;
//! again.step(&[Points(5)]);
//! assert_eq!(again.hash(), sim.hash());
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod angle;
mod fx;
mod game;
mod hash;
mod rng;
mod sine_table;
mod storage;
mod vec2;

pub use angle::Angle;
pub use fx::Fx;
pub use game::{Game, Input, Sim, System, Tick};
pub use hash::{StateHash, StateHasher};
pub use rng::Rng;
pub use storage::{EntityId, Pool, Table};
pub use vec2::Vec2;
