//! Finds the solid tiles that something could touch.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::mem::take;
use core::ops::Range;

use lindworm_crew::each_block;
use lindworm_sim::EntityId;

use super::area::Area;
use super::fine::{Fine, Fine2};
use super::haste_of;
use super::line::tile_outline;
use super::map::Map;
use super::parts::Tiling;
use super::shapes::{InCell, Nine};
use super::solver::{Grip, Part};
use super::tick::Tick;
use crate::tiles::Reader;
use crate::{Cell, TileForm};

/// For so many parts, looking for tiles is worth a thread of its own.
const PARTS: u32 = 64;

/// The number of a shape that nobody worked out yet.
const UNKNOWN: u32 = u32::MAX;

/// A map, the way this tick sees it.
struct Surface {
    /// Which of the maps it is.
    number: u32,
    /// That of its shapes.
    kind: u32,
    mover: u32,
    /// The body that it belongs to, if that sleeps.
    sleeper: Option<EntityId>,
    /// Whether it is only looked at where a sleeping body is.
    only_sleepers: bool,
    /// Around all of its tiles, and where they can get in this tick.
    area: Area,
}

/// The tiles close to some parts.
#[derive(Default)]
struct Near {
    /// Each with the number of the part.
    tiles: Vec<(u32, Part)>,
    unknown: Vec<Unknown>,
}

/// A tile with a shape that nobody worked out yet.
struct Unknown {
    /// Its place among the tiles.
    place: u32,
    kind: u32,
    around: Nine,
}

/// Which maps to make tiles for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Maps {
    /// Those of sleeping bodies.
    Asleep,
    /// All others.
    Awake,
    /// Those that move, and only where a sleeping body is.
    Moving,
}

impl Tick {
    /// Adds the tiles that parts could touch, and a pair for each. A tile that is close to several
    /// parts is there for each of them. Maps do not touch each other.
    pub fn find_tiles(mut self, which: Maps, found: &mut Vec<[u32; 2]>) -> Tick {
        let count = self.areas.count();
        let surfaces = self.surfaces(which);
        if surfaces.is_empty() || count == 0 {
            return self;
        }
        let ((mut tick, _), blocks) =
            each_block((self, surfaces), count, PARTS, |(tick, surfaces), parts| {
                let mut near = Near::default();
                for surface in surfaces {
                    tick.look_at(surface, parts.clone(), &mut near);
                }
                near
            });
        for near in blocks {
            tick.add_tiles(near, found);
        }
        tick
    }

    fn surfaces(&mut self, which: Maps) -> Vec<Surface> {
        let mut shapes = take(&mut self.solver.shapes);
        shapes.begin(&self.world.scenes);
        let maps = (0..).zip(self.world.maps()).filter_map(|(number, map)| {
            let sleeper = self.sleeper_of(map.object);
            let mover = self.mover_of(map.object);
            let is_wanted = match which {
                Maps::Asleep => sleeper.is_some(),
                Maps::Awake => sleeper.is_none(),
                Maps::Moving => sleeper.is_none() && mover != 0,
            };
            if !is_wanted {
                return None;
            }
            let area = map.wide_area(&self.solver.movers[mover])?;
            let only_sleepers = which == Maps::Moving;
            let kind = shapes.kind_of(&map);
            Some(Surface { number, kind, mover, sleeper, area, only_sleepers })
        });
        let surfaces = maps.collect();
        self.solver.shapes = shapes;
        surfaces
    }

    fn look_at(&self, surface: &Surface, parts: Range<u32>, near: &mut Near) {
        let (shapes, movers) = (&self.solver.shapes, &self.solver.movers);
        let (map, mover) = (self.world.map(surface.number), &movers[surface.mover]);
        let tiling = Tiling::new(&map, (surface.mover, mover), surface.sleeper);
        let has_platforms = map.is_solid && shapes.has_platforms(surface.kind);
        let mut cells = Reader::new(map.cells());
        for index in parts {
            let (part, area) = (&self.solver.parts[index], &self.areas[index]);
            if surface.only_sleepers && part.sleeper.is_none() {
                continue;
            }
            // What stands still is only looked at when one of the two is new, as a sleeping
            // map is with what stands around it.
            let is_new = surface.sleeper.is_some()
                && part.sleeper.is_none()
                && (self.known.is_fresh(map.object) || self.known.is_fresh(part.object));
            let is_near = (part.mover != surface.mover || is_new) && area.meets(&surface.area);
            let is_plain = part.is_plain && map.meets().is_plain();
            if !is_near || !is_plain && !self.world.agree_with(part.object, map.meets()) {
                continue;
            }
            // The middle and half of the size of what is around the part.
            let half = (area.high - area.low) * Fine::ratio(1, 2);
            let center = area.low + half;
            let far = if mover.spin == Fine::ZERO {
                Fine::ZERO
            } else {
                (center - mover.position).length() + part.half.length()
            };
            let haste = haste_of(mover, far);
            let reach = half + Fine2::new(haste, haste);
            // What passes through a platform has to meet the tiles next to it as if there
            // were nothing in its cell.
            let is_loose = movers[part.mover].is_loose() || mover.is_loose();
            let is_picky = has_platforms && part.is_solid && is_loose;
            let is_held = is_picky && Grip::is_any(&self.touches.grips, [part.object, map.object]);
            let mut known = BTreeMap::new();
            let mut is_there = |cell: Cell| {
                let holds = || self.holds_at(&map, &tiling, cell, part, is_held);
                !is_picky || *known.entry(cell).or_insert_with(holds)
            };
            for (cell, tile) in map.cells_near(center, reach) {
                // Backgrounds are painted with many tiles that have none.
                let form = shapes.form(surface.kind, tile);
                if form.is_none() || !is_there(cell) {
                    continue;
                }
                let nine = shapes.around(surface.kind, cell, |cell| {
                    if is_there(cell) { cells.bits(cell) } else { 0 }
                });
                let shape = match shapes.known(surface.kind, &nine) {
                    Some(None) => continue,
                    Some(Some(shape)) => shape,
                    None => {
                        let place = near.tiles.len() as u32;
                        near.unknown.push(Unknown { place, kind: surface.kind, around: nine });
                        UNKNOWN
                    }
                };
                near.tiles.push((index, tiling.part(cell, form, Some(InCell { cell, shape }))));
            }
        }
    }

    /// Whether the tile in a cell stops this part. Only platforms can let it through.
    fn holds_at(&self, map: &Map, tiling: &Tiling, cell: Cell, part: &Part, is_held: bool) -> bool {
        let Some(tile) = map.cells().get(cell) else { return true };
        let form = map.sheet.and_then(|sheet| sheet.form(tile.number));
        if !form.is_some_and(TileForm::is_platform) {
            return true;
        }
        let Some(outline) = tile_outline(map, tile) else { return true };
        self.lies_on(&tiling.part(cell, form, None), &outline, part, is_held)
    }

    fn add_tiles(&mut self, near: Near, found: &mut Vec<[u32; 2]>) {
        let mut unknown = near.unknown.into_iter().peekable();
        for (place, (index, mut part)) in (0..).zip(near.tiles) {
            if let Some(new) = unknown.next_if(|unknown| unknown.place == place) {
                let shape = self.solver.shapes.learn(new.kind, &new.around);
                // Other tiles can cover it.
                let Some(shape) = shape else { continue };
                part.tile = part.tile.map(|tile| InCell { shape, ..tile });
            }
            found.push([index, self.solver.parts.push(part)]);
        }
    }
}
