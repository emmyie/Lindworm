//! For tests of your own rules: record a run, repeat it, and check that it always
//! ends the same way.
//!
//! They are ordinary Rust tests, run with `cargo test` in the folder of the game.
//! A test needs no window:
//!
//! - [`start_scene!`](crate::start_scene) gives what the game starts from, with all
//!   scenes and animations. [`check`](crate::check) lists what in it does not fit
//!   the code.
//! - [`Sim`] is a running game. `step` does one tick with what the
//!   player presses, `game` is the world to look at, and `hash` sums it up.
//! - [`Recording`] keeps the seed and every input, which is enough to repeat a run.
//!
//! A [`Trial`] is a game whose world a test can change, to try a rule in a situation
//! that would take long to get to.
//!
//! [`kept_run`] reads a run that the editor kept in a file, and [`play_to_end`] repeats
//! it, so that a mistake that was corrected once does not come back.
//!
//! [`broken_check`] asks all [checks](crate::Check) of the game, and a [`Trial`] does so
//! after every tick. [`explore`] plays with random keys to find what breaks them, and what
//! makes a rule panic. It goes on from states where something new happened, and
//! often gets further than keys from the start would. A [`Failure`] has the run, made as short
//! as [`shorten`] can make it. A [`RandomPlayer`] presses anything in a loop of your own.
//!
//! [`hashes_to_store`] sums up a run as a text to keep, and [`check_stored_hashes`] compares
//! a run with it, here or on another computer. It names the first tick and the part of the
//! state that differ. [`play`] gives the hash after every tick.
//! [`check_rollback`] notices state that a snapshot misses, [`check_rebuild`] something
//! kept to save time that became wrong, and [`check_independent`] state outside of the
//! world, such as a global variable.
//! [`check_wrong_guesses`] goes back after wrong inputs, as rollback netcode does, and so
//! also notices what a snapshot misses but the same inputs would put back.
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

use lindworm_run::RunFile;
pub use lindworm_run::peers::{GuessError, check_wrong_guesses};
use lindworm_run::step_or_crash;
pub use lindworm_run::{
    Crash, Explored, Failure, Recording, RunError, check_independent, check_rebuild,
    check_rollback, check_stored_hashes, compare, explore, hashes_to_store, play, shorten,
};
pub use lindworm_world::RandomPlayer;
use lindworm_world::{Actions, Issue, MAIN, Pad, Pads, Project, Scene, Sim, Tick, split};

/// Whether a level that is loaded in regions has what belongs into them in its scene.
fn is_in_one_piece(all: &Scene) -> bool {
    let in_regions = all.others.iter().filter(|(_, level)| level.regions > 0);
    in_regions.map(|(_, level)| split(all, level)).any(|(_, regions)| !regions.is_empty())
}

/// Reads a run from a [`RunFile`]. `actions` are those that the game has now, because its
/// rules ask for these.
///
/// # Errors
///
/// If the text is not a run, or if the scenes in it do not fit the code any more. Without
/// that, a renamed field would lose its values, and the run would test something else.
pub fn kept_run<W: Project>(text: &str, actions: &Actions) -> Result<Recording<W>, String> {
    let run = RunFile::parse(text)?.with_actions(actions);
    if let Some(issue) = lindworm_world::check::<W>(&run.scenes).first() {
        let problem = describe(issue, &run.scenes);
        return Err(format!("the scenes of the run do not fit the code. {problem}"));
    }
    // The editor keeps each level in one piece. A run that was written by hand may not.
    let scenes = if is_in_one_piece(&run.scenes) {
        run.scenes.clone().in_regions()
    } else {
        crate::with_land(run.scenes.clone())?
    };
    let mut recording = Recording::new(run.seed, &scenes);
    run.pads.iter().for_each(|pads| recording.push(pads));
    Ok(recording)
}

/// What the game cannot use in its scenes and tables, one line each. The editor shows the
/// same next to what they are about.
pub fn problems<W: Project>(scenes: &Scene) -> Vec<String> {
    let issues = lindworm_world::check::<W>(scenes);
    issues.iter().map(|issue| describe(issue, scenes)).collect()
}

/// Prints [`problems`], so that a wrong field does not stay silent.
fn warn<W: Project>(scenes: &Scene) {
    for problem in problems::<W>(scenes) {
        eprintln!("{problem}");
    }
}

/// The same, for a game that `cargo run` started. A game that was exported stays quiet.
#[doc(hidden)]
pub fn warn_in_cargo<W: Project>(scenes: &Scene) {
    if std::env::var_os("CARGO_MANIFEST_DIR").is_some() {
        warn::<W>(scenes);
    }
}

/// Such as `cave: Guard.walker.speed: it has no such field`.
fn describe(issue: &Issue, all: &Scene) -> String {
    if let Some([table, row]) = &issue.row {
        // A problem with all of a table or of a row names no more than that.
        let place = [table, row, &issue.field];
        let place: Vec<&str> =
            place.into_iter().map(String::as_str).filter(|part| !part.is_empty()).collect();
        return format!("{}: {}", place.join(", "), issue.problem);
    }
    let scene = if issue.scene.is_empty() { Some(all) } else { all.other(&issue.scene) };
    let object = scene.and_then(|scene| scene.get(issue.object));
    let name = object.map_or("", |object| &object.name);
    let place = [name, &issue.component, &issue.field];
    let place: Vec<&str> = place.into_iter().filter(|part| !part.is_empty()).collect();
    let scene = if issue.scene.is_empty() { MAIN } else { &issue.scene };
    format!("{scene}: {}: {}", place.join("."), issue.problem)
}

/// Repeats a run, and gives the game as it is at its end.
///
/// # Errors
///
/// If a rule panics or a [check](crate::Check) of the game does not hold, with the tick.
pub fn play_to_end<W: Project>(recording: &Recording<W>) -> Result<Sim<W>, String> {
    let mut sim = recording.first_state();
    for pads in recording.ticks() {
        step_or_crash(&mut sim, pads).map_err(|crash| crash.to_string())?;
        if let Some(problem) = broken_check(sim.game()) {
            return Err(format!("tick {} broke the check {problem}", sim.tick()));
        }
    }
    Ok(sim)
}

/// The first check of the game that this world does not pass, with what it says.
pub fn broken_check<W: Project>(world: &W) -> Option<String> {
    W::CHECKS.iter().find_map(|(name, check)| Some(format!("{name}: {}", check(world)?)))
}

/// A game whose world can be changed between two ticks. Use it to test one rule: put
/// the objects where they have to be, do a few ticks, and look at what came of it.
///
/// Inputs alone do not repeat such a run. For a recording, use a [`Sim`].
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
    /// A game before its first tick, like that of [`Sim::new`](crate::Sim::new). What it
    /// cannot use in the scenes is printed.
    pub fn new(seed: u64, scenes: &Scene) -> Trial<W> {
        warn::<W>(scenes);
        Trial { world: W::new(seed, scenes), tick: 0 }
    }

    /// How many ticks have been done.
    pub fn tick(&self) -> u32 {
        self.tick
    }

    /// Does one tick with what the player presses, in the way the game does it. For several
    /// players, give it [`Pads`].
    ///
    /// # Panics
    ///
    /// If a [check](crate::Check) of the game does not hold afterwards.
    #[track_caller]
    pub fn step(&mut self, pads: impl Into<Pads>) {
        let tick = Tick { number: self.tick, inputs: &pads.into() };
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
