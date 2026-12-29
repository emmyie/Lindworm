//! Maps that are painted with tiles.

mod cells;
mod chunks;
mod form;
mod grid;
mod kind;
mod reach;

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Table, Vec2};

pub(crate) use cells::FURTHEST;
pub(crate) use cells::Reader;
pub use cells::{Cell, Cells, CellsWriter, Tile};
pub use form::{Edge, TileForm, edges};
pub use grid::{CellRow, CellSide, Grid, Quarters};
pub use kind::{Joints, Paint, TileKind, kind_of, paint, paint_while};
pub use reach::{MOST_ASKED, cell_route, cells_in_reach};

use crate::physics::fine::{Fine, Fine2};
use crate::picture::length;
use crate::sprite::sheet_of;
use crate::{Blocks, Color, Component, Layers, PictureFile, Place, Project, Sheet};

/// Fills a grid with tiles from a picture, for floors, walls and whole levels. Which
/// tiles are solid is a part of the picture.
///
/// The lower left corner of the cell 0, 0 is at the place of the object. The cells can also be
/// hexagons or diamonds, which is a part of the picture as well.
#[derive(Component, Debug)]
pub struct Tiles {
    /// A PNG file in the folder `pictures`. Each of its frames is a tile.
    pub picture: PictureFile,
    /// Width and height of one cell.
    #[default(1, 1)]
    pub size: Vec2,
    /// The picture is multiplied with this color, so white leaves it as it is.
    #[default(0xFFFFFF)]
    pub color: Color,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
    /// How well solid tiles grip what touches them. At 0, everything slides off.
    #[default(0.5)]
    #[range(0..=1)]
    pub friction: Fx,
    /// What its solid tiles are, such as `wall`, as with a collider.
    #[later]
    pub layers: Layers,
    /// The layers that its solid tiles touch. Without any, they touch everything that does
    /// not leave them out.
    #[later]
    pub meets: Layers,
    /// Lets every row of tiles stand on the ground by itself, so that somebody walks behind
    /// one wall and in front of the next. This needs `by_height` in the drawing of the map.
    #[later]
    pub by_row: bool,
    /// Which tile is where.
    pub cells: Cells,
    /// For how many ticks its tiles have been moving, if the picture has any that do.
    #[hidden]
    #[later]
    pub age: u32,
}

impl Tiles {
    /// The place of a map and the size of its tiles, as everything has to see them that asks
    /// where a cell is. A map is never mirrored, so neither the scale nor the size has a sign.
    pub fn grid(&self, place: &Place) -> (Place, Vec2) {
        let unsigned = |value: Vec2| Vec2::new(length(value.x), length(value.y));
        (Place { scale: unsigned(place.scale), ..place.clone() }, unsigned(self.size))
    }
}

/// How the cells of maps with this picture lie next to each other.
pub(crate) fn grid_of(sheets: &[Sheet], tiles: &Tiles) -> Grid {
    sheet_of(sheets, &tiles.picture).map_or(Grid::Square, |sheet| sheet.grid)
}

/// What painting a map needs.
pub struct Mapped<'a> {
    pub tiles: &'a mut Table<Tiles>,
    pub sheets: &'a [Sheet],
}

/// Runs at the end of every tick.
pub fn move_tiles(world: Mapped) {
    for (_, tiles) in world.tiles.iter_mut() {
        if sheet_of(world.sheets, &tiles.picture).is_some_and(|sheet| !sheet.motions.is_empty()) {
            tiles.age = tiles.age.saturating_add(1);
        }
    }
}

/// The cell of a map that a place in the world is in.
#[track_caller]
pub fn cell_at(world: &impl Project, map: EntityId, position: Vec2) -> Cell {
    let Blocks { objects, place, tiles, sheets, .. } = world.blocks();
    let grid = grid_of(sheets, &tiles[map]);
    let (place, size) = tiles[map].grid(&objects.place(place, map));
    cell_in(grid, &place, size, position)
}

/// The same for a map with this grid, at this place, with tiles of this size.
pub(crate) fn cell_in(grid: Grid, place: &Place, size: Vec2, position: Vec2) -> Cell {
    let inner = place.inner_point(position);
    if grid != Grid::Square && size.x != Fx::ZERO && size.y != Fx::ZERO {
        let [x, y] = [(inner.x, size.x), (inner.y, size.y)]
            .map(|(inner, size)| Fine::from(inner).over(size.into()));
        return grid.cell_under(Fine2::new(x, y));
    }
    let cell = |inner: Fx, size: Fx| {
        if size == Fx::ZERO { 0 } else { inner.saturating_div(size).floor() }
    };
    Cell::new(cell(inner.x, size.x), cell(inner.y, size.y))
}

/// Where the middle of a cell is in the world.
#[track_caller]
pub fn cell_center(world: &impl Project, map: EntityId, cell: Cell) -> Vec2 {
    let Blocks { objects, place, tiles, sheets, .. } = world.blocks();
    let grid = grid_of(sheets, &tiles[map]);
    let (place, size) = tiles[map].grid(&objects.place(place, map));
    center_in(grid, &place, size, cell)
}

/// The same for a map with this grid, at this place, with tiles of this size.
pub(crate) fn center_in(grid: Grid, place: &Place, size: Vec2, cell: Cell) -> Vec2 {
    if grid != Grid::Square {
        // The quarters are shifted into a Fine, which loses the bits above 2^31. A cell
        // further out than a map can hold is cut to the furthest one, so that it looks
        // strange rather than coming back as another cell, as the square way below does.
        let cell = Cell::new(cell.x.clamp(-FURTHEST, FURTHEST), cell.y.clamp(-FURTHEST, FURTHEST));
        let [x, y] = grid.middle(cell).map(|quarters| Fine::ratio(quarters, 4));
        return place.point(Fine2::new(x * size.x.into(), y * size.y.into()).to_vec());
    }
    let most = Fx::MAX.floor() - 1;
    let middle = |cell: i32, size: Fx| {
        (Fx::int(cell.clamp(-most, most)) + Fx::ratio(1, 2)).saturating_mul(size)
    };
    let inner = Vec2::new(middle(cell.x, size.x), middle(cell.y, size.y));
    place.point(inner)
}

/// A box of cells around all of a part of the world, from `low` to `high`, with a little room
/// around it.
pub(crate) fn box_of(grid: Grid, place: &Place, size: Vec2, [low, high]: [Vec2; 2]) -> [Cell; 2] {
    // The corners as seen from the map are within a box of cells, turned or not.
    let corners = [low, high, Vec2::new(low.x, high.y), Vec2::new(high.x, low.y)];
    let [first, others @ ..] = corners.map(|corner| cell_in(grid, place, size, corner));
    let lowest =
        others.iter().fold(first, |all, cell| Cell::new(all.x.min(cell.x), all.y.min(cell.y)));
    let highest =
        others.iter().fold(first, |all, cell| Cell::new(all.x.max(cell.x), all.y.max(cell.y)));
    [lowest.beside(-2, -2), highest.beside(2, 2)]
}

/// The tiles of a map whose middle is in a box, from `low` up to but not including `high`.
pub(crate) fn tiles_in(blocks: &Blocks, map: EntityId, low: Vec2, high: Vec2) -> Vec<(Cell, Tile)> {
    let Some(tiles) = blocks.tiles.get(map) else { return Vec::new() };
    let grid = grid_of(blocks.sheets, tiles);
    let (place, size) = tiles.grid(&blocks.objects.place(blocks.place, map));
    let [lowest, highest] = box_of(grid, &place, size, [low, high]);
    let is_inside = |(cell, _): &(Cell, Tile)| {
        let middle = center_in(grid, &place, size, *cell);
        middle.x >= low.x && middle.x < high.x && middle.y >= low.y && middle.y < high.y
    };
    tiles.cells.within(lowest, highest).filter(is_inside).collect()
}

/// The cells that have a side in common with this one, counterclockwise.
#[track_caller]
pub fn cells_beside(world: &impl Project, map: EntityId, cell: Cell) -> Vec<Cell> {
    let Blocks { tiles, sheets, .. } = world.blocks();
    grid_of(sheets, &tiles[map]).neighbors(cell).collect()
}

/// Over how many sides the shortest way between two cells leads, if nothing is in it.
#[track_caller]
pub fn cell_distance(world: &impl Project, map: EntityId, from: Cell, to: Cell) -> i32 {
    let Blocks { tiles, sheets, .. } = world.blocks();
    grid_of(sheets, &tiles[map]).distance(from, to)
}

#[track_caller]
pub fn tile_kind(world: &impl Project, map: EntityId, cell: Cell) -> Option<&str> {
    let Blocks { tiles, sheets, .. } = world.blocks();
    let tiles = &tiles[map];
    kind_of(sheet_of(sheets, &tiles.picture), tiles.cells.get(cell)?)
}

#[track_caller]
pub fn cells_of_kind(world: &impl Project, map: EntityId, kind: &str) -> Vec<Cell> {
    let Blocks { tiles, sheets, .. } = world.blocks();
    let tiles = &tiles[map];
    let sheet = sheet_of(sheets, &tiles.picture);
    let found = tiles.cells.iter().filter(|(_, tile)| kind_of(sheet, *tile) == Some(kind));
    let mut found: Vec<Cell> = found.map(|(cell, _)| cell).collect();
    // By rows and not by chunks, which nobody could make sense of.
    found.sort_by_key(|cell| (cell.y, cell.x));
    found
}

/// # Panics
///
/// If the picture has no such kind of tiles.
#[track_caller]
pub fn set_tile(world: &mut impl Project, map: EntityId, cell: Cell, new: Paint) {
    let Mapped { tiles, sheets } = world.mapped();
    let map = &mut tiles[map];
    let sheet = sheet_of(sheets, &map.picture);
    if let Err(kind) = paint(&mut map.cells, sheet, &[(cell, new)]) {
        panic!("{} has no kind of tiles called `{kind}`", map.picture.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell beyond the furthest one a map can hold is cut to it on every grid, so that
    /// the quarters cannot lose bits when they are shifted into a Fine.
    #[test]
    fn a_cell_beyond_the_furthest_is_cut_to_it() {
        let place = Place::default();
        let size = Vec2::new(Fx::ONE, Fx::ONE);
        let far = Cell::new(i32::MAX, i32::MIN);
        let cut = Cell::new(FURTHEST, -FURTHEST);
        for grid in [Grid::HexagonRows, Grid::HexagonColumns, Grid::Isometric, Grid::IsometricRows]
        {
            assert_eq!(center_in(grid, &place, size, far), center_in(grid, &place, size, cut));
        }
    }
}
