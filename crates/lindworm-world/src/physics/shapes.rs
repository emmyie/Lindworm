//! The solid parts of the tiles that something is close to.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;

use super::block::{Block, Shape};
use super::fine::Fine2;
use super::list::List;
use super::map::Map;
use crate::{Cell, Grid, Scene, Tile, TileForm, edges};

/// Where a tile and the eight around it are, in steps of the [`Grid`](crate::Grid)
/// from the one in the middle.
const PLACES: [[i32; 2]; 9] =
    [[-1, -1], [0, -1], [1, -1], [-1, 0], [0, 0], [1, 0], [-1, 1], [0, 1], [1, 1]];

/// The [`Tile::to_bits`] of the tiles at the [`PLACES`].
pub type Nine = [u32; 9];

/// With more shapes than this, the next tick begins without any. A game that paints new maps all
/// the time would otherwise need more and more memory.
const MANY: u32 = 10_000;

#[cfg(test)]
pub(crate) const TEST_MANY: u32 = MANY;

/// A tile that is solid.
#[derive(Clone, Copy, PartialEq)]
pub struct InCell {
    pub cell: Cell,
    /// Its number in the [`Shapes`].
    pub shape: u32,
}

/// The solid parts of tiles. Most tiles of a floor or a wall have the same tiles around them, and
/// then the same solid part, which is only worked out once.
///
/// They stay from one tick to the next, which saves time and nothing else: what one of them looks
/// like only depends on what is asked for.
#[derive(Default)]
pub struct Shapes {
    /// Where the forms of the tiles are from.
    scenes: Option<Arc<Scene>>,
    kinds: List<Kind>,
    all: List<Shape>,
}

/// All that is the same for maps with the same picture and the same size of a tile.
struct Kind {
    picture: String,
    /// Width and height of a tile.
    size: Fine2,
    grid: Grid,
    /// By the numbers of the tiles.
    forms: List<Option<TileForm>>,
    has_platforms: bool,
    /// Nothing for a tile that is covered by others.
    known: BTreeMap<Nine, Option<u32>>,
}

impl Shapes {
    /// Forgets everything if it is about other scenes, or if it has become a lot.
    pub fn begin(&mut self, scenes: &Arc<Scene>) {
        let is_same = self.scenes.as_ref().is_some_and(|known| Arc::ptr_eq(known, scenes));
        if !is_same || self.all.count() > MANY {
            *self = Shapes { scenes: Some(Arc::clone(scenes)), ..Shapes::default() };
        }
    }

    /// The number of the kind of a map.
    pub fn kind_of(&mut self, map: &Map) -> u32 {
        let (picture, size) = (&map.tiles.picture.0, map.tile_size());
        let is_it = |kind: &Kind| kind.size == size && kind.picture == *picture;
        if let Some((number, _)) = (0..).zip(self.kinds.iter()).find(|(_, kind)| is_it(kind)) {
            return number;
        }
        let forms = map.sheet.map(|sheet| &sheet.forms);
        let last = forms.and_then(|forms| forms.keys().next_back()).copied();
        let form = |number| forms.and_then(|forms| forms.get(&number)).copied();
        let forms: List<Option<TileForm>> = (0..=last.unwrap_or(-1)).map(form).collect();
        let has_platforms = forms.iter().flatten().any(|form| form.is_platform());
        let (picture, known) = (picture.clone(), BTreeMap::new());
        self.kinds.push(Kind { picture, size, grid: map.grid(), forms, has_platforms, known })
    }

    pub fn has_platforms(&self, kind: u32) -> bool {
        self.kinds[kind].has_platforms
    }

    /// Which part of a tile is solid, if any.
    pub fn form(&self, kind: u32, tile: Tile) -> Option<TileForm> {
        self.kinds[kind].form(tile)
    }

    /// The tiles around a cell and in it, where `bits` says what is in a cell.
    pub fn around(&self, kind: u32, cell: Cell, mut bits: impl FnMut(Cell) -> u32) -> Nine {
        let grid = self.kinds[kind].grid;
        PLACES.map(|steps| bits(grid.beside(cell, steps)))
    }

    /// The number of the shape in the middle of these tiles. Nothing if nobody asked for it yet,
    /// and nothing in that if other tiles cover it.
    pub fn known(&self, kind: u32, nine: &Nine) -> Option<Option<u32>> {
        self.kinds[kind].known.get(nine).copied()
    }

    /// The same, which works it out if nobody asked for it yet.
    pub fn learn(&mut self, kind: u32, nine: &Nine) -> Option<u32> {
        let Shapes { kinds, all, .. } = self;
        let kind = &mut kinds[kind];
        if let Some(known) = kind.known.get(nine) {
            return *known;
        }
        let number = kind.shape(nine).map(|shape| all.push(shape));
        kind.known.insert(*nine, number);
        number
    }

    pub fn block(&self, tile: InCell) -> Block<'_> {
        Block { cell: tile.cell, shape: &self.all[tile.shape] }
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> u32 {
        self.all.count()
    }
}

impl Kind {
    fn form(&self, tile: Tile) -> Option<TileForm> {
        let number = u32::try_from(tile.number).ok()?;
        self.forms.get(number).copied().flatten()
    }

    /// The solid part of the tile in the middle, as if it were in the cell 0, 0. It only
    /// gets what is passed here, so that nothing else can tell two tiles apart.
    fn shape(&self, nine: &Nine) -> Option<Shape> {
        let middle = Cell::default();
        let edges = edges(self.grid, middle, |cell| {
            let mut places = PLACES.iter().zip(nine);
            let (_, bits) = places.find(|(steps, _)| self.grid.beside(middle, **steps) == cell)?;
            let tile = Tile::from_bits(*bits)?;
            Some((self.form(tile)?, tile))
        });
        (!edges.is_empty()).then(|| Shape::new(&edges, self.size, self.grid))
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::vec::Vec;

    use lindworm_sim::{EntityId, Rng, vec2};

    use super::*;
    use crate::{PictureFile, Place, Sheet, Tiles};

    /// The same without anything that is kept.
    fn plain(tiles: &Tiles, sheet: &Sheet, size: Fine2, cell: Cell) -> Option<Shape> {
        let edges = edges(sheet.grid, cell, |cell| {
            let tile = tiles.cells.get(cell)?;
            Some((sheet.form(tile.number)?, tile))
        });
        (!edges.is_empty()).then(|| Shape::new(&edges, size, sheet.grid))
    }

    /// Asks for every tile of a map, and compares. Returns the number of the shape of each.
    fn compare(shapes: &mut Shapes, tiles: &Tiles, sheet: &Sheet) -> Vec<(Cell, u32)> {
        let map = Map::new(EntityId::from_bits(1), tiles, Some(sheet), &Place::default());
        let kind = shapes.kind_of(&map);
        let mut found = Vec::new();
        for (cell, tile) in tiles.cells.iter() {
            assert_eq!(shapes.form(kind, tile), sheet.form(tile.number));
            let nine = shapes.around(kind, cell, |cell| tiles.cells.bits(cell));
            let number = shapes.learn(kind, &nine);
            assert_eq!(shapes.known(kind, &nine), Some(number));
            let shape = number.map(|number| &shapes.all[number]);
            assert_eq!(
                shape,
                plain(tiles, sheet, map.tile_size(), cell).as_ref(),
                "{cell:?} {tile:?}"
            );
            found.extend(number.map(|number| (cell, number)));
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
        let found = compare(&mut Shapes::default(), &tiles, &sheet(0));
        let block = |x, y| {
            let found = found.iter().find(|(cell, _)| *cell == Cell::new(x, y));
            found.map(|(_, shape)| *shape)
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
        // The same ones for all of the maps, as it is in a game.
        let mut shapes = Shapes::default();
        for round in 0..200 {
            let size = match round % 3 {
                0 => vec2!(1, 1),
                1 => vec2!(2, 0.5),
                _ => vec2!(0.3, 1.7),
            };
            let mut tiles = Tiles { size, ..Tiles::default() };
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
            // From the last form on, some numbers have none.
            let first = round % 17;
            for (number, grid) in (0..).zip(Grid::ALL) {
                tiles.picture = PictureFile(format!("{first}-{number}.png"));
                compare(&mut shapes, &tiles, &Sheet { grid, ..sheet(first) });
            }
        }
    }
}
