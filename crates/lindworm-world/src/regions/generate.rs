//! Land that a function of the game makes as the players get near, so that a level can go on
//! without end. See `docs/manual/endless.md`.
//!
//! A region that is made has to be the same every time: it is made when it arrives, and again
//! when it leaves, to see what was changed. So a generator sees nothing of the world but the
//! maps of its level, and draws its numbers from the seed and the place.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::any::Any;
use core::fmt::Display;

use lindworm_sim::{Fx, Rng, Vec2};

use super::{Region, RegionKey};
use crate::tiles::{Grid, Paint, Tile, cell_in, center_in};
use crate::{Cell, Cells, Part, PictureFile, Place, SceneObject, Sheet};

/// Fills one region of a level. It must make the same from the same region and seed.
pub type Generator = fn(&mut NewLand);

/// How many squares of layers are kept, so that neighbors do not work them out again.
const KEPT: u32 = 512;

/// Numbers that are the same wherever they are asked from: in every region, on every computer,
/// and however often. The land of a game is made with them.
#[derive(Clone, Copy, Debug)]
pub struct Seeded {
    seed: u64,
}

impl Seeded {
    /// With a seed of your own, such as for land that is the same in every run.
    pub const fn new(seed: u64) -> Seeded {
        Seeded { seed }
    }

    /// A number that belongs to a place on a grid. `salt` tells apart what is chosen with it,
    /// such as trees and rocks.
    pub fn number(self, x: i32, y: i32, salt: u32) -> u32 {
        let parts = [x.cast_unsigned(), y.cast_unsigned(), salt];
        let mixed = parts.iter().fold(self.seed, |all, part| mix(all ^ u64::from(*part)));
        (mixed >> 32) as u32
    }

    /// True for one cell in `one_in`, and for the same cells every time.
    pub fn chance(self, cell: Cell, one_in: u32, salt: u32) -> bool {
        self.number(cell.x, cell.y, salt).is_multiple_of(one_in.max(1))
    }

    /// Smooth hills and valleys from 0 to 1, about 1 unit apart. Divide the place by how far
    /// apart they should be.
    pub fn noise(self, at: Vec2, salt: u32) -> Fx {
        let (x, y) = (at.x.floor(), at.y.floor());
        let ease = |part: Fx| part * part * (Fx::int(3) - part - part);
        let (across, up) = (ease(at.x - Fx::int(x)), ease(at.y - Fx::int(y)));
        // The upper 16 bits are a part of 1.
        let corner = |x: i32, y: i32| Fx::from_raw(i64::from(self.number(x, y, salt) >> 16));
        let between = |from: Fx, to: Fx, part: Fx| from + (to - from) * part;
        let (right, above) = (x.wrapping_add(1), y.wrapping_add(1));
        let low = between(corner(x, y), corner(right, y), across);
        let high = between(corner(x, above), corner(right, above), across);
        between(low, high, up)
    }

    /// Numbers apart from these, for something with a name.
    fn named(self, name: &str) -> Seeded {
        Seeded::new(name.bytes().fold(self.seed, |all, byte| mix(all ^ u64::from(byte))))
    }
}

/// The finisher of `SplitMix64`, which spreads every bit of a number over all of them.
fn mix(number: u64) -> u64 {
    let number = number.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let number = (number ^ (number >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let number = (number ^ (number >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    number ^ (number >> 31)
}

/// Something that is worked out for squares of the land, such as heights or where villages are,
/// and that the generator of a level or another layer reads.
///
/// ```
/// use lindworm_world::{Patch, Fx, Layer, Vec2};
///
/// /// How high the ground is, for each column of a square of 64 units.
/// const HEIGHTS: Layer<Vec<Fx>> = Layer::new("heights", 64, heights);
///
/// fn heights(patch: &mut Patch) -> Vec<Fx> {
///     let (low, seeded) = (patch.corners().0, patch.seeded());
///     (0..64)
///         .map(|x| seeded.noise(Vec2::new(low.x + Fx::int(x), Fx::ZERO) * Fx::ratio(1, 20), 0))
///         .collect()
/// }
/// ```
pub struct Layer<T> {
    name: &'static str,
    side: i32,
    make: fn(&mut Patch) -> T,
}

impl<T> Layer<T> {
    /// `name` tells layers apart, and `side` is that of its squares in units.
    pub const fn new(name: &'static str, side: i32, make: fn(&mut Patch) -> T) -> Layer<T> {
        Layer { name, side, make }
    }
}

type Made = BTreeMap<(&'static str, RegionKey), Arc<dyn Any + Send + Sync>>;

/// What the generator made before. None of it is ever needed: every part of it can be made
/// again. So it is neither hashed nor saved.
#[derive(Clone, Default)]
pub(crate) struct MadeBefore {
    pub layers: LayerCache,
    /// The regions that are there or on their way, as the generator made them.
    pub regions: Arc<BTreeMap<RegionKey, Arc<Region>>>,
}

/// What was worked out of layers, kept for a while.
#[derive(Clone, Default)]
pub(crate) struct LayerCache {
    made: Arc<Made>,
    /// The oldest first.
    order: Arc<VecDeque<(&'static str, RegionKey)>>,
    kept: u32,
}

impl LayerCache {
    fn keep(&mut self, key: (&'static str, RegionKey), value: Arc<dyn Any + Send + Sync>) {
        let (made, order) = (Arc::make_mut(&mut self.made), Arc::make_mut(&mut self.order));
        made.insert(key, value);
        order.push_back(key);
        self.kept += 1;
        if self.kept > KEPT
            && let Some(oldest) = order.pop_front()
        {
            made.remove(&oldest);
            self.kept -= 1;
        }
    }
}

/// A square patch of the land, as a layer sees it.
pub struct Patch<'a> {
    key: RegionKey,
    side: i32,
    seeded: Seeded,
    random: Rng,
    layers: &'a mut LayerCache,
    /// The layers that are being worked out, so that none needs itself.
    reading: &'a mut BTreeSet<&'static str>,
}

impl Patch<'_> {
    /// Which square this is.
    pub fn key(&self) -> RegionKey {
        self.key
    }

    /// Its lower left and its upper right corner.
    pub fn corners(&self) -> (Vec2, Vec2) {
        self.key.corners(self.side)
    }

    /// Numbers that are the same from everywhere, for what neighbors have to agree on.
    pub fn seeded(&self) -> Seeded {
        self.seeded
    }

    /// Random numbers of this square alone, for what nobody else has to know.
    pub fn random(&mut self) -> &mut Rng {
        &mut self.random
    }

    /// The square of a layer below that a place is in. It is worked out if it is not yet.
    ///
    /// # Panics
    ///
    /// If the layer reads itself, also through others, or if two layers have its name.
    pub fn read<T: Send + Sync + 'static>(&mut self, layer: &Layer<T>, at: Vec2) -> Arc<T> {
        let key = RegionKey::at(at, layer.side);
        let name = layer.name;
        if let Some(made) = self.layers.made.get(&(name, key)) {
            let made = made.clone().downcast::<T>().ok();
            return made.unwrap_or_else(|| panic!("two layers are called `{name}`"));
        }
        assert!(self.reading.insert(name), "the layer `{name}` reads itself");
        let seeded = self.seeded;
        let mut below = Patch {
            key,
            side: layer.side.max(1),
            seeded,
            random: random_of(seeded.named(name), key),
            layers: self.layers,
            reading: self.reading,
        };
        let made = Arc::new((layer.make)(&mut below));
        self.reading.remove(name);
        self.layers.keep((name, key), made.clone());
        made
    }
}

fn random_of(seeded: Seeded, key: RegionKey) -> Rng {
    let seed = u64::from(seeded.number(key.x, key.y, 0));
    Rng::new(seed, u64::from(seeded.number(key.x, key.y, 1)))
}

/// A map of the level that a generator fills, as it was when the level was opened.
pub(crate) struct MapShape {
    pub name: String,
    /// Its ID in the scene of the level.
    pub id: u32,
    pub grid: Grid,
    pub place: Place,
    pub size: Vec2,
    pub picture: PictureFile,
}

pub(crate) struct NewMap<'a> {
    pub shape: &'a MapShape,
    pub sheet: Option<&'a Sheet>,
}

impl MapShape {
    /// The cells whose middles are from `low` up to but not including `high`, row by row.
    fn cells(&self, low: Vec2, high: Vec2) -> Vec<(Cell, Vec2)> {
        let corners = [low, high, Vec2::new(low.x, high.y), Vec2::new(high.x, low.y)];
        let found = corners.map(|corner| cell_in(self.grid, &self.place, self.size, corner));
        let [first, others @ ..] = found;
        let lowest = others.iter().fold(first, |a, b| Cell::new(a.x.min(b.x), a.y.min(b.y)));
        let highest = others.iter().fold(first, |a, b| Cell::new(a.x.max(b.x), a.y.max(b.y)));
        let mut cells = Vec::new();
        for y in lowest.y.saturating_sub(2)..=highest.y.saturating_add(2) {
            for x in lowest.x.saturating_sub(2)..=highest.x.saturating_add(2) {
                let cell = Cell::new(x, y);
                let middle = center_in(self.grid, &self.place, self.size, cell);
                let is_inside = middle.x >= low.x && middle.x < high.x;
                if is_inside && middle.y >= low.y && middle.y < high.y {
                    cells.push((cell, middle));
                }
            }
        }
        cells
    }

    /// Those next to these that are outside, so that the edges of a kind of tiles fit across
    /// regions.
    fn around(&self, inside: &[(Cell, Vec2)], low: Vec2, high: Vec2) -> Vec<(Cell, Vec2)> {
        // Only the cells near an edge have any outside next to them.
        let near = (self.size.x.abs() + self.size.y.abs())
            .saturating_mul(self.place.scale.x.abs().max(self.place.scale.y.abs()));
        let near = near.saturating_add(near);
        let is_inside = |at: Vec2, room: Fx| {
            at.x >= low.x.saturating_add(room)
                && at.x < high.x.saturating_sub(room)
                && at.y >= low.y.saturating_add(room)
                && at.y < high.y.saturating_sub(room)
        };
        let mut found = BTreeMap::new();
        for (cell, _) in inside.iter().filter(|(_, middle)| !is_inside(*middle, near)) {
            for steps in self.grid.places() {
                let beside = self.grid.beside(*cell, steps);
                let middle = center_in(self.grid, &self.place, self.size, beside);
                if !is_inside(middle, Fx::ZERO) {
                    found.insert((beside.y, beside.x), (beside, middle));
                }
            }
        }
        found.into_values().collect()
    }
}

/// A region of a level that is being made. Its generator sets its tiles and adds its objects.
/// What was made by hand in the editor stays.
pub struct NewLand<'a> {
    patch: Patch<'a>,
    level: &'a str,
    maps: &'a [NewMap<'a>],
    region: Region,
    added: u32,
}

impl<'a> NewLand<'a> {
    /// Which region this is.
    pub fn key(&self) -> RegionKey {
        self.patch.key
    }

    /// Its lower left and its upper right corner.
    pub fn corners(&self) -> (Vec2, Vec2) {
        self.patch.corners()
    }

    /// Numbers that are the same from everywhere, for what neighbors have to agree on.
    pub fn seeded(&self) -> Seeded {
        self.patch.seeded
    }

    /// Random numbers of this region alone, such as for where to put a chest.
    pub fn random(&mut self) -> &mut Rng {
        &mut self.patch.random
    }

    /// The square of a layer that a place is in, see [`Patch::read`].
    pub fn read<T: Send + Sync + 'static>(&mut self, layer: &Layer<T>, at: Vec2) -> Arc<T> {
        self.patch.read(layer, at)
    }

    /// The cells of a map of the level whose middles are in this region, with their middles,
    /// row by row.
    ///
    /// # Panics
    ///
    /// If the level has no map with this name.
    #[track_caller]
    pub fn cells(&self, map: &str) -> Vec<(Cell, Vec2)> {
        let (low, high) = self.corners();
        self.map(map).shape.cells(low, high)
    }

    /// Paints each cell of a map in this region with what `tile` gives for it, and leaves it
    /// empty for nothing. Cells that have a tile by hand are not asked for.
    ///
    /// The cells just around the region are asked for as well, so that the edges of a kind of
    /// tiles fit. So `tile` must answer for a cell the same from every region: choose with
    /// [`Patch::seeded`] and layers, not with [`Patch::random`].
    ///
    /// # Panics
    ///
    /// If the level has no map with this name, or its picture no such kind of tiles.
    #[track_caller]
    pub fn fill(
        &mut self,
        map: &str,
        mut tile: impl FnMut(&mut Patch<'a>, Cell, Vec2) -> Option<Paint>,
    ) {
        let (low, high) = self.corners();
        let found = self.map(map);
        let inside = found.shape.cells(low, high);
        let around = found.shape.around(&inside, low, high);
        let (id, sheet) = (found.shape.id, found.sheet);

        let mut cells = self.region.cells(id).cloned().unwrap_or_default();
        let mut painted: Vec<(Cell, Paint)> = Vec::new();
        for &(cell, middle) in inside.iter().chain(&around) {
            if cells.get(cell).is_none()
                && let Some(paint) = tile(&mut self.patch, cell, middle)
            {
                painted.push((cell, paint));
            }
        }
        if let Err(kind) = crate::tiles::paint(&mut cells, sheet, &painted) {
            let picture = sheet.map_or("the picture", |sheet| sheet.picture.as_str());
            panic!("{picture} has no kind of tiles called `{kind}`");
        }
        let mut kept = Cells::default();
        for (cell, _) in &inside {
            kept.set(*cell, cells.get(*cell));
        }
        match self.region.maps.iter_mut().find(|(map, _)| *map == id) {
            Some((_, cells)) => *cells = kept,
            None => self.region.maps.push((id, kept)),
        }
    }

    /// What is in a cell of this region, made by hand or by this generator.
    #[track_caller]
    pub fn tile(&self, map: &str, cell: Cell) -> Option<Tile> {
        self.region.cells(self.map(map).shape.id)?.get(cell)
    }

    /// Adds a copy of a scene, such as `parts/tree`, at a place. It belongs to the region that
    /// the place is in. Give it values of its own with [`NewObject::with`].
    pub fn add(&mut self, scene: &str, at: Vec2) -> NewObject<'_> {
        let numbers = self.patch.seeded.named("objects");
        let key = self.patch.key;
        let id = numbers.number(key.x, key.y, self.added).max(1);
        self.added += 1;
        let position = format!("{} {}", at.x, at.y);
        let place =
            Part { component: "place".to_owned(), fields: vec![field("position", position)] };
        self.region.objects.push(SceneObject {
            id,
            name: scene.rsplit('/').next().unwrap_or(scene).to_owned(),
            from: Some(scene.to_owned()),
            parent: None,
            parts: vec![place],
        });
        let at = self.region.objects.len() - 1;
        NewObject { object: &mut self.region.objects[at] }
    }

    #[track_caller]
    fn map(&self, name: &str) -> &'a NewMap<'a> {
        let found = self.maps.iter().find(|map| map.shape.name == name);
        found.unwrap_or_else(|| panic!("the level `{}` has no map called `{name}`", self.level))
    }
}

fn field(name: &str, value: String) -> (String, String) {
    (name.to_owned(), value)
}

/// An object that was just added to new land.
pub struct NewObject<'a> {
    object: &'a mut SceneObject,
}

impl NewObject<'_> {
    /// Sets a value of a component, such as `with("chest", "coins", 3)`. A component that the
    /// scene does not have is added.
    pub fn with(self, component: &str, name: &str, value: impl Display) -> Self {
        let parts = &mut self.object.parts;
        let found = parts.iter().position(|part| part.component == component);
        let part = found.unwrap_or_else(|| {
            parts.push(Part { component: component.to_owned(), fields: Vec::new() });
            parts.len() - 1
        });
        let fields = &mut parts[part].fields;
        fields.retain(|(known, _)| known != name);
        fields.push(field(name, format!("{value}")));
        self
    }
}

/// What a level needs to make a region.
pub(crate) struct Making<'a> {
    pub level: &'a str,
    pub side: i32,
    pub seed: u64,
    pub generator: Generator,
    pub maps: Vec<NewMap<'a>>,
}

impl Making<'_> {
    /// A region as the generator makes it, on top of what was made by hand.
    pub(crate) fn region(&self, key: RegionKey, made: &Region, layers: &mut LayerCache) -> Region {
        let seeded = Seeded::new(self.seed).named(self.level);
        let mut reading = BTreeSet::new();
        let patch = Patch {
            key,
            side: self.side,
            seeded,
            random: random_of(seeded, key),
            layers,
            reading: &mut reading,
        };
        let mut land =
            NewLand { patch, level: self.level, maps: &self.maps, region: made.clone(), added: 0 };
        (self.generator)(&mut land);
        land.region.maps.retain(|(_, cells)| !cells.is_empty());
        land.region
    }
}
