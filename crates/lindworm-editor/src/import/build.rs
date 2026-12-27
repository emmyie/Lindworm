//! Makes the objects of a scene out of one map. An object of the map whose class or name is
//! that of a scene becomes a copy of it, with its fields filled from the properties. All
//! others become what they look like: sprites, texts, colliders and paths.

mod fields;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};

use lindworm_link::ComponentInfo;
use lindworm_world::{Cells, Part, Scene, SceneObject, Tile};

use super::model::{Content, Layer, Map, Object, Outline, multiplied};
use crate::actions::part;
use crate::stage::{decimal, vector};

/// What a tileset is in the project: its picture and how that is cut.
pub struct Placed {
    pub picture: String,
}

pub struct Build<'a> {
    /// The main scene with all others in it, to find the scenes of objects.
    pub all: &'a Scene,
    pub components: &'a [ComponentInfo],
    /// For each tileset that could be used, by its place in the source.
    pub tilesets: &'a BTreeMap<usize, Placed>,
    /// The pictures of layers that are one picture, by the path they came from.
    pub pictures: &'a BTreeMap<std::path::PathBuf, String>,
    /// The ids of the objects from the last time, by their keys.
    pub ids: HashMap<String, u32>,
    /// Ids that must not be given to new objects.
    pub taken: HashSet<u32>,
    /// Classes without a scene, and properties that no field takes.
    pub unmatched: BTreeSet<String>,
    pub unused: BTreeSet<String>,
}

/// An object with what stays the same when the map is read again.
pub type Keyed = (String, SceneObject);

impl Build<'_> {
    fn id(&mut self, key: &str) -> u32 {
        if let Some(&id) = self.ids.get(key) {
            return id;
        }
        let random = || RandomState::new().hash_one(0) as u32;
        let mut tries = std::iter::repeat_with(random);
        let id = tries.find(|id| *id != 0 && !self.taken.contains(id));
        let id = id.expect("the search only ends with an id");
        self.taken.insert(id);
        self.ids.insert(key.to_owned(), id);
        id
    }

    /// All objects of a map, from the bottom layer to the top one.
    pub fn map(&mut self, map: &Map) -> Vec<Keyed> {
        // What is below the objects gets a lower order, what is above a higher one.
        let base = map
            .layers
            .iter()
            .position(|layer| matches!(layer.content, Content::Objects(_)))
            .unwrap_or(map.layers.len());
        // All ids first, so that objects can name each other.
        for layer in &map.layers {
            self.id(&layer.key);
            if let Content::Objects(objects) = &layer.content {
                objects.iter().for_each(|object| {
                    self.id(&object.key);
                });
            }
        }
        let mut made = Vec::new();
        for (layer, place) in map.layers.iter().zip(0..) {
            let order = place - i32::try_from(base).unwrap_or(0);
            self.layer(&mut made, layer, order);
        }
        made
    }

    fn layer(&mut self, made: &mut Vec<Keyed>, layer: &Layer, order: i32) {
        let mut parts = Vec::new();
        let mut objects = &[][..];
        match &layer.content {
            Content::Tiles(tiles) => {
                let Some(set) = self.tilesets.get(&tiles.tileset) else { return };
                let mut cells = Cells::default();
                for (&cell, placed) in &tiles.cells {
                    let tile = Tile { number: placed.tile, flip: placed.flip, turns: placed.turns };
                    cells.set(cell, Some(tile));
                }
                parts.push(part("place", &[("position", &vector(tiles.place))]));
                let mut map = part("tiles", &[("picture", &set.picture)]);
                put(&mut map, "size", vector(tiles.size), "1 1");
                put(&mut map, "color", color(layer.color), "ffffff");
                put(&mut map, "order", order.to_string(), "0");
                put(&mut map, "cells", cells.write(), "");
                parts.push(map);
            }
            Content::Objects(found) => {
                parts.push(part("place", &[]));
                objects = found;
            }
            Content::Picture { file, place, size, repeat } => {
                let Some(picture) = self.pictures.get(file) else { return };
                parts.push(part("place", &[("position", &vector(*place))]));
                let mut sprite = part("sprite", &[("picture", picture), ("size", &vector(*size))]);
                put(&mut sprite, "color", color(layer.color), "ffffff");
                put(&mut sprite, "order", order.to_string(), "0");
                parts.push(sprite);
                let repeat = [0, 1].map(|axis| if repeat[axis] { size[axis] } else { 0.0 });
                if repeat != [0.0, 0.0] || layer.scroll != [1.0, 1.0] {
                    let mut backdrop = part("backdrop", &[("scroll", &vector(layer.scroll))]);
                    put(&mut backdrop, "repeat", vector(repeat), "0 0");
                    parts.push(backdrop);
                }
            }
        }
        let is_picture = matches!(layer.content, Content::Picture { .. });
        if !is_picture && layer.scroll != [1.0, 1.0] {
            parts.push(part("backdrop", &[("scroll", &vector(layer.scroll))]));
        }
        let id = self.id(&layer.key);
        let name = if layer.name.is_empty() { "Layer".to_owned() } else { layer.name.clone() };
        let object = SceneObject { id, name, from: None, parent: None, parts };
        made.push((layer.key.clone(), object));
        for object in objects {
            let built = self.object(object, id, order, layer.color);
            made.push((object.key.clone(), built));
        }
    }

    fn object(&mut self, object: &Object, parent: u32, order: i32, tint: [u8; 4]) -> SceneObject {
        let id = self.id(&object.key);
        let name = [&object.name, &object.class]
            .into_iter()
            .find(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| kind(&object.form).to_owned());
        let mut made =
            SceneObject { id, name, from: None, parent: Some(parent), parts: Vec::new() };
        let mut place = part("place", &[("position", &vector(object.place))]);
        put(&mut place, "angle", decimal(object.angle, 3), "0");
        made.parts.push(place);
        match self.scene_of(object) {
            Some(scene) => self.copy(&mut made, object, scene),
            None => {
                let shown = multiplied(tint, object.color);
                self.look(&mut made, object, order, shown);
            }
        }
        made
    }

    /// The scene that is named like the class of an object, or without one like the
    /// object itself.
    fn scene_of(&self, object: &Object) -> Option<String> {
        let wanted = if object.class.is_empty() { &object.name } else { &object.class };
        if wanted.is_empty() {
            return None;
        }
        let wanted = wanted.to_lowercase();
        let last = |name: &str| name.rsplit('/').next().unwrap_or(name).to_lowercase();
        let scenes = self.all.others.iter().filter(|(_, scene)| scene.top().is_some());
        let mut found = scenes.filter(|(name, _)| last(name) == wanted);
        found.next().map(|(name, _)| name.clone())
    }

    /// What an object looks like if there is no scene for it.
    fn look(&mut self, made: &mut SceneObject, object: &Object, order: i32, shown: [u8; 4]) {
        if !object.class.is_empty() && !object.class.eq_ignore_ascii_case("solid") {
            self.unmatched.insert(object.class.clone());
        }
        let mut collider = |form: &str, size: Option<[f64; 2]>, points: Option<&[[f64; 2]]>| {
            let mut collider = part("collider", &[]);
            put(&mut collider, "form", form.to_owned(), "Box");
            if let Some(size) = size {
                put(&mut collider, "size", vector(size), "1 1");
            }
            if let Some(points) = points {
                put(&mut collider, "points", written(points), "");
            }
            put(&mut collider, "solid", object.solid.to_string(), "true");
            made.parts.push(collider);
        };
        match &object.form {
            Outline::Point => {}
            Outline::Box(size) => collider("Box", Some(*size), None),
            Outline::Ellipse([width, height]) => {
                if (width - height).abs() < 0.001 {
                    collider("Round", Some([*width, *height]), None);
                } else {
                    let around = (0..12).map(|step| f64::from(step) / 12.0 * std::f64::consts::TAU);
                    let at = |angle: f64| [width / 2.0 * angle.cos(), height / 2.0 * angle.sin()];
                    let points: Vec<[f64; 2]> = around.map(at).collect();
                    collider("Free", None, Some(&points));
                }
            }
            Outline::Capsule(size) => collider("Capsule", Some(*size), None),
            Outline::Polygon(points) => collider("Free", None, Some(points)),
            Outline::Line(points) => {
                made.parts.push(part("track", &[("points", &written(points))]));
            }
            Outline::Tile { tileset, placed, size } => {
                let Some(set) = self.tilesets.get(tileset) else { return };
                let mut sprite =
                    part("sprite", &[("picture", &set.picture), ("size", &vector(*size))]);
                put(&mut sprite, "frame", placed.tile.to_string(), "0");
                put(&mut sprite, "flip", placed.flip.to_string(), "false");
                put(&mut sprite, "color", color(shown), "ffffff");
                put(&mut sprite, "order", order.to_string(), "0");
                made.parts.push(sprite);
            }
            Outline::Text { text, height, width, align, vertical } => {
                let mut found = part("text", &[("text", text)]);
                put(&mut found, "size", decimal(*height, 3), "1");
                put(&mut found, "width", decimal(*width, 3), "0");
                put(&mut found, "color", color(shown), "ffffff");
                put(&mut found, "align", (*align).to_owned(), "Center");
                put(&mut found, "vertical", (*vertical).to_owned(), "Middle");
                made.parts.push(found);
            }
        }
        self.add_named_fields(made, object);
    }
}

fn kind(form: &Outline) -> &'static str {
    match form {
        Outline::Point => "Point",
        Outline::Box(_) => "Box",
        Outline::Ellipse(_) => "Ellipse",
        Outline::Capsule(_) => "Capsule",
        Outline::Polygon(_) => "Polygon",
        Outline::Line(_) => "Path",
        Outline::Tile { .. } => "Tile",
        Outline::Text { .. } => "Text",
    }
}

/// Sets a field of a new part, unless it has that value anyway.
fn put(part: &mut Part, field: &str, value: String, default: &str) {
    if value != default {
        part.fields.push((field.to_owned(), value));
    }
}

fn written(points: &[[f64; 2]]) -> String {
    points.iter().map(|point| vector(*point)).collect::<Vec<_>>().join(", ")
}

fn color([red, green, blue, alpha]: [u8; 4]) -> String {
    let rgb = format!("{red:02x}{green:02x}{blue:02x}");
    if alpha < 255 { format!("{rgb}{alpha:02x}") } else { rgb }
}
