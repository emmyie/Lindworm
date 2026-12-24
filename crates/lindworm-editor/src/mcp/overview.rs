use std::fmt::Write;

use lindworm_document::{Damaged, SceneFile};
use lindworm_link::{ComponentInfo, FieldInfo, FieldKind};
use lindworm_world::{Clip, Scene, SceneObject};
use serde::Deserialize;
use serde_json::Value;

use super::game::Game;
use super::tools::{count, read};
use crate::checks::Checked;
use crate::code::mentions::CodeMentions;
use crate::findings::Goal;
use crate::pictures::PictureFiles;
use crate::project::{Folder, SCENE_FILE};
use crate::runs::{Runs, ago};
use crate::stage::decimal;

/// A bigger scene is only listed in part.
const MOST_OBJECTS: usize = 150;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[serde(default)]
    components: Vec<String>,
    #[serde(default)]
    objects: Vec<String>,
}

pub fn project(folder: &Folder, arguments: Value) -> Result<String, String> {
    let Arguments { components, objects } = read(arguments)?;
    let (file, document) = SceneFile::open(&folder.scene(), &folder.animations())?;
    let scene = document.scene().clone();
    let game = Game::build(folder);
    if components.is_empty() && objects.is_empty() {
        return Ok(overview(folder, &scene, file.damaged(), &game));
    }
    let mut text = String::new();
    if !components.is_empty() {
        let game = game.as_ref().map_err(Clone::clone)?;
        for name in &components {
            text.push_str(&describe(find_component(&game.components, name)?));
            text.push('\n');
        }
    }
    for wanted in &objects {
        let found = find_in_scene(&scene, wanted);
        if found.is_empty() {
            return Err(no_such_object(&scene, wanted));
        }
        for object in found {
            text.push_str(&show(object, &scene));
            text.push('\n');
        }
    }
    Ok(text.trim_end().to_owned())
}

/// The scene together with the frames and animations of all pictures.
pub fn read_scene(folder: &Folder) -> Result<Scene, String> {
    let (_, document) = SceneFile::open(&folder.scene(), &folder.animations())?;
    Ok(document.scene().clone())
}

/// The objects of a scene that have this id, or else this name.
pub fn find_in_scene<'a>(scene: &'a Scene, wanted: &str) -> Vec<&'a SceneObject> {
    let wanted = wanted.trim();
    let by_id = u32::from_str_radix(wanted, 16).ok().filter(|_| wanted.len() == 8);
    if let Some(object) = by_id.and_then(|id| scene.get(id)) {
        return vec![object];
    }
    scene.objects.iter().filter(|object| object.name.eq_ignore_ascii_case(wanted)).collect()
}

pub fn no_such_object(scene: &Scene, wanted: &str) -> String {
    let names: Vec<&str> = scene.objects.iter().map(|object| object.name.as_str()).collect();
    format!("The scene has no object called `{wanted}`. It has: {}.", names.join(", "))
}

pub fn find_component<'a>(
    components: &'a [ComponentInfo],
    name: &str,
) -> Result<&'a ComponentInfo, String> {
    components.iter().find(|component| component.name == name).ok_or_else(|| {
        let names: Vec<&str> = components.iter().map(|known| known.name.as_str()).collect();
        format!("The game has no component called `{name}`. It has: {}.", names.join(", "))
    })
}

fn overview(
    folder: &Folder,
    scene: &Scene,
    damaged: &Damaged,
    game: &Result<Game, String>,
) -> String {
    let mut text = format!("{} in {}\n", folder.name(), folder.root().display());
    match game {
        Ok(game) => {
            text.push_str("The code builds.\n");
            for warning in &game.warnings {
                line(&mut text, 0, &format!("Warning: {warning}"));
            }
            list_components(&mut text, folder, &game.components);
            if !game.bots.is_empty() {
                let _ = writeln!(text, "\nBots for `play`: {}", game.bots.join(", "));
            }
        }
        Err(problem) => line(&mut text, 0, problem),
    }
    let _ = writeln!(text, "\nObjects in {SCENE_FILE}, with their components:");
    let mut left = MOST_OBJECTS;
    add_objects(&mut text, scene, None, 1, &mut left);
    if left == 0 && scene.objects.len() > MOST_OBJECTS {
        let _ = writeln!(text, "  ... and more, {} in total", scene.objects.len());
    }
    let _ = writeln!(text, "\nCode in src: {}", folder.code_files().join(", "));
    text.push('\n');
    let components = game.as_ref().map(|game| game.components.clone()).unwrap_or_default();
    list_pictures(&mut text, folder, scene, damaged, &components);
    list_runs(&mut text, &Runs::of(folder));
    text.trim_end().to_owned()
}

/// All pictures, and what is wrong with their names in the scene and in the code.
fn list_pictures(
    text: &mut String,
    folder: &Folder,
    scene: &Scene,
    damaged: &Damaged,
    known: &[ComponentInfo],
) {
    let mut pictures = PictureFiles::default();
    pictures.refresh(folder, &folder.files());
    if pictures.names().next().is_some() {
        text.push_str("Pictures in the folder pictures, with their animations:\n");
    }
    for name in pictures.names() {
        line(text, 1, &about_picture(&pictures, scene, name));
    }
    let mut code = CodeMentions::default();
    let read = |file: String| Some((file.clone(), folder.read(&format!("src/{file}")).ok()?));
    code.refresh(folder.code_files().into_iter().filter_map(read));
    let checked = Checked { pictures: &pictures, scene, components: known, code: &code, damaged };
    for finding in checked.findings() {
        let place = match &finding.goal {
            Goal::Code(file, number, _) => format!("src/{file}:{number}: "),
            _ => String::new(),
        };
        let details = finding.details.join(" ");
        line(text, 1, &format!("Problem: {place}{}. {details}", finding.text));
    }
    text.push('\n');
}

/// Such as `moth.png: 80 x 16 pixels, 5 frames, hop 0-3 (10 per second)`.
fn about_picture(pictures: &PictureFiles, scene: &Scene, name: &str) -> String {
    let Some([width, height]) = pictures.loaded.size(name) else {
        return format!("{name}: cannot be shown");
    };
    let mut about = format!("{name}: {width} x {height} pixels");
    let Some(sheet) = scene.sheet(name) else { return about };
    if sheet.count() > 1 {
        let _ = write!(about, ", {} frames", sheet.count());
    }
    if sheet.rows > 1 {
        let _ = write!(about, " in {} rows", sheet.rows);
    }
    if sheet.smooth {
        about.push_str(", smooth");
    }
    for clip in &sheet.clips {
        let speed = clip.speed.to_string();
        let speed = decimal(speed.parse().unwrap_or_default(), 2);
        let once = if clip.repeat { "" } else { ", once" };
        let Clip { name, first, last, .. } = clip;
        let _ = write!(about, ", {name} {first}-{last} ({speed} per second{once})");
    }
    about
}

fn list_components(text: &mut String, folder: &Folder, components: &[ComponentInfo]) {
    let own = folder.own_code();
    let file_of = |name: &str| {
        let code = own.iter().find(|code| code.components.iter().any(|own| own == name));
        code.map(|code| code.file.as_str())
    };
    for (title, is_own) in [("Components from src", true), ("Components of the engine", false)] {
        let _ = writeln!(text, "\n{title}:");
        for component in components {
            let file = file_of(&component.name);
            if file.is_some() != is_own {
                continue;
            }
            let _ = write!(text, "  {}", component.name);
            if let Some(file) = file {
                let _ = write!(text, " ({file})");
            }
            let _ = write!(text, ": {}", first_sentence(&component.doc));
            let fields: Vec<&str> =
                shown_fields(component).map(|field| field.name.as_str()).collect();
            if !fields.is_empty() {
                let _ = write!(text, " Fields: {}.", fields.join(", "));
            }
            text.push('\n');
        }
    }
}

/// Without those that only the rules use.
fn shown_fields(component: &ComponentInfo) -> impl Iterator<Item = &FieldInfo> {
    component.fields.iter().filter(|field| field.kind != FieldKind::Hidden)
}

fn first_sentence(doc: &str) -> String {
    let doc = doc.split_whitespace().collect::<Vec<_>>().join(" ");
    match doc.split_once(". ") {
        Some((first, _)) => format!("{first}."),
        None => doc,
    }
}

fn add_objects(
    text: &mut String,
    scene: &Scene,
    parent: Option<u32>,
    depth: usize,
    left: &mut usize,
) {
    // A parent that does not exist counts as none.
    let parent_of = |object: &SceneObject| object.parent.filter(|id| scene.get(*id).is_some());
    for object in scene.objects.iter().filter(|object| parent_of(object) == parent) {
        if *left == 0 {
            return;
        }
        *left -= 1;
        let parts: Vec<&str> = object.parts.iter().map(|part| part.component.as_str()).collect();
        let about = format!("{} ({:08x}): {}", object.name, object.id, parts.join(", "));
        line(text, depth, about.trim_end_matches(": "));
        add_objects(text, scene, Some(object.id), depth + 1, left);
    }
}

fn line(text: &mut String, depth: usize, content: &str) {
    let _ = writeln!(text, "{}{content}", "  ".repeat(depth));
}

fn list_runs(text: &mut String, runs: &Runs) {
    let list = runs.summaries(&[]);
    if list.is_empty() {
        text.push_str("No saved runs yet.\n");
        return;
    }
    text.push_str("Saved runs, the newest first (you: the user, ai: you):\n");
    for run in list {
        let ticks = count(run.ticks as usize, "tick");
        let _ = write!(text, "  {}: {}, {ticks}", run.listed.name, ago(run.listed.saved));
        if let Some((tick, message)) = &run.crash {
            let _ = write!(text, ", crashed in tick {tick}: {}", first_line(message));
        }
        if !run.note.is_empty() {
            let _ = write!(text, ", {}", run.note);
        }
        text.push('\n');
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// A component with everything about its fields.
fn describe(component: &ComponentInfo) -> String {
    let mut text = format!("{}: {}\n", component.name, component.doc.trim());
    for field in shown_fields(component) {
        let kind = match &field.kind {
            FieldKind::Number => "number".to_owned(),
            FieldKind::Whole => "whole number".to_owned(),
            FieldKind::Switch => "true or false".to_owned(),
            FieldKind::Vector => "[x, y]".to_owned(),
            FieldKind::Angle => "degrees".to_owned(),
            FieldKind::Color => "color such as ffdf9a, or with opacity ffdf9a80".to_owned(),
            FieldKind::Text => "text".to_owned(),
            FieldKind::Picture => "PNG file in the folder pictures, such as player.png".to_owned(),
            FieldKind::Frames => "an animation of the picture, such as walk".to_owned(),
            FieldKind::Object => "name or id of an object".to_owned(),
            FieldKind::Choice(names) => names.join(" or "),
            FieldKind::Hidden => String::new(),
        };
        let _ = write!(text, "  {} ({kind}", field.name);
        if let Some([low, high]) = field.range {
            // The ends are stored in steps of 1/65536.
            let short = |end: f32| (end * 1000.0).round() / 1000.0;
            let _ = write!(text, ", {} to {}", short(low), short(high));
        }
        let default = if field.default.is_empty() { "nothing" } else { &field.default };
        let doc = field.doc.split_whitespace().collect::<Vec<_>>().join(" ");
        let _ = writeln!(text, ", default {default}): {doc}");
    }
    text
}

/// An object of the scene with every value that is not the default.
fn show(object: &SceneObject, scene: &Scene) -> String {
    let mut text = format!("{} ({:08x})", object.name, object.id);
    if let Some(parent) = object.parent.and_then(|id| scene.get(id)) {
        let _ = write!(text, " inside {} ({:08x})", parent.name, parent.id);
    }
    text.push_str(", without fields that have their default value\n");
    for part in &object.parts {
        line(&mut text, 1, &part.component);
        for (field, value) in &part.fields {
            line(&mut text, 2, &format!("{field}: {value}"));
        }
    }
    text
}
