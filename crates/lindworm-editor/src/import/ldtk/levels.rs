//! One level of LDtk and its layers.

use std::collections::{BTreeMap, HashMap};

use lindworm_world::{Cell, Grid};
use serde_json::Value;

use super::{Reading, Use};
use crate::import::model::{
    Content, Field, Layer, Map, Object, Outline, Placed, Tiles, color_with_alpha_first, flag, list,
    number, text, whole,
};

/// Where one layer of a level is.
#[derive(Clone, Copy)]
struct Level {
    /// In pixels.
    height: f64,
    unit: f64,
    offset: [f64; 2],
    grid: i64,
    rows: i64,
}

impl Level {
    /// A place in pixels of the layer, in the world.
    fn world(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let right = (x + self.offset[0]) / self.unit;
        [right, (self.height - y - self.offset[1]) / self.unit]
    }

    /// The cell that is so many cells from the left and from the top.
    fn cell(&self, column: i64, row: i64) -> Cell {
        let within = |at: i64| at.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        Cell::new(within(column), within(self.rows - 1 - row))
    }

    /// The object of a map with the cells of the layer.
    fn tiles(&self, tileset: usize, cells: BTreeMap<Cell, Placed>) -> Content {
        let side = self.grid as f64 / self.unit;
        let place = self.world([0.0, (self.rows * self.grid) as f64]);
        Content::Tiles(Tiles { tileset, grid: Grid::Square, place, size: [side, side], cells })
    }
}

impl Reading {
    pub(super) fn level(&mut self, name: &str, level: &Value) -> Result<Map, String> {
        let height = number(level, "pxHei").unwrap_or(0.0);
        if level.get("bgRelPath").is_some_and(|path| !path.is_null()) {
            self.source.note("background pictures of levels are not taken over");
        }
        if !list(level, "fieldInstances").is_empty() {
            self.source.note("fields of levels are not taken over");
        }
        let layers = level.get("layerInstances").and_then(Value::as_array);
        let layers = layers.ok_or_else(|| format!("the level {name} has no layers"))?;
        let mut map = Map { name: name.to_owned(), layers: Vec::new() };
        // LDtk names the one on top first.
        for layer in layers.iter().rev() {
            self.layer(&mut map, height, layer);
        }
        Ok(map)
    }

    fn layer(&mut self, map: &mut Map, height: f64, layer: &Value) {
        let grid = whole(layer, "__gridSize").unwrap_or(16).max(1);
        let at = Level {
            height,
            unit: self.unit,
            offset: [
                number(layer, "__pxTotalOffsetX").unwrap_or(0.0),
                number(layer, "__pxTotalOffsetY").unwrap_or(0.0),
            ],
            grid,
            rows: whole(layer, "__cHei").unwrap_or(0),
        };
        let opacity = number(layer, "__opacity").unwrap_or(1.0).clamp(0.0, 1.0);
        let is_shown = flag(layer, "visible", true);
        let alpha = if is_shown { (opacity * 255.0).round() as u8 } else { 0 };
        let color = [255, 255, 255, alpha];
        let definition = whole(layer, "layerDefUid").unwrap_or(0);
        let name = text(layer, "__identifier").to_owned();
        let add = |map: &mut Map, key: String, name: String, color: [u8; 4], content: Content| {
            map.layers.push(Layer { key, name, color, scroll: [1.0; 2], content });
        };
        if text(layer, "__type") == "Entities" {
            let entities = list(layer, "entityInstances").iter();
            let objects = entities.filter_map(|entity| self.entity(at, entity, alpha)).collect();
            add(map, format!("layer:{definition}"), name, color, Content::Objects(objects));
            return;
        }
        let drawn = [list(layer, "gridTiles"), list(layer, "autoLayerTiles")].concat();
        // The values come below what is drawn of them, which hides them.
        let values = list(layer, "intGridCsv");
        if values.iter().any(|value| value.as_i64().is_some_and(|value| value > 0)) {
            let columns = whole(layer, "__cWid").unwrap_or(0).max(1);
            let cells = values.iter().zip(0_i64..).filter_map(|(value, index)| {
                let tile = i32::try_from(value.as_i64()?).ok().filter(|value| *value > 0)?;
                let cell = at.cell(index % columns, index / columns);
                Some((cell, Placed { tile, flip: false, turns: 0 }))
            });
            let cells = cells.collect();
            let tileset = self.values(definition, grid);
            let shown = if drawn.is_empty() { color } else { [255, 255, 255, 0] };
            let content = at.tiles(tileset, cells);
            add(
                map,
                format!("layer:{definition}/values"),
                format!("{name} values"),
                shown,
                content,
            );
        }
        if drawn.is_empty() {
            return;
        }
        let tileset =
            whole(layer, "overrideTilesetUid").or_else(|| whole(layer, "__tilesetDefUid"));
        let Some(tileset) = tileset else { return };
        let (used, stacks) = self.stacks(at, tileset, definition, &drawn);
        let Some(set) = self.tileset(used) else { return };
        let several = stacks.len() > 1;
        for (cells, number) in stacks.into_iter().zip(1..) {
            let name = if several { format!("{name} {number}") } else { name.clone() };
            let key = format!("layer:{definition}/tiles:{number}");
            add(map, key, name, color, at.tiles(set, cells));
        }
    }

    /// The tiles of a layer. Where several are in one cell, each further one goes into a
    /// map of its own above.
    fn stacks(
        &mut self,
        at: Level,
        tileset: i64,
        definition: i64,
        drawn: &[Value],
    ) -> (Use, Vec<BTreeMap<Cell, Placed>>) {
        let layer = self.definition("layers", definition);
        let pivot = ["tilePivotX", "tilePivotY"]
            .map(|key| layer.and_then(|layer| number(layer, key)).unwrap_or(0.0));
        let tile = self.definition("tilesets", tileset).and_then(|set| whole(set, "tileGridSize"));
        let out = (tile.unwrap_or(at.grid).saturating_sub(at.grid)) as f64;
        let used = (
            tileset,
            at.grid,
            [(out * pivot[0]).round() as i64, (out * (1.0 - pivot[1])).round() as i64],
        );
        let mut stacks: Vec<BTreeMap<Cell, Placed>> = Vec::new();
        let mut depth: HashMap<Cell, usize> = HashMap::new();
        for drawn in drawn {
            let [Some(x), Some(y)] = [0, 1].map(|axis| drawn["px"][axis].as_f64()) else {
                continue;
            };
            let along = |pixels: f64, pivot: f64| ((pixels + out * pivot) / at.grid as f64).round();
            let cell = at.cell(along(x, pivot[0]) as i64, along(y, pivot[1]) as i64);
            let Some(tile) = whole(drawn, "t").and_then(|tile| i32::try_from(tile).ok()) else {
                continue;
            };
            match number(drawn, "a") {
                Some(alpha) if alpha <= 0.0 => continue,
                Some(alpha) if alpha < 1.0 => {
                    self.source.note("tiles that are partly see-through are shown in full");
                }
                _ => {}
            }
            // Bit 0 mirrors to the sides, bit 1 up and down.
            let [flip, turns] = match whole(drawn, "f").unwrap_or(0) & 3 {
                1 => [1, 0],
                2 => [1, 2],
                3 => [0, 2],
                _ => [0, 0],
            };
            let stack = depth.entry(cell).or_default();
            if stacks.len() <= *stack {
                stacks.push(BTreeMap::new());
            }
            stacks[*stack].insert(cell, Placed { tile, flip: flip == 1, turns });
            *stack += 1;
        }
        (used, stacks)
    }

    fn entity(&mut self, at: Level, entity: &Value, alpha: u8) -> Option<Object> {
        let identifier = text(entity, "__identifier").to_owned();
        let [x, y] = [0, 1].map(|axis| entity["px"][axis].as_f64().unwrap_or(0.0));
        let [width, height] = ["width", "height"].map(|key| number(entity, key).unwrap_or(0.0));
        // Its place is that of its pivot.
        let pivot = [0, 1].map(|axis| entity["__pivot"][axis].as_f64().unwrap_or(0.0));
        let middle = [x + (0.5 - pivot[0]) * width, y + (0.5 - pivot[1]) * height];
        let definition = whole(entity, "defUid").and_then(|id| self.definition("entities", id));
        let resizable = definition.is_some_and(|definition| {
            flag(definition, "resizableX", false) || flag(definition, "resizableY", false)
        });
        let mut fields = Vec::new();
        for field in list(entity, "fieldInstances") {
            self.field(&mut fields, at, field);
        }
        let solid =
            fields.iter().any(|(name, value)| name == "solid" && *value == Field::Flag(true));
        Some(Object {
            key: format!("entity:{}", text(entity, "iid")),
            name: identifier.clone(),
            class: identifier,
            place: at.world(middle),
            angle: 0.0,
            form: Outline::Box([width / self.unit, height / self.unit]),
            fields,
            solid,
            resizable,
            color: [255, 255, 255, alpha],
        })
    }

    fn field(&mut self, fields: &mut Vec<(String, Field)>, at: Level, field: &Value) {
        let name = text(field, "__identifier").to_owned();
        let kind = text(field, "__type");
        let value = &field["__value"];
        // The middle of a cell of the grid.
        let point = |point: &Value| {
            let cell = |key: &str| number(point, key).map(|cell| (cell + 0.5) * at.grid as f64);
            Some(at.world([cell("cx")?, cell("cy")?]))
        };
        let single = |kind: &str, value: &Value| {
            Some(match value {
                Value::Bool(flag) => Field::Flag(*flag),
                Value::Number(number) if kind == "Int" => Field::Whole(number.as_i64()?),
                Value::Number(number) => Field::Number(number.as_f64()?),
                Value::String(text) if kind == "Color" => {
                    Field::Color(color_with_alpha_first(text)?)
                }
                Value::String(text) => Field::Text(text.clone()),
                Value::Object(_) if kind == "Point" => Field::Point(point(value)?),
                Value::Object(found) => {
                    Field::Object(format!("entity:{}", found.get("entityIid")?.as_str()?))
                }
                _ => return None,
            })
        };
        let found = match (value, kind.strip_prefix("Array<")) {
            (Value::Array(values), Some("Point>")) => {
                Some(Field::Points(values.iter().filter_map(point).collect()))
            }
            (Value::Array(values), _) => {
                let words = values.iter().filter_map(|value| match value {
                    Value::String(word) => Some(word.clone()),
                    Value::Number(number) => Some(number.to_string()),
                    Value::Bool(flag) => Some(flag.to_string()),
                    _ => None,
                });
                let words: Vec<String> = words.collect();
                if words.len() < values.len() {
                    self.source.note(format!("the lists of {name} cannot be taken over"));
                }
                Some(Field::Text(words.join(", ")))
            }
            (value, _) => single(kind, value),
        };
        fields.extend(found.map(|found| (name, found)));
    }
}
