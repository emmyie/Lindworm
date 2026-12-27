//! The objects of a map of Tiled.
//!
//! Tiled gives the top left corner of a box and turns it around that, clockwise. Ours are
//! at their middle and turn counterclockwise. In isometric maps, a box is a diamond-like
//! shape on the screen, which is given to Lindworm as a free form.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::layout::Layout;
use super::tileset::Sets;
use super::{FLAGS, load_beside};
use crate::import::model::{
    Field, Object, Outline, Placed, Source, color_with_alpha_first, flag, list, number, text, whole,
};

/// What a layer of objects brings for its objects.
pub struct Layered<'a> {
    pub layout: &'a Layout,
    pub sets: &'a mut Sets,
    pub folder: &'a Path,
    /// In pixels of the screen.
    pub offset: [f64; 2],
}

/// The tile of a tile object: its tileset among the [`Sets`], its number there and its
/// flags.
type Shown = (usize, i32, u32);

impl Layered<'_> {
    pub fn object(
        mut self,
        object: &Value,
        templates: &mut HashMap<PathBuf, Value>,
        source: &mut Source,
    ) -> Result<Option<Object>, String> {
        let (values, shown) = self.complete(object, templates, source)?;
        let id = whole(&values, "id").unwrap_or(0);
        let mut class = [text(&values, "type"), text(&values, "class")]
            .into_iter()
            .find(|class| !class.is_empty())
            .unwrap_or_default()
            .to_owned();
        let mut properties = list(&values, "properties").to_vec();
        if let Some((set, tile, _)) = shown {
            let set = self.sets.get(set);
            if class.is_empty() {
                class = set.classes.get(&tile).cloned().unwrap_or_default();
            }
            properties =
                merged(set.properties.get(&tile).cloned().unwrap_or_default(), &properties);
        }
        let mut fields = Vec::new();
        for property in &properties {
            add_field(
                &mut fields,
                text(property, "name"),
                text(property, "type"),
                &property["value"],
            );
        }
        let solid = class.eq_ignore_ascii_case("solid")
            || fields.iter().any(|(name, value)| name == "solid" && *value == Field::Flag(true));
        let shape = self.shape(&values, shown, source);
        let Some(Shape { place, angle, form, mut color }) = shape else { return Ok(None) };
        if !flag(&values, "visible", true) {
            color[3] = 0;
        }
        Ok(Some(Object {
            key: format!("object:{id}"),
            name: text(&values, "name").to_owned(),
            class,
            place,
            angle,
            form,
            fields,
            solid,
            resizable: true,
            color,
        }))
    }

    /// The object with what its template says, and its tile.
    fn complete(
        &mut self,
        object: &Value,
        templates: &mut HashMap<PathBuf, Value>,
        source: &mut Source,
    ) -> Result<(Value, Option<Shown>), String> {
        let gid = |value: &Value| whole(value, "gid").map(|gid| gid as u32);
        let own = |sets: &Sets, gid: u32| {
            sets.find(gid & !FLAGS).map(|(set, tile)| (set, tile, gid & FLAGS))
        };
        let Some(file) = object.get("template").and_then(Value::as_str) else {
            let shown = gid(object).and_then(|gid| own(self.sets, gid));
            return Ok((object.clone(), shown));
        };
        let path = self.folder.join(file);
        if !templates.contains_key(&path) {
            let (_, template) = load_beside(self.folder, file)?;
            templates.insert(path.clone(), template);
        }
        let template = &templates[&path];
        let mut values = template["object"].as_object().cloned().unwrap_or_default();
        for (key, value) in object.as_object().into_iter().flatten() {
            if key == "properties" {
                let base = values.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
                let over = value.as_array().map_or(&[][..], Vec::as_slice);
                values.insert(key.clone(), merged(base, over).into());
            } else {
                values.insert(key.clone(), value.clone());
            }
        }
        let shown = match (gid(object), gid(&template["object"])) {
            (Some(gid), _) => own(self.sets, gid),
            (None, Some(gid)) => {
                let tileset = &template["tileset"];
                let folder = path.parent().unwrap_or(self.folder);
                // Never found for the layers of the map, which count differently.
                let set = self.sets.add(i64::MAX, tileset, folder, self.layout, source)?;
                let tile = i64::from(gid & !FLAGS) - whole(tileset, "firstgid").unwrap_or(1);
                let tile = i32::try_from(tile).ok().filter(|tile| *tile >= 0);
                tile.map(|tile| (set, tile, gid & FLAGS))
            }
            (None, None) => None,
        };
        Ok((Value::from(values), shown))
    }

    fn shape(&self, values: &Value, shown: Option<Shown>, source: &mut Source) -> Option<Shape> {
        let [x, y, width, height] =
            ["x", "y", "width", "height"].map(|key| number(values, key).unwrap_or(0.0));
        let clockwise = number(values, "rotation").unwrap_or(0.0);
        let drawn = Drawn { layout: self.layout, anchor: [x, y], clockwise, offset: self.offset };
        let unit = self.layout.tile_width();
        let mut shape = Shape {
            place: drawn.world([0.0, 0.0]),
            angle: 0.0,
            form: Outline::Point,
            color: WHITE,
        };
        if let Some((set, tile, flags)) = shown {
            let size = [width, height];
            return Some(self.tile_shape(drawn, (set, tile, flags), size, shape));
        }
        if let Some(found) = values.get("text") {
            return Some(text_shape(drawn, found, [width, height], unit, source));
        }
        if let Some((points, is_closed)) = ["polygon", "polyline"]
            .iter()
            .find_map(|key| Some((values.get(*key)?.as_array()?, *key == "polygon")))
        {
            let at = |point: &Value| {
                let [px, py] = ["x", "y"].map(|key| number(point, key).unwrap_or(0.0));
                drawn.relative([px, py], shape.place)
            };
            let points = points.iter().map(at).collect();
            shape.form = if is_closed { Outline::Polygon(points) } else { Outline::Line(points) };
            return Some(shape);
        }
        if flag(values, "point", false) || width <= 0.0 && height <= 0.0 {
            return Some(shape);
        }
        shape.place = drawn.world([width / 2.0, height / 2.0]);
        let is_round = flag(values, "ellipse", false) || flag(values, "capsule", false);
        if self.layout.is_isometric() {
            let corners = if is_round {
                let around = (0..12).map(|step| f64::from(step) / 12.0 * std::f64::consts::TAU);
                let at = |angle: f64| {
                    [width / 2.0 * (1.0 + angle.cos()), height / 2.0 * (1.0 + angle.sin())]
                };
                around.map(at).collect()
            } else {
                vec![[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]]
            };
            let points = corners.into_iter().map(|at| drawn.relative(at, shape.place));
            shape.form = Outline::Polygon(points.collect());
            return Some(shape);
        }
        let size = [width / unit, height / unit];
        shape.angle = -clockwise;
        shape.form = if flag(values, "ellipse", false) {
            Outline::Ellipse(size)
        } else if flag(values, "capsule", false) {
            Outline::Capsule(size)
        } else {
            Outline::Box(size)
        };
        Some(shape)
    }

    /// A tile object stands upright on the screen, with a part of it at its place.
    fn tile_shape(
        &self,
        drawn: Drawn,
        (set, tile, flags): Shown,
        [width, height]: [f64; 2],
        mut shape: Shape,
    ) -> Shape {
        let set = self.sets.get(set);
        let [width, height] = [(width, set.frame[0]), (height, set.frame[1])]
            .map(|(side, frame)| if side > 0.0 { side } else { frame });
        let default = if self.layout.is_isometric() { "bottom" } else { "bottomleft" };
        let alignment = match set.alignment.as_str() {
            "" | "unspecified" => default,
            named => named,
        };
        let along = if alignment.ends_with("left") {
            0.0
        } else if alignment.ends_with("right") {
            1.0
        } else {
            0.5
        };
        let down = if alignment.starts_with("top") {
            0.0
        } else if alignment.starts_with("bottom") {
            1.0
        } else {
            0.5
        };
        // The offset of the tileset counts in pixels of the frame.
        let shift = [set.offset[0] * width / set.frame[0], set.offset[1] * height / set.frame[1]];
        let middle = [(0.5 - along) * width + shift[0], (0.5 - down) * height + shift[1]];
        shape.place = drawn.upright(middle);
        let [flip, turns] = self.layout.turned(flags);
        let step = if self.layout.grid().is_hexagon() { 60.0 } else { 90.0 };
        shape.angle = f64::from(turns) * step - drawn.clockwise;
        let unit = self.layout.tile_width();
        shape.form = Outline::Tile {
            tileset: set.index,
            placed: Placed { tile, flip: flip == 1, turns: 0 },
            size: [width / unit, height / unit],
        };
        shape
    }
}

const WHITE: [u8; 4] = [255; 4];

struct Shape {
    place: [f64; 2],
    angle: f64,
    form: Outline,
    color: [u8; 4],
}

/// Where the parts of one object are.
#[derive(Clone, Copy)]
struct Drawn<'a> {
    layout: &'a Layout,
    /// The place of the object in pixels of the map.
    anchor: [f64; 2],
    clockwise: f64,
    offset: [f64; 2],
}

impl Drawn<'_> {
    /// A step on the screen from the place of the object, turned around it.
    fn upright(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let (sin, cos) = self.clockwise.to_radians().sin_cos();
        let [left, top] = self.layout.on_screen(self.anchor);
        let turned = [x * cos - y * sin, x * sin + y * cos];
        self.layout.world([left + turned[0] + self.offset[0], top + turned[1] + self.offset[1]])
    }

    /// A step from the place of the object as Tiled counts it, in the world.
    fn world(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let from = self.layout.on_screen(self.anchor);
        let to = self.layout.on_screen([self.anchor[0] + x, self.anchor[1] + y]);
        self.upright([to[0] - from[0], to[1] - from[1]])
    }

    fn relative(&self, step: [f64; 2], place: [f64; 2]) -> [f64; 2] {
        let at = self.world(step);
        [at[0] - place[0], at[1] - place[1]]
    }
}

fn text_shape(
    drawn: Drawn,
    found: &Value,
    [width, height]: [f64; 2],
    unit: f64,
    source: &mut Source,
) -> Shape {
    let (along, align) = match text(found, "halign") {
        "center" => (0.5, "Center"),
        "right" => (1.0, "Right"),
        other => {
            if other == "justify" {
                source.note("justified texts are aligned to the left");
            }
            (0.0, "Left")
        }
    };
    let (down, vertical) = match text(found, "valign") {
        "center" => (0.5, "Middle"),
        "bottom" => (1.0, "Bottom"),
        _ => (0.0, "Top"),
    };
    // The height of a capital letter is about 0.7 of the size of a font.
    let letters = number(found, "pixelsize").unwrap_or(16.0) * 0.7;
    if !text(found, "fontfamily").is_empty() {
        source.note("fonts of texts are not taken over: give the text a font in Lindworm");
    }
    Shape {
        place: drawn.world([along * width, down * height]),
        angle: -drawn.clockwise,
        form: Outline::Text {
            text: text(found, "text").to_owned(),
            height: letters / unit,
            width: if flag(found, "wrap", false) { width / unit } else { 0.0 },
            align,
            vertical,
        },
        color: color_with_alpha_first(text(found, "color")).unwrap_or([0, 0, 0, 255]),
    }
}

/// The properties of a base, with those of another in place of the ones with their names.
fn merged(mut base: Vec<Value>, over: &[Value]) -> Vec<Value> {
    for property in over {
        match base.iter_mut().find(|old| old["name"] == property["name"]) {
            Some(old) => *old = property.clone(),
            None => base.push(property.clone()),
        }
    }
    base
}

/// The members of a class are named after it and after themselves.
fn add_field(fields: &mut Vec<(String, Field)>, name: &str, kind: &str, value: &Value) {
    if let Value::Object(members) = value {
        add_members(fields, name, members);
        return;
    }
    let field = match (kind, value) {
        ("object", _) => match value.as_i64() {
            Some(0) | None => return,
            Some(id) => Field::Object(format!("object:{id}")),
        },
        ("color", _) => match value.as_str().and_then(color_with_alpha_first) {
            Some(color) => Field::Color(color),
            None => return,
        },
        (_, Value::Bool(flag)) => Field::Flag(*flag),
        ("int", Value::Number(number)) => Field::Whole(number.as_i64().unwrap_or(0)),
        (_, Value::Number(number)) => Field::Number(number.as_f64().unwrap_or(0.0)),
        (_, Value::String(text)) => Field::Text(text.clone()),
        _ => return,
    };
    fields.push((name.to_owned(), field));
}

/// What a class holds does not say its types, so a color is known by its form.
fn add_members(fields: &mut Vec<(String, Field)>, class: &str, members: &Map<String, Value>) {
    for (name, value) in members {
        let is_color = value.as_str().is_some_and(|text| {
            text.len() == 9 && color_with_alpha_first(text).is_some() && text.starts_with('#')
        });
        let kind = if is_color { "color" } else { "" };
        add_field(fields, &format!("{class}.{name}"), kind, value);
    }
}
