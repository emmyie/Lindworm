//! The tilesets of a map of Tiled, inside of it or in files of their own.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use lindworm_world::{Fx, Grid, Ground, Tile, TileForm, TileMotion};
use serde_json::Value;

use super::layout::Layout;
use super::load_beside;
use crate::import::model::{
    Pictures, Source, Tileset, color_with_alpha_first, list, number, text, whole,
};
use crate::import::picture;

/// The tilesets of a map, by the numbers of their tiles.
#[derive(Default)]
pub struct Sets {
    sets: Vec<Set>,
    /// Tilesets of files of their own, so that each is read only once.
    files: HashMap<PathBuf, usize>,
}

/// What is needed of a tileset while the map is read.
pub struct Set {
    /// The number of its first tile in the layers of the map.
    first: i64,
    /// One more than its highest tile.
    count: i64,
    /// Where it is among the tilesets that were read.
    pub index: usize,
    /// The size of one frame in pixels.
    pub frame: [f64; 2],
    pub offset: [f64; 2],
    /// Which part of a tile object is at its place.
    pub alignment: String,
    /// The class and the properties of each tile, which a tile object takes on.
    pub classes: BTreeMap<i32, String>,
    pub properties: BTreeMap<i32, Vec<Value>>,
}

impl Sets {
    /// Adds a tileset of the map, or one of a template.
    pub fn add(
        &mut self,
        first: i64,
        value: &Value,
        folder: &Path,
        layout: &Layout,
        source: &mut Source,
    ) -> Result<usize, String> {
        let outside = value.get("source").and_then(Value::as_str);
        let loaded = match outside {
            Some(file) => {
                let path = folder.join(file);
                if let Some(&at) = self.files.get(&path) {
                    return Ok(at);
                }
                Some(load_beside(folder, file)?)
            }
            None => None,
        };
        let (value, folder) = match &loaded {
            Some((path, value)) => (value, path.parent().unwrap_or(folder)),
            None => (value, folder),
        };
        let set = read(first, value, folder, layout, source)?;
        if let Some((path, _)) = &loaded {
            self.files.insert(path.clone(), self.sets.len());
        }
        self.sets.push(set);
        Ok(self.sets.len() - 1)
    }

    pub fn get(&self, set: usize) -> &Set {
        &self.sets[set]
    }

    /// The tileset and the number within it of a number of a layer.
    pub fn find(&self, gid: u32) -> Option<(usize, i32)> {
        let gid = i64::from(gid);
        let sets = self.sets.iter().enumerate().filter(|(_, set)| set.first <= gid);
        let (at, set) = sets.max_by_key(|(_, set)| set.first)?;
        let tile = gid - set.first;
        (tile < set.count).then_some((at, i32::try_from(tile).ok()?))
    }
}

fn read(
    first: i64,
    value: &Value,
    folder: &Path,
    layout: &Layout,
    source: &mut Source,
) -> Result<Set, String> {
    let name = text(value, "name").to_owned();
    let tile = ["tilewidth", "tileheight"].map(|key| whole(value, key).unwrap_or(0).max(0) as u32);
    let tiles = list(value, "tiles");
    let shift = value.get("tileoffset");
    let offset = ["x", "y"].map(|key| shift.and_then(|shift| number(shift, key)).unwrap_or(0.0));
    let (pictures, count, frame) = pictures(value, tiles, tile, folder)?;
    // Some are drawn at the size of the grid, whatever the size of their tiles.
    let is_stretched = text(value, "tilerendersize") == "grid";
    let ground = if is_stretched { None } else { ground(layout, frame, offset) };
    let mut tileset =
        Tileset { name, pictures, ground, forms: BTreeMap::new(), motions: Vec::new() };
    let mut classes = BTreeMap::new();
    let mut properties = BTreeMap::new();
    let mut animations = BTreeMap::new();
    for entry in tiles {
        let Some(id) = whole(entry, "id").and_then(|id| i32::try_from(id).ok()) else { continue };
        let class = [text(entry, "type"), text(entry, "class")]
            .into_iter()
            .find(|class| !class.is_empty())
            .unwrap_or_default()
            .to_owned();
        if !class.is_empty() {
            classes.insert(id, class);
        }
        if !list(entry, "properties").is_empty() {
            properties.insert(id, list(entry, "properties").to_vec());
        }
        if let Some(frames) = entry.get("animation").and_then(Value::as_array) {
            animations.insert(id, frames.clone());
        }
        if let Some(shapes) = entry.get("objectgroup") {
            let shapes = list(shapes, "objects");
            match form(shapes, frame.map(f64::from), ground, layout.grid()) {
                Some(Some(form)) => {
                    tileset.forms.insert(id, form);
                }
                Some(None) => {}
                None => source.note(format!(
                    "some tiles of {} have solid parts that no tile form matches",
                    tileset.name
                )),
            }
        }
    }
    tileset.motions = motions(&animations, &tileset.name, source);
    if !list(value, "wangsets").is_empty() {
        source.note("terrain sets are not taken over: the tiles stay as they were placed");
    }
    let alignment = text(value, "objectalignment").to_owned();
    let index = source.tilesets.len();
    source.tilesets.push(tileset);
    Ok(Set {
        first,
        count,
        index,
        frame: frame.map(f64::from),
        offset,
        alignment,
        classes,
        properties,
    })
}

/// Where the pictures of a tileset are, one more than its highest tile, and the size of a
/// frame.
fn pictures(
    value: &Value,
    tiles: &[Value],
    tile: [u32; 2],
    folder: &Path,
) -> Result<(Pictures, i64, [u32; 2]), String> {
    let name = text(value, "name");
    let whole_of = |key: &str| whole(value, key).unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32;
    if let Some(file) = value.get("image").and_then(Value::as_str) {
        let file = folder.join(file);
        if tile.contains(&0) {
            return Err(format!("the tileset {name} does not say how large its tiles are"));
        }
        let [margin, spacing] = ["margin", "spacing"].map(whole_of);
        let (mut columns, mut count) = (whole_of("columns"), whole_of("tilecount"));
        if columns == 0 || count == 0 {
            let size = picture::size_of(&file)?;
            // The numbers come from a file, so they can be anything.
            let fit = |length: u32, side: u32| {
                let [length, side, margin, spacing] =
                    [length, side, margin, spacing].map(u64::from);
                let fit = (length + spacing).saturating_sub(2 * margin) / (side + spacing);
                u32::try_from(fit).unwrap_or(u32::MAX)
            };
            columns = fit(size[0], tile[0]);
            count = columns.saturating_mul(fit(size[1], tile[1]));
        }
        let transparent = color_with_alpha_first(text(value, "transparentcolor"))
            .map(|[red, green, blue, _]| [red, green, blue]);
        let pictures = Pictures::Cut { file, tile, margin, spacing, columns, count, transparent };
        return Ok((pictures, i64::from(count), tile));
    }
    let mut parts = BTreeMap::new();
    let mut frame = [1, 1];
    for entry in tiles {
        let (Some(id), Some(file)) = (whole(entry, "id"), entry.get("image")) else { continue };
        let file = folder.join(file.as_str().unwrap_or_default());
        let at = |key: &str| whole(entry, key).map(|value| value.clamp(0, 1 << 16) as u32);
        let size = match (at("width"), at("height")) {
            (Some(width), Some(height)) => [width, height],
            _ => picture::size_of(&file)?,
        };
        let part = [at("x").unwrap_or(0), at("y").unwrap_or(0), size[0], size[1]];
        frame = [frame[0].max(size[0]), frame[1].max(size[1])];
        parts.insert(i32::try_from(id).unwrap_or(i32::MAX), (file, part));
    }
    let count = parts.keys().next_back().map_or(0, |id| i64::from(*id) + 1);
    Ok((Pictures::Loose(parts), count, frame))
}

/// The part of a frame that lies in its cell. Tiled puts the lower left of a tile at the
/// lower left of its cell, and then moves it by the offset, whose y goes down.
fn ground(layout: &Layout, frame: [u32; 2], offset: [f64; 2]) -> Option<Ground> {
    let tile = layout.tile();
    let cell = layout.cell_size().map(|side| side * tile[0]);
    let left = (tile[0] - cell[0]) / 2.0 - offset[0];
    let bottom = (tile[1] - cell[1]) / 2.0 + offset[1];
    let round = |value: f64| value.round() as i32;
    let ground = Ground {
        left: round(left),
        bottom: round(bottom),
        width: round(cell[0]).max(1),
        height: round(cell[1]).max(1),
    };
    let size = frame.map(|side| side as i32);
    let all = Ground { left: 0, bottom: 0, width: size[0], height: size[1] };
    (ground != all).then_some(ground)
}

/// The form that matches the shapes of a tile. `Some(None)` if the tile has no shape,
/// `None` if no form matches them.
fn form(
    shapes: &[Value],
    frame: [f64; 2],
    ground: Option<Ground>,
    grid: Grid,
) -> Option<Option<TileForm>> {
    let [shape] = shapes else { return shapes.is_empty().then_some(None) };
    let [x, y, width, height] =
        ["x", "y", "width", "height"].map(|key| number(shape, key).unwrap_or(0.0));
    let corners: Vec<[f64; 2]> = match shape.get("polygon").and_then(Value::as_array) {
        Some(points) => {
            let at = |point: &Value, key: &str| number(point, key).unwrap_or(0.0);
            points.iter().map(|point| [x + at(point, "x"), y + at(point, "y")]).collect()
        }
        None if ["ellipse", "point", "polyline"].iter().any(|key| shape.get(key).is_some()) => {
            return None;
        }
        None => vec![[x, y], [x + width, y], [x + width, y + height], [x, y + height]],
    };
    let ground = ground.map_or([0.0, 0.0, frame[0], frame[1]], |part| {
        [part.left, part.bottom, part.width, part.height].map(f64::from)
    });
    // In quarters of the cell from its middle, as the forms are.
    let quarter = |at: f64, start: f64, length: f64| {
        let exact = ((at - start) / length - 0.5) * 4.0;
        ((exact - exact.round()).abs() < 0.3).then_some(exact.round() as i8)
    };
    let mut found = Vec::with_capacity(corners.len());
    for [x, y] in corners {
        let corner =
            [quarter(x, ground[0], ground[2])?, quarter(frame[1] - y, ground[1], ground[3])?];
        if !found.contains(&corner) {
            found.push(corner);
        }
    }
    found.sort_unstable();
    let matches = |form: &TileForm| {
        let mut outline = form.outline(Tile::new(0), grid);
        outline.sort_unstable();
        !form.is_platform() && outline == found
    };
    TileForm::all().find(matches).map(Some)
}

/// Tiles of ours move by the same number of tiles each time, all at the same speed.
/// Neighbors that move alike are put together.
fn motions(
    animations: &BTreeMap<i32, Vec<Value>>,
    set: &str,
    source: &mut Source,
) -> Vec<TileMotion> {
    let mut motions: Vec<TileMotion> = Vec::new();
    let mut other = 0;
    for (&id, frames) in animations {
        let Some(motion) = motion(id, frames) else {
            other += 1;
            continue;
        };
        match motions.last_mut() {
            Some(last)
                if last.last + 1 == id
                    && (last.frames, last.step, last.speed)
                        == (motion.frames, motion.step, motion.speed) =>
            {
                last.last = id;
            }
            _ => motions.push(motion),
        }
    }
    if other > 0 {
        source.note(format!(
            "{other} animated tiles of {set} cannot be shown: theirs have to start at the \
             tile itself, go on in equal steps and show every frame equally long"
        ));
    }
    motions
}

fn motion(id: i32, frames: &[Value]) -> Option<TileMotion> {
    let tile = |frame: &Value| whole(frame, "tileid").and_then(|id| i32::try_from(id).ok());
    let shown: Vec<i32> = frames.iter().map(tile).collect::<Option<_>>()?;
    let duration = whole(frames.first()?, "duration")?;
    let equal = frames.iter().all(|frame| whole(frame, "duration") == Some(duration));
    let step = shown.get(1)? - shown.first()?;
    let even = shown.windows(2).all(|pair| pair[1] - pair[0] == step);
    if shown.first() != Some(&id) || step < 1 || !even || !equal || duration < 1 {
        return None;
    }
    let count = i32::try_from(shown.len()).ok()?;
    let speed = Fx::ratio(1000, i32::try_from(duration).ok()?);
    Some(TileMotion { first: id, last: id, frames: count, step, speed })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn polygon(points: &[[i32; 2]]) -> Value {
        let points: Vec<Value> = points.iter().map(|[x, y]| json!({"x": x, "y": y})).collect();
        json!({"x": 0, "y": 0, "polygon": points})
    }

    fn matched(shape: Value) -> Option<Option<&'static str>> {
        let found = form(&[shape], [16.0, 16.0], None, Grid::Square);
        found.map(|form| form.map(TileForm::name))
    }

    #[test]
    fn shapes_of_tiles_become_forms_of_tiles() {
        let box_of = |x, y, w, h| json!({"x": x, "y": y, "width": w, "height": h});
        assert_eq!(matched(box_of(0, 0, 16, 16)), Some(Some("full")));
        // Tiled counts y from the top, so this is the lower half.
        assert_eq!(matched(box_of(0, 8, 16, 8)), Some(Some("bottom")));
        assert_eq!(matched(box_of(8, 0, 8, 16)), Some(Some("right")));
        // A pixel off is meant as the whole.
        assert_eq!(matched(box_of(1, 0, 15, 16)), Some(Some("full")));
        let slope = polygon(&[[0, 16], [16, 16], [16, 0]]);
        assert_eq!(matched(slope), Some(Some("bottom-right")));
        assert_eq!(matched(box_of(0, 0, 16, 4)), None, "a quarter is no form");
        assert_eq!(matched(json!({"x": 0, "y": 0, "ellipse": true})), None);
        let two = [box_of(0, 0, 4, 4), box_of(8, 8, 4, 4)];
        assert_eq!(form(&two, [16.0, 16.0], None, Grid::Square), None);
    }

    #[test]
    fn animations_become_motions_if_they_go_in_equal_steps() {
        let frames = |tiles: &[(i32, i64)]| -> Vec<Value> {
            tiles.iter().map(|(id, ms)| json!({"tileid": id, "duration": ms})).collect()
        };
        let animations = BTreeMap::from([
            (0, frames(&[(0, 250), (4, 250)])),
            (1, frames(&[(1, 250), (5, 250)])),
            (2, frames(&[(2, 100), (3, 200)])),
            (8, frames(&[(9, 100), (10, 100)])),
        ]);
        let mut source = Source::default();
        let found = motions(&animations, "water", &mut source);
        let speed = Fx::int(4);
        assert_eq!(found, [TileMotion { first: 0, last: 1, frames: 2, step: 4, speed }]);
        assert!(source.notes[0].starts_with("2 animated tiles of water"), "{:?}", source.notes);
    }
}
