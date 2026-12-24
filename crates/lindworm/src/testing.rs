//! For tests of your own rules: record a run, repeat it, and check that it always
//! ends the same way.
//!
//! They are ordinary Rust tests, run with `cargo test` in the folder of the game.
//! A test needs no window:
//!
//! - [`start_scene!`](crate::start_scene) gives what the game starts from, with all
//!   scenes and animations. [`check`](crate::check) lists what in it does not fit
//!   the code.
//! - [`Sim`](crate::Sim) is a running game. `step` does one tick with what the
//!   player presses, `game` is the world to look at, and `hash` sums it up.
//! - [`Recording`] keeps the seed and every input, which is enough to repeat a run.
//!
//! [`play`] gives the hash after every tick, to store and [`compare`] with later.
//! [`check_rollback`] notices state that a snapshot misses, and
//! [`check_independent`] state outside of the world, such as a global variable.
//!
//! ```
//! use lindworm::prelude::*;
//! use lindworm::testing::{Recording, check_independent, check_rollback};
//! use lindworm::{Pad, Scene, Sim};
//!
//! # lindworm::project! { components {} systems {} }
//! // A game reads its own: lindworm::start_scene!("../scenes/main.scene").unwrap()
//! let scene = Scene::default();
//! let mut sim = Sim::<World>::new(7, &scene);
//! let mut recording = Recording::<World>::new(7, &scene);
//! for _ in 0..600 {
//!     // A bot would look at `sim.game()` to choose.
//!     let pad = Pad::new([Button::Right].into_iter(), [0, 0]);
//!     recording.push(&[pad]);
//!     sim.step(&[pad]);
//! }
//! assert_eq!(sim.tick(), 600);
//! check_rollback(&recording, 8).unwrap();
//! check_independent(&recording).unwrap();
//! ```

pub use lindworm_run::{
    Crash, Recording, RunError, check_independent, check_rollback, compare, play,
};
