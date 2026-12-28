//! The regions of a level as files, and a level in one piece divided into them.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Table};

use crate::scene::{top_of, write_object};
use crate::tiles::{center_in, grid_of};
use crate::{
    Cells, Component, LandRef, MemoryLand, Objects, Part, Place, Region, RegionKey, Scene,
    SceneError, SceneObject, Tiles,
};

const HEADER: &str = "lindworm-region 1";
/// How often a scene can be a copy of another one, to stop at a circle.
const DEEPEST: u32 = 16;

impl Region {
    /// The text of its file: the tiles of each map as in a scene, and then the objects.
    pub fn write(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for (map, cells) in self.maps.iter().filter(|(_, cells)| !cells.is_empty()) {
            text.push_str(&format!("\nmap {map:08x}\n"));
            // The text of tiles begins with a new line.
            for row in cells.write().lines().filter(|row| !row.is_empty()) {
                text.push_str(&format!("  {row}\n"));
            }
        }
        for object in &self.objects {
            write_object(&mut text, object).expect("writing to a String cannot fail");
        }
        text
    }

    /// The reverse of [`Region::write`].
    ///
    /// # Errors
    ///
    /// If the text is something else, with the first line that is wrong.
    pub fn parse(text: &str) -> Result<Region, SceneError> {
        let error = |line, problem| SceneError { line, problem };
        let mut lines = text.split_inclusive('\n');
        let header = lines.next().unwrap_or_default();
        if header.trim_end() != HEADER {
            return Err(error(1, "expected `lindworm-region 1`"));
        }
        let mut region = Region::default();
        let mut maps: Vec<(u32, String, u32)> = Vec::new();
        let mut read = header.len();
        let mut number = 2;
        for line in lines {
            if line.starts_with("object ") {
                break;
            }
            if let Some(id) = line.strip_prefix("map ") {
                let id = u32::from_str_radix(id.trim(), 16);
                let id = id.map_err(|_| error(number, "expected the ID of a map"))?;
                maps.push((id, String::new(), number));
            } else if !line.trim().is_empty() {
                let map = maps.last_mut().filter(|_| line.starts_with(' '));
                let (_, rows, _) = map.ok_or(error(number, "expected `map` or `object`"))?;
                rows.push_str(line.trim_start());
            }
            read += line.len();
            number += 1;
        }
        for (id, rows, line) in maps {
            let cells = Cells::parse(&rows).ok_or(error(line, "these are no tiles"))?;
            region.maps.push((id, cells));
        }
        region.objects = objects_from(&text[read..], number)?;
        Ok(region)
    }
}

/// The objects of a region, which are written as in a scene, from the given line on.
fn objects_from(text: &str, first: u32) -> Result<Vec<SceneObject>, SceneError> {
    let scene = Scene::parse(&format!("lindworm-scene 1\n{text}"));
    let shifted = |error: SceneError| {
        let line = (error.line + first).saturating_sub(2);
        SceneError { line, problem: error.problem }
    };
    scene.map(|scene| scene.objects).map_err(shifted)
}

/// The components of an object, also those that the scene that it is a copy of gives it.
fn parts_of<'a>(all: &'a Scene, object: &'a SceneObject) -> Vec<&'a Part> {
    let mut parts: Vec<&Part> = object.parts.iter().collect();
    let mut from = object.from.as_deref();
    for _ in 0..DEEPEST {
        let source = from.and_then(|name| all.other(name)).and_then(|scene| top_of(&scene.objects));
        let Some(source) = source else { break };
        parts.extend(&source.parts);
        from = source.from.as_deref();
    }
    parts
}

/// The value of a field: the first of these parts that has it says so.
fn value<'a>(parts: &[&'a Part], component: &str, field: &str) -> Option<&'a str> {
    let mut parts = parts.iter().filter(|part| part.component == component);
    parts.find_map(|part| part.field(field))
}

/// Sets the fields of a component as the parts have them.
fn component<T: Component>(parts: &[&Part], name: &str) -> T {
    let (mut component, objects) = (T::default(), Objects::new());
    let parts = parts.iter().rev().filter(|part| part.component == name);
    for (field, value) in parts.flat_map(|part| &part.fields) {
        // What does not fit is named when the scene is checked.
        _ = component.write(field, value, &objects);
    }
    component
}

/// Where the objects of a level are, worked out as in a world.
struct Places {
    objects: Objects,
    places: Table<Place>,
    /// The ID in the world of each object, by the one in the scene.
    ids: BTreeMap<u32, EntityId>,
}

impl Places {
    fn of(all: &Scene, level: &Scene) -> Places {
        let (mut objects, mut places) = (Objects::new(), Table::default());
        let mut ids = BTreeMap::new();
        for object in &level.objects {
            let id = objects.add(&object.name);
            ids.insert(object.id, id);
            places.set(id, component(&parts_of(all, object), "place"));
        }
        for object in &level.objects {
            let parent = object.parent.and_then(|parent| ids.get(&parent)).copied();
            let id = ids.get(&object.id);
            if let Some(object) = id.and_then(|id| objects.get_mut(*id)) {
                object.parent = parent;
            }
        }
        Places { objects, places, ids }
    }

    fn place(&self, id: u32) -> Place {
        let id = self.ids.get(&id);
        id.map(|id| self.objects.place(&self.places, *id)).unwrap_or_default()
    }
}

/// The object at the top of what each object is in, by their IDs.
fn tops(level: &Scene) -> BTreeMap<u32, u32> {
    let parents: BTreeMap<u32, Option<u32>> =
        level.objects.iter().map(|object| (object.id, object.parent)).collect();
    let top = |mut id: u32| {
        // As many steps as there are objects, in case they are inside of each other.
        for _ in 0..parents.len() {
            match parents.get(&id).copied().flatten().filter(|up| parents.contains_key(up)) {
                Some(up) => id = up,
                None => break,
            }
        }
        id
    };
    parents.keys().map(|id| (*id, top(*id))).collect()
}

/// Whether an object keeps all that it is inside of in the level itself: maps, what is on the
/// screen, and what is marked to be always loaded.
fn is_always_there(parts: &[&Part], is_top: bool) -> bool {
    const KEEPING: [&str; 4] = ["tiles", "overlay", "camera", "backdrop"];
    let keeps = parts.iter().any(|part| KEEPING.contains(&part.component.as_str()));
    let is_marked = value(parts, "far", "always_loaded") == Some("true");
    // What has no place is nowhere, and so in no region.
    let has_place = parts.iter().any(|part| part.component == "place");
    keeps || is_marked || (is_top && !has_place)
}

/// Divides a level that is in one piece into what is always there, and what is in each of its
/// regions.
pub fn split(all: &Scene, level: &Scene) -> (Vec<SceneObject>, BTreeMap<RegionKey, Region>) {
    let side = level.regions.max(1);
    let places = Places::of(all, level);
    let tops = tops(level);
    let top = |id: u32| tops.get(&id).copied().unwrap_or(id);
    let kept: BTreeSet<u32> = level
        .objects
        .iter()
        .filter(|object| is_always_there(&parts_of(all, object), top(object.id) == object.id))
        .map(|object| top(object.id))
        .collect();
    let mut own = Vec::new();
    let mut regions: BTreeMap<RegionKey, Region> = BTreeMap::new();
    for object in &level.objects {
        if kept.contains(&top(object.id)) {
            own.push(object.clone());
        } else {
            let key = RegionKey::at(places.place(top(object.id)).position, side);
            regions.entry(key).or_default().objects.push(object.clone());
        }
    }
    for object in &mut own {
        let maps = split_map(all, object, &places.place(object.id), side);
        for (key, cells) in maps {
            regions.entry(key).or_default().maps.push((object.id, cells));
        }
    }
    (own, regions)
}

/// Takes the tiles out of a map, and returns them by their regions.
fn split_map(
    all: &Scene,
    object: &mut SceneObject,
    place: &Place,
    side: i32,
) -> BTreeMap<RegionKey, Cells> {
    let mut found: BTreeMap<RegionKey, Cells> = BTreeMap::new();
    let tiles: Tiles = component(&parts_of(all, object), "tiles");
    // Those of a copy are in the scene that it is a copy of, and stay there.
    if !object.parts.iter().any(|part| part.component == "tiles" && part.field("cells").is_some()) {
        return found;
    }
    let grid = grid_of(&all.sheets, &tiles);
    let (place, size) = tiles.grid(place);
    for (cell, tile) in tiles.cells.iter() {
        let key = RegionKey::at(center_in(grid, &place, size, cell), side);
        found.entry(key).or_default().set(cell, Some(tile));
    }
    for part in object.parts.iter_mut().filter(|part| part.component == "tiles") {
        part.fields.retain(|(field, _)| field != "cells");
    }
    found
}

/// The reverse of [`split`]: a level in one piece. Also returns the IDs of maps that the
/// regions have tiles of and the level does not have, whose tiles are not in it.
pub fn join(
    mut own: Vec<SceneObject>,
    regions: impl IntoIterator<Item = Region>,
) -> (Vec<SceneObject>, Vec<u32>) {
    let mut maps: BTreeMap<u32, Cells> = BTreeMap::new();
    let mut others = Vec::new();
    for region in regions {
        for (map, cells) in region.maps {
            let all = maps.entry(map).or_default();
            cells.iter().for_each(|(cell, tile)| all.set(cell, Some(tile)));
        }
        others.extend(region.objects);
    }
    let mut lost = Vec::new();
    for (map, cells) in maps {
        let part = own
            .iter_mut()
            .find(|object| object.id == map)
            .and_then(|object| object.parts.iter_mut().find(|part| part.component == "tiles"));
        let Some(part) = part else {
            lost.push(map);
            continue;
        };
        part.fields.retain(|(field, _)| field != "cells");
        part.fields.push((String::from("cells"), cells.write()));
    }
    own.extend(others);
    (own, lost)
}

impl Scene {
    /// Whether any level is loaded in regions.
    pub fn has_regions(&self) -> bool {
        self.others.iter().any(|(_, scene)| scene.regions > 0)
    }

    /// The scenes as a run plays them: each level that is loaded in regions is divided into
    /// them. Scenes that have a land already are left as they are.
    pub fn in_regions(mut self) -> Scene {
        if self.land.is_some() || !self.has_regions() {
            return self;
        }
        let in_regions = self.others.iter().enumerate().filter(|(_, (_, level))| level.regions > 0);
        let divided: Vec<_> =
            in_regions.map(|(place, (_, level))| (place, split(&self, level))).collect();
        let mut land = MemoryLand::default();
        for (place, (own, regions)) in divided {
            let (name, level) = &mut self.others[place];
            level.objects = own;
            for (key, region) in regions {
                land.insert(name, key, region);
            }
        }
        self.land = Some(LandRef(Arc::new(land)));
        self
    }
}
