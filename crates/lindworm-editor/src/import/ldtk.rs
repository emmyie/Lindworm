//! Reads a project of LDtk. Every level becomes a map of its own.
//!
//! LDtk counts in pixels from the top left of a level and down. Everything is turned
//! around here, so that the lower left corner of a level is at 0, 0, and one cell of the
//! grid that the project is made with is one unit wide.

mod levels;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use lindworm_world::{Ground, TileForm};
use serde_json::Value;

use super::model::{
    Pictures, Source, Tileset, color_with_alpha_first, file_name, list, text, whole,
};

pub fn read(file: &Path) -> Result<Source, String> {
    let project = load(file)?;
    let folder = file.parent().unwrap_or(Path::new(".")).to_owned();
    let worlds = list(&project, "worlds");
    let mut levels: Vec<&Value> = list(&project, "levels").iter().collect();
    levels.extend(worlds.iter().flat_map(|world| list(world, "levels")));
    if levels.is_empty() {
        return Err(format!("{}: it has no levels, so it is no project of LDtk", file_name(file)));
    }
    let unit = whole(&project, "defaultGridSize").unwrap_or(16).max(1) as f64;
    let mut reading = Reading {
        folder,
        unit,
        definitions: project["defs"].clone(),
        tilesets: HashMap::new(),
        source: Source::default(),
    };
    for level in levels {
        let name = text(level, "identifier").to_owned();
        // Levels can be in files of their own.
        let outside = level.get("externalRelPath").and_then(Value::as_str);
        let loaded = match outside {
            Some(path) if level["layerInstances"].is_null() => {
                Some(load(&reading.folder.join(path))?)
            }
            _ => None,
        };
        let map = reading.level(&name, loaded.as_ref().unwrap_or(level))?;
        reading.source.maps.push(map);
    }
    Ok(reading.source)
}

fn load(file: &Path) -> Result<Value, String> {
    let shown = file_name(file);
    let content = fs::read_to_string(file).map_err(|error| format!("{shown}: {error}"))?;
    let content = content.trim_start_matches('\u{feff}');
    serde_json::from_str(content).map_err(|error| format!("{shown}: damaged JSON: {error}"))
}

/// How the tiles of a tileset lie in the cells of a layer: the tileset, the size of the
/// grid, and how much of a larger tile sticks out to the left and below.
type Use = (i64, i64, [i64; 2]);

struct Reading {
    folder: PathBuf,
    /// How many pixels are one unit.
    unit: f64,
    definitions: Value,
    tilesets: HashMap<Use, usize>,
    source: Source,
}

impl Reading {
    fn definition(&self, kind: &str, id: i64) -> Option<&Value> {
        let found = list(&self.definitions, kind).iter();
        found.into_iter().find(|definition| whole(definition, "uid") == Some(id))
    }

    /// The tileset of a layer, added the first time.
    fn tileset(&mut self, used: Use) -> Option<usize> {
        if let Some(&at) = self.tilesets.get(&used) {
            return Some(at);
        }
        let (id, grid, [left, bottom]) = used;
        let definition = self.definition("tilesets", id)?;
        let name = text(definition, "identifier").to_owned();
        let Some(path) = definition.get("relPath").and_then(Value::as_str) else {
            self.source.note("the icons that come with LDtk cannot be taken over");
            return None;
        };
        let of = |key: &str| whole(definition, key).unwrap_or(0).clamp(0, 1 << 20) as u32;
        let tile = of("tileGridSize").max(1);
        let [columns, rows] = [of("__cWid"), of("__cHei")];
        let pictures = Pictures::Cut {
            file: self.folder.join(path),
            tile: [tile, tile],
            margin: of("padding"),
            spacing: of("spacing"),
            columns,
            count: columns.saturating_mul(rows),
            transparent: None,
        };
        let number = |value: i64| value.clamp(-(1 << 16), 1 << 16) as i32;
        let is_larger = i64::from(tile) != grid;
        let ground = is_larger.then(|| Ground {
            left: number(left),
            bottom: number(bottom),
            width: number(grid),
            height: number(grid),
        });
        let tileset =
            Tileset { name, pictures, ground, forms: BTreeMap::new(), motions: Vec::new() };
        self.tilesets.insert(used, self.source.tilesets.len());
        self.source.tilesets.push(tileset);
        Some(self.source.tilesets.len() - 1)
    }

    /// Squares of the colors of an IntGrid layer, one for each value. All are solid, as
    /// such layers are mostly there to say what is in the way.
    fn values(&mut self, layer: i64, grid: i64) -> usize {
        let used = (-1 - layer, grid, [0, 0]);
        if let Some(&at) = self.tilesets.get(&used) {
            return at;
        }
        let definition = self.definition("layers", layer);
        let values = definition.map_or(&[][..], |found| list(found, "intGridValues"));
        let colors: BTreeMap<i32, [u8; 3]> = values
            .iter()
            .filter_map(|value| {
                let number = i32::try_from(whole(value, "value")?).ok()?;
                let [red, green, blue, _] = color_with_alpha_first(text(value, "color"))?;
                Some((number, [red, green, blue]))
            })
            .collect();
        let name = definition.map_or("values", |found| text(found, "identifier"));
        let tileset = Tileset {
            name: format!("{name}-values"),
            forms: colors.keys().map(|number| (*number, TileForm::FULL)).collect(),
            pictures: Pictures::Colors { side: grid.clamp(1, 64) as u32, colors },
            ground: None,
            motions: Vec::new(),
        };
        self.source.note(
            "the values of IntGrid layers are solid; change that with the tile forms of their \
             picture",
        );
        self.tilesets.insert(used, self.source.tilesets.len());
        self.source.tilesets.push(tileset);
        self.source.tilesets.len() - 1
    }
}
