//! Lets an AI paint maps, read them, and say what the tiles of a picture are.

use std::collections::BTreeMap;
use std::fmt::Write;

use lindworm_document::{Change, Document};
use lindworm_world::{
    Cell, Cells, Color, Fx, Grid, Ground, Joints, Paint, Part, Sheet, Tile, TileForm, TileKind,
    is_clip_name, paint_while,
};
use serde::Deserialize;
use serde_json::Value;

use super::calls::Calls;
use super::edits::given;
use crate::brush::has_room;
use crate::layout::{self, Layout};
use crate::motions::{Motion, set_motion};

/// A larger map is only described.
const LARGEST_DRAWN: [i32; 2] = [200, 120];
/// The signs of kinds in a map, and then those of single tiles.
const KIND_SIGNS: &str = "#=%+*@&$";
const TILE_SIGNS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Painting {
    pub scene: Option<String>,
    pub object: String,
    /// The lower left cell.
    at: [i32; 2],
    size: Option<[i32; 2]>,
    #[serde(default, deserialize_with = "given")]
    tile: Option<Value>,
    /// From top to bottom, with one sign for each cell.
    #[serde(default)]
    cells: Vec<String>,
    #[serde(default)]
    legend: BTreeMap<char, Value>,
}

/// What changes about a kind of tiles.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KindEdit {
    /// The upper left tile of each layout.
    #[serde(default)]
    layouts: BTreeMap<String, i32>,
    /// `None` takes a tile out of the kind.
    #[serde(default)]
    tiles: BTreeMap<String, Option<String>>,
}

/// Rows from top to bottom. Nothing leaves a cell as it is.
type Pattern = Vec<Vec<Option<Paint>>>;

impl Painting {
    fn pattern(&self) -> Result<Pattern, String> {
        if let Some(tile) = &self.tile {
            if !self.cells.is_empty() {
                return Err("give either `tile` or `cells`".to_owned());
            }
            return Ok(vec![vec![Some(paint_of(tile)?)]]);
        }
        let mut signs = BTreeMap::from([(' ', None)]);
        for (sign, value) in &self.legend {
            signs.insert(*sign, Some(paint_of(value)?));
        }
        let cell = |sign: char| {
            let known = signs.get(&sign).cloned();
            known.ok_or_else(|| format!("the sign `{sign}` is not in the `legend`"))
        };
        let rows = self.cells.iter().map(|row| row.chars().map(cell).collect());
        let mut rows = rows.collect::<Result<Pattern, String>>()?;
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return Err("give a `tile` with a `size`, or `cells` with a `legend`".to_owned());
        }
        rows.iter_mut().for_each(|row| row.resize(width, None));
        Ok(rows)
    }

    /// Every cell with what goes into it. A pattern that is smaller than the area
    /// repeats, beginning at the upper left.
    fn paints<'a>(&self, pattern: &'a Pattern) -> Result<Vec<(Cell, &'a Paint)>, String> {
        let [width, height] = self.size.unwrap_or([pattern[0].len() as i32, pattern.len() as i32]);
        let low = Cell::new(self.at[0], self.at[1]);
        if width < 1 || height < 1 {
            return Err("the `size` has to be at least 1".to_owned());
        }
        let high = [low.x.checked_add(width - 1), low.y.checked_add(height - 1)];
        let is_possible = matches!(high, [Some(x), Some(y)] if Cells::is_possible(Cell::new(x, y)));
        if !is_possible || !Cells::is_possible(low) {
            return Err("this is too far away from the cell 0, 0".to_owned());
        }
        let mut paints = Vec::new();
        // A `size` of billions of cells can ask for more than the computer has.
        let cells = u64::from(width.unsigned_abs()) * u64::from(height.unsigned_abs());
        let room = usize::try_from(cells).ok().filter(|_| has_room(cells));
        if room.is_none_or(|cells| paints.try_reserve(cells).is_err()) {
            return Err(format!("there is not enough memory for {cells} cells"));
        }
        for (row, y) in pattern.iter().cycle().zip((0..height).rev()) {
            for (paint, x) in row.iter().cycle().zip(0..width) {
                paints.extend(paint.as_ref().map(|paint| (low.beside(x, y), paint)));
            }
        }
        Ok(paints)
    }
}

/// The name of a kind, a tile, or null for an empty cell.
fn paint_of(value: &Value) -> Result<Paint, String> {
    let paint = match value {
        Value::Null => Some(Paint::Nothing),
        Value::String(text) if is_clip_name(text) => Some(Paint::Kind(text.clone())),
        Value::String(text) => Tile::parse(text).map(Paint::Tile),
        Value::Number(number) => Tile::parse(&number.to_string()).map(Paint::Tile),
        _ => None,
    };
    paint.ok_or_else(|| {
        format!(
            "{value} is no tile. Use its number, text such as 7ft1, the name of a kind, or null"
        )
    })
}

/// Paints the map of an object. Returns what was done.
pub fn paint_map(
    document: &mut Document,
    id: u32,
    edit: &Painting,
    calls: &Calls,
) -> Result<String, String> {
    let object = document.scene().get(id).ok_or("there is no such object")?;
    let name = object.name.clone();
    let Some(part) = object.part("tiles") else {
        return Err(match &object.from {
            Some(from) => format!("{name} is a copy. Paint the map in its scene {from}"),
            None => format!("{name} has no `tiles`. Add that component with its picture first"),
        });
    };
    let (picture, mut cells) = map_of(part);
    let sheet = document.all().sheet(picture).cloned();
    let sheet = sheet.unwrap_or_else(|| Sheet::new(picture));
    let pattern = edit.pattern()?;
    for paint in pattern.iter().flatten().flatten() {
        if let Paint::Tile(tile) = paint
            && tile.number >= sheet.count()
        {
            return Err(format!(
                "there is no tile {}. `{picture}` is cut into {} tiles, counted from 0",
                tile.number,
                sheet.count()
            ));
        }
    }
    let paints = edit.paints(&pattern)?;
    let mut go_on = |done, all| calls.go_on(done, all, "cells");
    let painted = paint_while(&mut cells, Some(&sheet), &paints, &mut go_on);
    let is_done = painted.map_err(|kind| {
        let names: Vec<&str> = sheet.kinds.iter().map(|kind| kind.name.as_str()).collect();
        let has = if names.is_empty() { "none".to_owned() } else { names.join(", ") };
        format!("`{picture}` has no kind `{kind}` with tiles. It has: {has}")
    })?;
    if !is_done {
        return Err("given up".to_owned());
    }
    let value = Some(cells.write()).filter(|text| !text.is_empty());
    let (component, field) = ("tiles".to_owned(), "cells".to_owned());
    document.apply("Paint", [Change::SetField { object: id, component, field, value }]);
    Ok(format!("Painted {} cells of {name} ({id:08x})", paints.len()))
}

/// The picture of a map, and what is in its cells.
fn map_of(part: &Part) -> (&str, Cells) {
    let cells = part.field("cells").and_then(Cells::parse).unwrap_or_default();
    (part.field("picture").unwrap_or_default(), cells)
}

/// A map with one sign for each cell, and the legend to paint it again.
pub fn drawn(part: &Part, sheets: &[Sheet]) -> String {
    let (picture, cells) = map_of(part);
    let sheet = sheets.iter().find(|sheet| sheet.picture == picture);
    let Some([low, high]) = cells.bounds() else { return "empty".to_owned() };
    let size = [high.x - low.x + 1, high.y - low.y + 1];
    let mut text =
        format!("{} x {} cells, the lower left one is {}, {}", size[0], size[1], low.x, low.y);
    text.push_str(about_grid(sheet.map_or(Grid::Square, |sheet| sheet.grid)));
    if size[0] > LARGEST_DRAWN[0] || size[1] > LARGEST_DRAWN[1] {
        return text + ". Too large to draw here";
    }
    let mut legend: BTreeMap<char, Value> = BTreeMap::new();
    let mut rows = String::new();
    for y in (low.y..=high.y).rev() {
        rows.push('\n');
        for x in low.x..=high.x {
            let value = value_of(sheet, cells.get(Cell::new(x, y)));
            rows.push(sign_for(&mut legend, value));
        }
    }
    let legend = serde_json::to_string(&legend).unwrap_or_default();
    let _ = write!(text, ", legend {legend}{rows}");
    text
}

/// How the cells lie that are drawn as rows and columns of signs.
fn about_grid(grid: Grid) -> &'static str {
    match grid {
        Grid::Square => "",
        Grid::HexagonRows => {
            ", hexagons in rows, of which those with an odd y are half a cell further right"
        }
        Grid::HexagonColumns => {
            ", hexagons in columns, of which those with an odd x are half a cell further up"
        }
        Grid::Isometric => ", isometric, with x to the lower right and y to the upper right",
        Grid::IsometricRows => {
            ", isometric in rows, of which those with an odd y are half a cell further right"
        }
    }
}

/// Four numbers, or null for tiles that do not stick out of their cells.
pub fn ground_of(value: &Value) -> Result<Option<Ground>, String> {
    let wrong = || {
        "ground is null or four numbers of pixels: left, bottom, width and height".to_owned()
    };
    if value.is_null() {
        return Ok(None);
    }
    let mut numbers = Vec::new();
    for entry in value.as_array().ok_or_else(wrong)? {
        numbers.push(entry.as_i64().ok_or_else(wrong)?);
    }
    let words: Vec<String> = numbers.iter().map(i64::to_string).collect();
    let ground = Ground::parse(&words.join(" "));
    ground.map(Some).ok_or_else(wrong)
}

/// The reverse of [`paint_of`].
fn value_of(sheet: Option<&Sheet>, tile: Option<Tile>) -> Value {
    let Some(tile) = tile else { return Value::Null };
    if tile != Tile::new(tile.number) {
        return tile.write().into();
    }
    let kind = sheet.and_then(|sheet| sheet.kind_of(tile.number));
    kind.map_or_else(|| tile.number.into(), |kind| kind.name.as_str().into())
}

/// The sign that stands for this already, or a new one.
fn sign_for(legend: &mut BTreeMap<char, Value>, value: Value) -> char {
    if let Some((sign, _)) = legend.iter().find(|(_, known)| **known == value) {
        return *sign;
    }
    let signs = match &value {
        Value::Null => ".",
        Value::String(name) if is_clip_name(name) => KIND_SIGNS,
        _ => TILE_SIGNS,
    };
    // There are more tiles than signs. This one then is not in the legend.
    let Some(sign) = signs.chars().find(|sign| !legend.contains_key(sign)) else { return '?' };
    legend.insert(sign, value);
    sign
}

/// Such as `full` with `0-3 7`. The form `none` takes the solid part away.
pub fn change_solid(sheet: &mut Sheet, solid: &BTreeMap<String, String>) -> Result<(), String> {
    for (name, tiles) in solid {
        let form = TileForm::named(name);
        if form.is_none() && name != "none" {
            let names: Vec<&str> = TileForm::all().map(TileForm::name).collect();
            return Err(format!("`{name}` is no solid form. Use none, {}", names.join(", ")));
        }
        // A mark can be on a tile that a new cut no longer has, and has to go away.
        let count = if form.is_some() { sheet.count() } else { MOST_TILES };
        for tile in numbers(count, tiles)? {
            match form {
                Some(form) => sheet.forms.insert(tile, form),
                None => sheet.forms.remove(&tile),
            };
        }
    }
    Ok(())
}

/// All tiles that stay visible on a map that is drawn far out, such as `0-3 7`. An empty text
/// takes all of them away.
pub fn change_important(sheet: &mut Sheet, tiles: &str) -> Result<(), String> {
    sheet.important = numbers(sheet.count(), tiles)?.into_iter().collect();
    Ok(())
}

/// Such as `8a5a2b` with `0-3 7`: the color of these tiles far out. `none` takes it away.
pub fn change_map_colors(
    sheet: &mut Sheet,
    colors: &BTreeMap<String, String>,
) -> Result<(), String> {
    for (color, tiles) in colors {
        let is_none = color == "none";
        let color = Color::parse(color);
        if color.is_none() && !is_none {
            return Err("`map_colors` takes colors such as 8a5a2b, and none".to_owned());
        }
        // As with solid parts, a color can be left on a tile that no longer exists.
        let count = if color.is_some() { sheet.count() } else { MOST_TILES };
        for tile in numbers(count, tiles)? {
            match color {
                Some(color) => sheet.map_colors.insert(tile, color),
                None => sheet.map_colors.remove(&tile),
            };
        }
    }
    Ok(())
}

/// More tiles than any picture can be cut into.
const MOST_TILES: i32 = Sheet::MOST * Sheet::MOST;

/// Tiles of a picture that is cut into `count`, such as `0-3 7`.
fn numbers(count: i32, text: &str) -> Result<Vec<i32>, String> {
    let mut found = Vec::new();
    for word in text.split([' ', ',']).filter(|word| !word.is_empty()) {
        let (first, last) = word.split_once('-').unwrap_or((word, word));
        let (first, last) = (tile_number(count, first)?, tile_number(count, last)?);
        if first > last {
            return Err(format!("`{word}` goes down from {first} to {last}"));
        }
        found.extend(first..=last);
    }
    Ok(found)
}

fn tile_number(count: i32, text: &str) -> Result<i32, String> {
    let number = text.parse().ok().filter(|number| (0..count).contains(number));
    number.ok_or_else(|| format!("`{text}` is no tile from 0 to {}", count - 1))
}

/// `None` removes the kind. Its tiles stay in the picture and in the maps.
pub fn change_kind(sheet: &mut Sheet, name: &str, edit: Option<KindEdit>) -> Result<(), String> {
    let Some(edit) = edit else {
        sheet.kinds.retain(|kind| kind.name != name);
        return Ok(());
    };
    if !is_clip_name(name) {
        return Err(format!("`{name}` is no name for a kind. Use one such as wall"));
    }
    let known = sheet.kinds.iter().position(|kind| kind.name == name);
    let kind = known.unwrap_or(sheet.kinds.len());
    if known.is_none() {
        sheet.kinds.push(TileKind { name: name.to_owned(), tiles: Vec::new() });
    }
    for (name, first) in &edit.layouts {
        let layout = Layout::ALL.into_iter().find(|layout| layout.name() == name);
        let layout = layout.filter(|layout| layout.fits(sheet));
        let layout = layout.ok_or_else(|| format!("there is no layout `{name}` that fits"))?;
        tile_number(sheet.count(), &first.to_string())?;
        for (tile, joints) in layout.tiles(sheet, *first) {
            layout::set_joints(sheet, kind, tile, joints);
        }
    }
    for (tile, joints) in &edit.tiles {
        let Some(joints) = joints else {
            // Also one that a new cut no longer has.
            layout::remove(sheet, tile_number(MOST_TILES, tile)?);
            continue;
        };
        let tile = tile_number(sheet.count(), tile)?;
        let joints = Joints::parse(joints);
        let joints = joints.ok_or("a tile of a kind needs nine signs, such as `... ### ###`")?;
        layout::set_joints(sheet, kind, tile, joints);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionEdit {
    frames: i32,
    step: Option<i32>,
    speed: Option<f32>,
}

/// `None` lets the tiles stand still. Look for missing frames once all of them are changed.
pub fn change_motion(
    sheet: &mut Sheet,
    tiles: &str,
    edit: Option<&MotionEdit>,
) -> Result<(), String> {
    let Some(MotionEdit { frames, step, speed }) = edit else {
        // Also those that a new cut no longer has.
        set_motion(sheet, numbers(MOST_TILES, tiles)?, None);
        return Ok(());
    };
    let in_range = |number: &i32| (1..=MOST_TILES).contains(number);
    let frames = Some(*frames).filter(in_range).ok_or("`frames` is a number from 1")?;
    let step = Some(step.unwrap_or(1)).filter(in_range).ok_or("`step` is a number from 1")?;
    let speed = Fx::parse(&speed.unwrap_or(8.0).to_string()).filter(|speed| *speed >= Fx::ZERO);
    let speed = speed.ok_or("`speed` is a number from 0")?;
    set_motion(sheet, numbers(sheet.count(), tiles)?, Some(Motion { frames, step, speed }));
    Ok(())
}

/// Such as `, grid isometric, solid full 0-55, kind wall 0-55`.
pub fn about_tiles(sheet: &Sheet) -> String {
    let mut about = String::new();
    // The file has the shortest way to write this.
    for line in sheet.write().lines().filter(|line| {
        let starts = ["grid ", "ground ", "solid ", "moving ", "important ", "map_color "];
        starts.iter().any(|start| line.starts_with(start))
    }) {
        let _ = write!(about, ", {line}");
    }
    for kind in &sheet.kinds {
        let _ = write!(about, ", kind {} ({} tiles)", kind.name, kind.tiles.len());
    }
    about
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Scene, SceneObject};
    use serde_json::json;

    use super::*;

    /// A map without cells, and a picture of 4 x 4 tiles with walls.
    fn document() -> Document {
        let mut sheet = Sheet { columns: 4, rows: 4, ..Sheet::new("land.png") };
        let edit = serde_json::from_value(json!({ "layouts": { "3x3": 0 } })).unwrap();
        change_kind(&mut sheet, "wall", Some(edit)).unwrap();
        let fields = vec![("picture".to_owned(), "land.png".to_owned())];
        let parts = vec![Part { component: "tiles".to_owned(), fields }];
        let object = SceneObject { id: 1, name: "Map".to_owned(), from: None, parent: None, parts };
        Document::new(Scene { objects: vec![object], sheets: vec![sheet], ..Scene::default() })
    }

    fn painted(document: &mut Document, edit: Value) -> Result<String, String> {
        let edit = serde_json::from_value(edit).map_err(|error| error.to_string())?;
        paint_map(document, 1, &edit, &Calls::default())?;
        let part = document.scene().get(1).and_then(|object| object.part("tiles")).unwrap();
        Ok(drawn(part, &document.all().sheets))
    }

    #[test]
    fn a_map_is_drawn_the_way_it_was_painted() {
        let mut document = document();
        let rows = json!(["###..", "###ab", "###.a"]);
        let legend = json!({ "#": "wall", "a": 12, "b": "13ft1", ".": null });
        let first = json!({ "object": "Map", "at": [-2, 4], "cells": rows, "legend": legend });
        let text = painted(&mut document, first).unwrap();
        let legend = r##"{"#":"wall",".":null,"a":12,"b":"13ft1"}"##;
        let wanted = format!(
            "5 x 3 cells, the lower left one is -2, 4, legend {legend}\n###..\n###ab\n###.a"
        );
        assert_eq!(text, wanted);
        // The wall found its edges.
        let part = document.scene().get(1).unwrap().part("tiles").unwrap();
        assert_eq!(
            part.field("cells"),
            Some("\n-2 6 0 1 2\n-2 5 4 5 6 12 13ft1\n-2 4 8 9 10 . 12")
        );

        // A space leaves what is there, and a pattern repeats from the upper left.
        let more = json!({ "object": "Map", "at": [1, 4], "size": [2, 3], "cells": ["c ", " c"],
            "legend": { "c": 14 } });
        let text = painted(&mut document, more).unwrap();
        assert!(
            text.ends_with("{\"#\":\"wall\",\".\":null,\"a\":14,\"b\":12}\n###a.\n###ba\n###ab"),
            "{text}"
        );
        let all = json!({ "object": "Map", "at": [-2, 4], "size": [5, 3], "tile": null });
        assert_eq!(painted(&mut document, all).unwrap(), "empty");
    }

    #[test]
    fn a_map_says_how_its_cells_lie() {
        let mut sheet = document().all().sheets[0].clone();
        sheet.grid = Grid::HexagonRows;
        sheet.ground = ground_of(&json!([0, -2, 32, 16])).unwrap();
        assert!(about_tiles(&sheet).starts_with(", grid hexagon-rows, ground 0 -2 32 16, kind"));
        assert_eq!(ground_of(&json!(null)), Ok(None));
        for wrong in [
            json!([1, 2, 3]),
            json!([0, 0, 0, 4]),
            json!("0 0 1 1"),
            json!([1, 2, 3, 4, 5]),
            json!([0, -2, 32, 16, "junk"]),
            json!([0, -2, 32, 16, 2.5]),
        ] {
            assert!(ground_of(&wrong).is_err(), "{wrong}");
        }
        let fields = [("picture", "land.png"), ("cells", "0 0 12 13")];
        let fields = fields.map(|(name, value)| (name.to_owned(), value.to_owned())).to_vec();
        let part = Part { component: "tiles".to_owned(), fields };
        let text = drawn(&part, &[sheet]);
        assert!(
            text.contains("those with an odd y are half a cell further right, legend"),
            "{text}"
        );
    }

    #[test]
    fn what_cannot_be_painted_is_told() {
        let mut document = document();
        let mut problem = |edit: Value| {
            let mut whole = json!({ "object": "Map", "at": [0, 0] });
            whole.as_object_mut().unwrap().extend(edit.as_object().unwrap().clone());
            painted(&mut document, whole).unwrap_err()
        };
        for (edit, wanted) in [
            (json!({ "tile": 16 }), "`land.png` is cut into 16 tiles"),
            (json!({ "tile": "lake" }), "no kind `lake` with tiles. It has: wall"),
            (json!({ "tile": 1.5 }), "1.5 is no tile"),
            (json!({ "cells": ["#"] }), "the sign `#` is not in the `legend`"),
            (json!({}), "give a `tile` with a `size`, or `cells`"),
            (json!({ "size": [3, 3] }), "give a `tile` with a `size`, or `cells`"),
            (json!({ "tile": 1, "size": [0, 3] }), "the `size` has to be"),
            (
                json!({ "tile": 1, "size": [100_000, 100_000] }),
                "not enough memory for 10000000000 cells",
            ),
            (json!({ "tile": 1, "at": [i32::MAX, 0], "size": [2, 1] }), "too far away"),
        ] {
            let problem = problem(edit);
            assert!(problem.contains(wanted), "{problem}");
        }
    }

    #[test]
    fn tiles_of_a_picture_are_marked() {
        let mut sheet = document().all().sheets[0].clone();
        let solid = |full: &str, none: &str| {
            BTreeMap::from([("full", full), ("none", none)].map(|(a, b)| (a.into(), b.into())))
        };
        change_solid(&mut sheet, &solid("0-10", "3, 7")).unwrap();
        assert_eq!(about_tiles(&sheet), ", solid full 0-2 4-6 8-10, kind wall (9 tiles)");
        assert!(change_solid(&mut sheet, &solid("16", "")).unwrap_err().contains("from 0 to 15"));
        let edit = json!({ "tiles": { "3": "... .#. ...", "0": null } });
        change_kind(&mut sheet, "wall", serde_json::from_value(edit).unwrap()).unwrap();
        let kind = &sheet.kinds[0];
        assert_eq!((kind.joints(3), kind.joints(0)), (Some(Joints(0)), None));
        change_kind(&mut sheet, "wall", None).unwrap();
        assert!(sheet.kinds.is_empty());
    }

    #[test]
    fn a_range_that_goes_down_is_said() {
        assert_eq!(numbers(16, "3-7 9"), Ok(vec![3, 4, 5, 6, 7, 9]));
        let error = numbers(16, "7-3").unwrap_err();
        assert!(error.contains("goes down"), "{error}");
        assert!(numbers(16, "3-7-1").is_err(), "two dashes are no range");
    }
}
