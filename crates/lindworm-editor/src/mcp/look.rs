use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::sync::Arc;

use lindworm_link::{
    FieldKind, Heard, MarkForm, Named, ObjectInfo, Scenery, Soundscape, ValueName, Watched, Whose,
};
use lindworm_run::ENGINE_VERSION;
use lindworm_world::EntityId;
use serde::Deserialize;
use serde_json::Value;

use super::game::{Game, Repeated, find, id_of, label, names_of, several};
use super::kept::{Kept, Repeat};
use super::overview::{find_component, read_scene, with_level};
use super::play::{describe_broken, describe_crash, describe_log, first_difference};
use super::tools::read;
use super::values::{Wanted, title_of};
use super::when::Condition;
use crate::checks::kind_of;
use crate::project::Folder;
use crate::runs::{Runs, SavedRun};
use crate::stage::decimal;

/// More objects are only counted.
const MOST_OBJECTS: usize = 60;
/// More objects are put into a table.
const MOST_IN_FULL: usize = 5;
const MOST_MARKS: usize = 20;
const MOST_PROGRESS: usize = 20;
/// More objects that had a name one after the other are only counted.
const MOST_OWNERS: usize = 8;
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

pub fn look(folder: &Folder, arguments: Value, kept: &mut Kept) -> Result<String, String> {
    let Look { run, scene, tick, objects, components } = read(arguments)?;
    // A game at its start is soon there again, and must not cost the run that is kept.
    let mut own = Kept::default();
    let opened = match scene {
        Some(_) if run.is_some() => {
            return Err("A run has its own scenes. Leave out `scene` or `run`.".to_owned());
        }
        Some(scene) => Opened::at_the_start(folder, scene, &mut own)?,
        None => Opened::new(folder, run, kept)?,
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
    describe_broken(&mut text, Some(&moment));
    let log: Vec<(u32, String)> = moment.log.iter().map(|line| (tick, line.clone())).collect();
    if !log.is_empty() {
        describe_log(&mut text, &log);
    }
    describe_sounds(&mut text, &moment.sounds);
    describe_marks(&mut text, &moment.views[0]);
    describe_progress(&mut text, &moment.chosen);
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
    if with_values.len() > MOST_IN_FULL {
        let rows: Vec<Row> = with_values
            .iter()
            .map(|(object, values)| Row::new(object, values, &moment.objects, is_wanted))
            .collect();
        compare_objects(&mut text, &rows);
        return Ok(text.trim_end().to_owned());
    }
    for (object, values) in &with_values {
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
        if is_wanted("pathfinder") && !values.way.is_empty() {
            let points = values.way.iter().map(|[x, y]| format!("{x:.2} {y:.2}"));
            let _ = writeln!(text, "  on its way over {}", points.collect::<Vec<_>>().join(", "));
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
    Ok(text.trim_end().to_owned())
}

/// An object in a table, with its values by the names of component and field.
struct Row {
    label: String,
    values: BTreeMap<String, String>,
}

impl Row {
    fn new(
        object: &ObjectInfo,
        values: &Watched,
        all: &[ObjectInfo],
        is_wanted: impl Fn(&str) -> bool,
    ) -> Row {
        let parts = values.parts.iter().filter(|(name, _)| is_wanted(name));
        let values = parts.flat_map(|(component, fields)| {
            fields.iter().map(move |value| {
                let now = if value.now.is_empty() { "nothing" } else { &value.now };
                (format!("{component}.{}", value.field), now.to_owned())
            })
        });
        Row { label: label(object, all), values: values.collect() }
    }
}

/// One line for each object with only the values that are not the same for all.
fn compare_objects(text: &mut String, rows: &[Row]) {
    let names: BTreeSet<&String> = rows.iter().flat_map(|row| row.values.keys()).collect();
    let is_same = |name: &&&String| {
        let first = rows[0].values.get(**name);
        first.is_some() && rows.iter().all(|row| row.values.get(**name) == first)
    };
    let (same, other): (Vec<&String>, Vec<&String>) = names.iter().partition(|name| is_same(name));
    let _ = writeln!(text, "\n{} objects match. The id of one shows all about it.", rows.len());
    if !same.is_empty() {
        let same = same.iter().map(|name| format!("{name} {}", rows[0].values[*name]));
        let _ = writeln!(text, "The same for all: {}", same.collect::<Vec<_>>().join(", "));
    }
    let titles: Vec<&str> = other.iter().map(|name| name.as_str()).collect();
    let _ = writeln!(text, "object | {}", titles.join(" | "));
    for row in rows.iter().take(MOST_OBJECTS) {
        let values = other.iter().map(|name| row.values.get(*name).map_or("-", String::as_str));
        let _ = writeln!(text, "{} | {}", row.label, values.collect::<Vec<_>>().join(" | "));
    }
    if rows.len() > MOST_OBJECTS {
        let _ = writeln!(text, "... and {} more objects.", rows.len() - MOST_OBJECTS);
    }
}

/// What rules drew with `world.debug`.
fn describe_marks(text: &mut String, view: &Scenery) {
    let marks = &view.marks;
    if marks.is_empty() {
        return;
    }
    text.push_str("Drawn with world.debug:\n");
    let two = |x: f64, y: f64| format!("{} {}", decimal(x, 2), decimal(y, 2));
    let at = |at: &[f32; 2]| {
        let [x, y] = view.in_world(*at);
        two(x, y)
    };
    for mark in marks.iter().take(MOST_MARKS) {
        let about = match &mark.form {
            MarkForm::Line { from, to } => format!("line from {} to {}", at(from), at(to)),
            MarkForm::Rect { center, half } => {
                format!("rect at {} of the size {}", at(center), {
                    let [width, height] = half.map(|half| f64::from(half) * 2.0);
                    two(width, height)
                })
            }
            MarkForm::Circle { center, radius } => {
                format!("circle at {} with the radius {}", at(center), decimal(*radius, 2))
            }
            MarkForm::Text { center, text } => format!("text at {}: {text}", at(center)),
        };
        let _ = writeln!(text, "  {about}");
    }
    if marks.len() > MOST_MARKS {
        let _ = writeln!(text, "  ... and {} more", marks.len() - MOST_MARKS);
    }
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
    let effects = sounds.effects.iter().map(|(group, effects)| {
        let amounts = [("dull", effects.dull), ("hall", effects.hall), ("echo", effects.echo)];
        let on = amounts.into_iter().filter(|(_, amount)| *amount > 0.0);
        let on: Vec<String> = on.map(|(name, at)| format!("{name} {}", decimal(at, 2))).collect();
        format!("{group} ({})", on.join(", "))
    });
    let effects: Vec<String> = effects.collect();
    if !effects.is_empty() {
        let _ = writeln!(text, "Sound effects: {}", effects.join(", "));
    }
}

/// All objects with the names of their components.
fn list(text: &mut String, objects: &[ObjectInfo], values: &[Watched]) {
    let _ = writeln!(text, "{} objects:", objects.len());
    for object in objects.iter().take(MOST_OBJECTS) {
        let values = values.iter().find(|values| values.object == object.id);
        let parts = values.map(|values| values.parts.iter().map(|(name, _)| name.as_str()));
        let parts: Vec<&str> = parts.into_iter().flatten().collect();
        let far = if object.far_away { " (far away)" } else { "" };
        let _ = writeln!(text, "  {}{far}: {}", label(object, objects), parts.join(", "));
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

pub fn history(folder: &Folder, arguments: Value, kept: &mut Kept) -> Result<String, String> {
    let History { run, values, first, last } = read(arguments)?;
    if values.is_empty() {
        return Err("Say which `values` to follow.".to_owned());
    }
    let mut opened = Opened::new(folder, run, kept)?;
    let last = opened.check(last)?;
    let first = first.unwrap_or(0);
    if first > last {
        return Err(format!("`first` is {first}, which is after {last}."));
    }
    let moments = opened.objects_between(first, last)?;
    let mut columns = Vec::new();
    let mut names = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for wanted in values {
        let followed = match &wanted.object {
            Some(object) => Some(
                follow(&moments, object)?
                    .ok_or_else(|| not_found(&moments, object, first, last))?,
            ),
            None => None,
        };
        let object = followed.as_ref().map(|followed| &followed.whose);
        let owner = followed.as_ref().map(|followed| followed.title.as_str());
        let (component, fields) = wanted.fields(&opened.game.components)?;
        for field in fields {
            let when = wanted.when.as_deref().map(Condition::parse).transpose()?;
            if let Some(when) = &when
                && kind_of(&opened.game.components, component, field) == Some(&FieldKind::Vector)
            {
                when.check_vector()?;
            }
            columns.push((title_of(owner, component, field), when));
            let (component, field) = (component.to_owned(), field.to_owned());
            names.push(ValueName { object: object.cloned(), component, field });
        }
        let note = followed.and_then(|followed| followed.note);
        notes.extend(note.filter(|note| !notes.contains(note)));
    }
    let (rows, named) = opened.game.history(names, first, last)?;
    notes.extend(named.iter().filter_map(|named| who_was(named, &moments)));
    let mut text = format!("{}, tick {first} to {last} of {}.\n", opened.name, opened.end);
    text.push_str(&opened.hint);
    text.extend(opened.game.strays().map(|strays| strays + "\n"));
    text.extend(notes);
    let (mut titles, mut shown) = (Vec::new(), Vec::new());
    for (place, (title, when)) in columns.into_iter().enumerate() {
        let values = || rows.iter().map(|row| row[place].as_deref());
        if let Some(when) = when {
            text.push_str(&when.tell(&title, &values().collect::<Vec<_>>(), first));
        } else {
            titles.push(title);
            shown.push(place);
        }
    }
    if !titles.is_empty() {
        let row =
            |row: Vec<Option<String>>| shown.iter().map(|place| row[*place].clone()).collect();
        let rows: Vec<Vec<Option<String>>> = rows.into_iter().map(row).collect();
        text.push_str(&table(&titles, &rows, first));
    }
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
struct Opened<'a> {
    name: String,
    game: &'a mut Game,
    end: u32,
    /// What the AI should know about it.
    hint: String,
}

/// What an exported game would find again the next time.
fn describe_progress(text: &mut String, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let shown: Vec<&str> = lines.iter().take(MOST_PROGRESS).map(String::as_str).collect();
    let more = match lines.len() - shown.len() {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    let _ = writeln!(text, "Kept when the game is closed: {}{more}", shown.join(", "));
}

impl<'a> Opened<'a> {
    /// Without a name, the newest one.
    fn new(folder: &Folder, name: Option<String>, kept: &'a mut Kept) -> Result<Self, String> {
        let runs = Runs::of(folder);
        let name = name.or_else(|| runs.list().first().map(|run| run.name.clone()));
        let name = name.ok_or("There are no saved runs yet. `play` makes one.")?;
        let (all, _) = read_scene(folder)?;
        let mut run = runs.load(&name)?;
        // Actions that its `changes` added are only known to the run itself.
        if run.changes.is_empty() {
            run = run.with_actions(&all.actions);
        }
        let inputs = run.inputs_to_show();
        let mut hint = String::new();
        // The repeated run does not get that far, and cannot tell.
        describe_crash(&mut hint, run.lost());
        let ticks = inputs.len() as u32;
        let Repeat { game, repeated, .. } = kept.repeat(folder, run.seed, &run.scene, inputs)?;
        let has_new_code = run.has_other_code(folder);
        hint.push_str(&differences(&run, repeated, ticks, has_new_code));
        Ok(Opened { name, game, end: repeated.moment.end, hint })
    }

    /// The first tick of a game that starts with this scene as its level.
    fn at_the_start(folder: &Folder, scene: String, own: &'a mut Kept) -> Result<Self, String> {
        let (all, hint) = read_scene(folder)?;
        let all = with_level(all, Some(scene.clone()))?;
        let Repeat { game, repeated, .. } = own.repeat(folder, 1, &all.write(), Vec::new())?;
        let name = format!("The start with the scene {scene}");
        Ok(Opened { name, game, end: repeated.moment.end, hint })
    }

    /// The tick that is meant. Without one, it is the last.
    fn check(&self, tick: Option<u32>) -> Result<u32, String> {
        let end = self.end;
        match tick {
            Some(tick) if tick > end => {
                Err(format!("{} has no tick {tick}. It ends after {end}.", self.name))
            }
            _ => Ok(tick.unwrap_or(end)),
        }
    }

    /// The objects at some ticks of this range, beginning with the last one.
    fn objects_between(
        &mut self,
        first: u32,
        last: u32,
    ) -> Result<Vec<Arc<Vec<ObjectInfo>>>, String> {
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
    whose: Whose,
    title: String,
    /// Says so if other objects could have been meant too.
    note: Option<String>,
}

/// Finds an object in the first of these moments that has it. Of several that rules
/// added with this name, it is the first one. If there never are several at once, it is
/// whichever has the name, so that a player is followed from level to level.
fn follow(moments: &[Arc<Vec<ObjectInfo>>], wanted: &str) -> Result<Option<Followed>, String> {
    let mut followed = None;
    let mut are_several = false;
    let mut matching = BTreeSet::new();
    for objects in moments {
        let found = find(objects, wanted);
        are_several |= found.len() > 1;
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
    if !are_several && object.name.eq_ignore_ascii_case(wanted.trim()) {
        let (whose, title) = (Whose::Name(object.name.clone()), object.name.clone());
        return Ok(Some(Followed { whose, title, note: None }));
    }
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
    Ok(Some(Followed { whose: Whose::Object(object.id), title, note }))
}

/// What to know about a name that was not the name of a single object all the time.
fn who_was(named: &Named, moments: &[Arc<Vec<ObjectInfo>>]) -> Option<String> {
    let Named { name, objects, most } = named;
    if objects.len() < 2 && *most < 2 {
        return None;
    }
    let known =
        |id: u64| moments.iter().flat_map(|objects| objects.iter()).find(|object| object.id == id);
    let id = |id: u64| known(id).map_or_else(|| format!("{:?}", EntityId::from_bits(id)), id_of);
    let shown = objects.iter().take(MOST_OWNERS);
    let shown: Vec<String> =
        shown.map(|(tick, object)| format!("{} from tick {tick}", id(*object))).collect();
    let mut text = format!("`{name}` was {}", shown.join(", "));
    if objects.len() > MOST_OWNERS {
        let _ = write!(text, ", and then {} more", objects.len() - MOST_OWNERS);
    }
    if *most > 1 {
        let _ = write!(
            text,
            ". Up to {most} objects had this name at once. This follows one until it is gone, and \
             then the next. For another one, give its id, which `look` tells"
        );
    }
    Some(text + ".\n")
}

fn not_found(moments: &[Arc<Vec<ObjectInfo>>], wanted: &str, first: u32, last: u32) -> String {
    let mut ids = BTreeSet::new();
    let all = moments.iter().flat_map(|objects| objects.iter());
    let seen: Vec<ObjectInfo> = all.filter(|object| ids.insert(id_of(object))).cloned().collect();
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
    if let Some(engine) = saved.other_engine() {
        let _ = writeln!(
            text,
            "The run was made with Lindworm {engine}, and this is {ENGINE_VERSION}. It is shown \
             as it goes with the engine of now."
        );
    }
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
    // A run that was kept for a test does not tell which code it was.
    if !has_new_code && saved.code != 0 {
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
    use lindworm_link::{Mark, Moment};

    use super::*;
    use crate::runs::Player;

    /// An object that rules added.
    fn added(id: u64, name: &str) -> ObjectInfo {
        let (name, scene_id, part_of, parent) = (name.to_owned(), None, None, None);
        ObjectInfo { id, name, scene_id, part_of, parent, far_away: false }
    }

    #[test]
    fn what_can_make_a_run_differ_is_told() {
        let mut saved = SavedRun::new(Player::User, 0, "", &[]);
        saved.log = vec![(1, "then".to_owned())];
        let now = Repeated { issues: Vec::new(), log: Vec::new(), moment: Moment::default() };
        let told = |saved: &SavedRun| differences(saved, &now, 1, false);
        assert!(!told(&saved).contains("The files in src"), "nothing is known about them");
        saved.code = 5;
        assert!(told(&saved).contains("The files in src are as they were then."));
        saved.engine = "0.0.1".to_owned();
        assert!(told(&saved).starts_with("The run was made with Lindworm 0.0.1, and this is "));
    }

    #[test]
    fn a_table_says_that_others_had_the_same_name() {
        let bat = added(9, "Bat");
        // The last moment comes first. One Draugr is there in both.
        let end = vec![bat.clone(), added(2, "Draugr"), added(3, "Draugr")];
        let before = vec![bat, added(1, "Draugr"), added(2, "Draugr")];
        let moments = [Arc::new(end), Arc::new(before)];
        let followed = |wanted: &str| follow(&moments, wanted).unwrap();

        let draugr = followed("Draugr").unwrap();
        assert_eq!((draugr.whose, draugr.title.as_str()), (Whose::Object(2), "Draugr (#2.0)"));
        let note = draugr.note.unwrap();
        assert!(note.contains("At least 2 more objects were called `Draugr`"), "{note}");
        assert!(note.contains("only Draugr (#2.0)") && note.contains("give its id"), "{note}");

        let whose = |wanted: &str| followed(wanted).map(|one| (one.whose, one.note));
        assert_eq!(whose("#1.0"), Some((Whose::Object(1), None)));
        assert_eq!(whose("bat"), Some((Whose::Name("Bat".to_owned()), None)));
        assert_eq!(followed("Wolf"), None);
        let problem = not_found(&moments, "Wolf", 0, 60);
        assert!(problem.contains("There are: Bat, 3 x Draugr."), "{problem}");
    }

    #[test]
    fn a_name_can_go_from_one_object_to_the_next() {
        let player = ObjectInfo { scene_id: Some(0xAB), ..added(4, "Player") };
        let moments = [Arc::new(vec![player]), Arc::new(vec![added(2, "Player")])];
        let followed = follow(&moments, "player").unwrap().unwrap();
        assert_eq!(followed.whose, Whose::Name("Player".to_owned()));

        let named = |objects: &[(u32, u64)], most| Named {
            name: "Player".to_owned(),
            objects: objects.to_vec(),
            most,
        };
        assert_eq!(who_was(&named(&[(0, 2)], 1), &moments), None);
        let told = who_was(&named(&[(0, 2), (60, 3), (90, 4)], 1), &moments).unwrap();
        let expected = "`Player` was #2.0 from tick 0, #3.0 from tick 60, 000000ab from tick 90.\n";
        assert_eq!(told, expected);
        let told = who_was(&named(&[(0, 2)], 3), &moments).unwrap();
        assert!(told.contains("Up to 3 objects") && told.contains("give its id"), "{told}");
        let many: Vec<(u32, u64)> = (0..20).map(|number| (number, u64::from(number))).collect();
        let told = who_was(&named(&many, 1), &moments).unwrap();
        assert!(told.ends_with("#7.0 from tick 7, and then 12 more.\n"), "{told}");
    }

    #[test]
    fn many_objects_are_compared_in_a_table() {
        let row = |number: usize| {
            let mut values = BTreeMap::new();
            values.insert("mob.speed".to_owned(), "2".to_owned());
            values.insert("mob.health".to_owned(), (number % 9).to_string());
            for name in ["armor", "until_it_bites", "damage", "wage", "target", "way"] {
                values.insert(format!("mob.{name}"), "0".to_owned());
            }
            if number == 3 {
                values.insert("lifetime.seconds".to_owned(), "1".to_owned());
            }
            Row { label: format!("Draugr (#{number}.0)"), values }
        };
        let rows: Vec<Row> = (0..70).map(row).collect();
        let mut text = String::new();
        compare_objects(&mut text, &rows);
        assert!(text.contains("70 objects match.") && text.contains("mob.speed 2"), "{text}");
        assert!(text.contains("\nobject | lifetime.seconds | mob.health\n"), "{text}");
        assert!(text.contains("\nDraugr (#3.0) | 1 | 3\n"), "{text}");
        assert!(text.contains("\nDraugr (#4.0) | - | 4\n"), "{text}");
        assert!(text.ends_with("... and 10 more objects.\n"), "{text}");
        assert!(text.len() < 2000, "{} characters", text.len());
    }

    #[test]
    fn what_rules_draw_is_told() {
        let mark = |form| Mark { color: [255; 4], form };
        let marks = vec![
            mark(MarkForm::Line { from: [0.0, 1.0], to: [2.5, 1.0] }),
            mark(MarkForm::Rect { center: [1.0, 1.0], half: [2.0, 0.5] }),
            mark(MarkForm::Circle { center: [1.0, 1.0], radius: 3.0 }),
            mark(MarkForm::Text { center: [0.0, 0.0], text: "awake".to_owned() }),
        ];
        let mut view = Scenery { marks, ..Scenery::default() };
        let mut text = String::new();
        describe_marks(&mut text, &view);
        assert_eq!(
            text,
            "Drawn with world.debug:\n  line from 0 1 to 2.5 1\n  rect at 1 1 of the size 4 1\n  \
             circle at 1 1 with the radius 3\n  text at 0 0: awake\n"
        );
        view.marks.extend(vec![view.marks[0].clone(); 30]);
        describe_marks(&mut text, &view);
        assert!(text.ends_with("  ... and 14 more\n"), "{text}");
        view.origin = [1_000_000_000, 0];
        text.clear();
        describe_marks(&mut text, &view);
        assert!(text.contains("line from 1000000000 1 to 1000000002.5 1\n"), "{text}");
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
