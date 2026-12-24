use std::fmt::Write;

use lindworm_link::{CrashInfo, Moment, ObjectInfo};
use lindworm_world::{Button, Input, Pad, Scene};
use serde::Deserialize;
use serde_json::Value;

use super::game::{Game, Lost, find, names_of};
use super::overview::read_scene;
use super::tools::{count, read};
use crate::project::Folder;
use crate::runs::{Player, Runs, SavedRun, code_stamp};

/// Ten minutes.
const LONGEST_RUN: usize = 36_000;
const MOST_LOG_LINES: usize = 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[serde(default)]
    inputs: Vec<Row>,
    run: Option<String>,
    until: Option<u32>,
    seed: Option<u64>,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    ticks: u32,
    #[serde(default)]
    held: Vec<String>,
    mouse: Option<Mouse>,
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "expected a place such as [3, 0.5], or the name of an object")]
enum Mouse {
    Place([f32; 2]),
    Object(String),
}

pub fn play(folder: &Folder, arguments: Value) -> Result<String, String> {
    let Arguments { inputs: rows, run, until, seed, note } = read(arguments)?;
    if run.is_some() && seed.is_some() {
        return Err("A repeated run keeps its seed. Leave out `seed` or `run`.".to_owned());
    }
    if run.is_none() && until.is_some() {
        return Err("`until` says how much of `run` to repeat, so `run` is needed too.".to_owned());
    }
    let runs = Runs::of(folder);
    let earlier = run.map(|name| Ok::<_, String>((runs.load(&name)?, name))).transpose()?;
    let mut inputs = earlier.as_ref().map(|(run, _)| run.inputs()).unwrap_or_default();
    inputs.truncate(until.map_or(usize::MAX, |until| until as usize));
    let all = rows.iter().fold(inputs.len(), |sum, row| sum.saturating_add(row.ticks as usize));
    if all == 0 {
        return Err("Say what the player does with `inputs`, or name a `run` to repeat. \
[{\"ticks\": 60}] waits for a second."
            .to_owned());
    }
    if all > LONGEST_RUN {
        return Err(format!("{all} ticks are too many. The most is {LONGEST_RUN}."));
    }
    let rows = rows.iter().map(|row| Ok((row, buttons(&row.held)?)));
    let rows = rows.collect::<Result<Vec<_>, String>>()?;

    let mut game = Game::build(folder)?;
    let scene = read_scene(folder)?.write();
    let seed = earlier.as_ref().map_or(seed.unwrap_or(1), |(run, _)| run.seed);
    let mut played = Played { inputs, log: Vec::new(), crash: None, last: None };
    let repeated = played.inputs.len();
    match game.run(seed, &scene, played.inputs.clone()) {
        Ok(result) => {
            played.log = result.log;
            played.take(result.moment);
        }
        Err(lost) => played.lose(lost),
    }
    let hints: Vec<String> =
        rows.iter().filter_map(|(row, held)| played.go_on(&mut game, row, held)).collect();

    let mut saved = SavedRun::new(Player::Ai, seed, &scene, &played.inputs);
    saved.note = note;
    saved.log = played.log;
    saved.crash = played.crash;
    saved.code = code_stamp(folder);
    let name = runs.add(&saved).map_err(|error| format!("Cannot save the run: {error}"))?;

    let mut text = format!("Saved as {name}: {}", count(saved.ticks() as usize, "tick"));
    let _ = writeln!(text, " ({:.1} s), seed {seed}.", saved.ticks() as f32 / 60.0);
    describe_crash(&mut text, saved.crash.as_ref());
    if let Some((earlier, earlier_name)) = &earlier {
        text.push_str(&compare(earlier, earlier_name, &saved, repeated as u32));
    }
    for hint in hints {
        let _ = writeln!(text, "{hint}");
    }
    describe_log(&mut text, &saved.log);
    let printed = game.printed.trim();
    if !printed.is_empty() {
        let _ = writeln!(text, "The game printed:\n{printed}");
    }
    if let Some(last) = &played.last {
        let scene = read_scene(folder)?;
        text.push_str(&describe_objects(&scene, &last.objects));
    }
    Ok(text.trim_end().to_owned())
}

struct Played {
    /// Also the one of the tick that crashed.
    inputs: Vec<u64>,
    log: Vec<(u32, String)>,
    crash: Option<CrashInfo>,
    last: Option<Moment>,
}

impl Played {
    fn take(&mut self, moment: Moment) {
        if let Some(crash) = &moment.crash {
            self.inputs.truncate(crash.tick as usize);
            self.crash = Some(crash.clone());
        }
        self.last = Some(moment);
    }

    fn lose(&mut self, lost: Lost) {
        self.inputs.truncate(lost.tick as usize);
        let system = String::new();
        self.crash =
            Some(CrashInfo { tick: lost.tick, system, message: lost.problem, place: None });
    }

    /// Returns something the AI should know, if there is anything.
    fn go_on(&mut self, game: &mut Game, row: &Row, held: &[Button]) -> Option<String> {
        let mut is_found = false;
        for _ in 0..row.ticks {
            let last = self.last.as_ref().filter(|_| self.crash.is_none())?;
            let target = row.mouse.as_ref().and_then(|mouse| place_of(last, mouse));
            is_found |= target.is_some();
            let mouse = target.map_or_else(|| self.mouse(), |target| in_view(last, target));
            let input = Pad::new(held.iter().copied(), mouse).to_bits();
            self.inputs.push(input);
            match game.step(input) {
                Ok(moment) => {
                    if moment.crash.is_none() {
                        let lines = moment.log.iter();
                        self.log.extend(lines.map(|line| (moment.tick, line.clone())));
                    }
                    self.take(moment);
                }
                Err(problem) => self.lose(Lost { tick: self.inputs.len() as u32, problem }),
            }
        }
        match &row.mouse {
            Some(Mouse::Object(wanted)) if !is_found => Some(format!(
                "The mouse could not follow `{wanted}` up to tick {}, because no such object was drawn.",
                self.inputs.len()
            )),
            _ => None,
        }
    }

    /// Where the mouse is now, in the units of a [`Pad`].
    fn mouse(&self) -> [i16; 2] {
        let bits = self.inputs.last().copied().unwrap_or_default();
        Pad::from_bits(bits).mouse()
    }
}

/// Where the mouse should point to in the world. An object may not be there yet,
/// or be gone.
fn place_of(now: &Moment, mouse: &Mouse) -> Option<[f32; 2]> {
    let wanted = match mouse {
        Mouse::Place(place) => return Some(*place),
        Mouse::Object(wanted) => find(&now.objects, wanted),
    };
    let is_wanted = |id: u64| wanted.iter().any(|object| object.id == id);
    now.scenery.items.iter().find(|item| is_wanted(item.object)).map(|item| item.center)
}

/// Where the mouse has to be in the view, in the units of a [`Pad`].
fn in_view(now: &Moment, place: [f32; 2]) -> [i16; 2] {
    let view = &now.scenery;
    let half = (view.height / 2.0).max(f32::EPSILON);
    let part = |axis: usize| {
        let distance = (place[axis] - view.center[axis]) / half;
        // The conversion stops at the ends of the range.
        (distance * f32::from(Pad::MOUSE_UNIT)).round() as i16
    };
    [part(0), part(1)]
}

fn buttons(names: &[String]) -> Result<Vec<Button>, String> {
    let find = |name: &String| {
        let known =
            Button::ALL.iter().find(|button| format!("{button:?}").eq_ignore_ascii_case(name));
        known.copied().ok_or_else(|| {
            let names: Vec<String> =
                Button::ALL.iter().map(|button| format!("{button:?}")).collect();
            format!("There is no button called `{name}`. There are: {}.", names.join(", "))
        })
    };
    names.iter().map(find).collect()
}

/// What was added and removed since the start.
fn describe_objects(scene: &Scene, objects: &[ObjectInfo]) -> String {
    let added = objects.iter().filter(|object| object.scene_id.is_none()).cloned();
    let added: Vec<ObjectInfo> = added.collect();
    let is_there = |id: u32| objects.iter().any(|object| object.scene_id == Some(id));
    let gone = scene.objects.iter().filter(|object| !is_there(object.id));
    let gone: Vec<&str> = gone.map(|object| object.name.as_str()).collect();
    let mut text = String::from("At the end, the objects of the scene are there");
    if !gone.is_empty() {
        let _ = write!(text, " except {}", gone.join(", "));
    }
    if !added.is_empty() {
        let _ = write!(text, ", and also {}", names_of(&added));
    }
    text.push_str(".\n");
    text
}

pub fn describe_crash(text: &mut String, crash: Option<&CrashInfo>) {
    let Some(crash) = crash else { return };
    let _ = write!(text, "Crash in tick {}", crash.tick);
    if !crash.system.is_empty() {
        let _ = write!(text, ", in the system `{}`", crash.system);
    }
    let _ = write!(text, ": {}", crash.message);
    if let Some((file, line)) = &crash.place {
        let _ = write!(text, " ({file}:{line})");
    }
    text.push('\n');
}

pub fn describe_log(text: &mut String, log: &[(u32, String)]) {
    if log.is_empty() {
        text.push_str("The log is empty.\n");
        return;
    }
    let skipped = log.len().saturating_sub(MOST_LOG_LINES);
    let _ = match skipped {
        0 => writeln!(text, "Log, with ticks:"),
        _ => writeln!(
            text,
            "The last {MOST_LOG_LINES} of {} lines of the log, with ticks:",
            log.len()
        ),
    };
    for (tick, line) in &log[skipped..] {
        let _ = writeln!(text, "  {tick}: {line}");
    }
}

/// What is different in the ticks that both runs have.
fn compare(earlier: &SavedRun, name: &str, now: &SavedRun, repeated: u32) -> String {
    let crash = |run: &SavedRun| run.crash.clone().filter(|crash| crash.tick <= repeated);
    let mut text = format!("Compared with {name}:");
    match (crash(earlier), crash(now)) {
        (None, None) => {}
        (Some(old), Some(new)) if old.tick == new.tick && old.message == new.message => {
            text.push_str(" it still crashes in the same way.");
        }
        (Some(old), Some(new)) => {
            let _ = write!(
                text,
                " it crashed in tick {} before, and now in tick {}.",
                old.tick, new.tick
            );
        }
        (Some(old), None) => {
            let _ = write!(text, " it crashed in tick {} before, and now it does not.", old.tick);
        }
        (None, Some(_)) => text.push_str(" it did not crash before."),
    }
    match first_difference(&earlier.log, &now.log, repeated) {
        None => text.push_str(" The log is the same."),
        Some((tick, old, new)) => {
            let quoted =
                |line: Option<&str>| line.map_or("nothing".to_owned(), |line| format!("`{line}`"));
            let _ = write!(
                text,
                " The log is different from tick {tick} on: {} before, and {} now.",
                quoted(old),
                quoted(new)
            );
        }
    }
    text.push('\n');
    text
}

/// The first line of two logs that is not the same up to this tick.
pub fn first_difference<'a>(
    old: &'a [(u32, String)],
    new: &'a [(u32, String)],
    until: u32,
) -> Option<(u32, Option<&'a str>, Option<&'a str>)> {
    let line =
        |log: &'a [(u32, String)], place: usize| log.get(place).filter(|(tick, _)| *tick <= until);
    for place in 0..=old.len().max(new.len()) {
        let (old, new) = (line(old, place), line(new, place));
        if old == new {
            continue;
        }
        let tick = [old, new].into_iter().flatten().map(|(tick, _)| *tick).min()?;
        let at_that_tick = |line: Option<&'a (u32, String)>| {
            line.filter(|(at, _)| *at == tick).map(|(_, text)| text.as_str())
        };
        return Some((tick, at_that_tick(old), at_that_tick(new)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_difference_counts() {
        let log = |lines: &[(u32, &str)]| -> Vec<(u32, String)> {
            lines.iter().map(|(tick, line)| (*tick, (*line).to_owned())).collect()
        };
        let old = log(&[(3, "hit"), (9, "hit")]);
        let new = log(&[(3, "hit"), (7, "missed")]);
        assert_eq!(first_difference(&old, &new, 20), Some((7, None, Some("missed"))));
        assert_eq!(first_difference(&old, &new, 5), None);
        assert_eq!(first_difference(&old, &old[..1], 20), Some((9, Some("hit"), None)));
    }

    #[test]
    fn the_mouse_points_into_the_world() {
        let mut now = Moment::default();
        now.scenery.height = 20.0;
        now.scenery.center = [4.0, 0.0];
        assert_eq!(in_view(&now, [9.0, -10.0]), [Pad::MOUSE_UNIT / 2, -Pad::MOUSE_UNIT]);
    }
}
