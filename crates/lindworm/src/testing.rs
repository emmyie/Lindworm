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
//! A [`Trial`] is a game whose world a test can change, to try a rule in a situation
//! that would take long to get to.
//!
//! [`broken_check`] asks all [checks](crate::Check) of the game, and a [`Trial`] does so
//! after every tick. A [`RandomPlayer`] presses anything, to find what breaks them.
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
pub use lindworm_world::RandomPlayer;
use lindworm_world::{Pad, Project, Scene, Tick};

/// The first check of the game that this world does not pass, with what it says.
pub fn broken_check<W: Project>(world: &W) -> Option<String> {
    W::CHECKS.iter().find_map(|(name, check)| Some(format!("{name}: {}", check(world)?)))
}

/// A game whose world can be changed between two ticks. Use it to test one rule: put
/// the objects where they have to be, do a few ticks, and look at what came of it.
///
/// Inputs alone do not repeat such a run. For a recording, use a [`Sim`](crate::Sim).
///
/// ```
/// use lindworm::prelude::*;
/// use lindworm::testing::Trial;
/// use lindworm::Scene;
///
/// # lindworm::project! { components {} systems { lindworm::physics } }
/// let mut trial = Trial::<World>::new(1, &Scene::default());
/// let stone = trial.world.objects.add("Stone");
/// trial.world.place.set(stone, Place::default());
/// trial.world.body.set(stone, Body::default());
/// trial.world.collider.set(stone, Collider::default());
/// trial.wait(60);
/// assert!(trial.world.place[stone].position.y < fx!(-1));
/// ```
#[derive(Clone)]
pub struct Trial<W> {
    pub world: W,
    tick: u32,
}

impl<W: Project> Trial<W> {
    /// A game before its first tick, like that of [`Sim::new`](crate::Sim::new).
    pub fn new(seed: u64, scenes: &Scene) -> Trial<W> {
        Trial { world: W::new(seed, scenes), tick: 0 }
    }

    /// How many ticks have been done.
    pub fn tick(&self) -> u32 {
        self.tick
    }

    /// Does one tick with what the player presses, in the way the game does it.
    ///
    /// # Panics
    ///
    /// If a [check](crate::Check) of the game does not hold afterwards.
    #[track_caller]
    pub fn step(&mut self, pad: Pad) {
        let tick = Tick { number: self.tick, inputs: &[pad] };
        for system in W::SYSTEMS {
            (system.run)(&mut self.world, &tick);
        }
        self.tick += 1;
        if let Some(problem) = broken_check(&self.world) {
            panic!("tick {} broke the check {problem}", self.tick);
        }
    }

    /// Does some ticks without a key.
    #[track_caller]
    pub fn wait(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step(Pad::default());
        }
    }
}
