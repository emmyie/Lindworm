//! The hashes of a run as a text, to keep in a file and to compare on another computer,
//! where there are no states to look at.
//!
//! The first line names all [parts](Game::hash_parts) that the state ever has. Then there is one line
//! for the start, one for each second, and one for the ticks that are left at the end. Such
//! a line has four things:
//!
//! 1. The hash of the state at its last tick.
//! 2. One hash of the hashes of all its ticks, so that a difference that is gone again at
//!    the end of the second is noticed.
//! 3. Two digits of the hash of each of its ticks, to name the first tick that differs.
//! 4. For each part, four digits of one hash of that part in all its ticks, to name the part.

use std::fmt::Write;
use std::str::Lines;

use lindworm_sim::{Game, Sim, StateHash, StateHasher};

use crate::{PartLists, Recording, RunError, step_or_crash};

/// What the first line starts with.
const PARTS: &str = "parts: ";
const TICKS_PER_LINE: u32 = 60;
const CHECK: &str = "comparing with the stored run";

/// One line while it is put together.
#[derive(Default)]
struct Line {
    last: u64,
    ticks: StateHasher,
    digits: String,
    parts: PartLists,
}

impl Line {
    fn add<G: Game>(&mut self, sim: &Sim<G>) {
        self.last = sim.hash();
        self.last.hash_into(&mut self.ticks);
        let _ = write!(self.digits, "{:02x}", self.last & 0xff);
        self.parts.add(sim.game());
    }

    fn write(&self, text: &mut String, names: &[&str]) {
        let _ = write!(text, "{:016x} {:016x} {}", self.last, self.ticks.finish(), self.digits);
        for name in names {
            let _ = write!(text, " {}", digits_of(self.parts.list(name)));
        }
        text.push('\n');
    }
}

/// Four digits for one part in all ticks of a line.
fn digits_of(hashes: impl Iterator<Item = u64>) -> String {
    let mut sum = StateHasher::new();
    hashes.for_each(|hash| hash.hash_into(&mut sum));
    format!("{:04x}", sum.finish() & 0xffff)
}

/// Plays a recording and sums it up for [`check_stored_hashes`].
///
/// # Errors
///
/// If a rule panics.
pub fn hashes_to_store<G: Game>(recording: &Recording<G>) -> Result<String, RunError> {
    let mut sim = recording.first_state();
    let mut start = Line::default();
    start.add(&sim);
    let mut lines = vec![start, Line::default()];
    for inputs in recording.ticks() {
        step_or_crash(&mut sim, inputs).map_err(RunError::Crash)?;
        lines.last_mut().expect("there always is one").add(&sim);
        if sim.tick().is_multiple_of(TICKS_PER_LINE) {
            lines.push(Line::default());
        }
    }
    let mut names: Vec<&str> = Vec::new();
    for name in lines.iter().flat_map(|line| line.parts.names()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let mut text = format!("{PARTS}{}\n", names.join(", "));
    for line in lines.iter().filter(|line| !line.digits.is_empty()) {
        line.write(&mut text, &names);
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
    let names =
        [header, header_now].map(|line| line.trim_start_matches(PARTS).split(", ").collect());
    let result = compare_ticks((&mut stored, &mut now), &names);
    // If only what came later differs, a part such as the particles may have come or gone with it.
    let began_the_same = matches!(result, Err(RunError::Diverged { tick: 1.., .. }));
    if header != header_now && !began_the_same {
        let what = format!(
            "The stored hashes are not for the parts of the state that there are now. Stored: \
             `{header}`. Now: `{header_now}`. Store them again if that is meant."
        );
        return Err(diverged(0, what));
    }
    result
}

/// `names` are those of the parts in the stored lines, and in those of now.
fn compare_ticks(
    (stored, now): (&mut Lines, &mut Lines),
    names: &[Vec<&str>; 2],
) -> Result<(), RunError> {
    // The tick of the first state in the line.
    let mut first = 0;
    loop {
        match (stored.next(), now.next()) {
            (None, None) => return Ok(()),
            // The rest of a line only says which parts differ.
            (Some(old), Some(new)) if old.split(' ').take(3).eq(new.split(' ').take(3)) => {
                first += new.split(' ').nth(2).unwrap_or_default().len() / 2;
            }
            (Some(old), Some(new)) => return Err(compare_line(first, old, new, names)),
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
fn compare_line(first: usize, stored: &str, now: &str, names: &[Vec<&str>; 2]) -> RunError {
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
    let nothing = digits_of(std::iter::repeat_n(0, new_ticks));
    let digits = |words: &[&str], names: &[&str], name: &str| {
        let place = names.iter().position(|known| *known == name);
        place.and_then(|place| words.get(3 + place)).map_or(nothing.clone(), |it| (*it).to_owned())
    };
    let [old_names, new_names] = names;
    let only_new = new_names.iter().filter(|name| !old_names.contains(name));
    let parts = old_names.iter().chain(only_new).copied();
    let differs = |name: &&str| digits(&stored, old_names, name) != digits(&now, new_names, name);
    let parts: Vec<&str> = parts.filter(differs).collect();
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
