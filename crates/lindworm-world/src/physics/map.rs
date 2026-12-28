//! Where the tiles of a map are.

use lindworm_sim::{EntityId, StateHash, StateHasher, Vec2};

use super::area::Area;
use super::fine::{Fine, Fine2};
use super::solid::Solid;
use super::solver::Mover;
use super::{haste_of, turn};
use crate::layers::Meets;
use crate::{Cell, Cells, Grid, Place, Sheet, Tile, Tiles};

/// A map that something can meet. It only borrows, so that it costs nothing to make one.
#[derive(Clone)]
pub struct Map<'a> {
    pub object: EntityId,
    pub tiles: &'a Tiles,
    pub sheet: Option<&'a Sheet>,
    /// Both are those of its [`Tiles::grid`].
    pub place: Place,
    pub size: Vec2,
    pub is_solid: bool,
}

impl<'a> Map<'a> {
    pub fn new(
        object: EntityId,
        tiles: &'a Tiles,
        sheet: Option<&'a Sheet>,
        place: &Place,
    ) -> Map<'a> {
        let (place, size) = tiles.grid(place);
        Map { object, tiles, sheet, place, size, is_solid: true }
    }

    pub fn meets(&self) -> Meets<'a> {
        Meets { layers: &self.tiles.layers, meets: &self.tiles.meets }
    }

    pub fn cells(&self) -> &'a Cells {
        &self.tiles.cells
    }

    /// Width and height of a tile in the world.
    pub fn tile_size(&self) -> Fine2 {
        let (size, scale) = (Fine2::from(self.size), Fine2::from(self.place.scale));
        Fine2::new(size.x * scale.x, size.y * scale.y)
    }

    pub fn along(&self) -> Fine2 {
        Fine2::from_turn(turn(self.place.angle))
    }

    /// Sums up all about it except of its cells.
    pub fn look(&self) -> u64 {
        let Tiles { picture, friction, layers, meets, .. } = self.tiles;
        let mut hasher = StateHasher::new();
        self.object.hash_into(&mut hasher);
        picture.hash_into(&mut hasher);
        friction.hash_into(&mut hasher);
        layers.hash_into(&mut hasher);
        meets.hash_into(&mut hasher);
        self.place.hash_into(&mut hasher);
        self.size.hash_into(&mut hasher);
        self.is_solid.hash_into(&mut hasher);
        hasher.finish()
    }

    pub fn grid(&self) -> Grid {
        self.sheet.map_or(Grid::Square, |sheet| sheet.grid)
    }

    /// The tiles that a box around `center` reaches, which goes this far to all sides.
    pub fn cells_near(
        &self,
        center: Fine2,
        reach: Fine2,
    ) -> impl Iterator<Item = (Cell, Tile)> + use<'a> {
        let (size, along) = (self.tile_size(), self.along());
        let middle = (center - self.place.position.into()).turned_back(along);
        // An upright box around it, as the map sees it.
        let (x, y) = (along.x.abs(), along.y.abs());
        let reach = Fine2::new(reach.x * x + reach.y * y, reach.x * y + reach.y * x);
        let cell = |at: Fine2| Cell::new(at.x.over(size.x).floor(), at.y.over(size.y).floor());
        let quarters = |at: Fine2| {
            let quarters = |at: Fine, size: Fine| (at.over(size) * Fine::ratio(4, 1)).floor();
            [quarters(at.x, size.x), quarters(at.y, size.y)].map(i64::from)
        };
        let grid = self.grid();
        let (low, high) = (middle - reach, middle + reach);
        let is_square = grid == Grid::Square;
        let ends = if is_square { [[0; 2]; 2] } else { [quarters(low), quarters(high)] };
        let [low, high] =
            if is_square { [cell(low), cell(high)] } else { grid.around(ends[0], ends[1]) };
        let has_size = size.x > Fine::ZERO && size.y > Fine::ZERO;
        let tiles = has_size.then(|| self.cells().within(low, high));
        let is_near = move |cell: Cell| is_square || grid.reaches(cell, ends[0], ends[1]);
        tiles.into_iter().flatten().filter(move |(cell, _)| is_near(*cell))
    }

    /// Around all of its tiles, with room for how far its mover can get in a tick.
    pub fn area(&self, mover: &Mover) -> Option<Area> {
        let [low, high] = self.cells().bounds()?;
        Some(self.area_of(low, high, mover))
    }

    /// Like [`Map::area`], but maybe larger than needed. It takes no time, also with a very
    /// large map, so it is for what asks in every tick.
    pub fn wide_area(&self, mover: &Mover) -> Option<Area> {
        let [low, high] = self.cells().room()?;
        Some(self.area_of(low, high, mover))
    }

    /// The same for the tiles from one cell to another one.
    pub fn area_of(&self, low: Cell, high: Cell, mover: &Mover) -> Area {
        // In some grids, the first cell is not the one that is furthest to the left or down.
        let ends = [low, high, Cell::new(low.x, high.y), Cell::new(high.x, low.y)];
        let [first, others @ ..] =
            ends.map(|cell| self.middle(cell)).map(|at| Area::between(at, at));
        let Area { low, high } = others.into_iter().fold(first, Area::with);
        // Tiles can reach further than their cell, but never as far as two of them.
        let room = self.tile_size() + self.tile_size();
        let half = (high - low) * Fine::ratio(1, 2) + room;
        let along = self.along();
        let middle = (low + high) * Fine::ratio(1, 2);
        let center = Fine2::from(self.place.position) + middle.turned(along);
        let solid = Solid { center, along, half, is_round: false };
        let reach = (center - mover.position).length() + half.length();
        let haste = haste_of(mover, reach);
        let reach = solid.reach() + Fine2::new(haste, haste);
        Area::between(center - reach, center + reach)
    }

    /// Where the middle of a cell is, seen from the place of the map, but not turned.
    pub fn middle(&self, cell: Cell) -> Fine2 {
        let (size, [x, y]) = (self.tile_size(), self.grid().middle(cell));
        Fine2::new(size.x * Fine::ratio(x, 4), size.y * Fine::ratio(y, 4))
    }
}
