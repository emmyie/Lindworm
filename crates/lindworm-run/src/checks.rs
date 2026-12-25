use std::collections::VecDeque;
use std::fmt;

use lindworm_sim::{Game, Sim, StateHasher};

use crate::{Crash, Recording, step_or_crash};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RunError {
    Crash(Crash),
    /// Two runs that should be identical first differ after this many ticks.
    Diverged {
        tick: usize,
        check: &'static str,
        /// Which parts of the state differ, in words. It is empty if only hashes were
        /// compared.
        what: String,
    },
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Crash(crash) => crash.fmt(f),
            RunError::Diverged { tick, check, what } => {
                write!(f, "{check}: the state first differs after {tick} ticks")?;
                if what.is_empty() { Ok(()) } else { write!(f, ". {what}") }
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
/// If a rule panics.
pub fn play<G: Game>(recording: &Recording<G>) -> Result<Vec<u64>, RunError> {
    let mut sim = recording.first_state();
    let mut hashes = vec![sim.hash()];
    for inputs in recording.ticks() {
        step_or_crash(&mut sim, inputs).map_err(RunError::Crash)?;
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
        Err(RunError::Diverged { tick: same, check, what: String::new() })
    }
}

/// The hash of each [part](Game::hash_parts) of a state, with its name.
pub fn part_hashes<G: Game>(game: &G) -> Vec<(&'static str, u64)> {
    let mut parts = Vec::new();
    game.hash_parts(&mut |name, part| {
        let mut hasher = StateHasher::new();
        part.hash_into(&mut hasher);
        parts.push((name, hasher.finish()));
    });
    parts
}

/// What differs from the state that was expected, in words.
fn describe<G: Game>(game: &G, expected: &G) -> String {
    let both = part_hashes(game).into_iter().zip(part_hashes(expected));
    let differing = both.filter(|(one, other)| one != other);
    let differing: Vec<&str> = differing.map(|((name, _), _)| name).collect();
    let mut text = format!("It differs in: {}.", differing.join(", "));
    let more = differing.iter().find_map(|part| game.describe_difference(expected, part));
    if let Some(more) = more {
        text.push(' ');
        text.push_str(&more);
    }
    text
}

/// Compares a state that a check got with the plain run, whose hashes are `expected`.
fn expect_same<G: Game>(
    recording: &Recording<G>,
    expected: &[u64],
    sim: &Sim<G>,
    check: &'static str,
) -> Result<(), RunError> {
    let tick = sim.tick() as usize;
    if sim.hash() == expected[tick] {
        return Ok(());
    }
    // Only hashes of the plain run were kept, so it is played again up to here.
    let mut plain = recording.first_state();
    let repeats = recording.ticks().take(tick).all(|it| step_or_crash(&mut plain, it).is_ok());
    let what = if repeats && plain.hash() == expected[tick] {
        describe(sim.game(), plain.game())
    } else {
        "The plain run does not repeat either, so it cannot be told what differs.".to_owned()
    };
    Err(RunError::Diverged { tick, check, what })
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
pub fn check_rollback<G: Game>(recording: &Recording<G>, depth: usize) -> Result<(), RunError> {
    assert!(depth > 0, "rolling back 0 ticks checks nothing");
    let expected = play(recording)?;
    let mut sim = recording.first_state();
    let mut recent: VecDeque<(Sim<G>, &[G::Input])> = VecDeque::new();
    for inputs in recording.ticks() {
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
        expect_same(recording, &expected, &sim, "rolling back")?;
    }
    Ok(())
}

/// Every `every` ticks, goes on with a state in which everything that is only kept to
/// save time is worked out from nothing, see [`Game::rebuilt`]. Catches such a shortcut
/// that became wrong. A snapshot copies it as it is, so [`check_rollback`] cannot see that.
///
/// # Errors
///
/// If the result differs from a plain run, or if [`play`] fails.
///
/// # Panics
///
/// If `every` is 0.
pub fn check_rebuild<G: Game>(recording: &Recording<G>, every: u32) -> Result<(), RunError> {
    assert!(every > 0, "rebuilding every 0 ticks makes no sense");
    let expected = play(recording)?;
    let mut sim = recording.first_state();
    for inputs in recording.ticks() {
        if sim.tick().is_multiple_of(every) {
            sim = sim.rebuilt();
            // Nothing of the state may be lost either.
            expect_same(recording, &expected, &sim, "rebuilding")?;
        }
        step_or_crash(&mut sim, inputs).map_err(RunError::Crash)?;
        expect_same(recording, &expected, &sim, "going on from a rebuilt state")?;
    }
    Ok(())
}

/// Steps two games in turn and expects the same results as running them alone.
/// Catches state hidden outside the game, such as a global variable.
///
/// # Errors
///
/// If either result differs, or if [`play`] fails.
pub fn check_independent<G: Game>(recording: &Recording<G>) -> Result<(), RunError> {
    let mut other = recording.clone();
    other.seed = other.seed.wrapping_add(1);
    let expected = [play(recording)?, play(&other)?];
    let mut sims = [recording.first_state(), other.first_state()];
    for inputs in recording.ticks() {
        for ((sim, alone), expected) in sims.iter_mut().zip([recording, &other]).zip(&expected) {
            step_or_crash(sim, inputs).map_err(RunError::Crash)?;
            expect_same(alone, expected, sim, "running two games in turn")?;
        }
    }
    Ok(())
}
