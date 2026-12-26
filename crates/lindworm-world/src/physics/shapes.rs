//! The solid parts of the tiles that something is close to.

use alloc::collections::BTreeMap;

use super::block::Block;
use super::fine::Fine2;
use crate::{Cell, Sheet, Tile, TileForm, Tiles, edges};

/// Where a tile and the eight around it are, in steps of the [`Grid`](crate::Grid)
/// from the one in the middle.
const PLACES: [[i32; 2]; 9] =
    [[-1, -1], [0, -1], [1, -1], [-1, 0], [0, 0], [1, 0], [-1, 1], [0, 1], [1, 1]];

/// The [`Tile::to_bits`] of the tiles at the [`PLACES`].
type Nine = [u16; 9];

/// The solid parts of the tiles of one map, for one tick. Most tiles of a floor or a
/// wall have the same tiles around them, and then the same solid part, which is only
/// worked out once. Nothing is kept for the next tick, because it would have to be a
/// part of the state.
pub struct Shapes<'a> {
    tiles: &'a Tiles,
    sheet: &'a Sheet,
    /// Width and height of a tile.
    size: Fine2,
    known: BTreeMap<Nine, Option<Block>>,
}

impl<'a> Shapes<'a> {
    pub fn new(tiles: &'a Tiles, sheet: &'a Sheet, size: Fine2) -> Shapes<'a> {
        Shapes { tiles, sheet, size, known: BTreeMap::new() }
    }

    /// The solid part of the tile in a cell, or nothing if it has none, or if other
    /// tiles cover it. A cell counts as empty if `is_there` says no.
    pub fn block(
        &mut self,
        cell: Cell,
        tile: Tile,
        mut is_there: impl FnMut(Cell) -> bool,
    ) -> Option<Block> {
        // Backgrounds are painted with many tiles that have none.
        self.sheet.form(tile.number)?;
        let grid = self.sheet.grid;
        let nine = PLACES.map(|steps| {
            let cell = grid.beside(cell, steps);
            if is_there(cell) { self.tiles.cells.bits(cell) } else { 0 }
        });
        let (sheet, size) = (self.sheet, self.size);
        let block = self.known.entry(nine).or_insert_with(|| shape(&nine, sheet, size));
        block.as_ref().map(|block| block.at(cell))
    }
}

/// The solid part of the tile in the middle, as if it were in the cell 0, 0. It only
/// gets what is passed here, so that nothing else can tell two tiles apart.
fn shape(nine: &Nine, sheet: &Sheet, size: Fine2) -> Option<Block> {
    let middle = Cell::default();
    let edges = edges(sheet.grid, middle, |cell| {
        let mut places = PLACES.iter().zip(nine);
        let (_, bits) = places.find(|(steps, _)| sheet.grid.beside(middle, **steps) == cell)?;
        solid_tile(sheet, Tile::from_bits(*bits)?)
    });
    (!edges.is_empty()).then(|| Block::new(middle, &edges, size, sheet.grid))
}

/// A tile with its form, if it is solid.
fn solid_tile(sheet: &Sheet, tile: Tile) -> Option<(TileForm, Tile)> {
    Some((sheet.form(tile.number)?, tile))
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use lindworm_sim::{Rng, Vec2, vec2};

    use super::*;
    use crate::Grid;

    /// The same without anything that is kept.
    fn plain(tiles: &Tiles, sheet: &Sheet, size: Fine2, cell: Cell) -> Option<Block> {
        let edges = edges(sheet.grid, cell, |cell| solid_tile(sheet, tiles.cells.get(cell)?));
        (!edges.is_empty()).then(|| Block::new(cell, &edges, size, sheet.grid))
    }

    /// Asks for every tile of a map, and compares.
    fn compare(tiles: &Tiles, sheet: &Sheet, size: Vec2) -> Vec<(Cell, Block)> {
        let size = Fine2::from(size);
        let mut shapes = Shapes::new(tiles, sheet, size);
        let mut found = Vec::new();
        for (cell, tile) in tiles.cells.iter() {
            let block = shapes.block(cell, tile, |_| true);
            assert_eq!(block, plain(tiles, sheet, size, cell), "{cell:?} {tile:?}");
            found.extend(block.map(|block| (cell, block)));
        }
        found
    }

    /// A sheet whose frame 0 is the form `first`, and so on.
    fn sheet(first: i32) -> Sheet {
        let forms = (0..).zip(TileForm::all()).filter(|(place, _)| *place >= first);
        let forms = forms.map(|(place, form)| (place - first, form));
        Sheet { columns: 8, rows: 8, forms: forms.collect(), ..Sheet::new("land.png") }
    }

    #[test]
    fn equal_tiles_among_other_tiles_have_solid_parts_of_their_own() {
        let mut tiles = Tiles::default();
        // Two rows of the same tile: its ends, its middle and what lies below differ.
        for x in 0..8 {
            for y in 0..2 {
                tiles.cells.set(Cell::new(x, y), Some(Tile::new(0)));
            }
        }
        let found = compare(&tiles, &sheet(0), vec2!(1, 1));
        let block = |x, y| {
            let found = found.iter().find(|(cell, _)| *cell == Cell::new(x, y));
            found.map(|(_, block)| block.at(Cell::default()))
        };
        assert!(block(0, 1) != block(3, 1) && block(7, 1) != block(3, 1));
        assert!(block(0, 0) != block(0, 1) && block(3, 0) != block(3, 1));
        assert!(block(3, 1) == block(4, 1), "these are worked out once");
    }

    /// Few different tiles, so that the same tiles are around many of them, but not
    /// around all.
    #[test]
    fn random_maps_have_the_same_solid_parts_as_without_keeping_any() {
        let mut random = Rng::new(11, 0);
        for round in 0..200 {
            let mut tiles = Tiles::default();
            let kinds = 1 + random.below(6);
            for _ in 0..random.below(300) {
                let cell = Cell::new(random.below(40) as i32 - 20, random.below(12) as i32 - 6);
                let tile = Tile {
                    number: random.below(kinds) as i32,
                    flip: random.below(4) == 0,
                    turns: if random.below(4) == 0 { random.below(4) as u8 } else { 0 },
                };
                tiles.cells.set(cell, (random.below(8) > 0).then_some(tile));
            }
            let size = match round % 3 {
                0 => vec2!(1, 1),
                1 => vec2!(2, 0.5),
                _ => vec2!(0.3, 1.7),
            };
            // From the last form on, some numbers have none.
            for grid in Grid::ALL {
                compare(&tiles, &Sheet { grid, ..sheet(round % 17) }, size);
            }
        }
    }
}
