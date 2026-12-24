use std::collections::BTreeMap;

use lindworm_document::{Change, Document, SceneFile};
use lindworm_link::{ComponentInfo, FieldKind, IssueInfo};
use lindworm_world::{Clip, Fx, Part, Scene, SceneObject, Sheet, is_clip_name};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::game::Game;
use super::overview::{find_component, find_in_scene, no_such_object};
use super::tools::read;
use crate::pictures::picture_name;
use crate::project::Folder;

type Values = BTreeMap<String, BTreeMap<String, Value>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    changes: Vec<Edit>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Edit {
    Add {
        name: String,
        parent: Option<String>,
        #[serde(default)]
        components: Values,
    },
    Set {
        object: String,
        name: Option<String>,
        /// Nothing if it stays where it is, and `Some(None)` to move it out.
        #[serde(default, deserialize_with = "given")]
        parent: Option<Option<String>>,
        #[serde(default)]
        components: Values,
    },
    Remove {
        object: String,
        /// The object itself if this is empty.
        #[serde(default)]
        components: Vec<String>,
    },
    Picture {
        picture: String,
        columns: Option<i32>,
        rows: Option<i32>,
        smooth: Option<bool>,
        /// Nothing removes one.
        #[serde(default)]
        animations: BTreeMap<String, Option<ClipEdit>>,
    },
}

/// What changes about an animation of a picture.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipEdit {
    /// The first and the last one.
    frames: Option<[i32; 2]>,
    speed: Option<f32>,
    repeat: Option<bool>,
}

/// Tells `null` from a field that is missing.
fn given<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(from).map(Some)
}

pub fn edit_scene(folder: &Folder, arguments: Value) -> Result<String, String> {
    let Arguments { changes } = read(arguments)?;
    let mut game = Game::build(folder)?;
    let (mut file, mut document) = SceneFile::open(&folder.scene(), &folder.animations())?;
    let known = issues(&mut game, document.scene())?;
    let mut done = Vec::new();
    for (edit, number) in changes.into_iter().zip(1..) {
        let result = apply(folder, &mut document, &game.components, edit);
        done.push(result.map_err(|problem| {
            format!("Change {number} does not fit: {problem}\nNothing was saved.")
        })?);
    }
    // The game itself knows best which values it can read.
    let new = issues(&mut game, document.scene())?;
    let new: Vec<String> = new
        .iter()
        .filter(|issue| !known.contains(issue))
        .map(|issue| describe(issue, document.scene()))
        .collect();
    if !new.is_empty() {
        return Err(format!("The game cannot use this:\n{}\nNothing was saved.", new.join("\n")));
    }
    if document.revision() == 0 {
        return Ok("The scene already was like this.".to_owned());
    }
    file.save(&document).map_err(|error| format!("Cannot save the scene: {error}"))?;
    Ok(format!("Saved the scene.\n{}", done.join("\n")))
}

fn issues(game: &mut Game, scene: &Scene) -> Result<Vec<IssueInfo>, String> {
    Ok(game.run(0, &scene.write(), Vec::new())?.issues)
}

fn describe(issue: &IssueInfo, scene: &Scene) -> String {
    let name = scene.get(issue.object).map_or("", |object| &object.name);
    let place = [name, &issue.component, &issue.field];
    let place: Vec<&str> = place.into_iter().filter(|part| !part.is_empty()).collect();
    format!("{}: {}", place.join("."), issue.problem)
}

/// Returns what was done.
fn apply(
    folder: &Folder,
    document: &mut Document,
    known: &[ComponentInfo],
    edit: Edit,
) -> Result<String, String> {
    match edit {
        Edit::Picture { picture, columns, rows, smooth, animations } => {
            // Another way to write the same name would lead to a second file for it.
            if !folder.files().iter().any(|file| picture_name(file) == Some(&picture)) {
                return Err(format!("there is no picture `{picture}` in the folder pictures"));
            }
            let old = document.scene().sheet(&picture).cloned();
            let mut sheet = old.unwrap_or_else(|| Sheet::new(&picture));
            sheet.columns = columns.unwrap_or(sheet.columns);
            sheet.rows = rows.unwrap_or(sheet.rows);
            sheet.smooth = smooth.unwrap_or(sheet.smooth);
            if [sheet.columns, sheet.rows].iter().any(|side| !(1..=Sheet::MOST).contains(side)) {
                return Err(format!("columns and rows go from 1 to {}", Sheet::MOST));
            }
            for (name, edit) in animations {
                change_clip(&mut sheet, &name, edit)?;
            }
            document.apply("Picture", [Change::SetSheet { picture, sheet: Some(sheet.clone()) }]);
            let names: Vec<&str> = sheet.clips.iter().map(|clip| clip.name.as_str()).collect();
            let has = if names.is_empty() { "no animations".to_owned() } else { names.join(", ") };
            Ok(format!("Changed {}: {} frames, {has}", sheet.picture, sheet.count()))
        }
        Edit::Add { name, parent, components } => {
            let parent = parent.map(|parent| find(document.scene(), &parent)).transpose()?;
            let id = document.new_id();
            let place = document.scene().objects.len();
            let object = SceneObject { id, name: name.clone(), parent, parts: Vec::new() };
            document.apply("Add", [Change::Insert(vec![(place, object)])]);
            set(document, known, id, components)?;
            Ok(format!("Added {name} ({id:08x}){}", with_parts(document.scene(), id)))
        }
        Edit::Set { object, name, parent, components } => {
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
            set(document, known, id, components)?;
            let name = document.scene().get(id).map_or(&object, |object| &object.name);
            Ok(format!("Changed {name} ({id:08x}){}", with_parts(document.scene(), id)))
        }
        Edit::Remove { object, components } if components.is_empty() => {
            let id = find(document.scene(), &object)?;
            let all = document.with_contents(&[id]);
            let inside = match all.len() - 1 {
                0 => String::new(),
                inside => format!(" and {inside} inside of it"),
            };
            document.apply("Remove", [Change::Remove(all)]);
            Ok(format!("Removed {object} ({id:08x}){inside}"))
        }
        Edit::Remove { object, components } => {
            let id = find(document.scene(), &object)?;
            for component in &components {
                let component = component.clone();
                if !document.apply("Remove", [Change::RemovePart { object: id, component }]) {
                    let has = with_parts(document.scene(), id);
                    return Err(format!("{object} is{has}"));
                }
            }
            Ok(format!("Removed {} from {object} ({id:08x})", components.join(", ")))
        }
    }
}

fn change_clip(sheet: &mut Sheet, name: &str, edit: Option<ClipEdit>) -> Result<(), String> {
    let Some(edit) = edit else {
        sheet.clips.retain(|clip| clip.name != name);
        return Ok(());
    };
    if !is_clip_name(name) {
        return Err(format!("`{name}` is no name for an animation. It cannot start with a digit"));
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

fn with_parts(scene: &Scene, id: u32) -> String {
    let parts = scene.get(id).map(|object| object.parts.as_slice()).unwrap_or_default();
    if parts.is_empty() {
        return " without components".to_owned();
    }
    let names: Vec<&str> = parts.iter().map(|part| part.component.as_str()).collect();
    format!(" with {}", names.join(", "))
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

fn set(
    document: &mut Document,
    known: &[ComponentInfo],
    object: u32,
    components: Values,
) -> Result<(), String> {
    let mut components: Vec<(String, BTreeMap<String, Value>)> = components.into_iter().collect();
    // The order in which the editor lists them.
    components.sort_by_key(|(name, _)| known.iter().position(|info| info.name == *name));
    for (component, fields) in components {
        let info = find_component(known, &component)?;
        let parts = document.scene().get(object).map_or(0, |object| object.parts.len());
        let is_new =
            document.scene().get(object).is_some_and(|object| object.part(&component).is_none());
        if is_new {
            let part = Part { component: component.clone(), fields: Vec::new() };
            document.apply("Add", [Change::AddPart { object, place: parts, part }]);
        }
        for (field, value) in fields {
            let found = info.fields.iter().find(|known| known.name == field);
            let Some(found) = found.filter(|known| known.kind != FieldKind::Hidden) else {
                let shown = info.fields.iter().filter(|known| known.kind != FieldKind::Hidden);
                let names = shown.map(|known| known.name.as_str());
                return Err(no_such_field(&component, &field, names));
            };
            let value = to_text(&value, &found.kind, document.scene())
                .map_err(|problem| format!("{component}.{field}: {problem}"))?;
            let value = value.filter(|value| *value != found.default);
            let component = component.clone();
            document.apply("Set", [Change::SetField { object, component, field, value }]);
        }
    }
    Ok(())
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

/// The way a scene stores a value. Nothing stands for the default.
fn to_text(value: &Value, kind: &FieldKind, scene: &Scene) -> Result<Option<String>, String> {
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(text) if *kind == FieldKind::Object && !text.is_empty() => {
            format!("{:08x}", find(scene, text)?)
        }
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(switch) => switch.to_string(),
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
    // Only texts may contain spaces that matter.
    let text = if *kind == FieldKind::Text { text } else { text.trim().replace(", ", " ") };
    Ok(Some(text))
}
