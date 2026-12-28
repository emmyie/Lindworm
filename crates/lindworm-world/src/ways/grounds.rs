//! Which grid a walker goes over. Maps whose cells lie in the same way share one, which is
//! most often all maps of a level. A level with maps of another kind, such as a mine seen from
//! the side under a world of diamonds, has one for each.

use alloc::vec::Vec;

use lindworm_sim::{Fx, Vec2};

use super::WITHOUT_MAP;
use super::lattice::Lattice;
use super::obstacles::Land;
use crate::physics::is_solid;
use crate::sprite::sheet_of;
use crate::tiles::{Grid, box_of, cell_in, center_in};
use crate::{Cell, Place};

/// One grid that ways go over, and where.
#[derive(Clone, PartialEq, Debug)]
pub struct Ground {
    pub lattice: Lattice,
    /// The boxes around the tiles of its solid maps.
    pub areas: Vec<Area>,
}

/// The box around the tiles of a map, counted in its cells.
#[derive(Clone, PartialEq, Debug)]
pub struct Area {
    grid: Grid,
    place: Place,
    size: Vec2,
    low: Cell,
    high: Cell,
}

impl Area {
    /// Whether a place is inside. Over a map of upright squares, `headroom` above it counts as
    /// well, where somebody jumps.
    fn holds(&self, at: Vec2, headroom: Fx) -> bool {
        let is_between = |cell: Cell| {
            (self.low.x..=self.high.x).contains(&cell.x)
                && (self.low.y..=self.high.y).contains(&cell.y)
        };
        let cell_of = |at| cell_in(self.grid, &self.place, self.size, at);
        let below = Vec2::new(at.x, at.y - headroom);
        is_between(cell_of(at)) || (headroom > Fx::ZERO && is_between(cell_of(below)))
    }

    /// The lower left and the upper right corner of a box in the world around all of it.
    fn in_the_world(&self) -> [Vec2; 2] {
        let corners = [
            self.low,
            self.high,
            Cell::new(self.low.x, self.high.y),
            Cell::new(self.high.x, self.low.y),
        ];
        let middles = corners.map(|cell| center_in(self.grid, &self.place, self.size, cell));
        let [mut low, mut high] = [middles[0], middles[0]];
        for at in middles {
            (low.x, low.y) = (low.x.min(at.x), low.y.min(at.y));
            (high.x, high.y) = (high.x.max(at.x), high.y.max(at.y));
        }
        [low - self.size, high + self.size]
    }
}

impl Ground {
    /// Whether maps of this kind of grid are its own.
    pub fn is_of(&self, grid: Grid) -> bool {
        self.lattice.grid == grid
    }

    pub fn holds(&self, at: Vec2, headroom: Fx) -> bool {
        self.areas.iter().any(|area| area.holds(at, headroom))
    }

    /// The cells of a map of another kind of grid that lie where this ground is: the lowest and
    /// the highest one. `None` for a ground without maps.
    pub fn overlap(&self, grid: Grid, place: &Place, size: Vec2) -> Option<[Cell; 2]> {
        let boxes = self.areas.iter().map(Area::in_the_world);
        let around = boxes.reduce(|[low, high], [first, last]| {
            [
                Vec2::new(low.x.min(first.x), low.y.min(first.y)),
                Vec2::new(high.x.max(last.x), high.y.max(last.y)),
            ]
        })?;
        Some(box_of(grid, place, size, around))
    }
}

/// A solid map as far as grids go.
struct Found {
    is_solid: bool,
    cells: Fx,
    lattice: Lattice,
    area: Option<Area>,
}

/// The grounds of a level. The first one is that of the solid map with the smallest cells, or
/// else of any map with them, and it is where nobody else is. Each further kind of grid among
/// the solid maps has one, and without upright squares there is one for jumpers.
pub fn grounds_of(land: &Land) -> Vec<Ground> {
    let mut maps = maps_of(land);
    maps.sort_by_key(|map| (!map.is_solid, map.cells));
    let mut grounds: Vec<Ground> = Vec::new();
    for map in maps {
        if let Some(ground) = grounds.iter_mut().find(|ground| ground.is_of(map.lattice.grid)) {
            ground.areas.extend(map.area);
        } else if grounds.is_empty() || map.is_solid {
            let areas = map.area.into_iter().collect();
            grounds.push(Ground { lattice: map.lattice, areas });
        }
    }
    // Without a map there are no upright squares either.
    if grounds.iter().all(|ground| ground.lattice.upright().is_none()) {
        grounds.push(squares());
    }
    grounds
}

fn squares() -> Ground {
    Ground { lattice: Lattice::of_squares(WITHOUT_MAP), areas: Vec::new() }
}

fn maps_of(land: &Land) -> Vec<Found> {
    let mut found = Vec::new();
    for (id, tiles) in land.tiles.iter_all() {
        let Some(sheet) = sheet_of(land.sheets, &tiles.picture) else { continue };
        let stands = is_solid(land.collider, id) && !land.body.has(id);
        let is_solid = stands && sheet.forms.values().any(|form| !form.is_platform());
        let (place, size) = tiles.grid(&land.objects.place(land.place, id));
        let cells = (size.x * place.scale.x).saturating_mul(size.y * place.scale.y);
        if cells <= Fx::ZERO {
            continue;
        }
        let grid = sheet.grid;
        let holds_walls = stands && !sheet.forms.is_empty();
        let room = holds_walls.then(|| tiles.cells.room()).flatten();
        let area = room.map(|[low, high]| Area { grid, place: place.clone(), size, low, high });
        let lattice = Lattice::new(grid, place, size);
        found.push(Found { is_solid, cells, lattice, area });
    }
    found
}

/// The ground of a walker at a place. A jumper needs upright squares.
pub fn ground_for(grounds: &[Ground], at: Vec2, jumps: Option<Fx>) -> u32 {
    if grounds.len() == 1 {
        return 0;
    }
    let is_fit = |ground: &Ground| jumps.is_none() || ground.lattice.upright().is_some();
    let headroom = jumps.unwrap_or(Fx::ZERO);
    let fit = |ground: &Ground| is_fit(ground) && ground.holds(at, headroom);
    let number = grounds.iter().position(fit).or_else(|| {
        // The last one, which has no maps, takes the jumpers that are on none.
        let first_fits = grounds.first().is_some_and(is_fit);
        if first_fits { Some(0) } else { grounds.iter().rposition(is_fit) }
    });
    number.unwrap_or(0) as u32
}
