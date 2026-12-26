//! Going back after guesses that are wrong on purpose, which needs only one player.

use std::fmt::Debug;
use std::ops::RangeInclusive;

use lindworm_sim::{Game, Rng, Sim};

use super::GuessError;
use crate::{Recording, play, step_or_crash};

/// The stream of the random numbers for guesses. Any number would do.
const STREAM: u64 = 0x12;

/// Repeats a recording, and again and again goes ahead with wrong inputs, goes back, and
/// does the right ones, as rollback netcode does after a bad guess. `depths` says how many
/// ticks it goes back: `8..=8` always 8, and `1..=30` any of these, chosen with the seed of
/// the recording. A wrong guess is what a player did on another tick.
///
/// [`check_rollback`](crate::check_rollback) repeats ticks with the same inputs, which
/// puts back a value that a snapshot misses. This one does not.
///
/// # Errors
///
/// If the state differs from a plain run, or if a rule panics.
///
/// # Panics
///
/// If `depths` is empty or has a 0 in it, or if the inputs of the recording are all the
/// same, so that no guess can be wrong.
pub fn check_wrong_guesses<G: Game>(
    recording: &Recording<G>,
    depths: RangeInclusive<u32>,
) -> Result<(), GuessError>
where
    G::Input: PartialEq + Debug,
{
    assert!(*depths.start() > 0, "going back 0 ticks checks nothing");
    assert!(!depths.is_empty(), "no depth is in {depths:?}");
    let guesses = Guesses::new(recording);
    let expected = play(recording).map_err(|error| failed(0, &error.to_string()))?;
    let mut random = Rng::new(recording.seed, STREAM);
    let mut sim = recording.first_state();
    let mut last = None;
    while (sim.tick() as usize) < expected.len() - 1 {
        // Some guesses turn out right before one is wrong.
        for _ in 0..random.below(3) {
            right_step(recording, &mut sim);
            compare(&sim, &expected, last.as_ref())?;
        }
        if sim.tick() as usize == expected.len() - 1 {
            break;
        }
        let depth = depths.start() + random.below(depths.end() - depths.start() + 1);
        let snapshot = sim.clone();
        let story = guesses.go_ahead(&mut sim, depth, &mut random)?;
        sim = snapshot;
        compare(&sim, &expected, Some(&story))?;
        right_step(recording, &mut sim);
        compare(&sim, &expected, Some(&story))?;
        last = Some(story);
    }
    Ok(())
}

fn failed(tick: u32, what: &str) -> GuessError {
    GuessError { peer: None, tick, message: format!("wrong guesses: {what}") }
}

/// The plain run has shown that this tick does not panic.
fn right_step<G: Game>(recording: &Recording<G>, sim: &mut Sim<G>) {
    if let Some(inputs) = recording.inputs_at(sim.tick()) {
        sim.step(inputs);
    }
}

fn compare<G: Game>(
    sim: &Sim<G>,
    expected: &[u64],
    last: Option<&String>,
) -> Result<(), GuessError> {
    let tick = sim.tick();
    if expected.get(tick as usize) == Some(&sim.hash()) {
        return Ok(());
    }
    let why = match last {
        Some(story) => format!(
            "{story} So a snapshot misses something that the wrong guesses changed, or the \
             rules use something outside of the state."
        ),
        None => {
            "It had not gone back yet, so the rules use something outside of the state.".to_owned()
        }
    };
    let what =
        format!("the state after {tick} ticks differs from a run that knew all inputs. {why}");
    Err(failed(tick, &what))
}

/// Wrong inputs, made from those of other ticks.
struct Guesses<'a, G: Game> {
    recording: &'a Recording<G>,
    /// A player who does not always do the same, and two of its inputs.
    differs: (usize, [G::Input; 2]),
}

impl<'a, G: Game> Guesses<'a, G>
where
    G::Input: PartialEq + Debug,
{
    fn new(recording: &'a Recording<G>) -> Guesses<'a, G> {
        let two_of = |player: usize| {
            let mut all = recording.ticks().map(|inputs| inputs[player]);
            let first = all.next()?;
            Some((player, [first, all.find(|input| *input != first)?]))
        };
        let differs = (0..G::PLAYERS as usize).find_map(two_of).expect(
            "all inputs of the recording are the same, so no guess can be wrong. Record a run \
             in which the players do something.",
        );
        Guesses { recording, differs }
    }

    /// Does `depth` ticks with wrong inputs, and says what was done.
    fn go_ahead(
        &self,
        sim: &mut Sim<G>,
        depth: u32,
        random: &mut Rng,
    ) -> Result<String, GuessError> {
        let first = sim.tick();
        let mut story = String::new();
        for _ in 0..depth {
            let (right, wrong) = self.wrong(sim.tick(), random);
            if story.is_empty() {
                story = format!(
                    "Before that, it went back {depth} ticks to tick {first}, after guessing \
                     {wrong:?} there and not {right:?}."
                );
            }
            step_or_crash(sim, &wrong).map_err(|crash| {
                let what = format!("{crash}, with inputs that were guessed. {story}");
                failed(crash.tick, &what)
            })?;
        }
        Ok(story)
    }

    /// The inputs of a tick as they are, and a guess that is not the same. After the end
    /// of the recording, its last inputs stand for the right ones.
    fn wrong(&self, tick: u32, random: &mut Rng) -> (Vec<G::Input>, Vec<G::Input>) {
        let ticks = self.recording.ticks().count() as u32;
        let inputs = |tick| self.recording.inputs_at(tick).expect("not after the end");
        let right = inputs(tick.min(ticks - 1));
        // Each player on a tick of its own, so that they are put together anew.
        let players = 0..right.len();
        let mut other = |player: usize| {
            // Not everybody is there in every tick.
            inputs(random.below(ticks)).get(player).copied().unwrap_or(right[player])
        };
        let mut guess: Vec<G::Input> = players.map(&mut other).collect();
        if guess == right {
            let (player, [a, b]) = self.differs;
            guess[player] = if a == right[player] { b } else { a };
        }
        (right.to_vec(), guess)
    }
}
