use alloc::borrow::{Cow, ToOwned};
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use lindworm_sim::{StateHash, StateHasher};

use crate::rebuild::Rebuild;
use crate::regions::LandRef;
use crate::text::{escape, unescape};
use crate::{
    Actions, Chosen, DataTable, FieldValue, GameSettings, Kind, Language, Objects, Sheet,
    game_settings,
};

const HEADER: &str = "lindworm-scene 1";
/// The largest side of a region.
const MOST_SIDE: i32 = 1 << 20;
/// In front of each of the settings of the game.
const GAME: &str = "game";
/// In front of the name of a table of data.
const TABLE: &str = "table";
/// In front of the code of a language that the player can choose. The language that was
/// chosen starts in another way.
const LANGUAGE: &str = "in_language";
/// The scene that every game starts with.
pub const MAIN: &str = "main";

/// What a world starts from.
///
/// The editor saves the objects as a scene. The pictures and actions are for all scenes
/// of a game, so it keeps them in files of their own. See [`Sheet`] and [`Actions`].
///
/// A scene can have copies of others inside: a gate that is placed four times, or
/// a level with a player. Such an object says where it comes from, and holds only the
/// values that are its own.
///
/// Fields are kept as text. A scene can therefore be read, changed and saved
/// even if the game's components are missing or have changed. The tiles of a map have
/// a line for each row, further to the right than the name of their field.
///
/// ```
/// use lindworm_world::Scene;
///
/// let text = "lindworm-scene 1
///
/// object 3fa91c02 Lantern
///   place
///     position 3 0.5
///   flame
///
/// object 00c4e871 Glow
///   in 3fa91c02
/// ";
/// let scene = Scene::parse(text).unwrap();
/// assert_eq!(scene.objects[0].parts[0].fields[0], ("position".into(), "3 0.5".into()));
/// assert_eq!(scene.objects[1].parent, Some(scene.objects[0].id));
/// assert_eq!(scene.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Scene {
    /// What the maker chose for the whole game, which only the main scene has.
    pub game: GameSettings,
    /// What the player can do, which only the main scene has.
    pub actions: Actions,
    /// What the player chose in the last game, if the game remembers it, and otherwise
    /// what every player [starts with](Chosen::first).
    pub chosen: Chosen,
    /// The pictures that are cut into frames, in the order of their names.
    pub sheets: Vec<Sheet>,
    /// The tables of data, in the order of their names, which only the main scene has.
    pub tables: Vec<DataTable>,
    /// What the game says in other languages, in the order of their codes, which only the
    /// main scene has.
    pub languages: Vec<Language>,
    /// Objects that are inside of others can come before or after them.
    pub objects: Vec<SceneObject>,
    /// The other scenes of the game with their names, which only the main scene
    /// has. They have no pictures and scenes of their own.
    pub others: Vec<(String, Scene)>,
    /// The level that is open when the game starts, to try a single one.
    pub level: Option<String>,
    /// For a level that is loaded in regions, their side in units. 0 for one that is whole.
    pub regions: i32,
    /// Where the regions of levels come from, which only the main scene has.
    pub land: Option<LandRef>,
}

/// The name of a file in the folder `scenes` of the project, without its ending,
/// such as `cave` or `levels/cave`.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct SceneFile(pub String);

impl From<&str> for SceneFile {
    fn from(name: &str) -> SceneFile {
        SceneFile(name.to_owned())
    }
}

impl StateHash for SceneFile {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}

impl FieldValue for SceneFile {
    const KIND: Kind = Kind::Scene;

    fn to_text(&self, _: &Objects) -> String {
        self.0.clone()
    }

    fn from_text(text: &str, _: &Objects) -> Option<SceneFile> {
        Some(text.into())
    }
}

#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct SceneObject {
    /// It never changes, so that other objects and tools can refer to it.
    pub id: u32,
    pub name: String,
    /// The scene that it is a copy of. The object stands for the one at the top of
    /// that scene: it has its components and everything inside of it.
    pub from: Option<String>,
    pub parent: Option<u32>,
    /// For a copy, only its own values. Everything else comes from the scene, except
    /// for the position, which is always its own.
    pub parts: Vec<Part>,
}

/// One component of an object, with the fields that differ from the defaults.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Part {
    pub component: String,
    pub fields: Vec<(String, String)>,
}

/// Why a text is not a scene, not a [`Sheet`], or not a list of [`Actions`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SceneError {
    pub line: u32,
    pub problem: &'static str,
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

impl core::error::Error for SceneError {}

impl SceneObject {
    pub fn part(&self, component: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.component == component)
    }
}

impl Part {
    pub fn field(&self, name: &str) -> Option<&str> {
        let (_, value) = self.fields.iter().find(|(field, _)| field == name)?;
        Some(value)
    }
}

impl Rebuild for Scene {
    fn rebuilt(&self) -> Scene {
        let Scene {
            game,
            actions,
            chosen,
            sheets,
            tables,
            languages,
            objects,
            others,
            level,
            regions,
            land,
        } = self;
        Scene {
            regions: *regions,
            // It only reads what never changes during a run.
            land: land.clone(),
            game: game.clone(),
            actions: actions.clone(),
            chosen: chosen.clone(),
            sheets: sheets.iter().map(Sheet::rebuilt).collect(),
            tables: tables.clone(),
            languages: languages.clone(),
            objects: objects.clone(),
            others: others.iter().map(|(name, scene)| (name.clone(), scene.rebuilt())).collect(),
            level: level.clone(),
        }
    }
}

impl Scene {
    pub fn get(&self, id: u32) -> Option<&SceneObject> {
        self.objects.iter().find(|object| object.id == id)
    }

    /// Whether an object in this scene or in any other one has one of these components.
    pub(crate) fn uses_any(&self, components: &[&str]) -> bool {
        let is_used = |part: &Part| components.contains(&part.component.as_str());
        let mut parts = self.objects.iter().flat_map(|object| &object.parts);
        parts.any(is_used) || self.others.iter().any(|(_, scene)| scene.uses_any(components))
    }

    pub fn other(&self, name: &str) -> Option<&Scene> {
        self.others.iter().find(|(other, _)| other == name).map(|(_, scene)| scene)
    }

    /// The object that has all others inside of it. Only a scene with such an object
    /// can be placed in another one.
    pub fn top(&self) -> Option<&SceneObject> {
        top_of(&self.objects)
    }

    /// The objects that are not inside of another one.
    pub fn outermost(&self) -> impl Iterator<Item = &SceneObject> {
        outermost(&self.objects)
    }

    /// Puts the files of a game together. All names are without their endings. It does
    /// not matter whether the others contain the main scene too.
    ///
    /// # Errors
    ///
    /// If a file is damaged.
    pub fn gather(
        main: &str,
        others: &[(&str, &str)],
        animations: &[(&str, &str)],
    ) -> Result<Scene, String> {
        let read = |name: &str, text: &str| {
            let scene = Scene::parse(text).map_err(|error| format!("{name}.scene: {error}"))?;
            let (objects, regions) = (scene.objects, scene.regions);
            Ok::<Scene, String>(Scene { objects, regions, ..Scene::default() })
        };
        let parsed = Scene::parse(main).map_err(|error| format!("{MAIN}.scene: {error}"))?;
        let mut all = Scene {
            objects: parsed.objects,
            regions: parsed.regions,
            // `write_as` puts the level line into the scene text, and neither a
            // `with_*` method nor a parameter of `gather` puts it back, so `gather`
            // keeps it. Game settings, actions, tables and languages come from files
            // of their own; sheets and other scenes are parameters here.
            level: parsed.level,
            ..Scene::default()
        };
        for (name, text) in others.iter().filter(|(name, _)| *name != MAIN) {
            all.others.push(((*name).to_owned(), read(name, text)?));
        }
        for (picture, text) in animations {
            let sheet = Sheet::parse(picture, text);
            all.sheets.push(sheet.map_err(|error| format!("{picture}.frames: {error}"))?);
        }
        Ok(all)
    }

    /// The same with the actions of a game, if it has a file for them.
    ///
    /// # Errors
    ///
    /// If the file is damaged.
    pub fn with_actions(self, text: Option<&str>) -> Result<Scene, String> {
        let actions = text.map_or(Ok(Actions::default()), Actions::parse);
        let actions = actions.map_err(|error| format!("input.actions: {error}"))?;
        Ok(Scene { actions, ..self })
    }

    /// The same with the tables of data of a game.
    ///
    /// # Errors
    ///
    /// If a file is damaged.
    pub fn with_tables(self, files: &[(&str, &str)]) -> Result<Scene, String> {
        let read = |(name, text): &(&str, &str)| {
            DataTable::parse(name, text).map_err(|error| format!("{name}.table: {error}"))
        };
        let tables = files.iter().map(read).collect::<Result<_, _>>()?;
        Ok(Scene { tables, ..self })
    }

    /// The same with what a game says in other languages.
    ///
    /// # Errors
    ///
    /// If a file is damaged.
    pub fn with_languages(self, files: &[(&str, &str)]) -> Result<Scene, String> {
        let read = |(code, text): &(&str, &str)| {
            Language::parse(code, text).map_err(|error| format!("{code}.language: {error}"))
        };
        let languages = files.iter().map(read).collect::<Result<_, _>>()?;
        Ok(Scene { languages, ..self })
    }

    /// The same with the settings of a game, if it has a file for them.
    ///
    /// # Errors
    ///
    /// If the file is damaged.
    pub fn with_game_settings(self, text: Option<&str>) -> Result<Scene, String> {
        let mut scene = self;
        scene.set_game(game_settings::read(text)?);
        Ok(scene)
    }

    /// Puts other settings of the game in place of those it has. The player then has not
    /// chosen anything.
    pub fn set_game(&mut self, game: GameSettings) {
        self.chosen = Chosen::first(&game);
        self.game = game;
    }

    /// # Errors
    ///
    /// If the text is not a scene, with the first line that is wrong.
    pub fn parse(text: &str) -> Result<Scene, SceneError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(SceneError { line: 1, problem: "expected `lindworm-scene 1`" });
        }
        let mut all = Scene::default();
        let mut section = Section::Objects;
        // What the last lines of a language were about.
        let mut text_of_language = None;
        // Those of the scene that the lines are in.
        let mut ids = BTreeSet::new();
        for (line, number) in lines.zip(2..) {
            let error = |problem| SceneError { line: number, problem };
            let content = line.trim_start_matches(' ');
            if content.is_empty() {
                continue;
            }
            let indent = &line[..line.len() - content.len()];
            let (word, rest) = content.split_once(' ').unwrap_or((content, ""));
            if Actions::is_start(line) || section == Section::Actions && !indent.is_empty() {
                all.actions.read_line(line).map_err(error)?;
                section = Section::Actions;
                continue;
            }
            if indent.is_empty() && word == "picture" {
                let picture = unescape(rest);
                if picture.is_empty() || all.sheet(&picture).is_some() {
                    return Err(error("expected the name of another picture"));
                }
                all.sheets.push(Sheet::new(&picture));
                section = Section::Sheet;
                continue;
            }
            if indent.is_empty() && word == TABLE {
                let name = unescape(rest);
                if name.is_empty() || all.table(&name).is_some() {
                    return Err(error("expected the name of another table"));
                }
                all.tables.push(DataTable::new(&name));
                section = Section::Table;
                continue;
            }
            if indent.is_empty() && word == LANGUAGE && all.language(rest).is_none() {
                all.languages.push(Language::new(rest));
                (section, text_of_language) = (Section::Language, None);
                continue;
            }
            if indent.is_empty() && word == GAME {
                all.game.read_line(rest).map_err(error)?;
                // What the player chose comes after this, and only says what differs.
                all.chosen = Chosen::first(&all.game);
                continue;
            }
            if indent.is_empty() && Chosen::WORDS.contains(&word) {
                let read = all.chosen.read(content);
                read.ok_or_else(|| error("expected a setting or something that was saved"))?;
                continue;
            }
            if indent.is_empty() && word == "level" {
                all.level = Some(unescape(rest));
                continue;
            }
            if indent.is_empty() && word == "regions" {
                let side = rest.parse().ok().filter(|side| (1..=MOST_SIDE).contains(side));
                let side = side.ok_or_else(|| error("expected a side from 1 to 1048576"))?;
                // It belongs to the scene that the objects before it are in.
                match all.others.last_mut() {
                    Some((_, scene)) => scene.regions = side,
                    None => all.regions = side,
                }
                continue;
            }
            if indent.is_empty() && word == "scene" {
                let name = unescape(rest);
                if name.is_empty() || all.other(&name).is_some() {
                    return Err(error("expected the name of another scene"));
                }
                all.others.push((name, Scene::default()));
                section = Section::Objects;
                ids.clear();
                continue;
            }
            let is_sheet = section == Section::Sheet && !indent.is_empty();
            if let Some(sheet) = all.sheets.last_mut().filter(|_| is_sheet) {
                sheet.read_line(line.strip_prefix("  ").unwrap_or(line)).map_err(error)?;
                continue;
            }
            let is_table = section == Section::Table && !indent.is_empty();
            if let Some(table) = all.tables.last_mut().filter(|_| is_table) {
                table.read_line(line.strip_prefix("  ").unwrap_or(line)).map_err(error)?;
                continue;
            }
            let is_language = section == Section::Language && !indent.is_empty();
            if let Some(language) = all.languages.last_mut().filter(|_| is_language) {
                let line = line.strip_prefix("  ").unwrap_or(line);
                language.read_line(line, &mut text_of_language).map_err(error)?;
                continue;
            }
            // All objects after the name of a scene belong to it.
            let scene = match all.others.last_mut() {
                Some((_, other)) => other,
                None => &mut all,
            };
            if indent.is_empty() {
                section = Section::Objects;
                let rest = rest.split_once(' ').unwrap_or((rest, ""));
                let id = parse_id(rest.0).filter(|_| word == "object");
                let id = id.ok_or_else(|| error("expected `object`, its id and its name"))?;
                if !ids.insert(id) {
                    return Err(error("another object already has this id"));
                }
                let name = unescape(rest.1);
                scene.objects.push(SceneObject { id, name, ..SceneObject::default() });
                continue;
            }
            let object =
                scene.objects.last_mut().ok_or_else(|| error("expected an `object` first"))?;
            match (indent, word) {
                // No component can have this name, because Rust does not allow it.
                ("  ", "in") => {
                    let id = parse_id(rest);
                    object.parent = Some(id.ok_or_else(|| error("expected the id of an object"))?);
                }
                ("  ", "from") if !rest.is_empty() => object.from = Some(unescape(rest)),
                ("  ", _) if !rest.is_empty() => {
                    return Err(error("expected only the name of a component"));
                }
                ("  ", _) if object.part(word).is_some() => {
                    return Err(error("the object already has this component"));
                }
                ("  ", _) => {
                    object.parts.push(Part { component: word.to_owned(), fields: Vec::new() });
                }
                ("    ", _) => {
                    let part = object.parts.last_mut();
                    let part = part.ok_or_else(|| error("expected a component first"))?;
                    if part.field(word).is_some() {
                        return Err(error("the component already has this field"));
                    }
                    part.fields.push((word.to_owned(), unescape(rest)));
                }
                (ROW, _) => {
                    let part = object.parts.last_mut();
                    let field = part.and_then(|part| part.fields.last_mut());
                    let has_rows = |(_, value): &&mut (String, String)| {
                        value.is_empty() || value.starts_with('\n')
                    };
                    let field = field.filter(has_rows);
                    let (_, value) = field.ok_or_else(|| error("expected a field with rows"))?;
                    value.push('\n');
                    value.push_str(&unescape(content));
                }
                _ => return Err(error("expected zero, two, four or six spaces at the start")),
            }
        }
        Ok(all)
    }

    pub fn sheet(&self, picture: &str) -> Option<&Sheet> {
        self.sheets.iter().find(|sheet| sheet.picture == picture)
    }

    pub fn table(&self, name: &str) -> Option<&DataTable> {
        self.tables.iter().find(|table| table.name == name)
    }

    /// Everything, so that a world can start from it.
    pub fn write(&self) -> String {
        self.write_as(self.level.as_deref(), &self.chosen)
    }

    /// The same, but with another level open and other things chosen, without a copy of
    /// the scene.
    pub fn write_as(&self, level: Option<&str>, chosen: &Chosen) -> String {
        let mut text = format!("{HEADER}\n");
        if let Some(level) = level {
            text.push_str(&format!("\nlevel {}\n", escape(level)));
        }
        for line in self.game.lines() {
            text.push_str(&format!("\n{GAME} {line}\n"));
        }
        text.push_str(&self.actions.write_all());
        for line in chosen.lines(&self.game) {
            text.push_str(&format!("\n{line}\n"));
        }
        for sheet in &self.sheets {
            text.push_str(&format!("\npicture {}\n", escape(&sheet.picture)));
            sheet.lines().iter().for_each(|line| text.push_str(&format!("  {line}\n")));
        }
        for table in &self.tables {
            text.push_str(&format!("\n{TABLE} {}\n", escape(&table.name)));
            table.lines().iter().for_each(|line| text.push_str(&format!("  {line}\n")));
        }
        for language in &self.languages {
            text.push_str(&format!("\n{LANGUAGE} {}\n", language.code));
            language.lines().iter().for_each(|line| text.push_str(&format!("  {line}\n")));
        }
        self.append_objects(&mut text);
        for (name, scene) in &self.others {
            text.push_str(&format!("\nscene {}\n", escape(name)));
            scene.append_objects(&mut text);
        }
        text
    }

    /// What the file of this scene contains, without the actions, the pictures and the
    /// other scenes.
    pub fn write_objects(&self) -> String {
        let mut text = format!("{HEADER}\n");
        self.append_objects(&mut text);
        text
    }

    fn append_objects(&self, text: &mut String) {
        if self.regions > 0 {
            text.push_str(&format!("\nregions {}\n", self.regions));
        }
        for object in &self.objects {
            write_object(text, object).expect("writing to a String cannot fail");
        }
    }
}

/// What the lines of a text are about.
#[derive(PartialEq)]
enum Section {
    Objects,
    /// The last picture.
    Sheet,
    /// The last table of data.
    Table,
    /// The last language.
    Language,
    Actions,
}

fn outermost(objects: &[SceneObject]) -> impl Iterator<Item = &SceneObject> {
    let ids: BTreeSet<u32> = objects.iter().map(|object| object.id).collect();
    objects.iter().filter(move |object| !object.parent.is_some_and(|id| ids.contains(&id)))
}

pub(crate) fn top_of(objects: &[SceneObject]) -> Option<&SceneObject> {
    let mut outermost = outermost(objects);
    outermost.next().filter(|_| outermost.next().is_none())
}

/// What is in front of a row of a field.
/// The indent of a row of a scene, in the text of a scene or of a run.
pub const ROW: &str = "      ";

/// The lines of a value that is written in rows: one that begins with a new line, if
/// all of it can be read again.
fn rows(value: &str) -> Option<core::str::Split<'_, char>> {
    let rows = value.strip_prefix('\n')?.split('\n');
    let is_readable = |row: &str| !row.is_empty() && row.trim() == row;
    rows.clone().all(is_readable).then_some(rows)
}

pub(crate) fn write_object(text: &mut String, object: &SceneObject) -> fmt::Result {
    let SceneObject { id, name, from, parent, parts } = object;
    writeln!(text, "\nobject {id:08x} {}", escaped(name))?;
    if let Some(from) = from {
        writeln!(text, "  from {}", escaped(from))?;
    }
    if let Some(parent) = parent {
        writeln!(text, "  in {parent:08x}")?;
    }
    // A large scene has very many of the lines below, which are put together without the
    // slower `writeln!`.
    for Part { component, fields } in parts {
        push_all(text, &["  ", component, "\n"]);
        for (field, value) in fields {
            match rows(value) {
                None => push_all(text, &["    ", field, " ", &escaped(value), "\n"]),
                Some(rows) => {
                    push_all(text, &["    ", field, "\n"]);
                    for row in rows {
                        push_all(text, &[ROW, &escaped(row), "\n"]);
                    }
                }
            }
        }
    }
    Ok(())
}

fn push_all(text: &mut String, pieces: &[&str]) {
    pieces.iter().for_each(|piece| text.push_str(piece));
}

/// Like [`escape`], without a copy of a text that it would not change, as nearly all are.
fn escaped(text: &str) -> Cow<'_, str> {
    let changes = text.bytes().any(|byte| matches!(byte, b'\\' | b'\n' | b'\r'));
    if changes { Cow::Owned(escape(text)) } else { Cow::Borrowed(text) }
}

fn parse_id(text: &str) -> Option<u32> {
    let is_hex = text.bytes().all(|byte| byte.is_ascii_hexdigit());
    u32::from_str_radix(text, 16).ok().filter(|_| is_hex)
}
