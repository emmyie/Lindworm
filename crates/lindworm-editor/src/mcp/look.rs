use std::collections::BTreeSet;
use std::fmt::Write;

use lindworm_link::{Heard, Moment, ObjectInfo, Soundscape, ValueName, Watched};
use serde::Deserialize;
use serde_json::Value;

use super::edits::no_such_field;
use super::game::{Game, Repeated, find, id_of, label, names_of, several};
use super::overview::{find_component, read_scene, with_level};
use super::play::{describe_crash, describe_log, first_difference};
use super::tools::read;
use crate::project::Folder;
use crate::runs::{Runs, SavedRun, code_stamp};
use crate::stage::decimal;

/// More objects are only counted.
const MOST_OBJECTS: usize = 60;
const MOST_ROWS: usize = 60;
/// A value that changes less often is shown at every change.
const RARE: usize = 20;
/// How many ticks to search for an object, besides the last one.
const PLACES_TO_LOOK: u32 = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    run: Option<String>,
    scene: Option<String>,
    tick: Option<u32>,
    #[serde(default)]
    objects: Vec<String>,
    #[serde(default)]
    components: Vec<String>,
}

pub fn look(folder: &Folder, arguments: Value) -> Result<String, String> {
    let Look { run, scene, tick, objects, components } = read(arguments)?;
    let mut opened = match scene {
        Some(_) if run.is_some() => {
            return Err("A run has its own scenes. Leave out `scene` or `run`.".to_owned());
        }
        Some(scene) => Opened::at_the_start(folder, scene)?,
        None => Opened::new(folder, run)?,
    };
    for name in &components {
        find_component(&opened.game.components, name)?;
    }
    let tick = opened.check(tick)?;
    let moment = opened.game.show(tick)?;
    let values = opened.game.values(tick)?;
    let mut text = format!("{} at tick {} of {}.\n", opened.name, moment.tick, moment.end);
    text.push_str(&opened.hint);
    if tick == moment.end {
        describe_crash(&mut text, moment.crash.as_ref());
    }
    let log: Vec<(u32, String)> = moment.log.iter().map(|line| (tick, line.clone())).collect();
    if !log.is_empty() {
        describe_log(&mut text, &log);
    }
    describe_sounds(&mut text, &moment.sounds);
    let is_wanted =
        |name: &str| components.is_empty() || components.iter().any(|known| known == name);
    if objects.is_empty() && components.is_empty() {
        list(&mut text, &moment.objects, &values);
        return Ok(text.trim_end().to_owned());
    }
    let shown: Vec<&ObjectInfo> = if objects.is_empty() {
        moment.objects.iter().collect()
    } else {
        let mut shown = Vec::new();
        for wanted in &objects {
            let found = find(&moment.objects, wanted);
            if found.is_empty() {
                return Err(format!(
                    "There is no `{wanted}` at tick {tick}. There are: {}.",
                    names_of(&moment.objects, &moment.objects)
                ));
            }
            shown.extend(found);
        }
        shown
    };
    let with_values = shown.into_iter().filter_map(|object| {
        let values = values.iter().find(|values| values.object == object.id)?;
        let has_any = values.parts.iter().any(|(name, _)| is_wanted(name));
        (has_any || !objects.is_empty()).then_some((object, values))
    });
    let with_values: Vec<_> = with_values.collect();
    for (object, values) in with_values.iter().take(MOST_OBJECTS) {
        let _ = write!(text, "\n{}", label(object, &moment.objects));
        let parent = moment.objects.iter().find(|other| Some(other.id) == object.parent);
        if let Some(parent) = parent {
            let _ = write!(text, " inside {}", label(parent, &moment.objects));
        }
        text.push('\n');
        if !values.parts.iter().any(|(name, _)| is_wanted(name)) {
            let names: Vec<&str> = values.parts.iter().map(|(name, _)| name.as_str()).collect();
            let _ = writeln!(text, "  none of these components, only {}", names.join(", "));
        }
        for (component, fields) in values.parts.iter().filter(|(name, _)| is_wanted(name)) {
            let _ = writeln!(text, "  {component}");
            for value in fields {
                let now = if value.now.is_empty() { "nothing" } else { &value.now };
                let _ = write!(text, "    {}: {now}", value.field);
                if let Some(before) = &value.before {
                    let _ = write!(text, " (one tick earlier: {before})");
                }
                text.push('\n');
            }
        }
    }
    if with_values.len() > MOST_OBJECTS {
        let _ = writeln!(text, "\n... and {} more objects.", with_values.len() - MOST_OBJECTS);
    }
    Ok(text.trim_end().to_owned())
}

/// What there is to hear, such as `Heard: hit.wav, music.ogg (goes on)`.
fn describe_sounds(text: &mut String, sounds: &Soundscape) {
    let about = |heard: &Heard, more: &str| {
        let volume = decimal(heard.volume, 2);
        format!("{} (volume {volume}{more})", heard.file)
    };
    let played = sounds.played.iter().map(|heard| about(heard, ""));
    let going = sounds.going.iter().map(|going| about(&going.heard, ", goes on"));
    let heard: Vec<String> = played.chain(going).collect();
    if !heard.is_empty() {
        let _ = writeln!(text, "Heard: {}", heard.join(", "));
    }
}

/// All objects with the names of their components.
fn list(text: &mut String, objects: &[ObjectInfo], values: &[Watched]) {
    let _ = writeln!(text, "{} objects:", objects.len());
    for object in objects.iter().take(MOST_OBJECTS) {
        let values = values.iter().find(|values| values.object == object.id);
        let parts = values.map(|values| values.parts.iter().map(|(name, _)| name.as_str()));
        let parts: Vec<&str> = parts.into_iter().flatten().collect();
        let _ = writeln!(text, "  {}: {}", label(object, objects), parts.join(", "));
    }
    if objects.len() > MOST_OBJECTS {
        let rest = names_of(&objects[MOST_OBJECTS..], objects);
        let _ = writeln!(text, "  ... and: {rest}. Name them to see more.");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    run: Option<String>,
    values: Vec<Wanted>,
    first: Option<u32>,
    last: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wanted {
    object: String,
    component: String,
    field: Option<String>,
}

pub fn history(folder: &Folder, arguments: Value) -> Result<String, String> {
    let History { run, values, first, last } = read(arguments)?;
    if values.is_empty() {
        return Err("Say which `values` to follow.".to_owned());
    }
    let mut opened = Opened::new(folder, run)?;
    let last = opened.check(last)?;
    let first = first.unwrap_or(0);
    if first > last {
        return Err(format!("`first` is {first}, which is after {last}."));
    }
    let moments = opened.objects_between(first, last)?;
    let mut titles = Vec::new();
    let mut names = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for wanted in values {
        let Followed { object, title, note } = follow(&moments, &wanted.object)?
            .ok_or_else(|| not_found(&moments, &wanted.object, first, last))?;
        notes.extend(note.filter(|note| !notes.contains(note)));
        let component = find_component(&opened.game.components, &wanted.component)?;
        let fields: Vec<&str> = match &wanted.field {
            Some(field) if component.fields.iter().any(|known| known.name == *field) => vec![field],
            Some(field) => {
                let names = component.fields.iter().map(|known| known.name.as_str());
                return Err(no_such_field(&component.name, field, names));
            }
            None => component.fields.iter().map(|field| field.name.as_str()).collect(),
        };
        for field in fields {
            titles.push(format!("{title}.{}.{field}", component.name));
            names.push(ValueName {
                object,
                component: component.name.clone(),
                field: field.to_owned(),
            });
        }
    }
    let rows = opened.game.history(names, first, last)?;
    let mut text = format!("{}, tick {first} to {last} of {}.\n", opened.name, opened.moment.end);
    text.push_str(&opened.hint);
    text.extend(notes);
    text.push_str(&table(&titles, &rows, first));
    Ok(text)
}

/// Leaves out rows where nothing changed, and more if there are too many.
fn table(titles: &[String], rows: &[Vec<Option<String>>], first: u32) -> String {
    let changed = |place: usize, column: usize| rows[place - 1][column] != rows[place][column];
    let is_rare: Vec<bool> = (0..titles.len())
        .map(|column| (1..rows.len()).filter(|place| changed(*place, column)).count() <= RARE)
        .collect();
    let all = (1..rows.len()).filter(|place| rows[place - 1] != rows[*place]).count();
    let step = all.div_ceil(MOST_ROWS).max(1);
    // Round steps are easier to read.
    let step = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600].into_iter().find(|round| *round >= step);
    let step = step.unwrap_or(1200);
    let mut text = String::new();
    if step > 1 {
        let _ = writeln!(
            text,
            "Every {step} ticks, and where a value changed that rarely does. Use `first` and `last` \
to see each tick."
        );
    } else {
        text.push_str("Only ticks where something changed.\n");
    }
    let _ = writeln!(text, "tick | {}", titles.join(" | "));
    for (place, row) in rows.iter().enumerate() {
        let is_end = place == 0 || place + 1 == rows.len();
        let has_changed = !is_end && rows[place - 1] != *row;
        let is_shown = is_end
            || has_changed && (place + first as usize).is_multiple_of(step)
            || (0..row.len()).any(|column| is_rare[column] && changed(place, column));
        if is_shown {
            let values = row.iter().map(|value| match value.as_deref() {
                None => "not there",
                Some("") => "nothing",
                Some(value) => value,
            });
            let values: Vec<&str> = values.collect();
            let _ = writeln!(text, "{} | {}", place + first as usize, values.join(" | "));
        }
    }
    text
}

/// A saved run that was repeated to its end.
struct Opened {
    name: String,
    game: Game,
    moment: Moment,
    /// What the AI should know about it.
    hint: String,
}

impl Opened {
    /// Without a name, the newest one.
    fn new(folder: &Folder, name: Option<String>) -> Result<Opened, String> {
        let runs = Runs::of(folder);
        let name = name.or_else(|| runs.list().first().map(|run| run.name.clone()));
        let name = name.ok_or("There are no saved runs yet. `play` makes one.")?;
        let (all, _) = read_scene(folder)?;
        let run = runs.load(&name)?.with_actions(&all.actions);
        let mut game = Game::build(folder)?;
        let inputs = run.inputs_to_show();
        let mut hint = String::new();
        // The repeated run does not get that far, and cannot tell.
        describe_crash(&mut hint, run.lost());
        let ticks = inputs.len() as u32;
        let repeated = game.run(run.seed, &run.scene, inputs)?;
        let has_new_code = run.code != code_stamp(folder);
        hint.push_str(&differences(&run, &repeated, ticks, has_new_code));
        Ok(Opened { name, game, moment: repeated.moment, hint })
    }

    /// The first tick of a game that starts with this scene as its level.
    fn at_the_start(folder: &Folder, scene: String) -> Result<Opened, String> {
        let (all, hint) = read_scene(folder)?;
        let all = with_level(all, Some(scene.clone()))?;
        let mut game = Game::build(folder)?;
        let moment = game.run(1, &all.write(), Vec::new())?.moment;
        let name = format!("The start with the scene {scene}");
        Ok(Opened { name, game, moment, hint })
    }

    /// The tick that is meant. Without one, it is the last.
    fn check(&self, tick: Option<u32>) -> Result<u32, String> {
        let end = self.moment.end;
        match tick {
            Some(tick) if tick > end => {
                Err(format!("{} has no tick {tick}. It ends after {end}.", self.name))
            }
            _ => Ok(tick.unwrap_or(end)),
        }
    }

    /// The objects at some ticks of this range, beginning with the last one.
    fn objects_between(&mut self, first: u32, last: u32) -> Result<Vec<Vec<ObjectInfo>>, String> {
        let mut ticks: Vec<u32> = (0..=PLACES_TO_LOOK)
            .rev()
            .map(|place| first + (last - first) * place / PLACES_TO_LOOK)
            .collect();
        ticks.dedup();
        ticks.into_iter().map(|tick| Ok(self.game.show(tick)?.objects)).collect()
    }
}

/// The object that a table is about.
#[derive(PartialEq, Debug)]
struct Followed {
    object: u64,
    title: String,
    /// Says so if other objects could have been meant too.
    note: Option<String>,
}

/// Finds an object in the first of these moments that has it. Of several that rules
/// added with this name, it is the first one.
fn follow(moments: &[Vec<ObjectInfo>], wanted: &str) -> Result<Option<Followed>, String> {
    let mut followed = None;
    let mut matching = BTreeSet::new();
    for objects in moments {
        let found = find(objects, wanted);
        matching.extend(found.iter().map(|object| object.id));
        if followed.is_some() {
            continue;
        }
        if let Some(problem) = several(&found, wanted, objects) {
            return Err(problem);
        }
        followed = found.first().map(|object| (*object, label(object, objects)));
    }
    let Some((object, label)) = followed else { return Ok(None) };
    let others = matching.len() - 1;
    let note = (others > 0).then(|| {
        let objects = if others == 1 { "object was" } else { "objects were" };
        format!(
            "At least {others} more {objects} called `{wanted}`. This follows only {label}. For \
another one, give its id, which `look` tells.\n"
        )
    });
    // Those that rules added or that came with a copy often share a name.
    let title = match object.scene_id.filter(|_| object.part_of.is_none()) {
        Some(_) => object.name.clone(),
        None => label,
    };
    Ok(Some(Followed { object: object.id, title, note }))
}

fn not_found(moments: &[Vec<ObjectInfo>], wanted: &str, first: u32, last: u32) -> String {
    let mut seen: Vec<ObjectInfo> = Vec::new();
    for object in moments.iter().flatten() {
        if !seen.iter().any(|known| id_of(known) == id_of(object)) {
            seen.push(object.clone());
        }
    }
    format!(
        "No `{wanted}` was found from tick {first} to {last}. There are: {}. Something that \
was only there for a short time can be found with `look`, which tells its id.",
        names_of(&seen, &seen)
    )
}

/// What the AI should know if the run, repeated up to `ticks`, may not be what was
/// saved.
fn differences(saved: &SavedRun, now: &Repeated, ticks: u32, has_new_code: bool) -> String {
    let mut text = String::new();
    if has_new_code {
        text.push_str(
            "The code changed after this run was saved. It is shown as it goes with the code \
of now.\n",
        );
    }
    // A lost game is not repeated up to where it was lost.
    let crashed = saved.crash.as_ref().filter(|_| saved.lost().is_none());
    let crashed = crashed.map(|crash| crash.tick);
    let crashes = now.moment.crash.as_ref().map(|crash| crash.tick);
    let log = first_difference(&saved.log, &now.log, ticks).map(|(tick, ..)| tick);
    if crashed == crashes && log.is_none() {
        return text;
    }
    if let Some(tick) = log {
        let _ = writeln!(text, "Repeated now, it gives another log from tick {tick} on.");
    }
    if crashed != crashes {
        let tick = |tick: Option<u32>| {
            tick.map_or("no crash".to_owned(), |tick| format!("a crash in tick {tick}"))
        };
        let _ = writeln!(text, "It had {} then, and has {} now.", tick(crashed), tick(crashes));
    }
    if !has_new_code {
        text.push_str(
            "The files in src are as they were then. The cause can be a newer engine, another \
version of a library, a build that was older than the files, or a rule that is not \
deterministic.\n",
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An object that rules added.
    fn added(id: u64, name: &str) -> ObjectInfo {
        ObjectInfo { id, name: name.to_owned(), scene_id: None, part_of: None, parent: None }
    }

    #[test]
    fn a_table_says_that_others_had_the_same_name() {
        let bat = added(9, "Bat");
        // The last moment comes first. One Draugr is there in both.
        let end = vec![bat.clone(), added(2, "Draugr"), added(3, "Draugr")];
        let before = vec![bat, added(1, "Draugr"), added(2, "Draugr")];
        let moments = [end, before];
        let followed = |wanted: &str| follow(&moments, wanted).unwrap();

        let draugr = followed("Draugr").unwrap();
        assert_eq!((draugr.object, draugr.title.as_str()), (2, "Draugr (#2.0)"));
        let note = draugr.note.unwrap();
        assert!(note.contains("At least 2 more objects were called `Draugr`"), "{note}");
        assert!(note.contains("only Draugr (#2.0)") && note.contains("give its id"), "{note}");

        assert_eq!(followed("#1.0").map(|one| (one.object, one.note)), Some((1, None)));
        assert_eq!(followed("Bat").map(|one| (one.object, one.note)), Some((9, None)));
        assert_eq!(followed("Wolf"), None);
        let problem = not_found(&moments, "Wolf", 0, 60);
        assert!(problem.contains("There are: Bat, 3 x Draugr."), "{problem}");
    }

    #[test]
    fn long_tables_keep_rare_changes() {
        let health = |tick: u32| if tick < 777 { "3" } else { "2" };
        let rows: Vec<Vec<Option<String>>> = (0..1000)
            .map(|tick| vec![Some(tick.to_string()), Some(health(tick).to_owned())])
            .collect();
        let text = table(&["x".to_owned(), "health".to_owned()], &rows, 0);
        assert!(text.lines().count() < MOST_ROWS + 10, "{text}");
        assert!(text.contains("\n777 | 777 | 2\n") && text.contains("\n999 | 999 | 2\n"), "{text}");
        assert!(!text.contains("\n778 |"), "{text}");
    }
}
