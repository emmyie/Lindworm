use std::collections::VecDeque;
use std::fmt;

use lindworm_sim::{Game, Sim};

use crate::{Crash, Replay, step_or_crash};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RunError {
    WrongGame {
        expected: &'static str,
        found: String,
    },
    Crash(Crash),
    /// Two runs that should be identical first differ after this many ticks.
    Diverged {
        tick: usize,
        check: &'static str,
    },
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::WrongGame { expected, found } => {
                write!(f, "this replay is for `{found}`, but the game is `{expected}`")
            }
            RunError::Crash(crash) => crash.fmt(f),
            RunError::Diverged { tick, check } => {
                write!(f, "{check}: the state first differs after {tick} ticks")
            }
        }
    }
}

impl std::error::Error for RunError {}

/// Repeats a recording. Returns the state hash before the first tick, then the
/// hash after every tick.
///
/// # Errors
///
/// If the recording is for another game, or if a rule panics.
pub fn play<G: Game>(replay: &Replay) -> Result<Vec<u64>, RunError> {
    if replay.game != G::NAME {
        return Err(RunError::WrongGame { expected: G::NAME, found: replay.game.clone() });
    }
    let mut sim = Sim::<G>::new(replay.seed);
    let mut hashes = vec![sim.hash()];
    for inputs in replay.ticks() {
        step_or_crash(&mut sim, &inputs).map_err(RunError::Crash)?;
        hashes.push(sim.hash());
    }
    Ok(hashes)
}

/// Checks that two lists of hashes are the same. `check` names the comparison
/// in the error message.
///
/// # Errors
///
/// [`RunError::Diverged`] with the first difference. A list that ends early
/// counts as different.
pub fn compare(expected: &[u64], actual: &[u64], check: &'static str) -> Result<(), RunError> {
    let same = expected.iter().zip(actual).take_while(|(a, b)| a == b).count();
    if same == expected.len() && same == actual.len() {
        Ok(())
    } else {
        Err(RunError::Diverged { tick: same, check })
    }
}

/// On every tick, goes back `depth` ticks and runs them again, as rollback
/// netcode does. Catches state that a snapshot misses.
///
/// # Errors
///
/// If the result differs from a plain run, or if [`play`] fails.
///
/// # Panics
///
/// If `depth` is 0.
pub fn check_rollback<G: Game>(replay: &Replay, depth: usize) -> Result<(), RunError> {
    assert!(depth > 0, "rolling back 0 ticks checks nothing");
    let expected = play::<G>(replay)?;
    let mut actual = vec![expected[0]];
    let mut sim = Sim::<G>::new(replay.seed);
    let mut recent: VecDeque<(Sim<G>, Vec<G::Input>)> = VecDeque::new();
    for inputs in replay.ticks() {
        recent.push_back((sim.clone(), inputs));
        if recent.len() > depth {
            recent.pop_front();
        }
        // Continue from the oldest snapshot, so that any error adds up.
        sim = recent[0].0.clone();
        for (snapshot, inputs) in &mut recent {
            *snapshot = sim.clone();
            step_or_crash(&mut sim, inputs).map_err(RunError::Crash)?;
        }
        actual.push(sim.hash());
    }
    compare(&expected, &actual, "rolling back")
}

/// Steps two games in turn and expects the same results as running them alone.
/// Catches state hidden outside the game, such as a global variable.
///
/// # Errors
///
/// If either result differs, or if [`play`] fails.
pub fn check_independent<G: Game>(replay: &Replay) -> Result<(), RunError> {
    let mut other = replay.clone();
    other.seed = other.seed.wrapping_add(1);
    let expected = [play::<G>(replay)?, play::<G>(&other)?];
    let mut sims = [Sim::<G>::new(replay.seed), Sim::<G>::new(other.seed)];
    let mut actual = sims.each_ref().map(|sim| vec![sim.hash()]);
    for inputs in replay.ticks() {
        for (sim, hashes) in sims.iter_mut().zip(&mut actual) {
            step_or_crash(sim, &inputs).map_err(RunError::Crash)?;
            hashes.push(sim.hash());
        }
    }
    compare(&expected[0], &actual[0], "running two games in turn")?;
    compare(&expected[1], &actual[1], "running two games in turn")
}
