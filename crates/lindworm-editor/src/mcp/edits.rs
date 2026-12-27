use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;
use std::fs;

use lindworm_document::{Change, Damaged, Document, Files, sheet_file};
use lindworm_link::{ComponentInfo, FieldKind, IssueInfo};
use lindworm_player::Pictures;
use lindworm_world::{
    Action, ActionKind, Actions, Cells, Clip, DataRow, DataTable, FieldValue, Fx, GameSettings,
    Grid, MAIN, Objects, Part, Path, Points, Scene, SceneObject, Sheet, is_action_name,
    is_clip_name, list_item,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::calls::Calls;
use super::game::Game;
use super::languages;
use super::overview::{
    components_of, find_component, find_in_scene, find_table, no_such_object, no_such_scene,
    shown_fields,
};
use super::tiles::{self, KindEdit, MotionEdit, Painting};
use super::tools::read;
use crate::assets::Asset;
use crate::checks::{broken_range, cut_kinds, is_cut_too_small, missing_solid_tile};
use crate::effects::scene_text;
use crate::filing::{checked_name, renaming_scenes};
use crate::findings::forget;
use crate::game_settings::use_defaults_of;
use crate::import;
use crate::motions::missing_frame;
use crate::outline::MOST_TRACED;
use crate::project::{ACTIONS, FileChange, Folder, GAME_SETTINGS, files};
use crate::ready;
use crate::scenes::USUAL_REGION;
use crate::sheets::make_smooth;
use crate::stage::{Stage, collider_like};
use crate::tables::{checked_row_name, renaming_row, set_value};

type Values = BTreeMap<String, BTreeMap<String, Value>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    /// The scene that objects are added to, changed in and removed from, unless a
    /// change names its own.
    scene: Option<String>,
    changes: Vec<Edit>,
}

/// More lines than this are put together, with one for each scene.
const MOST_LINES: usize = 40;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Edit {
    Add {
        scene: Option<String>,
        name: Option<String>,
        /// A scene to add a copy of.
        from: Option<String>,
        parent: Option<String>,
        #[serde(default)]
        components: Values,
    },
    Set {
        scene: Option<String>,
        object: String,
        name: Option<String>,
        /// Nothing if it stays where it is, and `Some(None)` to move it out.
        #[serde(default, deserialize_with = "given")]
        parent: Option<Option<String>>,
        #[serde(default)]
        components: Values,
    },
    Remove {
        scene: Option<String>,
        object: String,
        /// The object itself if this is empty.
        #[serde(default)]
        components: Vec<String>,
    },
    /// Adds a row to a table of data, or changes one.
    Row {
        table: String,
        row: String,
        /// `None` leaves it as it is, and `Some(None)` lets it build on nothing.
        #[serde(default, deserialize_with = "given")]
        base: Option<Option<String>>,
        #[serde(default)]
        values: BTreeMap<String, Value>,
        /// The place of the row, counted from 0.
        place: Option<usize>,
    },
    #[serde(rename = "rename_row")]
    RenameRow {
        table: String,
        row: String,
        name: String,
    },
    #[serde(rename = "remove_row")]
    RemoveRow {
        table: String,
        row: String,
    },
    /// Says texts in another language.
    Translate {
        language: String,
        #[serde(default)]
        words: BTreeMap<String, Option<String>>,
    },
    #[serde(rename = "remove_language")]
    RemoveLanguage {
        language: String,
    },
    #[serde(rename = "new_scene")]
    NewScene {
        scene: String,
    },
    #[serde(rename = "rename_scene")]
    RenameScene {
        scene: String,
        name: String,
    },
    #[serde(rename = "remove_scene")]
    RemoveScene {
        scene: String,
    },
    /// Makes a level one that is loaded in regions with this side, or with 0 a whole one.
    Regions {
        scene: String,
        side: Option<i32>,
    },
    Picture(PictureEdit),
    Paint(Painting),
    Trace(Tracing),
    Import {
        file: String,
    },
    Action {
        action: String,
        kind: Option<KindName>,
        keys: Vec<String>,
    },
    #[serde(rename = "remove_action")]
    RemoveAction {
        action: String,
    },
    Settings {
        settings: BTreeMap<String, Value>,
    },
}

impl Edit {
    /// The scene of the object it is about, if it names one.
    fn own_scene(&self) -> Option<&str> {
        match self {
            Edit::Add { scene, .. } | Edit::Set { scene, .. } | Edit::Remove { scene, .. } => {
                scene.as_deref()
            }
            Edit::Paint(painting) => painting.scene.as_deref(),
            Edit::Trace(tracing) => tracing.scene.as_deref(),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KindName {
    Button,
    Direction,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureEdit {
    picture: String,
    columns: Option<i32>,
    rows: Option<i32>,
    smooth: Option<bool>,
    sharp_when_small: Option<bool>,
    edge: Option<i32>,
    edge_size: Option<f32>,
    grid: Option<String>,
    /// `None` leaves it as it is, and null is for tiles that do not stick out.
    #[serde(default, deserialize_with = "given")]
    ground: Option<Value>,
    /// `None` removes the animation.
    #[serde(default)]
    animations: BTreeMap<String, Option<ClipEdit>>,
    /// The tiles of each form.
    #[serde(default)]
    solid: BTreeMap<String, String>,
    /// All tiles that stay visible far out.
    important: Option<String>,
    /// The tiles of each color that they have far out.
    #[serde(default)]
    map_colors: BTreeMap<String, String>,
    /// `None` removes the kind.
    #[serde(default)]
    kinds: BTreeMap<String, Option<KindEdit>>,
    /// `None` lets tiles stand still.
    #[serde(default)]
    moving: BTreeMap<String, Option<MotionEdit>>,
}

/// Makes a component of an object go around what its picture shows.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tracing {
    scene: Option<String>,
    object: String,
    #[serde(default)]
    component: Traced,
    /// The most that it can have.
    corners: Option<usize>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Traced {
    #[default]
    Collider,
    Shape,
}

/// What changes about an animation of a picture.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipEdit {
    /// The first and the last one.
    frames: Option<[i32; 2]>,
    speed: Option<f32>,
    repeat: Option<bool>,
}

/// Tells `null` from a field that is missing.
pub fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

pub fn edit_scene(folder: &Folder, arguments: Value, calls: &Calls) -> Result<String, String> {
    let asked: Arguments = read(arguments)?;
    let game = Game::build(folder);
    let mut game = game.map_err(|problem| format!("{}\nNothing was saved.", problem.trim_end()))?;
    let (mut file, mut document) = open(folder)?;
    // Maps that are taken over write their files at once, which go back if anything
    // does not fit.
    let mut written = Vec::new();
    let done = make(folder, &mut game, file.damaged(), &mut document, asked, &mut written, calls);
    let unchanged = document.revision() == 0 && written.is_empty();
    let saved = done.and_then(|done| {
        let saved = file.save(&mut document);
        saved.map_err(|error| format!("Cannot save the scenes: {error}"))?;
        Ok(done)
    });
    match saved {
        Ok(_) if unchanged => Ok("The scenes already were like this.".to_owned()),
        Ok(done) => Ok(format!("Saved.\n{}", tell(&done).join("\n"))),
        Err(problem) => match files::take_back(folder, &written) {
            Ok(()) => Err(problem),
            Err(back) => Err(format!("{problem}\nAlso, the files could not be taken back: {back}")),
        },
    }
}

/// The files, and a document that knows what the code says.
fn open(folder: &Folder) -> Result<(Files, Document), String> {
    let (files, mut document) = folder.open_files()?;
    let code = languages::code_of(folder);
    document.know_words_of_code(code.said().map(|(_, said)| said.words.clone()).collect());
    Ok((files, document))
}

/// All scenes as they would be with these changes. No file is changed in the end.
pub fn try_out(
    folder: &Folder,
    game: &mut Game,
    changes: Vec<Edit>,
    calls: &Calls,
) -> Result<Scene, String> {
    let (file, mut document) = open(folder)?;
    let mut written = Vec::new();
    let asked = Arguments { scene: None, changes };
    let done = make(folder, game, file.damaged(), &mut document, asked, &mut written, calls);
    // Where the work and the taking back both fail, both problems are said, so that the
    // first is not hidden by the second.
    match (done, files::take_back(folder, &written)) {
        (Ok(_), Ok(())) => Ok(document.all().clone()),
        (Err(problem), Ok(())) => Err(problem),
        (Ok(_), Err(back)) => Err(format!("{back}\nFiles of the import may be left.")),
        (Err(problem), Err(back)) => {
            Err(format!("{problem}\nAlso, the files could not be taken back: {back}"))
        }
    }
}

/// The scene of a change if it names its own, and what was done.
type Done = (Option<String>, String);

/// Takes a map of another program over.
fn import(
    folder: &Folder,
    document: &mut Document,
    components: &[ComponentInfo],
    damaged: &Damaged,
    file: &str,
    written: &mut Vec<FileChange>,
) -> Result<String, String> {
    let path = folder.root().join(file);
    if !import::is_map(&path) {
        return Err(format!("{file} is no map of Tiled or LDtk"));
    }
    let project = import::Project {
        folder,
        document,
        components,
        damaged: damaged.scenes.keys().cloned().collect(),
    };
    let plan = import::plan(&project, &path)?;
    files::make(folder, &plan.files)?;
    written.extend(plan.files);
    document.apply("Import", plan.changes);
    let mut told = format!("Read {file} into {}", plan.scenes.join(", "));
    plan.notes.iter().for_each(|note| told.push_str(&format!("\n- {note}")));
    Ok(told)
}

/// Makes all of the changes in the document, or tells why one of them does not fit.
fn make(
    folder: &Folder,
    game: &mut Game,
    damaged: &Damaged,
    document: &mut Document,
    Arguments { scene, changes }: Arguments,
    written: &mut Vec<FileChange>,
    calls: &Calls,
) -> Result<Vec<Done>, String> {
    let mut known = issues(game, document.all())?;
    let mut done = Vec::new();
    for (edit, number) in changes.into_iter().zip(1..) {
        // The last change may have been one of the settings.
        use_defaults_of(&document.all().game, &mut game.components);
        let own_scene = edit.own_scene().map(str::to_owned);
        let target = own_scene.as_deref().or(scene.as_deref()).unwrap_or(MAIN);
        let result = match edit {
            Edit::NewScene { scene } => new_scene(document, damaged, &scene),
            Edit::RenameScene { scene, name } => {
                // What was wrong with it before still is, under its new name.
                for issue in known.iter_mut().filter(|issue| issue.scene == scene) {
                    issue.scene.clone_from(&name);
                }
                rename_scene(document, damaged, (&game.components, &game.tables), scene, name)
            }
            Edit::RemoveScene { scene } => remove_scene(document, scene),
            Edit::Import { file } => {
                import(folder, document, &game.components, damaged, &file, written)
            }
            Edit::Regions { scene, side } => set_regions(document, scene, side),
            Edit::Picture(ref picture) => match damaged.sheets.get(&picture.picture) {
                // Saving would replace a file that somebody may want to repair.
                Some(problem) => Err(format!(
                    "the file animations/{} is damaged ({problem}). Repair or delete it first",
                    sheet_file(&picture.picture)
                )),
                None => apply(folder, document, &game.components, edit, calls),
            },
            Edit::Action { .. } | Edit::RemoveAction { .. } => match &damaged.actions {
                Some(problem) => Err(format!(
                    "the file {ACTIONS} is damaged ({problem}). Repair or delete it first"
                )),
                None => apply(folder, document, &game.components, edit, calls),
            },
            Edit::Row { ref table, .. }
            | Edit::RenameRow { ref table, .. }
            | Edit::RemoveRow { ref table, .. } => match damaged.tables.get(table) {
                Some(problem) => Err(format!(
                    "the file tables/{table}.table is damaged ({problem}). Repair or delete it first"
                )),
                None => change_rows(document, (&game.components, &game.tables), edit),
            },
            Edit::Translate { ref language, .. } | Edit::RemoveLanguage { ref language } => {
                match (damaged.languages.get(language), &edit) {
                    (Some(problem), _) => Err(format!(
                        "the file languages/{language}.language is damaged ({problem}). Repair or \
                         delete it first"
                    )),
                    (None, Edit::Translate { words, .. }) => {
                        languages::translate(document, language, words)
                    }
                    (None, _) => languages::remove(document, language),
                }
            }
            Edit::Settings { .. } => match &damaged.game {
                Some(problem) => Err(format!(
                    "the file {GAME_SETTINGS} is damaged ({problem}). Repair or delete it first"
                )),
                None => apply(folder, document, &game.components, edit, calls),
            },
            // It may only just have been made.
            _ if !document.open(target) => Err(no_such_scene(document.all(), target)),
            _ => apply(folder, document, &game.components, edit, calls),
        };
        let text = result.map_err(|problem| {
            let place = own_scene.as_ref().map(|scene| format!(" in {scene}")).unwrap_or_default();
            format!("Change {number}{place} does not fit: {problem}\nNothing was saved.")
        })?;
        done.push((own_scene, text));
    }
    // The game itself knows best which values it can read.
    let new = issues(game, document.all())?;
    let known: HashSet<&IssueInfo> = known.iter().collect();
    let new: Vec<String> = new
        .iter()
        .filter(|issue| !known.contains(issue))
        .map(|issue| describe_issue(issue, document.all()))
        .collect();
    if !new.is_empty() {
        return Err(format!("The game cannot use this:\n{}\nNothing was saved.", new.join("\n")));
    }
    Ok(done)
}

/// One line for each change. If they are many, those that name their scene are only
/// counted.
fn tell(done: &[Done]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (scene, text) in done {
        match scene {
            Some(scene) if done.len() > MOST_LINES => *counts.entry(scene).or_default() += 1,
            Some(scene) => lines.push(format!("{scene}: {text}")),
            None => lines.push(text.clone()),
        }
    }
    let counts = counts.into_iter().map(|(scene, count)| format!("{scene}: {count} changes"));
    lines.extend(counts);
    lines
}

fn issues(game: &mut Game, scene: &Scene) -> Result<Vec<IssueInfo>, String> {
    Ok(game.run(0, &scene.write(), Vec::new(), &mut |_| true)?.issues)
}

/// Such as `cave: Lamp.place.position: ...`, without the name for the main scene.
pub fn describe_issue(issue: &IssueInfo, all: &Scene) -> String {
    if let Some([table, row]) = &issue.row {
        let field =
            if issue.field.is_empty() { String::new() } else { format!(", {}", issue.field) };
        return format!("{table}, {row}{field}: {}", issue.problem);
    }
    let scene = if issue.scene.is_empty() { Some(all) } else { all.other(&issue.scene) };
    let object = scene.and_then(|scene| scene.get(issue.object));
    let name = object.map_or("", |object| &object.name);
    let place = [name, &issue.component, &issue.field];
    let place: Vec<&str> = place.into_iter().filter(|part| !part.is_empty()).collect();
    let text = format!("{}: {}", place.join("."), issue.problem);
    if issue.scene.is_empty() { text } else { format!("{}: {text}", issue.scene) }
}

fn set_action(
    document: &mut Document,
    name: String,
    kind: Option<KindName>,
    keys: &[String],
) -> Result<String, String> {
    if !is_action_name(&name) {
        return Err(format!("`{name}` is no name for an action. Use letters, digits and _."));
    }
    let mut actions = document.all().actions.clone();
    let old = actions.0.iter().position(|action| action.name == name);
    let kind = match (kind, old) {
        (Some(KindName::Button), _) => ActionKind::Button,
        (Some(KindName::Direction), _) => ActionKind::Direction,
        (None, Some(old)) => actions.0[old].kind,
        (None, None) => ActionKind::Button,
    };
    let mut action = Action { name, kind, bindings: Vec::new(), second: Vec::new() };
    for text in keys {
        action.add_key(text).map_err(|problem| {
            format!("`{text}` does not fit {}: {problem}. See `keys` of this tool", action.name)
        })?;
    }
    let labels: Vec<String> = action.everything().map(|binding| binding.label()).collect();
    let done = format!("{} is on {}", action.name, labels.join(", "));
    let is_new_kind = old.is_none_or(|old| actions.0[old].kind != kind);
    if is_new_kind && !actions.has_space(kind) {
        return Err(format!("there can be no more than {} of this kind", Actions::most(kind)));
    }
    match old {
        Some(old) => actions.0[old] = action,
        None => actions.0.push(action),
    }
    document.apply("Change action", [Change::SetActions(actions)]);
    Ok(done)
}

fn change_rows(
    document: &mut Document,
    (components, tables): (&[ComponentInfo], &[ComponentInfo]),
    edit: Edit,
) -> Result<String, String> {
    let named = |name: &str| find_table(tables, name);
    let known = |document: &Document, name: &str| {
        document.all().table(name).cloned().unwrap_or_else(|| DataTable::new(name))
    };
    let missing = |table: &DataTable, row: &str| {
        let names: Vec<&str> = table.rows.iter().map(|row| row.name.as_str()).collect();
        format!("{} has no row `{row}`. It has: {}", table.name, names.join(", "))
    };
    match edit {
        Edit::Row { table: name, row, base, values, place } => {
            let info = named(&name)?;
            let mut table = known(document, &name);
            let old = table.rows.iter().position(|other| other.name == row);
            let mut new = match old {
                Some(place) => table.rows.remove(place),
                None => DataRow { name: checked_row_name(&table, &row)?, ..DataRow::default() },
            };
            if let Some(base) = base {
                new.base = base;
            }
            for (field, value) in &values {
                let known = info.fields.iter().find(|known| known.name == *field);
                let known = known.ok_or_else(|| {
                    no_such_field(&name, field, shown_fields(info).map(|field| &*field.name))
                })?;
                let text = to_text(value, &known.kind, document.all())
                    .map_err(|problem| format!("{row}, {field}: {problem}"))?;
                set_value(&mut new, field, text);
            }
            let place = place.or(old).unwrap_or(table.rows.len()).min(table.rows.len());
            table.rows.insert(place, new);
            let done = if old.is_some() { "Changed" } else { "Added" };
            document.apply("Row", [Change::SetTable { name: name.clone(), table: Some(table) }]);
            Ok(format!("{done} {row} in {name}"))
        }
        Edit::RenameRow { table, row, name } => {
            named(&table)?;
            let rows = known(document, &table);
            rows.row(&row).ok_or_else(|| missing(&rows, &row))?;
            let new = checked_row_name(&rows, &name)?;
            let names = [row.as_str(), new.as_str()];
            let changes = renaming_row(document.all(), components, tables, &table, names);
            document.apply("Rename row", changes);
            Ok(format!("Renamed {row} to {new} in {table}. Names in the code stay as they are"))
        }
        Edit::RemoveRow { table: name, row } => {
            let mut table = known(document, &name);
            table.row(&row).ok_or_else(|| missing(&table, &row))?;
            table.rows.retain(|other| other.name != row);
            document.apply("Row", [Change::SetTable { name: name.clone(), table: Some(table) }]);
            Ok(format!("Removed {row} from {name}"))
        }
        _ => Err("this is no change of a row".to_owned()),
    }
}

/// Makes the scene of a ready-made part, such as `parts/button`, if there is none yet.
fn make_ready(document: &mut Document, name: &str) -> String {
    if document.get(name).is_some() {
        return String::new();
    }
    let Some(changes) = ready::making(document, name) else { return String::new() };
    let made = changes.iter().filter_map(|change| match change {
        Change::AddScene { name, .. } => Some(name.as_str()),
        _ => None,
    });
    let made = made.collect::<Vec<_>>().join(", ");
    document.apply("Add a part", changes);
    format!(". Made the scenes {made}")
}

/// `null` gives a setting its usual value again.
fn change_settings(
    folder: &Folder,
    document: &mut Document,
    settings: BTreeMap<String, Value>,
) -> Result<String, String> {
    let usual = GameSettings::default().values();
    let mut game = document.all().game.clone();
    for (name, value) in &settings {
        let value = match value {
            Value::Null => usual.iter().find(|(known, _)| known == name).map(|(_, text)| text),
            value => Some(&setting_text(value)),
        };
        let text = value.map_or("", String::as_str);
        if name == "icon" && !text.is_empty() && !is_picture(folder, text) {
            return Err(format!("there is no picture `{text}` in the folder pictures"));
        }
        game.set(name, text).map_err(|problem| {
            let names: Vec<&str> = usual.iter().map(|(name, _)| *name).collect();
            format!("{name}: {problem}. The settings are {}", names.join(", "))
        })?;
    }
    let now = game.values().into_iter().filter(|(name, _)| settings.contains_key(*name));
    let now: Vec<String> = now.map(|(name, value)| format!("{name} {value}")).collect();
    document.apply("Settings of the game", [Change::SetGame(game)]);
    Ok(format!("The game now has {}", now.join(", ")))
}

/// The value as it is in the file.
fn setting_text(value: &Value) -> String {
    match value {
        // Two lines in a title stay a single line of the file.
        Value::String(text) => text.replace('\\', "\\\\").replace('\n', "\\n"),
        Value::Array(parts) => parts.iter().map(setting_text).collect::<Vec<_>>().join(" "),
        other => other.to_string(),
    }
}

fn is_picture(folder: &Folder, name: &str) -> bool {
    folder.files().iter().any(|file| Asset::Picture.name_of(file) == Some(name))
}

fn remove_action(document: &mut Document, name: &str) -> Result<String, String> {
    let mut actions = document.all().actions.clone();
    if actions.get(name).is_none() {
        return Err(format!("there is no action called {name}"));
    }
    actions.0.retain(|action| action.name != name);
    document.apply("Remove action", [Change::SetActions(actions)]);
    Ok(format!("Removed the action {name}"))
}

/// A name that no scene has yet, and that can be the name of a file.
fn free_scene_name(document: &Document, damaged: &Damaged, name: &str) -> Result<(), String> {
    for part in name.split('/') {
        if checked_name(part)? != part || part.ends_with(".scene") {
            return Err(format!("`{name}` is no name for a scene. Use one such as levels/cave."));
        }
    }
    let is_it = |other: &str| other.to_lowercase() == name.to_lowercase();
    let mut damaged = damaged.scenes.keys();
    if document.scenes().any(|(other, _)| is_it(other)) || damaged.any(|other| is_it(other)) {
        return Err(format!("there already is a scene called {name}"));
    }
    Ok(())
}

fn new_scene(document: &mut Document, damaged: &Damaged, name: &str) -> Result<String, String> {
    free_scene_name(document, damaged, name)?;
    if let Some(changes) = scene_text(name).and_then(|_| ready::making(document, name)) {
        document.apply("Add effect", changes);
        return Ok(format!("Made the scene {name}, which is ready-made"));
    }
    let change = Change::AddScene { name: name.to_owned(), scene: Box::default() };
    document.apply("New scene", [change]);
    Ok(format!("Made the scene {name}"))
}

/// The main scene and those that do not exist cannot be renamed or removed.
fn other_scene(document: &Document, name: &str) -> Result<(), String> {
    if name == MAIN {
        return Err("the main scene always stays".to_owned());
    }
    let found = document.get(name).map(drop);
    found.ok_or_else(|| no_such_scene(document.all(), name))
}

fn rename_scene(
    document: &mut Document,
    damaged: &Damaged,
    known: (&[ComponentInfo], &[ComponentInfo]),
    scene: String,
    name: String,
) -> Result<String, String> {
    other_scene(document, &scene)?;
    free_scene_name(document, damaged, &name)?;
    let done = format!("Renamed the scene {scene} to {name}. Names in the code stay as they are");
    let changes = renaming_scenes(document, known, &[(scene, name)]);
    document.apply("Rename scene", changes);
    Ok(done)
}

fn remove_scene(document: &mut Document, name: String) -> Result<String, String> {
    other_scene(document, &name)?;
    let done = format!("Removed the scene {name}");
    document.apply("Remove scene", [Change::RemoveScene { name }]);
    Ok(done)
}

fn set_regions(document: &mut Document, name: String, side: Option<i32>) -> Result<String, String> {
    other_scene(document, &name)?;
    let side = side.unwrap_or(USUAL_REGION);
    if side < 0 {
        return Err("the side of a region is a number of units, or 0 for a whole level".to_owned());
    }
    let done = match side {
        0 => format!("{name} is loaded as a whole"),
        side => format!("{name} is loaded in regions with a side of {side}"),
    };
    let changes = vec![Change::SetRegions(side)];
    document.apply("Load in regions", [Change::In { scene: name, changes }]);
    Ok(done)
}

fn change_picture(
    folder: &Folder,
    document: &mut Document,
    edit: PictureEdit,
) -> Result<String, String> {
    let picture = edit.picture;
    // Another way to write the same name would lead to a second file for it.
    if !is_picture(folder, &picture) {
        return Err(format!("there is no picture `{picture}` in the folder pictures"));
    }
    let old = document.all().sheet(&picture).cloned();
    let mut sheet = old.unwrap_or_else(|| Sheet::new(&picture));
    let frames_before = sheet.count();
    sheet.columns = edit.columns.unwrap_or(sheet.columns);
    sheet.rows = edit.rows.unwrap_or(sheet.rows);
    if let Some(is_smooth) = edit.smooth {
        make_smooth(&mut sheet, is_smooth, &document.all().game);
    }
    sheet.sharp_when_small = edit.sharp_when_small.unwrap_or(sheet.sharp_when_small);
    if [sheet.columns, sheet.rows].iter().any(|side| !(1..=Sheet::MOST).contains(side)) {
        return Err(format!("columns and rows go from 1 to {}", Sheet::MOST));
    }
    if let Some(edge) = edit.edge {
        let in_range = Some(edge).filter(|edge| (0..=1024).contains(edge));
        sheet.edge = in_range.ok_or("edge is a number of pixels up to 1024")?;
    }
    if let Some(size) = edit.edge_size {
        let size = Fx::parse(&size.to_string()).filter(|size| *size >= Fx::ZERO);
        sheet.edge_size = size.ok_or("edge_size is a number from 0")?;
    }
    if let Some(grid) = edit.grid {
        sheet.grid = Grid::named(&grid).ok_or_else(|| {
            let names = Grid::ALL.map(Grid::name).join(", ");
            format!("`{grid}` is no grid. Use one of {names}")
        })?;
    }
    if let Some(ground) = edit.ground {
        sheet.ground = tiles::ground_of(&ground)?;
    }
    if edit.columns.is_some() || edit.rows.is_some() {
        frames_have_pixels(folder, &sheet)?;
    }
    for (name, edit) in edit.animations {
        change_clip(&mut sheet, &name, edit)?;
    }
    tiles::change_solid(&mut sheet, &edit.solid)?;
    if let Some(important) = &edit.important {
        tiles::change_important(&mut sheet, important)?;
    }
    tiles::change_map_colors(&mut sheet, &edit.map_colors)?;
    for (name, edit) in edit.kinds {
        tiles::change_kind(&mut sheet, &name, edit)?;
    }
    for (numbers, edit) in &edit.moving {
        tiles::change_motion(&mut sheet, numbers, edit.as_ref())?;
    }
    if !edit.moving.is_empty()
        && let Some(last) = missing_frame(&sheet)
    {
        let count = sheet.count() - 1;
        return Err(format!("moving tiles would show frame {last}, and the last one is {count}"));
    }
    if sheet.count() < frames_before {
        nothing_is_cut_off(&sheet)?;
    }
    document.apply("Picture", [Change::SetSheet { picture, sheet: Some(sheet.clone()) }]);
    let names: Vec<&str> = sheet.clips.iter().map(|clip| clip.name.as_str()).collect();
    let has = if names.is_empty() { "no animations".to_owned() } else { names.join(", ") };
    let tiles = tiles::about_tiles(&sheet);
    Ok(format!("Changed {}: {} frames, {has}{tiles}", sheet.picture, sheet.count()))
}

/// Returns what was done.
fn apply(
    folder: &Folder,
    document: &mut Document,
    known: &[ComponentInfo],
    edit: Edit,
    calls: &Calls,
) -> Result<String, String> {
    match edit {
        Edit::Settings { settings } => change_settings(folder, document, settings),
        Edit::Picture(edit) => change_picture(folder, document, edit),
        Edit::Paint(edit) => {
            let id = find(document.scene(), &edit.object)?;
            tiles::paint_map(document, id, &edit, calls)
        }
        Edit::Trace(edit) => trace(folder, document, &edit),
        Edit::Action { action, kind, keys } => set_action(document, action, kind, &keys),
        Edit::RemoveAction { action } => remove_action(document, &action),
        // They are about whole scenes, tables and languages, and done before.
        Edit::Row { .. }
        | Edit::RenameRow { .. }
        | Edit::RemoveRow { .. }
        | Edit::Translate { .. }
        | Edit::RemoveLanguage { .. }
        | Edit::NewScene { .. }
        | Edit::RenameScene { .. }
        | Edit::RemoveScene { .. }
        | Edit::Regions { .. }
        | Edit::Import { .. } => unreachable!(),
        Edit::Add { name, from, parent, components, .. } => {
            let made = from.as_deref().map(|from| make_ready(document, from)).unwrap_or_default();
            let name = match (name, &from) {
                (Some(name), _) => name,
                (None, Some(from)) => {
                    document.can_place(from)?;
                    let top = document.get(from).and_then(Scene::top);
                    document.free_name(top.map_or(from, |top| &top.name))
                }
                (None, None) => return Err("a new object needs a `name` or `from`".to_owned()),
            };
            if let Some(from) = &from {
                document.can_place(from)?;
            }
            let parent = parent.map(|parent| find(document.scene(), &parent)).transpose()?;
            let id = document.new_id();
            let place = document.scene().objects.len();
            let object = SceneObject { id, name: name.clone(), from, parent, parts: Vec::new() };
            document.apply("Add", [Change::Insert(vec![(place, object)])]);
            let notes = set(document, known, id, components)?;
            Ok(format!("Added {name} ({id:08x}){}{notes}{made}", with_parts(document, id)))
        }
        Edit::Set { object, name, parent, components, .. } => {
            let id = find(document.scene(), &object)?;
            if let Some(name) = name {
                document.apply("Rename", [Change::Rename { object: id, name }]);
            }
            if let Some(parent) = parent {
                let parent = parent.map(|parent| find(document.scene(), &parent)).transpose()?;
                if parent.is_some_and(|parent| parent == id || document.is_inside(parent, id)) {
                    return Err("an object cannot be inside of itself".to_owned());
                }
                let place = document.scene().objects.iter().position(|other| other.id == id);
                let place = place.unwrap_or_default();
                document.apply("Move", [Change::Move { object: id, parent, place }]);
            }
            let notes = set(document, known, id, components)?;
            let name = document.scene().get(id).map_or(&object, |object| &object.name);
            Ok(format!("Changed {name} ({id:08x}){}{notes}", with_parts(document, id)))
        }
        Edit::Remove { object, components, .. } if components.is_empty() => {
            let id = find(document.scene(), &object)?;
            let all = document.with_contents(&[id]);
            let inside = match all.len() - 1 {
                0 => String::new(),
                inside => format!(" and {inside} inside of it"),
            };
            document.apply("Remove", [Change::Remove(all)]);
            Ok(format!("Removed {object} ({id:08x}){inside}"))
        }
        Edit::Remove { object, components, .. } => {
            let id = find(document.scene(), &object)?;
            for component in &components {
                let part = Change::RemovePart { object: id, component: component.clone() };
                if !document.apply("Remove", [part]) {
                    let has = with_parts(document, id);
                    return Err(format!(
                        "{object} has no `{component}` of its own to remove. It is{has}. A copy \
only loses what it has of its own"
                    ));
                }
            }
            Ok(format!("Removed {} from {object} ({id:08x})", components.join(", ")))
        }
    }
}

/// Fails with the names of the animations that have frames which the picture does
/// not have.
fn frames_have_pixels(folder: &Folder, sheet: &Sheet) -> Result<(), String> {
    let mut pictures = Pictures::default();
    if let Ok(file) = fs::read(folder.path(&Asset::Picture.path_of(&sheet.picture))) {
        // One that cannot be shown has no size, and is a problem of its own.
        let _ = pictures.add(&sheet.picture, &file);
    }
    let Some([width, height]) = pictures.size(&sheet.picture) else { return Ok(()) };
    if !is_cut_too_small(sheet, [width, height]) {
        return Ok(());
    }
    Err(format!(
        "the picture is {width} x {height} pixels, so it can have at most {width} columns and \
         {height} rows"
    ))
}

/// Whether a sheet with fewer frames than before still has all that it names.
fn nothing_is_cut_off(sheet: &Sheet) -> Result<(), String> {
    let cut = sheet.clips.iter().filter(|clip| clip.last >= sheet.count());
    let cut: Vec<&str> = cut.map(|clip| clip.name.as_str()).collect();
    let count = sheet.count();
    if !cut.is_empty() {
        return Err(format!(
            "with {count} frames, these animations have frames that do not exist: {}. Give them \
other `frames` in the same change, or remove them with null",
            cut.join(", ")
        ));
    }
    if let Some(last) = missing_solid_tile(sheet) {
        return Err(format!(
            "with {count} frames, some tiles that are solid do not exist. Take that away in the \
same change with \"solid\": {{\"none\": \"{count}-{last}\"}}"
        ));
    }
    if let Some(last) = missing_frame(sheet) {
        return Err(format!(
            "with {count} frames, there is no frame {last}, which some moving tiles show. Change \
             `moving` in the same change, or let them stand still with null"
        ));
    }
    let cut = cut_kinds(sheet);
    if !cut.is_empty() {
        return Err(format!(
            "with {count} frames, these kinds have tiles that do not exist: {}. Remove them with \
null, or give those tiles null in their `tiles` in the same change",
            cut.join(", ")
        ));
    }
    Ok(())
}

fn change_clip(sheet: &mut Sheet, name: &str, edit: Option<ClipEdit>) -> Result<(), String> {
    let Some(edit) = edit else {
        sheet.clips.retain(|clip| clip.name != name);
        return Ok(());
    };
    if !is_clip_name(name) {
        return Err(format!(
            "`{name}` is no name for an animation. It cannot be empty, start with a digit, have a \
             space at an end, or have quotes or backslashes in it"
        ));
    }
    let end = sheet.count() - 1;
    if sheet.clip(name).is_none() {
        sheet.clips.push(Clip::new(name, 0, end));
    }
    let Some(clip) = sheet.clips.iter_mut().find(|clip| clip.name == name) else { return Ok(()) };
    if let Some([first, last]) = edit.frames {
        if first < 0 || last < first || last > end {
            return Err(format!("the frames of `{name}` have to be from 0 to {end}"));
        }
        (clip.first, clip.last) = (first, last);
    }
    if let Some(speed) = edit.speed {
        let speed = Fx::parse(&speed.to_string()).filter(|speed| *speed >= Fx::ZERO);
        clip.speed = speed.ok_or("the speed is a number of frames per second")?;
    }
    clip.repeat = edit.repeat.unwrap_or(clip.repeat);
    Ok(())
}

fn with_parts(document: &Document, id: u32) -> String {
    let object = document.scene().get(id);
    let names = object.map(|object| components_of(document.all(), object)).unwrap_or_default();
    let from = object.and_then(|object| object.from.as_deref());
    let copy = from.map(|from| format!(" as a copy of {from}")).unwrap_or_default();
    if names.is_empty() {
        return format!("{copy} without components");
    }
    format!("{copy} with {}", names.join(", "))
}

/// The one object that is meant.
fn find(scene: &Scene, wanted: &str) -> Result<u32, String> {
    match find_in_scene(scene, wanted).as_slice() {
        [] => Err(no_such_object(scene, wanted)),
        [object] => Ok(object.id),
        several => {
            let ids: Vec<String> =
                several.iter().map(|object| format!("{:08x}", object.id)).collect();
            Err(format!(
                "several objects are called `{wanted}`. Use one of the ids: {}",
                ids.join(", ")
            ))
        }
    }
}

/// Finds the outline of the picture of an object, so that nobody has to guess points.
fn trace(folder: &Folder, document: &mut Document, edit: &Tracing) -> Result<String, String> {
    let id = find(document.scene(), &edit.object)?;
    let most = edit.corners.unwrap_or(MOST_TRACED);
    if !(3..=Points::MOST as usize).contains(&most) {
        return Err(format!("`corners` goes from 3 to {}", Points::MOST));
    }
    let object = document.scene().get(id).map(|object| document.whole(object));
    let sprite = object.as_ref().and_then(|object| object.part("sprite"));
    let picture = sprite.and_then(|sprite| sprite.field("picture")).unwrap_or_default();
    let mut pictures = Pictures::default();
    if let Ok(file) = fs::read(folder.path(&Asset::Picture.path_of(picture))) {
        pictures.add(picture, &file).map_err(|problem| format!("{picture}: {problem}"))?;
    }
    let stage = Stage::new(&document.alone());
    let corners = stage.traced(id, &pictures, most)?;
    let component = match edit.component {
        Traced::Collider => "collider",
        Traced::Shape => "shape",
    };
    let place = document.scene().get(id).map_or(0, |object| object.parts.len());
    let part = Part { component: component.to_owned(), fields: Vec::new() };
    // It does nothing if the object has the component already.
    document.apply("Add", [Change::AddPart { object: id, place, part }]);
    let changes = stage.go_around(id, component, &corners);
    document.apply("Find the outline", changes);
    let object = document.scene().get(id);
    let points = object.and_then(|object| object.part(component)?.field("points"));
    Ok(format!(
        "The {component} of {} ({id:08x}) has {} corners now: {}",
        edit.object,
        corners.len(),
        points.unwrap_or_default()
    ))
}

/// Gives an object these values. Returns what else there is to say about it.
fn set(
    document: &mut Document,
    known: &[ComponentInfo],
    object: u32,
    components: Values,
) -> Result<String, String> {
    let mut notes = String::new();
    let mut components: Vec<(String, BTreeMap<String, Value>)> = components.into_iter().collect();
    // The order in which the editor lists them.
    components.sort_by_key(|(name, _)| known.iter().position(|info| info.name == *name));
    for (component, fields) in components {
        let info = find_component(known, &component)?;
        let parts = document.scene().get(object).map_or(0, |object| object.parts.len());
        // It does nothing if the object has the component already.
        let mut part = Part { component: component.clone(), fields: Vec::new() };
        let has_look = ["form", "size", "points"].iter().any(|name| fields.contains_key(*name));
        if component == "collider" && !has_look {
            part.fields = like_the_shape(document, object);
        }
        let is_like_shape = !part.fields.is_empty();
        let is_added = document.apply("Add", [Change::AddPart { object, place: parts, part }]);
        if is_added && is_like_shape {
            notes.push_str(". The collider has the form and size of the shape");
        }
        // Points are of no use to any other form.
        let is_free = is_formed(&component)
            && fields.get("points").is_some_and(|points| !points.is_null())
            && !fields.contains_key("form");
        if is_free {
            let (component, field) = (component.clone(), "form".to_owned());
            let value = Some("Free".to_owned());
            document.apply("Set", [Change::SetField { object, component, field, value }]);
        }
        for (field, value) in fields {
            let Some(found) = shown_fields(info).find(|known| known.name == field) else {
                // The code had it before. Its value can only be removed.
                if value.is_null() && has_field(document, object, &component, &field) {
                    document.apply("Set", [forget(object, &component, &field)]);
                    continue;
                }
                let names = shown_fields(info).map(|known| known.name.as_str());
                return Err(no_such_field(&component, &field, names));
            };
            let value = to_text(&value, &found.kind, document.scene())
                .map_err(|problem| format!("{component}.{field}: {problem}"))?;
            if let Some(text) = &value
                && let Some(range) = broken_range(&component, found, text)
            {
                return Err(format!("{component}.{field}: {text} is not {range}"));
            }
            // What a copy leaves out comes from its scene, not from the default.
            let is_copy = document.scene().get(object).is_some_and(|object| object.from.is_some());
            let value = value.filter(|value| is_copy || *value != found.default);
            let component = component.clone();
            document.apply("Set", [Change::SetField { object, component, field, value }]);
        }
        if is_formed(&component) && lacks_points(document, object, &component) {
            let _ = write!(
                notes,
                ". The form of its {component} is Free, but it has no `points`, so there is \
                 nothing yet"
            );
        }
    }
    Ok(notes)
}

/// Whether a component has a form, a size and points.
fn is_formed(component: &str) -> bool {
    matches!(component, "shape" | "collider")
}

/// What a new collider starts with, so that it fits what is seen.
fn like_the_shape(document: &Document, object: u32) -> Vec<(String, String)> {
    let object = document.scene().get(object).map(|object| document.whole(object));
    let shape = object.as_ref().and_then(|object| object.part("shape"));
    shape.map(collider_like).unwrap_or_default()
}

fn lacks_points(document: &Document, object: u32, component: &str) -> bool {
    let object = document.scene().get(object).map(|object| document.whole(object));
    let part = object.as_ref().and_then(|object| object.part(component));
    part.is_some_and(|part| {
        part.field("form") == Some("Free") && part.field("points").is_none_or(str::is_empty)
    })
}

/// Points of a free form or a line, from text or from a list such as `[[0, 0], [4, 0], [4, 2]]`.
fn points_of(value: &Value, kind: &FieldKind) -> Result<String, String> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Array(points) => {
            let point = |value: &Value| {
                let [x, y] = value.as_array()?.as_slice() else { return None };
                (x.is_number() && y.is_number()).then(|| format!("{x} {y}"))
            };
            let points: Option<Vec<String>> = points.iter().map(point).collect();
            points
                .ok_or("every point is a pair of numbers, as in [[0, 0], [4, 0], [4, 2]]")?
                .join(", ")
        }
        _ => return Err("points are text such as `0 0, 4 0, 4 2`".to_owned()),
    };
    let objects = Objects::new();
    match kind {
        FieldKind::Path => Ok(Path::parse(&text)?.to_text(&objects)),
        _ => Ok(Points::parse(&text)?.to_text(&objects)),
    }
}

pub fn no_such_field<'a>(
    component: &str,
    field: &str,
    known: impl Iterator<Item = &'a str>,
) -> String {
    let known: Vec<&str> = known.collect();
    let known = if known.is_empty() { "no fields".to_owned() } else { known.join(", ") };
    format!("`{component}` has no field called `{field}`. It has: {known}")
}

fn has_field(document: &Document, object: u32, component: &str, field: &str) -> bool {
    let object = document.scene().get(object);
    object.and_then(|object| object.part(component)?.field(field)).is_some()
}

/// The way a scene stores a value. Nothing stands for the default.
fn to_text(value: &Value, kind: &FieldKind, scene: &Scene) -> Result<Option<String>, String> {
    let text = match value {
        Value::Null => return Ok(None),
        points if matches!(kind, FieldKind::Points | FieldKind::Path) => {
            return points_of(points, kind).map(Some);
        }
        Value::String(text) if *kind == FieldKind::Object && !text.is_empty() => {
            format!("{:08x}", find(scene, text)?)
        }
        Value::String(text) if *kind == FieldKind::Tiles => {
            let cells = Cells::parse(text).ok_or("this is no map. Use the change `paint`")?;
            cells.write()
        }
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(switch) => switch.to_string(),
        Value::Array(items) if let FieldKind::List(inner) = kind => {
            let items: Result<Vec<_>, String> = items
                .iter()
                .map(|item| Ok(list_item(&to_text(item, inner, scene)?.unwrap_or_default())))
                .collect();
            items?.join(", ")
        }
        Value::Array(names) if *kind == FieldKind::Layers => {
            let names: Option<Vec<&str>> = names.iter().map(Value::as_str).collect();
            names.ok_or("a list of layers may only contain names")?.join(", ")
        }
        Value::Array(parts) => {
            let parts: Option<Vec<String>> =
                parts.iter().map(|part| part.is_number().then(|| part.to_string())).collect();
            parts.ok_or("a list may only contain numbers")?.join(" ")
        }
        Value::Object(_) => return Err("a value cannot have fields of its own".to_owned()),
    };
    if let FieldKind::Choice(names) = kind
        && !names.contains(&text)
    {
        return Err(format!("`{text}` is not one of {}", names.join(", ")));
    }
    Ok(Some(match kind {
        // Its spaces and lines matter.
        FieldKind::Text | FieldKind::Name | FieldKind::Tiles => text,
        // It may be written as `1, 2`. A comma in a name is part of the name.
        FieldKind::Vector => text.trim().replace(", ", " "),
        _ => text.trim().to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use lindworm_link::FieldInfo;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_frame_has_at_least_a_pixel() {
        let root = env::temp_dir().join(format!("lindworm-thin-{}", process::id()));
        let folder = Folder::create(&root, "Thin").unwrap();
        crate::pictures::tests::write(&folder, "land.png", 16, 8);
        let mut document = Document::new(Scene::default());
        let mut cut = |columns: i32, rows: i32| {
            let change =
                json!({ "op": "picture", "picture": "land.png", "columns": columns, "rows": rows });
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &[], edit, &Calls::default())
        };
        for (columns, rows) in [(64, 64), (17, 1), (1, 9)] {
            let problem = cut(columns, rows).unwrap_err();
            assert!(problem.contains("at most 16 columns and 8 rows"), "{problem}");
        }
        cut(16, 8).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cutting_into_fewer_tiles_keeps_none_that_are_gone() {
        let root = env::temp_dir().join(format!("lindworm-cut-{}", process::id()));
        let folder = Folder::create(&root, "Cut").unwrap();
        crate::pictures::tests::write(&folder, "land.png", 32, 16);
        let mut document = Document::new(Scene::default());
        let mut edit = |mut change: Value| {
            change["op"] = json!("picture");
            change["picture"] = json!("land.png");
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &[], edit, &Calls::default())
        };
        let wall = json!({ "tiles": { "3": "... ### ###" } });
        let marks = json!({ "columns": 4, "solid": { "full": "0-3" }, "kinds": { "wall": wall } });
        edit(marks).unwrap();
        let problem = edit(json!({ "columns": 2 })).unwrap_err();
        assert!(problem.contains("{\"none\": \"2-3\"}"), "{problem}");
        let problem = edit(json!({ "columns": 2, "solid": { "none": "2-3" } })).unwrap_err();
        assert!(problem.contains("these kinds have tiles that do not exist: wall."), "{problem}");
        let gone = json!({ "wall": { "tiles": { "3": null } } });
        edit(json!({ "columns": 2, "solid": { "none": "2-3" }, "kinds": gone })).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tiles_can_stay_visible_far_out_and_have_their_own_color_there() {
        let root = env::temp_dir().join(format!("lindworm-far-{}", process::id()));
        let folder = Folder::create(&root, "Far").unwrap();
        crate::pictures::tests::write(&folder, "land.png", 64, 16);
        let mut document = Document::new(Scene::default());
        let mut edit = |mut change: Value| {
            change["op"] = json!("picture");
            change["picture"] = json!("land.png");
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &[], edit, &Calls::default())?;
            Ok::<String, String>(tiles::about_tiles(document.scene().sheet("land.png").unwrap()))
        };
        let colors = json!({ "8a5a2b": "1-2", "102030": "3" });
        let text = edit(json!({ "columns": 4, "important": "2 3", "map_colors": colors })).unwrap();
        assert_eq!(text, ", important 2-3, map_color 8a5a2b 1-2, map_color 102030 3");
        let text = edit(json!({ "important": "", "map_colors": { "none": "1 3" } })).unwrap();
        assert_eq!(text, ", map_color 8a5a2b 2");
        let problem = edit(json!({ "map_colors": { "brown": "1" } })).unwrap_err();
        assert!(problem.contains("colors such as"), "{problem}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tiles_can_be_made_to_move() {
        let root = env::temp_dir().join(format!("lindworm-moving-{}", process::id()));
        let folder = Folder::create(&root, "Moving").unwrap();
        crate::pictures::tests::write(&folder, "water.png", 64, 64);
        let mut document = Document::new(Scene::default());
        let mut edit = |mut change: Value| {
            change["op"] = json!("picture");
            change["picture"] = json!("water.png");
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &[], edit, &Calls::default())?;
            Ok::<String, String>(tiles::about_tiles(document.scene().sheet("water.png").unwrap()))
        };
        let slow = json!({ "frames": 4, "step": 4, "speed": 6 });
        let text = edit(json!({ "columns": 4, "rows": 4, "moving": { "0-3": slow } })).unwrap();
        assert_eq!(text, ", moving 0-3 frames 4 step 4 speed 6");
        let problem = edit(json!({ "moving": { "4": slow } })).unwrap_err();
        assert!(problem.contains("would show frame 16, and the last one is 15"), "{problem}");
        let problem = edit(json!({ "rows": 2 })).unwrap_err();
        assert!(problem.contains("there is no frame 15"), "{problem}");
        let text = edit(json!({ "rows": 2, "moving": { "0-3": null, "1": { "frames": 2 } } }));
        assert_eq!(text.unwrap(), ", moving 1 frames 2 step 1 speed 8");
        // It only has to fit once all of it is changed.
        edit(json!({ "rows": 4, "moving": { "1": null, "4-7": { "frames": 3, "step": 4 } } }))
            .unwrap();
        let text = edit(json!({ "rows": 2, "moving": { "0": { "frames": 2 }, "4-7": null } }));
        assert_eq!(text.unwrap(), ", moving 0 frames 2 step 1 speed 8");
        fs::remove_dir_all(&root).unwrap();
    }

    /// Most ranges only are where a slider ends.
    #[test]
    fn values_that_the_engine_cannot_use_are_refused() {
        let root = env::temp_dir().join(format!("lindworm-ranges-{}", process::id()));
        let folder = Folder::create(&root, "Ranges").unwrap();
        let mut known = lindworm_link::describe::<crate::stage::World>();
        let speed = FieldInfo {
            name: "speed".to_owned(),
            doc: String::new(),
            kind: FieldKind::Number,
            range: Some([0.0, 10.0]),
            default: "1".to_owned(),
        };
        let own =
            ComponentInfo { name: "walker".to_owned(), doc: String::new(), fields: vec![speed] };
        known.push(own);
        let mut document = Document::new(Scene::default());
        let mut add = |components: Value| {
            let change = json!({ "op": "add", "name": "Box", "components": components });
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &known, edit, &Calls::default())
        };
        for (field, value, range) in [
            ("weight", json!(-5), "from 0.1 to 20"),
            ("bounce", json!(7), "from 0 to 1"),
            ("drag", json!(-1), "from 0 to 20"),
        ] {
            let problem = add(json!({ "body": { field: value } })).unwrap_err();
            assert_eq!(problem, format!("body.{field}: {value} is not {range}"));
        }
        add(json!({ "body": { "weight": 0.1, "bounce": 1, "gravity": -5 } })).unwrap();
        add(json!({ "camera": { "height": 80 }, "text": { "size": 6 } })).unwrap();
        add(json!({ "walker": { "speed": 30 } })).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn settings_of_the_game_are_changed_by_name() {
        let root = env::temp_dir().join(format!("lindworm-game-edits-{}", process::id()));
        let folder = Folder::create(&root, "Game edits").unwrap();
        let mut document = Document::new(Scene::default());
        let mut edit = |settings: Value| {
            let change = json!({ "op": "settings", "settings": settings });
            let edit = serde_json::from_value(change).unwrap();
            let done = apply(&folder, &mut document, &[], edit, &Calls::default());
            (done, document.all().game.clone())
        };
        let new = json!({ "title": "Two\nmoths", "window": [800, 600], "gravity": -1.5,
            "full_screen": true, "background": "102030" });
        let (done, game) = edit(new);
        assert_eq!(
            done.unwrap(),
            "The game now has title Two\\nmoths, window 800 600, \
            full_screen true, background 102030, gravity -1.5"
        );
        assert_eq!((game.title.as_str(), game.window), ("Two\nmoths", [800, 600]));
        assert!(game.full_screen && game.vsync);

        let (done, same) = edit(json!({ "title": "Owl", "vsync": "often" }));
        assert!(done.unwrap_err().starts_with("vsync: expected `true` or `false`"));
        assert_eq!(same, game, "nothing changes if one of them does not fit");
        let problem = edit(json!({ "speed": 3 })).0.unwrap_err();
        assert!(problem.contains("there is no such setting") && problem.contains("smooth_edges"));
        assert!(edit(json!({ "icon": "owl.png" })).0.unwrap_err().contains("no picture `owl.png`"));
        crate::pictures::tests::write(&folder, "owl.png", 8, 8);
        assert_eq!(edit(json!({ "icon": "owl.png" })).1.icon, "owl.png");
        let (_, game) = edit(json!({ "icon": null, "gravity": null, "window": null }));
        let usual = GameSettings::default();
        assert_eq!(
            (game.icon, game.gravity, game.window),
            (usual.icon, usual.gravity, usual.window)
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn values_are_set_and_objects_are_moved_and_removed() {
        let root = env::temp_dir().join(format!("lindworm-edits-{}", process::id()));
        let folder = Folder::create(&root, "Edits").unwrap();
        let field = |name: &str, kind| FieldInfo {
            name: name.to_owned(),
            doc: String::new(),
            kind,
            range: None,
            default: "1".to_owned(),
        };
        let fields = vec![
            field("size", FieldKind::Number),
            field("form", FieldKind::Choice(vec!["Box".to_owned(), "Round".to_owned()])),
        ];
        let known = [ComponentInfo { name: "shape".to_owned(), doc: String::new(), fields }];
        let mut document = Document::new(Scene::default());
        let mut edit = |change: Value| {
            let edit = serde_json::from_value(change).unwrap();
            let done = apply(&folder, &mut document, &known, edit, &Calls::default());
            let scene = document.scene();
            let written = |name: &str| scene.objects.iter().find(|object| object.name == name);
            let inside = written("Lamp").and_then(|lamp| lamp.parent);
            let size = written("Lamp").and_then(|lamp| lamp.part("shape")?.fields.first().cloned());
            (done, inside, size, scene.objects.len())
        };
        edit(json!({ "op": "add", "name": "Post" })).0.unwrap();
        let add = json!({ "op": "add", "name": "Lamp", "parent": "Post",
            "components": { "shape": { "size": 3 } } });
        let (done, inside, size, _) = edit(add);
        done.unwrap();
        assert!(inside.is_some() && size == Some(("size".to_owned(), "3".to_owned())));

        let set = |fields: Value| json!({ "op": "set", "object": "Lamp", "components": fields });
        // The default is not written down.
        assert_eq!(edit(set(json!({ "shape": { "size": 1 } }))).2, None);
        let problem = edit(set(json!({ "shape": { "form": "Star" } }))).0.unwrap_err();
        assert!(problem.contains("`Star` is not one of Box, Round"), "{problem}");
        let problem =
            edit(json!({ "op": "set", "object": "Post", "parent": "Lamp" })).0.unwrap_err();
        assert!(problem.contains("cannot be inside of itself"), "{problem}");
        let (done, inside, ..) = edit(json!({ "op": "set", "object": "Lamp", "parent": null }));
        assert!(done.is_ok() && inside.is_none());
        let (done, .., left) = edit(json!({ "op": "remove", "object": "Post" }));
        assert!(done.is_ok() && left == 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn points_are_text_or_pairs_and_say_what_is_wrong() {
        let stored = |value: Value| to_text(&value, &FieldKind::Points, &Scene::default());
        let expected = Ok(Some("0 0, 4 0, 4 2.5".to_owned()));
        assert_eq!(stored(json!("0 0,4 0,  4 2.5, 0 0")), expected);
        assert_eq!(stored(json!([[0, 0], [4, 0], [4, 2.5]])), expected);
        assert_eq!(stored(json!(null)), Ok(None));
        for (value, reason) in [
            (json!("0 0, 4 0"), "at least 3 points, and has 2"),
            (json!("0 0, 4 0, 4"), "point 3 is `4`"),
            (json!([[0, 0], [2, 2], [2, 0], [0, 2]]), "from point 1 to 2 crosses or touches"),
            (json!([0, 0, 4, 0]), "every point is a pair"),
            (json!(7), "points are text"),
        ] {
            let problem = stored(value).unwrap_err();
            assert!(problem.contains(reason), "{problem}");
        }
    }

    /// A project with a picture of a triangle, 32 pixels wide and high.
    fn with_triangle(name: &str) -> Folder {
        let root = env::temp_dir().join(format!("lindworm-{name}-{}", process::id()));
        let folder = Folder::create(&root, "Triangle").unwrap();
        let path = folder.path("pictures/rock.png");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), 32, 32);
        encoder.set_color(png::ColorType::GrayscaleAlpha);
        // The right angle is at the lower left.
        let pixels = (0..32 * 32).flat_map(|at| [90, if at % 32 <= at / 32 { 255 } else { 0 }]);
        let pixels: Vec<u8> = pixels.collect();
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        folder
    }

    fn block(name: &str, fields: &[(&str, FieldKind)]) -> ComponentInfo {
        let field = |(name, kind): &(&str, FieldKind)| FieldInfo {
            name: (*name).to_owned(),
            doc: String::new(),
            kind: kind.clone(),
            range: None,
            default: String::new(),
        };
        let fields = fields.iter().map(field).collect();
        ComponentInfo { name: name.to_owned(), doc: String::new(), fields }
    }

    #[test]
    fn a_value_without_a_field_can_only_be_removed() {
        let folder = with_triangle("old-field");
        let known = [block("mob", &[("pace", FieldKind::Number)])];
        let text = "lindworm-scene 1\n\nobject 1 Bat\n  mob\n    speed 2\n";
        let mut document = Document::new(Scene::parse(text).unwrap());
        let mut set = |fields: Value| {
            let change = json!({ "op": "set", "object": "Bat", "components": { "mob": fields } });
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &known, edit, &Calls::default())
        };
        assert!(set(json!({ "speed": 3 })).unwrap_err().contains("no field called `speed`"));
        set(json!({ "speed": null, "pace": 2 })).unwrap();
        assert!(set(json!({ "speed": null })).is_err(), "it is gone");
        assert!(document.all().write().contains("mob\n    pace 2\n"));
        fs::remove_dir_all(folder.root()).unwrap();
    }

    #[test]
    fn colliders_fit_shapes_and_pictures() {
        let folder = with_triangle("trace");
        let look =
            [("form", FieldKind::Text), ("size", FieldKind::Vector), ("points", FieldKind::Points)];
        let known = [
            block("place", &[("position", FieldKind::Vector)]),
            block("shape", &look),
            block("sprite", &[("picture", FieldKind::Picture), ("size", FieldKind::Vector)]),
            block("collider", &look),
        ];
        let mut document = Document::new(Scene::default());
        let mut edit = |change: Value| {
            let edit = serde_json::from_value(change).unwrap();
            apply(&folder, &mut document, &known, edit, &Calls::default())
        };
        let hill = json!({ "place": {}, "shape": { "points": "0 0, 4 0, 2 1" }, "collider": {} });
        let done = edit(json!({ "op": "add", "name": "Hill", "components": hill })).unwrap();
        assert!(done.contains("the form and size of the shape"), "{done}");
        let hollow = json!({ "place": {}, "collider": { "form": "Free" } });
        let done = edit(json!({ "op": "add", "name": "Hollow", "components": hollow })).unwrap();
        assert!(done.contains("it has no `points`"), "{done}");
        let sprite = json!({ "picture": "rock.png", "size": [4, 4] });
        let rock = json!({ "place": { "position": [9, 9] }, "sprite": sprite });
        edit(json!({ "op": "add", "name": "Rock", "components": rock })).unwrap();
        let done = edit(json!({ "op": "trace", "object": "Rock", "corners": 3 })).unwrap();
        assert!(done.contains("has 3 corners now"), "{done}");
        let problem = edit(json!({ "op": "trace", "object": "Hill" })).unwrap_err();
        assert!(problem.contains("no picture"), "{problem}");
        let problem = edit(json!({ "op": "trace", "object": "Rock", "corners": 99 })).unwrap_err();
        assert!(problem.contains("from 3 to 64"), "{problem}");

        let collider = |name: &str| {
            let scene = document.scene();
            let object = scene.objects.iter().find(|object| object.name == name).unwrap();
            let part = object.part("collider").unwrap();
            (part.field("form").unwrap().to_owned(), part.field("points").map(str::to_owned))
        };
        assert_eq!(collider("Hill"), ("Free".to_owned(), Some("0 0, 4 0, 2 1".to_owned())));
        let (form, points) = collider("Rock");
        let points = Points::parse(&points.unwrap()).unwrap();
        let [low, high] = points.bounds().unwrap();
        let sides = [low.x, low.y, high.x, high.y].map(|side| lindworm_link::number(side).round());
        assert_eq!((form.as_str(), sides), ("Free", [-2.0, -2.0, 2.0, 2.0]));
        fs::remove_dir_all(folder.root()).unwrap();
    }

    #[test]
    fn only_vectors_lose_their_commas() {
        let stored = |text: &str, kind| {
            to_text(&Value::from(text), &kind, &Scene::default()).unwrap().unwrap()
        };
        assert_eq!(stored(" 1, 2 ", FieldKind::Vector), "1 2");
        assert_eq!(stored(" go, stop ", FieldKind::Frames), "go, stop");
        assert_eq!(stored(" go, stop ", FieldKind::Text), " go, stop ");
    }
}
