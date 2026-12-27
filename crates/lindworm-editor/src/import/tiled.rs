//! Reads a map of Tiled, as XML (`.tmx`) or as JSON (`.tmj` or `.json`). The XML is turned
//! into the shape of the JSON first, so that this is one reader.
//!
//! Tiled counts from the top left and down. Everything is turned around here, so that the
//! lower left corner of the map is at 0, 0, and a tile is one unit wide.

mod layout;
mod objects;
mod tileset;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use lindworm_world::Cell;
use serde_json::Value;

use super::model::{
    Content, Layer, Map, Placed, Source, Tiles, color_with_alpha_first, file_name, flag, list,
    multiplied, number, text, whole,
};
use super::{unpack, xml};
use layout::Layout;
use tileset::Sets;

/// The flags of a tile in a layer: mirrored to the sides, up and down, along the diagonal,
/// and for hexagons turned by 120 degrees.
const SIDEWAYS: u32 = 0x8000_0000;
const UPWARDS: u32 = 0x4000_0000;
const DIAGONAL: u32 = 0x2000_0000;
const THIRD: u32 = 0x1000_0000;
const FLAGS: u32 = SIDEWAYS | UPWARDS | DIAGONAL | THIRD;

pub fn read(file: &Path) -> Result<Source, String> {
    let map = load(file)?;
    let folder = file.parent().unwrap_or(Path::new("."));
    let layout = Layout::of(&map)?;
    let mut source = Source::default();
    let mut sets = Sets::default();
    for tileset in list(&map, "tilesets") {
        let first = whole(tileset, "firstgid").unwrap_or(1);
        sets.add(first, tileset, folder, &layout, &mut source)?;
    }
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut reading = Reading { layout, sets, source, folder: folder.to_owned(), layers: vec![] };
    for layer in list(&map, "layers") {
        reading.layer(layer, &Outer::default())?;
    }
    let Reading { mut source, layers, .. } = reading;
    source.maps.push(Map { name, layers });
    Ok(source)
}

/// A file of Tiled, whether it is XML or JSON.
fn load(file: &Path) -> Result<Value, String> {
    let shown = file_name(file);
    let content = fs::read_to_string(file).map_err(|error| format!("{shown}: {error}"))?;
    let content = content.trim_start_matches('\u{feff}').trim_start();
    let value = if content.starts_with('<') {
        xml::to_json(content)
    } else {
        serde_json::from_str(content).map_err(|error| format!("damaged JSON: {error}"))
    };
    value.map_err(|problem| format!("{shown}: {problem}"))
}

/// What the groups around a layer do to it.
#[derive(Clone)]
struct Outer {
    /// In pixels.
    offset: [f64; 2],
    color: [u8; 4],
    scroll: [f64; 2],
}

impl Default for Outer {
    fn default() -> Outer {
        Outer { offset: [0.0; 2], color: [255; 4], scroll: [1.0; 2] }
    }
}

impl Outer {
    /// With what a layer or group says itself.
    fn with(&self, layer: &Value) -> Outer {
        let tint = color_with_alpha_first(text(layer, "tintcolor")).unwrap_or([255; 4]);
        let opacity = if flag(layer, "visible", true) {
            number(layer, "opacity").unwrap_or(1.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let alpha = (opacity * 255.0).round() as u8;
        let color = multiplied(self.color, multiplied(tint, [255, 255, 255, alpha]));
        let along = |key: &str, at: f64| at + number(layer, key).unwrap_or(0.0);
        let times = |key: &str, by: f64| by * number(layer, key).unwrap_or(1.0);
        Outer {
            offset: [along("offsetx", self.offset[0]), along("offsety", self.offset[1])],
            color,
            scroll: [times("parallaxx", self.scroll[0]), times("parallaxy", self.scroll[1])],
        }
    }
}

struct Reading {
    layout: Layout,
    sets: Sets,
    source: Source,
    folder: PathBuf,
    layers: Vec<Layer>,
}

impl Reading {
    fn layer(&mut self, layer: &Value, outer: &Outer) -> Result<(), String> {
        let own = outer.with(layer);
        if !matches!(text(layer, "mode"), "" | "normal") {
            self.source.note("blend modes of layers are not taken over");
        }
        match text(layer, "type") {
            "group" => {
                for inner in list(layer, "layers") {
                    self.layer(inner, &own)?;
                }
                Ok(())
            }
            "tilelayer" => self.tiles(layer, &own),
            "objectgroup" => self.objects(layer, &own),
            "imagelayer" => {
                self.picture(layer, &own);
                Ok(())
            }
            other => {
                self.source.note(format!("layers of the kind `{other}` are not taken over"));
                Ok(())
            }
        }
    }

    fn add(&mut self, key: String, name: String, outer: &Outer, content: Content) {
        let (color, scroll) = (outer.color, outer.scroll);
        self.layers.push(Layer { key, name, color, scroll, content });
    }

    /// A tile layer becomes one map for each tileset that it uses.
    fn tiles(&mut self, layer: &Value, outer: &Outer) -> Result<(), String> {
        let name = text(layer, "name").to_owned();
        let mut found: BTreeMap<usize, BTreeMap<Cell, Placed>> = BTreeMap::new();
        let chunks = list(layer, "chunks");
        let pieces = if chunks.is_empty() { std::slice::from_ref(layer) } else { chunks };
        for piece in pieces {
            // A damaged size or place would move or empty the layer silently.
            let width =
                whole(piece, "width").ok_or_else(|| format!("the layer {name} has no width"))?;
            let height =
                whole(piece, "height").ok_or_else(|| format!("the layer {name} has no height"))?;
            let [left, top] = if chunks.is_empty() {
                [0, 0]
            } else {
                let x = whole(piece, "x").ok_or_else(|| format!("a chunk of {name} has no x"))?;
                let y = whole(piece, "y").ok_or_else(|| format!("a chunk of {name} has no y"))?;
                [x, y]
            };
            let sides = [width, height].map(|side| usize::try_from(side).ok());
            let cells =
                sides[0].zip(sides[1]).and_then(|(width, height)| width.checked_mul(height));
            let cells = cells.ok_or_else(|| format!("the layer {name} has no possible size"))?;
            // As far as cells of a map can lie.
            if [left, top].iter().any(|at| at.unsigned_abs() > 1 << 30) {
                return Err(format!("the layer {name} lies too far away"));
            }
            let tiles = match piece.get("data") {
                Some(Value::String(packed)) => {
                    unpack::tiles(packed, text(layer, "compression"), cells)?
                }
                Some(Value::Array(numbers)) => {
                    // A damaged tile would become tile 0 silently, and a too large one would
                    // be cut to fit.
                    let gid = |value: &Value| {
                        value
                            .as_u64()
                            .filter(|gid| *gid <= u64::from(u32::MAX))
                            .map(|gid| gid as u32)
                            .ok_or_else(|| format!("the layer {name} has a tile that is no number"))
                    };
                    numbers.iter().map(gid).collect::<Result<Vec<_>, String>>()?
                }
                _ => return Err(format!("the layer {name} has no tiles")),
            };
            if tiles.len() != cells {
                let found = tiles.len();
                return Err(format!("the layer {name} has {found} tiles for {width} x {height}"));
            }
            for (gid, at) in tiles.into_iter().zip(0..) {
                if gid & !FLAGS == 0 {
                    continue;
                }
                let Some((set, tile)) = self.sets.find(gid & !FLAGS) else {
                    self.source.note(format!("tiles of {name} that are in no tileset"));
                    continue;
                };
                let [flip, turns] = self.layout.turned(gid);
                let placed = Placed { tile, flip: flip == 1, turns };
                let cell = self.layout.cell(left + at % width, top + at / width);
                found.entry(self.sets.get(set).index).or_default().insert(cell, placed);
            }
        }
        let several = found.len() > 1;
        for (set, cells) in found {
            let set_name = self.source.tilesets[set].name.clone();
            let key = format!("layer:{}/{set_name}", whole(layer, "id").unwrap_or(0));
            let name = if several { format!("{name} ({set_name})") } else { name.clone() };
            let [x, y] = self.layout.place_of_map();
            let [right, down] = outer.offset.map(|pixels| pixels / self.layout.tile_width());
            let content = Content::Tiles(Tiles {
                tileset: set,
                grid: self.layout.grid(),
                place: [x + right, y - down],
                size: self.layout.cell_size(),
                cells,
            });
            self.add(key, name, outer, content);
        }
        Ok(())
    }

    fn objects(&mut self, layer: &Value, outer: &Outer) -> Result<(), String> {
        let id = whole(layer, "id").unwrap_or(0);
        let name = text(layer, "name").to_owned();
        let mut found = Vec::new();
        let mut templates: HashMap<PathBuf, Value> = HashMap::new();
        for object in list(layer, "objects") {
            let from = objects::Layered {
                layout: &self.layout,
                sets: &mut self.sets,
                folder: &self.folder,
                offset: outer.offset,
            };
            found.extend(from.object(object, &mut templates, &mut self.source)?);
        }
        self.add(format!("layer:{id}"), name, outer, Content::Objects(found));
        Ok(())
    }

    fn picture(&mut self, layer: &Value, outer: &Outer) {
        let file = text(layer, "image");
        if file.is_empty() {
            return;
        }
        let file = self.folder.join(file);
        let pixels = match super::picture::size_of(&file) {
            Ok(pixels) => pixels,
            Err(problem) => return self.source.note(problem),
        };
        let unit = self.layout.tile_width();
        let size = pixels.map(|side| f64::from(side) / unit);
        // Its top left corner is that of the map, moved by its offset.
        let [left, top] = self.layout.world(outer.offset);
        let place = [left + size[0] / 2.0, top - size[1] / 2.0];
        let repeat = [flag(layer, "repeatx", false), flag(layer, "repeaty", false)];
        let key = format!("layer:{}", whole(layer, "id").unwrap_or(0));
        let name = text(layer, "name").to_owned();
        self.add(key, name, outer, Content::Picture { file, place, size, repeat });
    }
}

/// Loads what a map names, seen from the folder of the file that names it.
fn load_beside(folder: &Path, file: &str) -> Result<(PathBuf, Value), String> {
    let path = folder.join(file);
    let value = load(&path)?;
    Ok((path, value))
}
