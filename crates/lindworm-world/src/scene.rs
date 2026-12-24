use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use crate::Sheet;

const HEADER: &str = "lindworm-scene 1";

/// What a world starts from.
///
/// The editor saves the objects as a scene. The pictures are for all scenes of a
/// game, so it keeps each of them in a file of its own. See [`Sheet`].
///
/// Fields are kept as text. A scene can therefore be read, changed and saved
/// even if the game's components are missing or have changed.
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
    /// The pictures that are cut into frames, in the order of their names.
    pub sheets: Vec<Sheet>,
    /// Objects that are inside of others can come before or after them.
    pub objects: Vec<SceneObject>,
}

#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct SceneObject {
    /// It never changes, so that other objects and tools can refer to it.
    pub id: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub parts: Vec<Part>,
}

/// One component of an object, with the fields that differ from the defaults.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Part {
    pub component: String,
    pub fields: Vec<(String, String)>,
}

/// Why a text is not a scene.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SceneError {
    pub line: u32,
    pub problem: &'static str,
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "scene line {}: {}", self.line, self.problem)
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

impl Scene {
    pub fn get(&self, id: u32) -> Option<&SceneObject> {
        self.objects.iter().find(|object| object.id == id)
    }

    /// # Errors
    ///
    /// If the text is not a scene, with the first line that is wrong.
    pub fn parse(text: &str) -> Result<Scene, SceneError> {
        let mut scene = Scene::default();
        // Whether the lines are about the last picture, and not the last object.
        let mut is_sheet = false;
        for (line, number) in text.lines().zip(1..) {
            let error = |problem| SceneError { line: number, problem };
            if number == 1 {
                if line != HEADER {
                    return Err(error("expected `lindworm-scene 1`"));
                }
                continue;
            }
            let content = line.trim_start_matches(' ');
            if content.is_empty() {
                continue;
            }
            let indent = &line[..line.len() - content.len()];
            let (word, rest) = content.split_once(' ').unwrap_or((content, ""));
            if indent.is_empty() && word == "picture" {
                let picture = unescape(rest);
                if picture.is_empty() || scene.sheet(&picture).is_some() {
                    return Err(error("expected the name of another picture"));
                }
                scene.sheets.push(Sheet::new(&picture));
                is_sheet = true;
                continue;
            }
            if indent.is_empty() {
                is_sheet = false;
                let rest = rest.split_once(' ').unwrap_or((rest, ""));
                let id = parse_id(rest.0).filter(|_| word == "object");
                let id = id.ok_or_else(|| error("expected `object`, its id and its name"))?;
                if scene.get(id).is_some() {
                    return Err(error("another object already has this id"));
                }
                let name = unescape(rest.1);
                scene.objects.push(SceneObject { id, name, ..SceneObject::default() });
                continue;
            }
            if let Some(sheet) = scene.sheets.last_mut().filter(|_| is_sheet) {
                sheet.read_line(line.strip_prefix("  ").unwrap_or(line)).map_err(error)?;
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
                _ => return Err(error("expected zero, two or four spaces at the start")),
            }
        }
        if text.is_empty() {
            return Err(SceneError { line: 1, problem: "expected `lindworm-scene 1`" });
        }
        Ok(scene)
    }

    pub fn sheet(&self, picture: &str) -> Option<&Sheet> {
        self.sheets.iter().find(|sheet| sheet.picture == picture)
    }

    /// Everything, so that a world can start from it.
    pub fn write(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for sheet in &self.sheets {
            text.push_str(&format!("\npicture {}\n", escape(&sheet.picture)));
            sheet.lines().iter().for_each(|line| text.push_str(&format!("  {line}\n")));
        }
        text + &self.write_objects()[HEADER.len() + 1..]
    }

    /// What the file of a scene contains, which is everything but the pictures.
    pub fn write_objects(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for object in &self.objects {
            write_object(&mut text, object).expect("writing to a String cannot fail");
        }
        text
    }
}

fn write_object(text: &mut String, object: &SceneObject) -> fmt::Result {
    let SceneObject { id, name, parent, parts } = object;
    writeln!(text, "\nobject {id:08x} {}", escape(name))?;
    if let Some(parent) = parent {
        writeln!(text, "  in {parent:08x}")?;
    }
    for Part { component, fields } in parts {
        writeln!(text, "  {component}")?;
        for (field, value) in fields {
            writeln!(text, "    {field} {}", escape(value))?;
        }
    }
    Ok(())
}

fn parse_id(text: &str) -> Option<u32> {
    let is_hex = text.bytes().all(|byte| byte.is_ascii_hexdigit());
    u32::from_str_radix(text, 16).ok().filter(|_| is_hex)
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape(text: &str) -> String {
    let mut result = String::new();
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        result.push(match letter {
            '\\' => match letters.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some(other) => other,
                None => '\\',
            },
            letter => letter,
        });
    }
    result
}
