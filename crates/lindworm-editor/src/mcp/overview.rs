use std::fmt::Write;

use lindworm_document::{Damaged, sheet_file};
use lindworm_link::{ComponentInfo, FieldInfo, FieldKind, IssueInfo, number};
use lindworm_world::{ActionKind, Actions, Clip, MAIN, RandomPlayer, Scene, SceneObject, Sheet};
use serde::Deserialize;
use serde_json::Value;

use super::edits::describe_issue;
use super::game::Game;
use super::languages;
use super::tiles;
use super::tools::{count, read};
use crate::checks::{Checked, is_checked_here, kind_of, names_of_layers};
use crate::findings::Goal;
use crate::fonts::FontFiles;
use crate::game_settings::use_defaults_of;
use crate::languages::texts;
use crate::names::time_since;
use crate::pictures::PictureFiles;
use crate::project::{ACTIONS, Folder, GAME_SETTINGS, RUNS};
use crate::runs::Runs;
use crate::sounds::SoundFiles;
use crate::stage::decimal;
use crate::upgrade;
use crate::view::length;

/// Of all scenes together. The others are only counted.
const MOST_OBJECTS: usize = 150;
/// Of one table.
const MOST_ROWS: usize = 40;
/// Of a single scene that was asked for.
const MOST_OF_ONE: usize = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[serde(default)]
    components: Vec<String>,
    /// A scene can be named too.
    #[serde(default)]
    objects: Vec<String>,
    #[serde(default)]
    tables: Vec<String>,
    /// The codes of those to list with all texts.
    #[serde(default)]
    languages: Vec<String>,
}

pub fn project(folder: &Folder, arguments: Value) -> Result<String, String> {
    let Arguments { components, objects, tables, languages } = read(arguments)?;
    let (file, document) = folder.open_files()?;
    let scene = document.all().clone();
    let mut game = Game::build(folder);
    if let Ok(game) = &mut game {
        use_defaults_of(&scene.game, &mut game.components);
    }
    if [&components, &objects, &tables, &languages].iter().all(|asked| asked.is_empty()) {
        let issues =
            game.as_mut().ok().map(|game| game.run(0, &scene.write(), Vec::new(), &mut |_| true));
        let issues = issues.transpose()?.map(|run| run.issues).unwrap_or_default();
        return Ok(overview(folder, &scene, file.damaged(), &game, &issues));
    }
    let mut text = String::new();
    if !components.is_empty() {
        let game = game.as_ref().map_err(Clone::clone)?;
        for name in &components {
            text.push_str(&describe(find_component(&game.components, name)?));
            text.push('\n');
        }
    }
    for name in &tables {
        let game = game.as_ref().map_err(Clone::clone)?;
        text.push_str(&describe(find_table(&game.tables, name)?));
        text.push_str(&rows_of(&scene, name));
        text.push('\n');
    }
    for code in &languages {
        let game = game.as_ref().map_err(Clone::clone)?;
        let known = [&game.components[..], &game.tables];
        text.push_str(&languages::describe(folder, &scene, known, code)?);
        text.push('\n');
    }
    for wanted in &objects {
        let mut found = Vec::new();
        for (name, other) in scenes(&scene).filter(|(name, _)| name == wanted) {
            let mut listed = String::new();
            list_scene(&mut listed, &scene, name, other, &mut { MOST_OF_ONE });
            found.push(listed);
        }
        for (name, other) in scenes(&scene) {
            let objects = find_in_scene(other, wanted);
            found
                .extend(objects.into_iter().map(|object| show(object, name, other, &scene.sheets)));
        }
        if found.is_empty() {
            let problem = no_such_object(&scene, wanted);
            return Err(format!("{problem} {}", no_such_scene(&scene, wanted)));
        }
        for object in found {
            text.push_str(&object);
            text.push('\n');
        }
    }
    Ok(text.trim_end().to_owned())
}

/// The scene together with the frames and animations of all pictures, and a warning
/// for each picture whose file of those is damaged.
pub fn read_scene(folder: &Folder) -> Result<(Scene, String), String> {
    let (file, document) = folder.open_files()?;
    let mut warnings = String::new();
    for (picture, problem) in &file.damaged().sheets {
        let _ = writeln!(
            warnings,
            "Warning: {picture} counts as a single frame, because animations/{} is damaged \
({problem}).",
            sheet_file(picture)
        );
    }
    if let Some(problem) = &file.damaged().actions {
        let _ = writeln!(
            warnings,
            "Warning: the game has no actions, because {ACTIONS} is damaged ({problem})."
        );
    }
    if let Some(problem) = &file.damaged().game {
        let _ = writeln!(
            warnings,
            "Warning: the game has the usual settings, because {GAME_SETTINGS} is damaged \
({problem})."
        );
    }
    Ok((document.all().clone(), warnings))
}

fn list_settings(text: &mut String, scene: &Scene) {
    text.push_str("\nSettings of the game:");
    for (name, value) in scene.game.values() {
        let value = if value.is_empty() { "none" } else { &value };
        let _ = write!(text, " {name} {value},");
    }
    text.pop();
    text.push('\n');
}

/// Every scene with its name, from the main scene on.
fn scenes(all: &Scene) -> impl Iterator<Item = (&str, &Scene)> {
    let others = all.others.iter().map(|(name, scene)| (name.as_str(), scene));
    std::iter::once((MAIN, all)).chain(others)
}

pub fn no_such_scene(all: &Scene, wanted: &str) -> String {
    let names: Vec<&str> = scenes(all).map(|(name, _)| name).collect();
    format!("There is no scene called `{wanted}`. There are: {}.", names.join(", "))
}

/// All scenes, to start a game with this one as its level. The main scene is no
/// level.
pub fn with_level(all: Scene, level: Option<String>) -> Result<Scene, String> {
    let level = level.filter(|level| level != MAIN);
    if let Some(level) = level.as_ref().filter(|level| all.other(level).is_none()) {
        return Err(no_such_scene(&all, level));
    }
    Ok(Scene { level, ..all })
}

/// The components that an object has, with those of the scene that it is a copy
/// of.
pub fn components_of<'a>(all: &'a Scene, object: &'a SceneObject) -> Vec<&'a str> {
    // A damaged file could have a scene inside of itself.
    let source = |object: &&'a SceneObject| all.other(object.from.as_deref()?)?.top();
    let chain = std::iter::successors(Some(object), source).take(all.others.len() + 1);
    let chain: Vec<&SceneObject> = chain.collect();
    let mut names: Vec<&str> = Vec::new();
    for part in chain.iter().rev().flat_map(|object| &object.parts) {
        if !names.contains(&part.component.as_str()) {
            names.push(&part.component);
        }
    }
    names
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
    issues: &[IssueInfo],
) -> String {
    let mut text = format!("{} in {}\n", folder.name(), folder.root().display());
    if let Some(note) = upgrade::note(folder) {
        line(&mut text, 0, &note);
    }
    match game {
        Ok(game) => {
            text.push_str("The code builds.\n");
            for warning in &game.warnings {
                line(&mut text, 0, &format!("Warning: {warning}"));
            }
            list_components(&mut text, folder, &game.components);
            let bots = game.bots.iter().map(|bot| format!("{bot}, ")).collect::<String>();
            let random = RandomPlayer::NAME;
            let _ = writeln!(text, "\nBots for `play`: {bots}{random} (presses anything)");
            if !game.checks.is_empty() {
                let _ = writeln!(text, "\nChecked after every tick: {}", game.checks.join(", "));
            }
        }
        Err(problem) => line(&mut text, 0, problem),
    }
    if let Ok(game) = game {
        list_tables(&mut text, scene, &game.tables);
        let said = texts(scene, &game.components, &game.tables, &languages::code_of(folder));
        languages::list(&mut text, scene, &said);
    }
    list_settings(&mut text, scene);
    list_scenes(&mut text, scene);
    list_actions(&mut text, &scene.actions);
    list_layers(&mut text, scene, game.as_ref().map_or(&[], |game| &game.components));
    let _ = writeln!(text, "\nCode in src: {}", folder.code_files().join(", "));
    text.push('\n');
    let known = game.as_ref().map_or((&[][..], &[][..]), |game| (&game.components, &game.tables));
    let mut pictures = PictureFiles::default();
    let mut sounds = SoundFiles::default();
    let on_disk = folder.look();
    pictures.refresh(folder, &on_disk);
    sounds.refresh(folder, &on_disk);
    let mut fonts = FontFiles::default();
    fonts.refresh(folder, &on_disk);
    list_pictures(&mut text, &pictures, scene);
    list_sounds(&mut text, &sounds);
    list_fonts(&mut text, &fonts);
    let files = (&pictures, &sounds, &fonts);
    list_problems(&mut text, folder, files, scene, damaged, known, issues);
    list_runs(&mut text, &Runs::of(folder));
    text.trim_end().to_owned()
}

/// The tables of data with the names of their rows, as far as they fit.
fn list_tables(text: &mut String, scene: &Scene, tables: &[ComponentInfo]) {
    if tables.is_empty() {
        return;
    }
    text.push_str("\nTables of data, which rules read as `world.NAME`. Name one in `tables` to see all values:\n");
    for info in tables {
        let rows = scene.table(&info.name).map_or(&[][..], |table| &table.rows);
        let names: Vec<&str> = rows.iter().take(MOST_ROWS).map(|row| row.name.as_str()).collect();
        let more = rows.len() - names.len();
        let more = if more == 0 { String::new() } else { format!(" and {more} more") };
        let names = if names.is_empty() { "no rows yet".to_owned() } else { names.join(", ") };
        line(text, 1, &format!("{}: {names}{more}", info.name));
    }
}

/// Every row with what it says itself.
fn rows_of(scene: &Scene, table: &str) -> String {
    let rows = scene.table(table).map_or(&[][..], |table| &table.rows);
    let mut text = String::from("Rows, with the values that are not the default:\n");
    for row in rows {
        let base = row.base.as_ref().map(|base| format!(" builds on {base}")).unwrap_or_default();
        let values = row.fields.iter().map(|(field, value)| format!("{field} {value}"));
        line(
            &mut text,
            1,
            &format!("{}{base}: {}", row.name, values.collect::<Vec<_>>().join("; ")),
        );
    }
    text
}

pub fn find_table<'a>(
    tables: &'a [ComponentInfo],
    name: &str,
) -> Result<&'a ComponentInfo, String> {
    tables.iter().find(|table| table.name == name).ok_or_else(|| {
        let names: Vec<&str> = tables.iter().map(|known| known.name.as_str()).collect();
        let names = if names.is_empty() { "none".to_owned() } else { names.join(", ") };
        format!("The game has no table called `{name}`. It has: {names}.")
    })
}

/// Such as `move (direction): W A S D, Left stick`.
fn list_actions(text: &mut String, actions: &Actions) {
    if actions.0.is_empty() {
        return;
    }
    text.push_str("\nActions of the player, which rules ask world.keys for:\n");
    for action in &actions.0 {
        let (name, kind) = (&action.name, action.kind);
        let kind = if kind == ActionKind::Button { "button" } else { "direction" };
        let keys: Vec<String> = action.keys().collect();
        let keys = if keys.is_empty() { "no keys".to_owned() } else { keys.join(", ") };
        line(text, 1, &format!("{name} ({kind}): {keys}"));
    }
}

/// The layers that colliders and maps are in, or look for.
fn list_layers(text: &mut String, all: &Scene, known: &[ComponentInfo]) {
    let names: Vec<String> = names_of_layers(all, known).into_iter().collect();
    if !names.is_empty() {
        let _ = writeln!(text, "\nLayers of colliders and maps: {}", names.join(", "));
    }
}

/// The objects of all scenes, as far as they fit.
fn list_scenes(text: &mut String, all: &Scene) {
    text.push_str(
        "\nScenes in the folder scenes, with their objects and components. Every game starts \
with main, which stays while rules change the level in it with `world.open_level(\"name\")`. \
`portal scene` marks a copy of the scene portal, which `edit_scene` places with `from`.\n",
    );
    let mut left = MOST_OBJECTS;
    let mut is_cut = false;
    for (name, scene) in scenes(all) {
        is_cut |= list_scene(text, all, name, scene, &mut left);
    }
    if is_cut {
        text.push_str("To see all of a scene, name it in `objects`.\n");
    }
}

/// Takes the number of its objects from `left`. Returns whether there were too many.
fn list_scene(text: &mut String, all: &Scene, name: &str, scene: &Scene, left: &mut usize) -> bool {
    if let [object] = scene.objects.as_slice() {
        let _ = writeln!(text, "{name}: {}", about_object(all, object));
        return false;
    }
    let count = scene.objects.len();
    let is_cut = count > *left;
    let cut = if is_cut { format!(" ({count} objects, not all listed)") } else { String::new() };
    let in_regions = match scene.regions {
        0 => String::new(),
        side => format!(" (loaded in regions of {side})"),
    };
    let _ = writeln!(text, "{name}{in_regions}{cut}:");
    add_objects(text, all, scene, None, 1, left);
    is_cut
}

/// Such as `Way out (00000003): portal scene, place, sprite`.
fn about_object(all: &Scene, object: &SceneObject) -> String {
    let mut parts = components_of(all, object).join(", ");
    if let Some(from) = &object.from {
        parts = format!("{from} scene, {parts}");
    }
    let about = format!("{} ({:08x}): {parts}", object.name, object.id);
    about.trim_end_matches([':', ',', ' ']).to_owned()
}

fn list_pictures(text: &mut String, pictures: &PictureFiles, scene: &Scene) {
    if pictures.names().next().is_some() {
        text.push_str("Pictures in the folder pictures, with their animations:\n");
    }
    for name in pictures.names() {
        line(text, 1, &about_picture(pictures, scene, name));
    }
}

fn list_sounds(text: &mut String, sounds: &SoundFiles) {
    if sounds.names().next().is_some() {
        text.push_str("Sounds in the folder sounds:\n");
    }
    for name in sounds.names() {
        let about = match sounds.player.get(name) {
            Some(sound) => length(sound.seconds()),
            None => "cannot be played".to_owned(),
        };
        line(text, 1, &format!("{name}: {about}"));
    }
}

fn list_fonts(text: &mut String, fonts: &FontFiles) {
    if fonts.names().next().is_some() {
        text.push_str("Fonts in the folder fonts:\n");
    }
    for name in fonts.names() {
        let about = match (fonts.problem(name), fonts.loaded.squares(name)) {
            (Some(problem), _) => format!("cannot be used, because {problem}"),
            (None, Some(squares)) => {
                format!("made of squares, a capital letter is {squares} of them high")
            }
            (None, None) => "smooth".to_owned(),
        };
        line(text, 1, &format!("{name}: {about}"));
    }
}

/// What is wrong in any scene, and with the names in the code.
fn list_problems(
    text: &mut String,
    folder: &Folder,
    (pictures, sounds, fonts): (&PictureFiles, &SoundFiles, &FontFiles),
    all: &Scene,
    damaged: &Damaged,
    (known, tables): (&[ComponentInfo], &[ComponentInfo]),
    issues: &[IssueInfo],
) {
    let code = languages::code_of(folder);
    let checked = Checked {
        pictures,
        sounds,
        fonts,
        scene: all,
        sheets: &all.sheets,
        components: known,
        tables,
        code: &code,
        damaged,
    };
    let beyond = checked.beyond_the_screen();
    for finding in checked.findings().into_iter().chain(beyond) {
        let place = match &finding.goal {
            Goal::Code(file, number, _) => format!("src/{file}:{number}: "),
            _ => String::new(),
        };
        let details = finding.details.join(" ");
        line(text, 1, &format!("Problem: {place}{}. {details}", finding.text));
    }
    for issue in issues.iter().filter(|issue| !is_checked(issue, known, tables)) {
        line(text, 1, &format!("Problem: {}", describe_issue(issue, all)));
    }
    text.push('\n');
}

/// Whether [`Checked`] finds what the game reports: animations, copies of scenes that
/// cannot be placed, and fields that lead to a scene.
fn is_checked(issue: &IssueInfo, known: &[ComponentInfo], tables: &[ComponentInfo]) -> bool {
    if let Some([table, _]) = &issue.row {
        let kind = kind_of(tables, table, &issue.field);
        // Without a kind, the code has no such field any more.
        return !issue.field.is_empty() && kind.is_none_or(is_checked_here);
    }
    if issue.component.is_empty() || (&*issue.component, &*issue.field) == ("animation", "frames") {
        return true;
    }
    kind_of(known, &issue.component, &issue.field).is_some_and(is_checked_here)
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
    match sheet.smooth {
        Some(true) => about.push_str(", smooth"),
        Some(false) => about.push_str(", not smooth"),
        None => {}
    }
    if sheet.sharp_when_small {
        about.push_str(", sharp when small");
    }
    if sheet.edge > 0 {
        let size = decimal(number(sheet.edge_size), 2);
        let _ = write!(about, ", edge of {} pixels, {size} wide in the world", sheet.edge);
    }
    for clip in &sheet.clips {
        let speed = decimal(number(clip.speed), 2);
        let once = if clip.repeat { "" } else { ", once" };
        let Clip { name, first, last, .. } = clip;
        let _ = write!(about, ", {name} {first}-{last} ({speed} per second{once})");
    }
    about + &tiles::about_tiles(sheet)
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
pub fn shown_fields(component: &ComponentInfo) -> impl Iterator<Item = &FieldInfo> {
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
    all: &Scene,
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
        line(text, depth, &about_object(all, object));
        add_objects(text, all, scene, Some(object.id), depth + 1, left);
    }
}

fn line(text: &mut String, depth: usize, content: &str) {
    let _ = writeln!(text, "{}{content}", "  ".repeat(depth));
}

fn list_runs(text: &mut String, runs: &Runs) {
    let kept = runs.kept();
    if !kept.is_empty() {
        let _ = writeln!(text, "Runs that tests can repeat, in {RUNS}: {}", kept.join(", "));
    }
    let list = runs.summaries(&[]);
    if list.is_empty() {
        text.push_str("No saved runs yet.\n");
        return;
    }
    text.push_str("Saved runs, the newest first (you: the user, ai: you):\n");
    for run in list {
        let ticks = count(run.ticks as usize, "tick");
        let _ = write!(text, "  {}: {}, {ticks}", run.listed.name, time_since(run.listed.saved));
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
            FieldKind::Name => "text for the rules, which nobody sees".to_owned(),
            FieldKind::Picture => "PNG file in the folder pictures, such as player.png".to_owned(),
            FieldKind::Sound => "WAV or OGG file in the folder sounds, such as jump.wav. With \
                                 commas between several, one of them by chance"
                .to_owned(),
            FieldKind::Font => "pixel, smooth, or a TTF or OTF file in the folder fonts, such as \
                                title.ttf. Without a name, small capitals"
                .to_owned(),
            FieldKind::Frames => "an animation of the picture, such as walk".to_owned(),
            FieldKind::Scene => "the name of a scene, such as cave".to_owned(),
            FieldKind::Tiles => "a map. Change it with `paint` of `edit_scene`".to_owned(),
            FieldKind::Points => "points in units, seen from the place of the object, such as \
                                  `0 0, 4 0, 4 2.5` or [[0, 0], [4, 0], [4, 2.5]]"
                .to_owned(),
            FieldKind::Path => "points in units that it goes through, seen from the place of the \
                                object, such as `0 0, 4 0, 4 2.5` or [[0, 0], [4, 0], [4, 2.5]]"
                .to_owned(),
            FieldKind::Layers => "names of layers, such as `enemy, flying`".to_owned(),
            FieldKind::Object => "name or id of an object".to_owned(),
            FieldKind::Choice(names) => names.join(" or "),
            FieldKind::Row(_) | FieldKind::List(_) => several(&field.kind),
            FieldKind::Hidden => String::new(),
        };
        let _ = write!(text, "  {} ({kind}", field.name);
        if let Some([low, high]) = field.range {
            // The ends are stored in steps of 1/65536.
            let _ = write!(text, ", {} to {}", decimal(low, 3), decimal(high, 3));
        }
        let default = if field.default.is_empty() { "nothing" } else { &field.default };
        let doc = field.doc.split_whitespace().collect::<Vec<_>>().join(" ");
        let _ = writeln!(text, ", default {default}): {doc}");
    }
    text
}

fn several(kind: &FieldKind) -> String {
    match kind {
        FieldKind::Row(table) => format!("the name of a row of the table {table}"),
        FieldKind::List(inner) => {
            let one = match &**inner {
                FieldKind::Number => "numbers".to_owned(),
                FieldKind::Whole => "whole numbers".to_owned(),
                FieldKind::Text | FieldKind::Name => "texts".to_owned(),
                FieldKind::Choice(names) => format!("any of {}", names.join(", ")),
                FieldKind::Row(table) => format!("names of rows of the table {table}"),
                other => format!("{other:?} values").to_lowercase(),
            };
            format!("several with commas between them, or a list: {one}")
        }
        _ => String::new(),
    }
}

/// An object of a scene with every value that is written there.
fn show(object: &SceneObject, name: &str, scene: &Scene, sheets: &[Sheet]) -> String {
    let mut text = format!("{} ({:08x})", object.name, object.id);
    if name != MAIN {
        let _ = write!(text, " in the scene {name}");
    }
    if let Some(parent) = object.parent.and_then(|id| scene.get(id)) {
        let _ = write!(text, " inside {} ({:08x})", parent.name, parent.id);
    }
    match &object.from {
        Some(from) => {
            let _ = writeln!(text, ", a copy of {from} with only its own values");
        }
        None => text.push_str(", without fields that have their default value\n"),
    }
    for part in &object.parts {
        line(&mut text, 1, &part.component);
        for (field, value) in &part.fields {
            if (part.component.as_str(), field.as_str()) == ("tiles", "cells") {
                line(&mut text, 2, &format!("cells: {}", tiles::drawn(part, sheets)));
                continue;
            }
            line(&mut text, 2, &format!("{field}: {value}"));
        }
    }
    text
}
