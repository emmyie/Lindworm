//! The hashes of a run as a text, to keep in a file and to compare on another computer,
//! where there are no states to look at.
//!
//! The first line names the [parts](Game::hash_parts) of the state. Then there is one line
//! for the start, one for each second, and one for the ticks that are left at the end. Such
//! a line has four things:
//!
//! 1. The hash of the state at its last tick.
//! 2. One hash of the hashes of all its ticks, so that a difference that is gone again at
//!    the end of the second is noticed.
//! 3. Two digits of the hash of each of its ticks, to name the first tick that differs.
//! 4. For each part, four digits of one hash of that part in all its ticks, to name the part.

use std::fmt::Write;

use lindworm_sim::{Game, Sim, StateHash, StateHasher};

use crate::{Recording, RunError, part_hashes, step_or_crash};

/// What the first line starts with.
const PARTS: &str = "parts: ";
const TICKS_PER_LINE: u32 = 60;
const CHECK: &str = "comparing with the stored run";

/// One line while it is put together.
struct Line {
    ticks: StateHasher,
    digits: String,
    parts: Vec<StateHasher>,
}

impl Line {
    fn new(parts: usize) -> Line {
        let parts = (0..parts).map(|_| StateHasher::new()).collect();
        Line { ticks: StateHasher::new(), digits: String::new(), parts }
    }

    fn add<G: Game>(&mut self, sim: &Sim<G>) {
        let hash = sim.hash();
        hash.hash_into(&mut self.ticks);
        let _ = write!(self.digits, "{:02x}", hash & 0xff);
        for ((_, part), sum) in part_hashes(sim.game()).iter().zip(&mut self.parts) {
            part.hash_into(sum);
        }
    }

    /// Writes the line that ends with the state of `sim`, and starts the next one.
    fn write<G: Game>(&mut self, text: &mut String, sim: &Sim<G>) {
        let _ = write!(text, "{:016x} {:016x} {}", sim.hash(), self.ticks.finish(), self.digits);
        for part in &self.parts {
            let _ = write!(text, " {:04x}", part.finish() & 0xffff);
        }
        text.push('\n');
        *self = Line::new(self.parts.len());
    }
}

/// Plays a recording and sums it up for [`check_stored_hashes`].
///
/// # Errors
///
/// If a rule panics.
pub fn hashes_to_store<G: Game>(recording: &Recording<G>) -> Result<String, RunError> {
    let mut sim = recording.first_state();
    let names: Vec<&str> = part_hashes(sim.game()).iter().map(|(name, _)| *name).collect();
    let mut text = format!("{PARTS}{}\n", names.join(", "));
    let mut line = Line::new(names.len());
    line.add(&sim);
    line.write(&mut text, &sim);
    for inputs in recording.ticks() {
        step_or_crash(&mut sim, inputs).map_err(RunError::Crash)?;
        line.add(&sim);
        if sim.tick().is_multiple_of(TICKS_PER_LINE) {
            line.write(&mut text, &sim);
        }
    }
    if !line.digits.is_empty() {
        line.write(&mut text, &sim);
    }
    Ok(text)
}

/// Plays a recording and compares it with what [`hashes_to_store`] gave for it, here or
/// on another computer.
///
/// # Errors
///
/// [`RunError::Diverged`] with the first tick that differs and the parts of the state, or
/// if a rule panics.
pub fn check_stored_hashes<G: Game>(
    recording: &Recording<G>,
    stored: &str,
) -> Result<(), RunError> {
    compare_lines(stored, &hashes_to_store(recording)?)
}

fn diverged(tick: usize, what: String) -> RunError {
    RunError::Diverged { tick, check: CHECK, what }
}

fn compare_lines(stored: &str, now: &str) -> Result<(), RunError> {
    let [mut stored, mut now] = [stored.lines(), now.lines()];
    let [header, header_now] = [stored.next(), now.next()].map(Option::unwrap_or_default);
    if header != header_now {
        let what = format!(
            "The stored hashes are not for the parts of the state that there are now. Stored: \
             `{header}`. Now: `{header_now}`. Store them again if that is meant."
        );
        return Err(diverged(0, what));
    }
    let names: Vec<&str> = header.trim_start_matches(PARTS).split(", ").collect();
    // The tick of the first state in the line.
    let mut first = 0;
    loop {
        match (stored.next(), now.next()) {
            (None, None) => return Ok(()),
            (Some(old), Some(new)) if old == new => {
                first += new.split(' ').nth(2).unwrap_or_default().len() / 2;
            }
            (Some(old), Some(new)) => return Err(compare_line(first, old, new, &names)),
            (Some(_), None) => {
                let what = "The run ends here, and the stored one goes on.".to_owned();
                return Err(diverged(first, what));
            }
            (None, Some(_)) => {
                let what = "The stored run ends here, and this one goes on.".to_owned();
                return Err(diverged(first, what));
            }
        }
    }
}

/// What two lines that are not the same tell. `first` is the tick of their first state.
fn compare_line(first: usize, stored: &str, now: &str, names: &[&str]) -> RunError {
    let [stored, now]: [Vec<&str>; 2] = [stored, now].map(|line| line.split(' ').collect());
    let [old, new] = [&stored, &now].map(|words| words.get(2).copied().unwrap_or_default());
    let pairs = old.as_bytes().chunks(2).zip(new.as_bytes().chunks(2));
    let same = pairs.take_while(|(old, new)| old == new).count();
    let [old_ticks, new_ticks] = [old.len() / 2, new.len() / 2];
    if same == old_ticks.min(new_ticks) && old_ticks != new_ticks {
        let (shorter, longer) = if old_ticks < new_ticks {
            ("stored run", "this one")
        } else {
            ("run", "the stored one")
        };
        return diverged(first + same, format!("The {shorter} ends here, and {longer} goes on."));
    }
    let parts = names.iter().zip(3..);
    let parts = parts.filter(|(_, column)| stored.get(*column) != now.get(*column));
    let parts: Vec<&str> = parts.map(|(name, _)| *name).collect();
    // The hash of a part is for all ticks of the line, so what only differs as a result of
    // the first difference is named too.
    let last = first + new_ticks.saturating_sub(1);
    let mut what = match parts.is_empty() {
        true => "Which part differs cannot be told.".to_owned(),
        false => format!("By tick {last}, it differs in: {}.", parts.join(", ")),
    };
    // Two digits can be the same for two states, for one tick in 256. Then the other
    // numbers of the line still tell that something is different.
    if same == new_ticks {
        let _ = write!(what, " The tick cannot be told: it is one from {first} to {last}.");
        return diverged(first, what);
    }
    diverged(first + same, what)
}
