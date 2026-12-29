//! What the maps of another program hold, as the readers give it to the part that makes a
//! scene of it. All places and sizes are in world units, where x goes right and y up.

use std::collections::BTreeMap;
use std::path::PathBuf;

use lindworm_world::{Cell, Grid, Ground, TileForm, TileMotion};
use serde_json::Value;

#[derive(Default)]
pub struct Source {
    pub maps: Vec<Map>,
    pub tilesets: Vec<Tileset>,
    /// What could not be taken over, each said once.
    pub notes: Vec<String>,
}

impl Source {
    pub fn note(&mut self, note: impl Into<String>) {
        let note = note.into();
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }
}

/// One map, which becomes one scene.
#[derive(Default)]
pub struct Map {
    pub name: String,
    /// From the bottom to the top.
    pub layers: Vec<Layer>,
}

pub struct Layer {
    /// What stays the same when the file is read again.
    pub key: String,
    pub name: String,
    /// Multiplied with all that it shows. A hidden layer has an alpha of 0.
    pub color: [u8; 4],
    /// How fast it goes by, if not as the world does.
    pub scroll: [f64; 2],
    pub content: Content,
}

pub enum Content {
    /// The tiles of one tileset.
    Tiles(Tiles),
    Objects(Vec<Object>),
    /// A picture around `place`.
    Picture {
        file: PathBuf,
        place: [f64; 2],
        size: [f64; 2],
        repeat: [bool; 2],
    },
}

pub struct Tiles {
    pub tileset: usize,
    pub grid: Grid,
    /// Where the object of the map is, and the size of its cells.
    pub place: [f64; 2],
    pub size: [f64; 2],
    pub cells: BTreeMap<Cell, Placed>,
}

/// A tile in a cell: its number in the tileset, mirrored and then turned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Placed {
    pub tile: i32,
    pub flip: bool,
    pub turns: u8,
}

pub struct Object {
    pub key: String,
    pub name: String,
    /// The class of Tiled or the identifier of LDtk. A scene of this name is placed.
    pub class: String,
    pub place: [f64; 2],
    /// Degrees counterclockwise.
    pub angle: f64,
    pub form: Outline,
    pub fields: Vec<(String, Field)>,
    /// Whether bodies are stopped by it, if it becomes a collider.
    pub solid: bool,
    /// Whether the source lets its size differ from one to the next.
    pub resizable: bool,
    pub color: [u8; 4],
}

/// The form of an object around its place.
pub enum Outline {
    Point,
    Box([f64; 2]),
    Ellipse([f64; 2]),
    Capsule([f64; 2]),
    Polygon(Vec<[f64; 2]>),
    /// An open line.
    Line(Vec<[f64; 2]>),
    Tile {
        tileset: usize,
        placed: Placed,
        size: [f64; 2],
    },
    Text {
        text: String,
        /// The height of its letters.
        height: f64,
        /// Where lines are broken, or 0.
        width: f64,
        align: &'static str,
        vertical: &'static str,
    },
}

/// The value of a property of the other program.
#[derive(Clone, PartialEq, Debug)]
pub enum Field {
    Text(String),
    Number(f64),
    Whole(i64),
    Flag(bool),
    Color([u8; 4]),
    Point([f64; 2]),
    /// Several places, such as a way to patrol.
    Points(Vec<[f64; 2]>),
    /// Another object, by its key.
    Object(String),
}

pub struct Tileset {
    pub name: String,
    pub pictures: Pictures,
    /// The part of each frame that lies in its cell, if that is not all of it.
    pub ground: Option<Ground>,
    pub forms: BTreeMap<i32, TileForm>,
    /// The tiles that move.
    pub motions: Vec<TileMotion>,
}

pub enum Pictures {
    /// One picture that is cut into equal parts, with a margin around all of them and a
    /// spacing between them.
    Cut {
        file: PathBuf,
        tile: [u32; 2],
        margin: u32,
        spacing: u32,
        columns: u32,
        count: u32,
        /// Pixels of this color are not shown.
        transparent: Option<[u8; 3]>,
    },
    /// Every tile is a part of a picture of its own: left, top, width and height.
    Loose(BTreeMap<i32, (PathBuf, [u32; 4])>),
    /// Squares of one color each, for values that have no picture.
    Colors { side: u32, colors: BTreeMap<i32, [u8; 3]> },
}

impl Pictures {
    /// A file that the pictures come from, which tells one tileset from another of the
    /// same name.
    pub fn first_file(&self) -> Option<&std::path::Path> {
        match self {
            Pictures::Cut { file, .. } => Some(file),
            Pictures::Loose(parts) => parts.values().next().map(|(file, _)| file.as_path()),
            Pictures::Colors { .. } => None,
        }
    }
}

/// The name of a file for messages, without its long path.
pub fn file_name(path: &std::path::Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

// What both readers ask of JSON.

/// A number, also if it is written as a text, as in XML.
pub fn number(value: &Value, key: &str) -> Option<f64> {
    let value = value.get(key)?;
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

pub fn whole(value: &Value, key: &str) -> Option<i64> {
    let value = value.get(key)?;
    value.as_i64().or_else(|| value.as_str()?.trim().parse().ok())
}

pub fn flag(value: &Value, key: &str, or: bool) -> bool {
    match value.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64() != Some(0),
        Some(Value::String(text)) => matches!(text.as_str(), "1" | "true"),
        _ => or,
    }
}

pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The class of a tile or an object. Tiled called it `type` in old files and `class`
/// in new ones; of the two, the first that is not empty wins.
pub fn class_of(value: &Value) -> String {
    [text(value, "type"), text(value, "class")]
        .into_iter()
        .find(|class| !class.is_empty())
        .unwrap_or_default()
        .to_owned()
}

pub fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Such as `#80ff0000`, with the alpha first, or `#ff0000`.
pub fn color_with_alpha_first(text: &str) -> Option<[u8; 4]> {
    let digits = text.trim_start_matches('#');
    let part = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    match digits.len() {
        6 => Some([part(0)?, part(2)?, part(4)?, 255]),
        8 => Some([part(2)?, part(4)?, part(6)?, part(0)?]),
        _ => None,
    }
}

/// One color as much as another lets through.
pub fn multiplied(one: [u8; 4], other: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|part| ((u16::from(one[part]) * u16::from(other[part]) + 127) / 255) as u8)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_class_is_type_or_class_whichever_is_not_empty() {
        assert_eq!(class_of(&json!({})), "");
        assert_eq!(class_of(&json!({"type": "old"})), "old");
        assert_eq!(class_of(&json!({"class": "new"})), "new");
        assert_eq!(class_of(&json!({"type": "old", "class": "new"})), "old");
        assert_eq!(class_of(&json!({"type": "", "class": "new"})), "new");
    }
}
