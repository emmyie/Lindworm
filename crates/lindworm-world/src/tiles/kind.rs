use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::borrow::Borrow;

use lindworm_sim::{StateHash, StateHasher};

use super::cells::{Cell, Cells, Tile};
use super::grid::Grid;
use crate::Sheet;

/// Tiles of a picture that belong together, such as all pieces of a wall. Whoever
/// paints with the kind gets the piece that fits to the tiles around it.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct TileKind {
    /// Such as `wall`. Rules know it by this name.
    pub name: String,
    /// The number of each tile, and where it goes on in the same kind.
    pub tiles: Vec<(i32, Joints)>,
}

/// Which of the eight cells around a tile have the same kind. The places are counted with the
/// two steps of the [`Grid`]. A hexagon has only six of them.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Joints(pub u8);

impl Joints {
    pub const ALL: Joints = Joints(0xFF);
    /// How far to the right and up the cell of each bit is, clockwise from the one
    /// above.
    pub const PLACES: [[i32; 2]; 8] =
        [[0, 1], [1, 1], [1, 0], [1, -1], [0, -1], [-1, -1], [-1, 0], [-1, 1]];
    /// The tile itself and the cells around it, the way they are written.
    const DRAWN: [[i32; 2]; 9] =
        [[-1, 1], [0, 1], [1, 1], [-1, 0], [0, 0], [1, 0], [-1, -1], [0, -1], [1, -1]];
    /// The bits of the four sides. The others are corners.
    const SIDES: u8 = 0b0101_0101;

    pub fn new(is_joined: impl Fn([i32; 2]) -> bool) -> Joints {
        let bits = Joints::PLACES.iter().zip(0..);
        let bits = bits.filter(|(place, _)| is_joined(**place)).map(|(_, bit)| 1 << bit);
        Joints(bits.sum())
    }

    pub fn has(self, place: [i32; 2]) -> bool {
        Joints::PLACES.iter().zip(0..).any(|(other, bit)| *other == place && self.0 >> bit & 1 == 1)
    }

    /// The three rows of cells from top to bottom, such as `... ### ###` for the upper
    /// side of a wall. `#` is where the kind goes on.
    pub fn write(self) -> String {
        let sign = |place| if place == [0, 0] || self.has(place) { '#' } else { '.' };
        let row = |row: &[[i32; 2]]| row.iter().map(|place| sign(*place)).collect::<String>();
        Joints::DRAWN.chunks(3).map(row).collect::<Vec<_>>().join(" ")
    }

    /// The reverse of [`Joints::write`].
    pub fn parse(text: &str) -> Option<Joints> {
        let signs = || text.chars().filter(|sign| *sign != ' ');
        let is_known = signs().all(|sign| ".#".contains(sign));
        if !is_known || signs().count() != Joints::DRAWN.len() {
            return None;
        }
        let places = Joints::DRAWN.iter().zip(signs());
        Some(Joints::new(|place| {
            places.clone().any(|(other, sign)| *other == place && sign == '#')
        }))
    }

    /// Without the corners that cannot be seen, because a side next to them ends there. In a
    /// grid of hexagons, all places are at sides.
    fn seen(self, grid: Grid) -> Joints {
        if grid.is_hexagon() {
            return Joints::new(|place| self.has(place) && grid.places().any(|it| it == place));
        }
        let sides = self.0 & Joints::SIDES;
        // The sides before and after each corner.
        let corners = sides.rotate_left(1) & sides.rotate_right(1);
        Joints(sides | self.0 & corners)
    }

    /// How badly a tile with these joints fits to what is around it. A wrong side is
    /// worse than four wrong corners.
    fn difference(self, wanted: Joints, grid: Grid) -> u32 {
        let wrong = self.seen(grid).0 ^ wanted.seen(grid).0;
        if grid.is_hexagon() {
            return wrong.count_ones();
        }
        (wrong & Joints::SIDES).count_ones() * 5 + (wrong & !Joints::SIDES).count_ones()
    }
}

impl TileKind {
    pub fn joints(&self, number: i32) -> Option<Joints> {
        self.tiles.iter().find(|(tile, _)| *tile == number).map(|(_, joints)| *joints)
    }

    /// The number of the tile that fits best. If several do, `now` stays if it is one of
    /// them, and otherwise the cell decides, so that a wall does not look the same
    /// everywhere.
    fn fitting(&self, (wanted, grid): (Joints, Grid), cell: Cell, now: Option<i32>) -> Option<i32> {
        let difference = |joints: &Joints| joints.difference(wanted, grid);
        let least = self.tiles.iter().map(|(_, joints)| difference(joints)).min()?;
        let best = self.tiles.iter().filter(|(_, joints)| difference(joints) == least);
        let best = best.map(|(number, _)| *number);
        if let Some(now) = now.filter(|now| best.clone().any(|number| number == *now)) {
            return Some(now);
        }
        let mut hasher = StateHasher::new();
        cell.hash_into(&mut hasher);
        // The upper bits are mixed better.
        let numbers: Vec<i32> = best.collect();
        let choice = (hasher.finish() >> 40) as u32 % numbers.len().max(1) as u32;
        numbers.iter().zip(0..).find(|(_, place)| *place == choice).map(|(number, _)| *number)
    }
}

/// What to put into a cell.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Paint {
    /// Exactly this one.
    Tile(Tile),
    /// The tile of this kind that fits to those around it.
    Kind(String),
    Nothing,
}

impl From<Tile> for Paint {
    fn from(tile: Tile) -> Paint {
        Paint::Tile(tile)
    }
}

impl From<i32> for Paint {
    fn from(number: i32) -> Paint {
        Paint::Tile(Tile::new(number))
    }
}

impl From<&str> for Paint {
    fn from(kind: &str) -> Paint {
        Paint::Kind(kind.to_owned())
    }
}

impl From<Option<Tile>> for Paint {
    fn from(tile: Option<Tile>) -> Paint {
        tile.map_or(Paint::Nothing, Paint::Tile)
    }
}

/// Puts something into each of these cells. Afterwards, the tiles of a kind around
/// them are exchanged for those that fit now.
///
/// # Errors
///
/// If the picture has no such kind, or one without tiles. Nothing is painted then.
pub fn paint(
    cells: &mut Cells,
    sheet: Option<&Sheet>,
    painted: &[(Cell, Paint)],
) -> Result<(), String> {
    paint_while(cells, sheet, painted, &mut |_, _| true).map(|_| ())
}

/// How many cells [`paint_while`] handles between two questions.
const BETWEEN_QUESTIONS: u64 = 1 << 16;

/// Like [`paint`], for so many cells that it takes a while: `go_on` is told now and then
/// how far it is, from nothing to the second number, and says whether to go on. Returns
/// whether all of them were painted. If not, `cells` are left half done.
///
/// # Errors
///
/// As [`paint`].
pub fn paint_while<P: Borrow<Paint>>(
    cells: &mut Cells,
    sheet: Option<&Sheet>,
    painted: &[(Cell, P)],
    go_on: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<bool, String> {
    // Placing them, finding those around them, and letting tiles fit take turns.
    let count = painted.len() as u64;
    let mut asks = |turn: u64, done: u64, of: u64| {
        let done_in_turn = done * count / of.max(1);
        !done.is_multiple_of(BETWEEN_QUESTIONS) || go_on(turn * count + done_in_turn, 3 * count)
    };
    let mut placed = Vec::new();
    // Any tile of the kind will do in these cells, until all of them are there.
    let mut fresh = Vec::new();
    // Tiles that were placed by themselves stay as they are.
    let mut exact = Vec::new();
    for ((cell, paint), done) in painted.iter().zip(0..) {
        if !asks(0, done, count) {
            return Ok(false);
        }
        let tile = match paint.borrow() {
            Paint::Nothing => None,
            Paint::Tile(tile) => {
                exact.push(*cell);
                Some(*tile)
            }
            Paint::Kind(name) => {
                let kind = sheet.and_then(|sheet| sheet.kind(name));
                let (first, _) =
                    kind.and_then(|kind| kind.tiles.first()).ok_or_else(|| name.clone())?;
                let now = cells.get(*cell).filter(|now| *now == Tile::new(now.number));
                let now = now.filter(|now| kind_of(sheet, *now) == Some(name));
                if now.is_none() {
                    fresh.push(*cell);
                }
                now.or(Some(Tile::new(*first)))
            }
        };
        placed.push((*cell, tile));
    }
    for (cell, tile) in placed {
        cells.set(cell, tile);
    }
    let Some(sheet) = sheet.filter(|sheet| !sheet.kinds.is_empty()) else { return Ok(true) };
    for list in [&mut fresh, &mut exact] {
        list.sort();
        list.dedup();
    }
    // Those that were painted and all around them, each once. A map takes little room for it.
    let grid = sheet.grid;
    let mut fitted = Cells::default();
    for ((cell, _), done) in painted.iter().zip(0..) {
        if !asks(1, done, count) {
            return Ok(false);
        }
        let around = grid.places().map(|steps| grid.beside(*cell, steps));
        for cell in around.chain([*cell]) {
            fitted.set(cell, Some(Tile::new(0)));
        }
    }
    // This changes tiles, but never their kinds, so the order does not matter.
    let fitted_count = fitted.len() as u64;
    for ((cell, _), done) in fitted.iter().zip(0..) {
        if !asks(2, done, fitted_count) {
            return Ok(false);
        }
        if exact.binary_search(&cell).is_err() {
            fit(cells, sheet, cell, fresh.binary_search(&cell).is_ok());
        }
    }
    Ok(true)
}

/// Exchanges a tile of a kind if another one fits better, or in any case if it is
/// `fresh`.
fn fit(cells: &mut Cells, sheet: &Sheet, cell: Cell, is_fresh: bool) {
    // One that was mirrored or turned by hand would lose that.
    let Some(now) = cells.get(cell).filter(|now| *now == Tile::new(now.number)) else { return };
    let Some(kind) = sheet.kind_of(now.number) else { return };
    let grid = sheet.grid;
    let wanted = Joints::new(|steps| {
        let other = cells.get(grid.beside(cell, steps));
        other.is_some_and(|tile| kind.joints(tile.number).is_some())
    });
    let number = kind.fitting((wanted, grid), cell, (!is_fresh).then_some(now.number));
    cells.set(cell, number.map(Tile::new));
}

/// The name of the kind that a tile belongs to.
pub fn kind_of(sheet: Option<&Sheet>, tile: Tile) -> Option<&str> {
    sheet?.kind_of(tile.number).map(|kind| kind.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall with a piece for every combination of sides. The number of a tile is
    /// 1 for a neighbor above, 2 to the right, 4 below and 8 to the left.
    fn sheet() -> Sheet {
        let sides = [[0, 1], [1, 0], [0, -1], [-1, 0]];
        let tile = |number: i32| {
            let has = |place| {
                sides.iter().zip(0..).any(|(side, bit)| *side == place && number >> bit & 1 == 1)
            };
            (number, Joints::new(has))
        };
        let wall = TileKind { name: "wall".to_owned(), tiles: (0..16).map(tile).collect() };
        let water = TileKind {
            name: "water".to_owned(),
            tiles: (20..24).map(|n| (n, Joints::ALL)).collect(),
        };
        Sheet { columns: 8, rows: 8, kinds: Vec::from([wall, water]), ..Sheet::new("land.png") }
    }

    fn numbers(cells: &Cells, y: i32) -> Vec<Option<i32>> {
        (0..4).map(|x| cells.get(Cell::new(x, y)).map(|tile| tile.number)).collect()
    }

    #[test]
    fn painting_many_cells_tells_how_far_it_is_and_can_be_stopped() {
        let sheet = sheet();
        let area = (0..300).flat_map(|y| (0..300).map(move |x| (Cell::new(x, y), "wall".into())));
        let painted: Vec<(Cell, Paint)> = area.collect();
        let mut at_once = Cells::default();
        paint(&mut at_once, Some(&sheet), &painted).unwrap();

        let (mut cells, mut told) = (Cells::default(), Vec::new());
        let mut hear = |done, all| {
            told.push((done, all));
            true
        };
        assert_eq!(paint_while(&mut cells, Some(&sheet), &painted, &mut hear), Ok(true));
        assert_eq!(cells, at_once);
        assert!(told.len() > 3 && told.is_sorted(), "{told:?}");
        assert!(told.iter().all(|(done, all)| done <= all && *all == 270_000), "{told:?}");

        let mut half = Cells::default();
        let mut stop = |done, _| done == 0;
        assert_eq!(paint_while(&mut half, Some(&sheet), &painted, &mut stop), Ok(false));
        assert_ne!(half, at_once);
    }

    #[test]
    fn a_wall_chooses_its_own_edges() {
        let (sheet, mut cells) = (sheet(), Cells::default());
        let row = |y: i32| (0..3).map(move |x| (Cell::new(x, y), Paint::from("wall")));
        let both: Vec<_> = row(0).chain(row(1)).collect();
        paint(&mut cells, Some(&sheet), &both).unwrap();
        assert_eq!(numbers(&cells, 1), [Some(6), Some(14), Some(12), None]);
        assert_eq!(numbers(&cells, 0), [Some(3), Some(11), Some(9), None]);

        // One by one gives the same as all at once.
        let mut slowly = Cells::default();
        for one in both.iter().rev() {
            paint(&mut slowly, Some(&sheet), core::slice::from_ref(one)).unwrap();
        }
        assert_eq!(slowly, cells);

        paint(&mut cells, Some(&sheet), &[(Cell::new(1, 1), Paint::Nothing)]).unwrap();
        assert_eq!(numbers(&cells, 1), [Some(4), None, Some(4), None]);
        assert_eq!(numbers(&cells, 0), [Some(3), Some(10), Some(9), None]);
    }

    #[test]
    fn other_kinds_and_single_tiles_do_not_join() {
        let (sheet, mut cells) = (sheet(), Cells::default());
        let painted = [
            (Cell::new(0, 0), Paint::from("wall")),
            (Cell::new(1, 0), Paint::from("water")),
            (Cell::new(2, 0), Paint::from(30)),
            (Cell::new(3, 0), Paint::Tile(Tile { flip: true, ..Tile::new(5) })),
        ];
        paint(&mut cells, Some(&sheet), &painted).unwrap();
        let found = numbers(&cells, 0);
        assert_eq!((found[0], found[2], found[3]), (Some(0), Some(30), Some(5)));
        assert!(found[1].is_some_and(|number| (20..24).contains(&number)));
        let missing = paint(&mut cells, Some(&sheet), &[(Cell::new(0, 0), Paint::from("lava"))]);
        assert_eq!(missing, Err("lava".to_owned()));
        assert_eq!(numbers(&cells, 0), found);
    }

    #[test]
    fn equal_tiles_take_turns_and_then_stay() {
        let (sheet, mut cells) = (sheet(), Cells::default());
        let lake: Vec<_> =
            (0..64).map(|n| (Cell::new(n % 8, n / 8), Paint::from("water"))).collect();
        paint(&mut cells, Some(&sheet), &lake).unwrap();
        let before = cells.clone();
        let mut found: Vec<i32> = cells.iter().map(|(_, tile)| tile.number).collect();
        found.sort();
        found.dedup();
        assert_eq!(found, [20, 21, 22, 23]);
        // One that was chosen by hand stays when its neighbors change.
        let by_hand = Cell::new(3, 3);
        let other = if cells.get(by_hand) == Some(Tile::new(20)) { 21 } else { 20 };
        paint(&mut cells, Some(&sheet), &[(by_hand, Paint::from(other))]).unwrap();
        paint(&mut cells, Some(&sheet), &[(Cell::new(4, 3), Paint::from("water"))]).unwrap();
        assert_eq!(cells.get(by_hand), Some(Tile::new(other)));
        paint(&mut cells, Some(&sheet), &[(by_hand, before.get(by_hand).into())]).unwrap();
        assert_eq!(cells, before);
    }

    #[test]
    fn a_corner_only_counts_between_two_sides() {
        let above_and_corner = Joints::new(|place| place == [0, 1] || place == [1, 1]);
        let above = Joints::new(|place| place == [0, 1]);
        assert_eq!(above_and_corner.difference(above, Grid::Square), 0);
        let both = Joints::new(|place| place == [0, 1] || place == [1, 0]);
        let filled = Joints::new(|place| both.has(place) || place == [1, 1]);
        assert_eq!(filled.difference(both, Grid::Square), 1);
        assert_eq!(above.difference(both, Grid::Square), 5);
        assert_eq!(filled.difference(both, Grid::HexagonRows), 0, "it has no such place");
    }

    /// A tile for every way in which the six cells around a hexagon can be filled.
    #[test]
    fn hexagons_and_diamonds_choose_their_own_edges() {
        for grid in Grid::ALL {
            let places: Vec<[i32; 2]> = grid.places().collect();
            let tile = |number: i32| {
                let has = |place: [i32; 2]| {
                    places.iter().zip(0..).any(|(it, bit)| *it == place && number >> bit & 1 == 1)
                };
                (number, Joints::new(has))
            };
            let tiles = (0..1 << places.len()).map(tile).collect();
            let kinds = Vec::from([TileKind { name: "wall".to_owned(), tiles }]);
            let sheet = Sheet { grid, columns: 16, rows: 16, kinds, ..Sheet::new("land.png") };
            let mut random = lindworm_sim::Rng::new(4, 0);
            let mut cells = Cells::default();
            for _ in 0..200 {
                let cell = Cell::new(random.below(12) as i32 - 6, random.below(12) as i32 - 6);
                let new = if random.below(4) == 0 { Paint::Nothing } else { Paint::from("wall") };
                paint(&mut cells, Some(&sheet), &[(cell, new)]).unwrap();
            }
            for (cell, tile) in cells.iter() {
                let joints = sheet.kinds[0].joints(tile.number).unwrap();
                for place in &places {
                    let is_filled = cells.get(grid.beside(cell, *place)).is_some();
                    if grid.is_hexagon() || place.contains(&0) {
                        assert_eq!(joints.has(*place), is_filled, "{grid:?} {cell:?} {place:?}");
                    }
                }
            }
        }
    }
}
