//! A level that is loaded in regions: only what is near the players is in the world. The
//! rest waits where it came from, which a [`Land`] stands for. See `docs/ARCHITECTURE.md`.
//!
//! Which regions are there follows from the state alone. A region that is wanted arrives a
//! fixed number of ticks later, so that runs repeat on every computer, however fast its disk
//! is.

mod files;
mod generate;

pub use files::{join, split};
pub use generate::{Generator, Layer, NewLand, NewObject, Patch, Seeded};
use generate::{MadeBefore, Making, MapShape, NewMap};

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;
use core::fmt;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Vec2};

use crate::project::Blocks;
use crate::sprite::sheet_of;
use crate::tiles::grid_of;
use crate::{Cells, Choice, Issue, Project, Scene, SceneObject};

/// What becomes of the objects of a region that is not needed any more.
#[derive(Choice, Default, Debug)]
pub enum FarObjects {
    /// They stay, and rest.
    #[default]
    Stay,
    /// Their values are put away until the region comes back.
    Leave,
}

/// Which region of a level. Regions are squares of the same size, counted from the origin.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct RegionKey {
    // The order of these two is that of the files of a level: row by row.
    pub y: i32,
    pub x: i32,
}

impl RegionKey {
    pub const fn new(x: i32, y: i32) -> RegionKey {
        RegionKey { y, x }
    }

    /// The region that a place is in, for regions with this side.
    pub fn at(position: Vec2, side: i32) -> RegionKey {
        let count = |at: Fx| at.floor().div_euclid(side.max(1));
        RegionKey::new(count(position.x), count(position.y))
    }

    /// What its file is called, without the ending, such as `3_-2`.
    pub fn name(self) -> String {
        format!("{}_{}", self.x, self.y)
    }

    /// The reverse of [`RegionKey::name`].
    pub fn from_name(name: &str) -> Option<RegionKey> {
        let (x, y) = name.split_once('_')?;
        let key = RegionKey::new(x.parse().ok()?, y.parse().ok()?);
        (key.name() == name).then_some(key)
    }

    /// Its lower left and its upper right corner.
    pub fn corners(self, side: i32) -> (Vec2, Vec2) {
        let at = |count: i32| Fx::int(count.saturating_mul(side.max(1)));
        let low = Vec2::new(at(self.x), at(self.y));
        let high = Vec2::new(at(self.x.saturating_add(1)), at(self.y.saturating_add(1)));
        (low, high)
    }
}

impl StateHash for RegionKey {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.x.hash_into(hasher);
        self.y.hash_into(hasher);
    }
}

/// What a region of a level holds.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Region {
    /// The tiles of the maps of the level, by the ID of each map in its scene. A tile is in the
    /// region that the middle of its cell is in.
    pub maps: Vec<(u32, Cells)>,
    /// The objects there. Their IDs are not those of any other object of the level.
    pub objects: Vec<SceneObject>,
}

impl Region {
    pub fn cells(&self, map: u32) -> Option<&Cells> {
        self.maps.iter().find(|(id, _)| *id == map).map(|(_, cells)| cells)
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty() && self.maps.iter().all(|(_, cells)| cells.is_empty())
    }
}

/// Where the regions of levels come from: files, a pack or a generator.
///
/// A region has to be the same every time that it is asked for during a run, on every computer.
/// Otherwise runs do not repeat.
pub trait Land: Send + Sync {
    /// The regions from `low` to `high`, both included, that have anything in them, in their
    /// order.
    fn keys(&self, level: &str, low: RegionKey, high: RegionKey) -> Vec<RegionKey>;

    /// What is in a region, which is nothing for one that [`Land::keys`] leaves out. Waits
    /// until it is there.
    fn region(&self, level: &str, key: RegionKey) -> Arc<Region>;

    /// This region will be wanted soon.
    fn ask(&self, _level: &str, _key: RegionKey) {}
}

/// Regions that are kept in memory.
#[derive(Default)]
pub struct MemoryLand {
    levels: BTreeMap<String, BTreeMap<RegionKey, Arc<Region>>>,
}

impl MemoryLand {
    pub fn insert(&mut self, level: &str, key: RegionKey, region: Region) {
        let regions = self.levels.entry(level.to_owned()).or_default();
        regions.insert(key, Arc::new(region));
    }
}

impl Land for MemoryLand {
    fn keys(&self, level: &str, low: RegionKey, high: RegionKey) -> Vec<RegionKey> {
        let regions = self.levels.get(level);
        regions.map(|regions| between(regions, low, high).collect()).unwrap_or_default()
    }

    fn region(&self, level: &str, key: RegionKey) -> Arc<Region> {
        let region = self.levels.get(level).and_then(|regions| regions.get(&key));
        region.cloned().unwrap_or_default()
    }
}

/// The keys of a map that are in a box of regions, from `low` to `high`. Each row is looked
/// up by itself, so that a wide world does not cost more.
pub fn between<T>(
    regions: &BTreeMap<RegionKey, T>,
    low: RegionKey,
    high: RegionKey,
) -> impl Iterator<Item = RegionKey> {
    let first = regions.keys().next().map_or(0, |key| key.y);
    let last = regions.keys().next_back().map_or(-1, |key| key.y);
    let rows = low.y.max(first)..=high.y.min(last);
    let rows = rows.filter(move |_| low.x <= high.x);
    rows.flat_map(move |y| {
        let row = regions.range(RegionKey::new(low.x, y)..=RegionKey::new(high.x, y));
        row.map(|(key, _)| *key)
    })
}

/// The land of a game, which its scenes carry.
#[derive(Clone)]
pub struct LandRef(pub Arc<dyn Land>);

impl fmt::Debug for LandRef {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("Land")
    }
}

impl PartialEq for LandRef {
    fn eq(&self, other: &LandRef) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for LandRef {}

/// The side of a region of a generated level whose scene names none.
const USUAL_SIDE: i32 = 128;

/// The level that is loaded in regions.
struct InRegions {
    name: String,
    /// The side of a region in units.
    side: i32,
    /// What makes land beyond what was made by hand, and the seed it makes it with.
    generator: Option<Generator>,
    seed: u64,
    /// Its maps as they were when it was opened, which the generator fills.
    maps: Vec<MapShape>,
    /// The object that has all objects of the level inside of it.
    top: EntityId,
    /// The objects of the scene of the level, which are always there, by their IDs in it.
    own: Vec<(u32, EntityId)>,
}

/// The values of one component, of objects that are away.
#[derive(Clone)]
struct Stored {
    table: &'static str,
    values: Arc<dyn Any + Send + Sync>,
    hash: u64,
}

/// What is kept of a region while it is not there.
#[derive(Clone, Default)]
struct Left {
    /// The tiles of the maps that differ from what the land has.
    maps: Vec<(u32, Cells)>,
    away: Vec<EntityId>,
    values: Vec<Stored>,
    /// Of all of the above, taken once when it is put away.
    hash: u64,
}

impl Left {
    fn hashed(mut self) -> Left {
        let mut hasher = StateHasher::new();
        self.maps.len().try_into().unwrap_or(u32::MAX).hash_into(&mut hasher);
        for (map, cells) in &self.maps {
            map.hash_into(&mut hasher);
            cells.hash_into(&mut hasher);
        }
        self.away.hash_into(&mut hasher);
        // Every list with its length before it, as [`Vec`] hashes it.
        u32::try_from(self.values.len()).unwrap_or(u32::MAX).hash_into(&mut hasher);
        for stored in &self.values {
            // With its length before it, as every list is, so that two names cannot hash
            // as one another's tail.
            stored.table.as_bytes().hash_into(&mut hasher);
            stored.hash.hash_into(&mut hasher);
        }
        self.hash = hasher.finish();
        self
    }
}

/// Which regions of the level are there, which are on their way, and what was kept of those
/// that were there before.
#[derive(Clone, Default)]
pub struct Regions {
    level: Option<Arc<InRegions>>,
    /// Sorted.
    active: Vec<RegionKey>,
    /// Those that were asked for, with the tick in which they arrive. Sorted.
    asked: Vec<(RegionKey, u32)>,
    /// Every region that was there, and what is kept of it while it is not.
    visited: Arc<BTreeMap<RegionKey, Arc<Left>>>,
    /// What the generator made before, which is not part of the state.
    made: MadeBefore,
}

impl Regions {
    /// Whether a level is loaded in regions.
    pub fn is_on(&self) -> bool {
        self.level.is_some()
    }

    /// The same state, with nothing that could be worked out again.
    #[doc(hidden)]
    pub fn rebuilt(&self) -> Regions {
        Regions { made: MadeBefore::default(), ..self.clone() }
    }

    fn is_active(&self, key: RegionKey) -> bool {
        self.active.binary_search(&key).is_ok()
    }
}

impl StateHash for Regions {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Some(level) = &self.level else { return };
        // With its length before it, as [`String`] hashes it.
        level.name.hash_into(hasher);
        level.side.hash_into(hasher);
        if level.generator.is_some() {
            level.seed.hash_into(hasher);
        }
        // Every list with its length before it, as [`Vec`] hashes it, so that the parts of
        // the state cannot hash as one another's tails.
        self.active.hash_into(hasher);
        u32::try_from(self.asked.len()).unwrap_or(u32::MAX).hash_into(hasher);
        for (key, due) in &self.asked {
            key.hash_into(hasher);
            due.hash_into(hasher);
        }
        u32::try_from(self.visited.len()).unwrap_or(u32::MAX).hash_into(hasher);
        for (key, left) in self.visited.iter() {
            key.hash_into(hasher);
            left.hash.hash_into(hasher);
        }
    }
}

/// Starts to load a level in regions, and brings in all that is wanted at once.
pub(crate) fn open(
    world: &mut impl Project,
    name: &str,
    side: i32,
    top: EntityId,
    own: Vec<(u32, EntityId)>,
) -> Vec<Issue> {
    let side = if side > 0 { side } else { USUAL_SIDE };
    let (generator, seed) = (world.generator(name), world.blocks().seed);
    let maps = if generator.is_some() { map_shapes(&world.blocks(), &own) } else { Vec::new() };
    let level = InRegions { name: name.to_owned(), side, generator, seed, maps, top, own };
    *world.regions_mut() = Regions { level: Some(Arc::new(level)), ..Regions::default() };
    update(world, 0)
}

/// Asks for the regions that will be needed, brings in those whose time has come, and puts
/// away those that nobody is near.
pub(crate) fn update(world: &mut impl Project, delay: u32) -> Vec<Issue> {
    let blocks = world.blocks();
    let tick = blocks.tick;
    let Some(level) = blocks.regions.level.clone() else { return Vec::new() };
    let land = blocks.scenes.land.clone();
    let (wanted, _) = keys_around(&blocks, &level, level.side / 2);
    let (kept, is_too_much) = keys_around(&blocks, &level, level.side);
    let leaving: Vec<RegionKey> =
        blocks.regions.active.iter().copied().filter(|key| !kept.contains(key)).collect();
    if !leaving.is_empty() {
        leave(world, &level, &leaving);
    }

    let regions = world.regions_mut();
    regions.asked.retain(|(key, _)| kept.contains(key));
    forget_unwanted(regions);
    for key in wanted {
        let is_asked = regions.asked.binary_search_by_key(&key, |(asked, _)| *asked);
        let Err(at) = is_asked else { continue };
        if !regions.is_active(key) {
            if let Some(LandRef(land)) = &land {
                land.ask(&level.name, key);
            }
            regions.asked.insert(at, (key, tick.saturating_add(delay)));
        }
    }
    let arriving: Vec<RegionKey> =
        regions.asked.iter().filter(|(_, due)| *due <= tick).map(|(key, _)| *key).collect();
    let mut issues = Vec::new();
    issues.extend(is_too_much.then(too_much));
    for key in arriving {
        issues.extend(arrive(world, &level, key));
    }
    make_ahead(world, &level);
    issues
}

/// Drops what was made of regions that are neither there nor on their way.
fn forget_unwanted(regions: &mut Regions) {
    let wanted = |key: &RegionKey| {
        regions.active.binary_search(key).is_ok()
            || regions.asked.binary_search_by_key(key, |(asked, _)| *asked).is_ok()
    };
    if !regions.made.regions.keys().all(wanted) {
        let dropped: Vec<RegionKey> =
            regions.made.regions.keys().copied().filter(|key| !wanted(key)).collect();
        let made = Arc::make_mut(&mut regions.made.regions);
        dropped.iter().for_each(|key| {
            made.remove(key);
        });
    }
}

/// Makes some of the regions that are on their way, so that the work of a generator is spread
/// over the ticks until they arrive.
fn make_ahead(world: &mut impl Project, level: &InRegions) {
    if level.generator.is_none() {
        return;
    }
    let tick = world.blocks().tick;
    let regions = world.blocks().regions;
    let waiting: Vec<(RegionKey, u32)> = regions
        .asked
        .iter()
        .filter(|(key, _)| !regions.made.regions.contains_key(key))
        .copied()
        .collect();
    let Some(first_due) = waiting.iter().map(|(_, due)| *due).min() else { return };
    let ticks = first_due.saturating_sub(tick).max(1);
    let count = u32::try_from(waiting.len()).unwrap_or(u32::MAX).div_ceil(ticks);
    for (_, (key, _)) in (0..count).zip(waiting) {
        base_of(world, level, key);
    }
}

/// The regions with anything in them around all that is awake, with this much room around it,
/// and whether there are more than this computer holds.
fn keys_around(blocks: &Blocks, level: &InRegions, room: i32) -> (BTreeSet<RegionKey>, bool) {
    let room_of = |room: i32| Vec2::new(Fx::int(room), Fx::int(room));
    let corners = |(low, high): (Vec2, Vec2), room: Vec2| {
        let low = Vec2::new(low.x.saturating_sub(room.x), low.y.saturating_sub(room.y));
        let high = Vec2::new(high.x.saturating_add(room.x), high.y.saturating_add(room.y));
        (RegionKey::at(low, level.side), RegionKey::at(high, level.side))
    };
    // Many things that run far away are often close to each other, and are looked up once.
    // Each with the most room that is asked for, so that what is wanted is also kept.
    let boxes: BTreeSet<_> = crate::resting::areas(blocks)
        .into_iter()
        .map(|area| (corners(area, room_of(room)), corners(area, room_of(level.side))))
        .collect();
    let mut keys = BTreeSet::new();
    let mut is_too_much = false;
    for ((low, high), most) in boxes {
        // Rules can leave things where the land has nothing. These are always kept,
        // even when the generated land around them does not fit.
        let before = keys.len();
        keys.extend(between(&blocks.regions.visited, low, high));
        if level.generator.is_some() {
            // There is land everywhere.
            if !fits(level, before, most) {
                is_too_much = true;
                continue;
            }
            let row = |y| (low.x..=high.x).map(move |x| RegionKey::new(x, y));
            keys.extend((low.y..=high.y).flat_map(row));
        } else if let Some(LandRef(land)) = &blocks.scenes.land {
            keys.extend(land.keys(&level.name, low, high));
        }
    }
    (keys, is_too_much)
}

/// The most memory that the land kept awake may take, besides what else is kept. A run may
/// not depend on the computer it runs on, so this is a fixed number and not what the machine
/// happens to have free. A game that wants more land awake than this gets an issue and leaves
/// the rest out, and a computer with less memory than this cannot play such a game at all.
const AWAKE_MEMORY: u64 = 1 << 30;

/// Whether the land kept awake fits in [`AWAKE_MEMORY`] besides the others. With a generator
/// there is land everywhere, so that what is kept awake could take any amount of memory.
fn fits(level: &InRegions, others: impl TryInto<u64>, (low, high): (RegionKey, RegionKey)) -> bool {
    // What a region takes besides the cells of its maps.
    const BYTES: u64 = 128;
    let side = u64::try_from(level.side).unwrap_or(0);
    let maps = u64::try_from(level.maps.len()).unwrap_or(u64::MAX);
    let cells = side.saturating_mul(side).saturating_mul(maps);
    let each = cells.saturating_mul(4).saturating_add(BYTES);
    let length = |low: i32, high: i32| u64::try_from(i64::from(high) - i64::from(low) + 1);
    let [wide, tall] =
        [(low.x, high.x), (low.y, high.y)].map(|(low, high)| length(low, high).unwrap_or(0));
    let others = others.try_into().unwrap_or(u64::MAX);
    let bytes = wide.saturating_mul(tall).saturating_add(others).saturating_mul(each);
    bytes <= AWAKE_MEMORY
}

fn too_much() -> Issue {
    Issue {
        row: None,
        scene: String::new(),
        object: 0,
        component: "far".to_owned(),
        field: "keeps_awake".to_owned(),
        problem: "more land is awake than fits in memory, and is left out. A `keeps_awake` or \
                  the height of a camera is very large"
            .to_owned(),
    }
}

/// The top of what this object is in, below the level. Nothing for the level itself and for
/// what belongs to the main scene.
fn top_below(blocks: &Blocks, level: &InRegions, id: EntityId) -> Option<EntityId> {
    let mut top = None;
    for around in core::iter::once(id).chain(blocks.objects.parents(id)) {
        if around == level.top {
            return top;
        }
        top = Some(around);
    }
    // Rules add objects outside of the level. Those of the main scene came from a scene.
    top.filter(|top| blocks.objects.get(*top).is_some_and(|object| object.scene_id.is_none()))
}

/// Where this object and all inside of it go, if they leave with their region.
fn region_of(blocks: &Blocks, level: &InRegions, top: EntityId) -> Option<RegionKey> {
    let is_own = level.own.iter().any(|(_, own)| *own == top);
    let is_kept = blocks.far.get(top).is_some_and(|far| far.always_loaded);
    // What has no place is nowhere. A menu, a camera or a backdrop that is not in anything
    // is always there.
    let is_screen = blocks.overlay.has(top) || blocks.camera.has(top) || blocks.backdrop.has(top);
    let is_screen = is_screen || crate::resting::is_on_screen(blocks, top);
    if is_own || is_kept || is_screen || !blocks.place.has(top) {
        return None;
    }
    let position = blocks.objects.place(blocks.place, top).position;
    Some(RegionKey::at(position, level.side))
}

/// The objects that leave with each of these regions.
fn leavers(
    blocks: &Blocks,
    level: &InRegions,
    leaving: &[RegionKey],
) -> BTreeMap<RegionKey, Vec<EntityId>> {
    let mut found: BTreeMap<RegionKey, Vec<EntityId>> = BTreeMap::new();
    let mut tops: BTreeMap<EntityId, Option<RegionKey>> = BTreeMap::new();
    for (id, _) in blocks.objects.iter() {
        let Some(top) = top_below(blocks, level, id) else { continue };
        let key = *tops
            .entry(top)
            .or_insert_with(|| region_of(blocks, level, top).filter(|key| leaving.contains(key)));
        if let Some(key) = key {
            found.entry(key).or_default().push(id);
        }
    }
    found
}

/// The maps of the level, by their IDs in its scene.
fn maps_of<'a>(blocks: &'a Blocks, level: &'a InRegions) -> impl Iterator<Item = (u32, EntityId)> {
    level.own.iter().copied().filter(|(_, id)| blocks.tiles.has(*id))
}

/// What a region holds before anyone changed it: what was made by hand, and what the generator
/// of the level adds to it.
fn base_of(world: &mut impl Project, level: &InRegions, key: RegionKey) -> Arc<Region> {
    if let Some(region) = world.blocks().regions.made.regions.get(&key) {
        return region.clone();
    }
    let land = world.blocks().scenes.land.clone();
    let made = land.map(|LandRef(land)| land.region(&level.name, key)).unwrap_or_default();
    let Some(generator) = level.generator else { return made };
    let mut layers = core::mem::take(&mut world.regions_mut().made.layers);
    let region = {
        let blocks = world.blocks();
        let maps = level.maps.iter().map(|shape| {
            let sheet = sheet_of(blocks.sheets, &shape.picture);
            NewMap { shape, sheet }
        });
        let making = Making {
            level: &level.name,
            side: level.side,
            seed: level.seed,
            generator,
            maps: maps.collect(),
        };
        Arc::new(making.region(key, &made, &mut layers))
    };
    let made = &mut world.regions_mut().made;
    made.layers = layers;
    Arc::make_mut(&mut made.regions).insert(key, region.clone());
    region
}

/// The maps of a level as they are, for its generator.
fn map_shapes(blocks: &Blocks, own: &[(u32, EntityId)]) -> Vec<MapShape> {
    let found = own.iter().filter_map(|&(id, map)| {
        let tiles = blocks.tiles.get(map)?;
        let name = blocks.objects.get(map)?.name.clone();
        let grid = grid_of(blocks.sheets, tiles);
        let (place, size) = tiles.grid(&blocks.objects.place(blocks.place, map));
        let picture = tiles.picture.clone();
        Some(MapShape { name, id, grid, place, size, picture })
    });
    found.collect()
}

fn leave(world: &mut impl Project, level: &InRegions, leaving: &[RegionKey]) {
    let blocks = world.blocks();
    let takes_objects = blocks.game.far_objects == crate::FarObjects::Leave;
    let mut objects =
        if takes_objects { leavers(&blocks, level, leaving) } else { BTreeMap::new() };
    for &key in leaving {
        let left = Left {
            away: objects.remove(&key).unwrap_or_default(),
            maps: take_tiles(world, level, key),
            ..Left::default()
        };
        put_away(world, key, left);
    }
}

/// Takes the values of the objects that leave out of the tables.
fn put_away(world: &mut impl Project, key: RegionKey, mut left: Left) {
    let (objects, tables) = world.tables_mut();
    if !left.away.is_empty() {
        for (table, values) in tables {
            if let Some((values, hash)) = values.take(&left.away) {
                left.values.push(Stored { table, values, hash });
            }
        }
    }
    for id in &left.away {
        objects.set_away(*id, true);
    }
    let regions = world.regions_mut();
    Arc::make_mut(&mut regions.visited).insert(key, Arc::new(left.hashed()));
    if let Ok(at) = regions.active.binary_search(&key) {
        regions.active.remove(at);
    }
}

/// Takes the tiles of a region out of the maps, and returns those of the maps that differ
/// from what the land has.
fn take_tiles(world: &mut impl Project, level: &InRegions, key: RegionKey) -> Vec<(u32, Cells)> {
    let base = base_of(world, level, key);
    let (low, high) = key.corners(level.side);
    let blocks = world.blocks();
    let mut taken = Vec::new();
    for (scene_id, map) in maps_of(&blocks, level) {
        let mut kept = Cells::default();
        for (cell, tile) in crate::tiles::tiles_in(&blocks, map, low, high) {
            kept.set(cell, Some(tile));
        }
        taken.push((scene_id, map, kept));
    }
    let mut changed = Vec::new();
    let tables = world.mapped().tiles;
    for (scene_id, map, kept) in taken {
        for (cell, _) in kept.iter() {
            tables[map].cells.set(cell, None);
        }
        let is_as_before = match base.cells(scene_id) {
            Some(base) => *base == kept,
            None => kept.is_empty(),
        };
        if !is_as_before {
            changed.push((scene_id, kept));
        }
    }
    changed
}

fn arrive(world: &mut impl Project, level: &InRegions, key: RegionKey) -> Vec<Issue> {
    let base = base_of(world, level, key);
    let left = world.blocks().regions.visited.get(&key).cloned();
    let scenes = world.moving().scenes.clone();
    let mut issues = Vec::new();
    match &left {
        None => {
            put_tiles(world, level, &base.maps);
            issues = add_objects(world, &scenes, level, key, &base.objects);
        }
        Some(left) => {
            let is_kept = |map: u32| left.maps.iter().any(|(kept, _)| *kept == map);
            let unchanged: Vec<(u32, Cells)> =
                base.maps.iter().filter(|(map, _)| !is_kept(*map)).cloned().collect();
            put_tiles(world, level, &unchanged);
            put_tiles(world, level, &left.maps);
            bring_back(world, left);
        }
    }
    let regions = world.regions_mut();
    // That the region was there is kept, so that its objects are never added again.
    Arc::make_mut(&mut regions.visited).insert(key, Arc::default());
    if let Err(at) = regions.active.binary_search(&key) {
        regions.active.insert(at, key);
    }
    regions.asked.retain(|(asked, _)| *asked != key);
    issues
}

/// Adds the objects of a region that was not there yet, and says in the log what does not fit.
fn add_objects(
    world: &mut impl Project,
    scenes: &Scene,
    level: &InRegions,
    key: RegionKey,
    objects: &[SceneObject],
) -> Vec<Issue> {
    // Such as a reference to an object of another region, which may not be there.
    let mut issues = crate::load::add_region(world, scenes, level.top, &level.own, objects);
    for issue in &mut issues {
        issue.scene.clone_from(&level.name);
        let (x, y, object) = (key.x, key.y, issue.object);
        let (component, field, problem) = (&issue.component, &issue.field, &issue.problem);
        world
            .log_mut()
            .write(format!("Region {x} {y}, object {object:08x}, {component} {field}: {problem}"));
    }
    issues
}

/// Sets tiles, but not where there is one already: rules put it there while the region was
/// away.
fn put_tiles(world: &mut impl Project, level: &InRegions, maps: &[(u32, Cells)]) {
    let tables = world.mapped().tiles;
    for (map, cells) in maps {
        let map = level.own.iter().find(|(own, _)| own == map).map(|(_, id)| *id);
        let Some(tiles) = map.and_then(|map| tables.get_mut(map)) else { continue };
        for (cell, tile) in cells.iter() {
            if tiles.cells.get(cell).is_none() {
                tiles.cells.set(cell, Some(tile));
            }
        }
    }
}

fn bring_back(world: &mut impl Project, left: &Left) {
    let (objects, mut tables) = world.tables_mut();
    let is_there = |id| objects.get(id).is_some();
    for stored in &left.values {
        let table = tables.iter_mut().find(|(name, _)| *name == stored.table);
        if let Some((_, table)) = table {
            table.put(&*stored.values, &is_there);
        }
    }
    for id in &left.away {
        objects.set_away(*id, false);
    }
}

/// Whether what is at a place is in the world: it is, unless the level is loaded in regions and
/// the region there has something that has not arrived.
pub fn is_loaded(blocks: &Blocks, position: Vec2) -> bool {
    let Some(level) = &blocks.regions.level else { return true };
    let key = RegionKey::at(position, level.side);
    let land = blocks.scenes.land.as_ref();
    let has_land = land.is_some_and(|LandRef(land)| !land.keys(&level.name, key, key).is_empty());
    let has_more =
        level.generator.is_some() || has_land || blocks.regions.visited.contains_key(&key);
    blocks.regions.is_active(key) || !has_more
}
