//! What tiles are painted with, and which cells of a map that reaches.

use std::collections::BTreeMap;

use lindworm_world::{Cell, Cells, Fx, Grid, Paint, Sheet, Tile, Vec2};

/// What the mouse does with a map.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Way {
    #[default]
    Brush,
    Rectangle,
    Fill,
    Eraser,
}

/// What it leaves behind.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Brush {
    /// Tiles that find their edges and corners by themselves.
    Kind(String),
    Stamp(Stamp),
}

/// Tiles next to each other, from the picture or from the map. In a larger area, they
/// repeat.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Stamp {
    size: [i32; 2],
    /// Row by row from the bottom. Empty places leave the map as it is.
    tiles: Vec<Option<Tile>>,
    /// Where the first one comes from, but only whether that is in a row or column that is
    /// shifted. In another one, the tiles would not lie next to each other in the same way.
    from: Cell,
}

/// The first cell whose row and column are shifted like those of another one.
fn first_like(grid: Grid, cell: Cell) -> Cell {
    match grid {
        Grid::Square | Grid::Isometric => Cell::default(),
        Grid::HexagonRows | Grid::IsometricRows => Cell::new(0, cell.y & 1),
        Grid::HexagonColumns => Cell::new(cell.x & 1, 0),
    }
}

impl Stamp {
    fn new([width, height]: [i32; 2], tile: impl Fn([i32; 2]) -> Option<Tile>) -> Stamp {
        let tiles = places([width, height]).map(tile).collect();
        Stamp { size: [width, height], tiles, from: Cell::default() }
    }

    /// The tiles of a picture between two corners.
    pub fn of_picture(sheet: &Sheet, a: i32, b: i32) -> Stamp {
        let columns = sheet.columns;
        let (left, right) = sorted(a % columns, b % columns);
        let (top, bottom) = sorted(a / columns, b / columns);
        // The rows of a picture go down, and those of a map go up.
        let tile = |[x, y]: [i32; 2]| Some(Tile::new((bottom - y) * columns + left + x));
        Stamp::new([right - left + 1, bottom - top + 1], tile)
    }

    /// What is in a map between two corners.
    pub fn of_map(cells: &Cells, grid: Grid, a: Cell, b: Cell) -> Stamp {
        let [low, high] = corners(a, b);
        let size = [high.x - low.x + 1, high.y - low.y + 1];
        let stamp = Stamp::new(size, |[x, y]| cells.get(low.beside(x, y)));
        Stamp { from: first_like(grid, low), ..stamp }
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.iter().all(Option::is_none)
    }

    fn at(&self, [x, y]: [i32; 2]) -> Option<Tile> {
        let [width, height] = self.size;
        let place = y.rem_euclid(height) * width + x.rem_euclid(width);
        self.tiles.get(usize::try_from(place).ok()?).copied().flatten()
    }

    /// As seen in a mirror.
    pub fn flipped(&self, grid: Grid) -> Stamp {
        // Where the two steps of the grid lead then.
        let steps = |[one, other]: [i64; 2]| match grid {
            Grid::Square => [-one, other],
            Grid::HexagonRows => [-one - other, other],
            Grid::HexagonColumns => [-one, one + other],
            Grid::Isometric | Grid::IsometricRows => [-other, -one],
        };
        let all = grid.turns();
        let turns = |tile: Tile| (all - tile.turns % all) % all;
        self.changed(grid, steps, |tile| Tile { flip: !tile.flip, turns: turns(tile), ..tile })
    }

    /// Turned by a quarter, or by a sixth in a map of hexagons, counterclockwise. Diamonds stay as
    /// they are, because they are only seen from one side.
    pub fn turned(&self, grid: Grid) -> Stamp {
        if grid.is_isometric() {
            return self.clone();
        }
        let steps = |[one, other]: [i64; 2]| match grid.is_hexagon() {
            true => [-other, one + other],
            false => [-other, one],
        };
        let turns = |tile: Tile| (tile.turns + 1) % grid.turns();
        self.changed(grid, steps, |tile| Tile { turns: turns(tile), ..tile })
    }

    /// Moves every tile, and changes it. Places are counted in the two steps of the grid, from
    /// the first tile on.
    fn changed(
        &self,
        grid: Grid,
        steps: impl Fn([i64; 2]) -> [i64; 2],
        tile: impl Fn(Tile) -> Tile,
    ) -> Stamp {
        // A form that leans to one side fits into a smaller block if that begins in a row that is
        // shifted, or in one that is not.
        let starts = [self.from, first_like(grid, self.from.beside(1, 1))];
        let stamps = starts.map(|start| self.changed_from(grid, start, &steps, &tile));
        let [one, other] = stamps;
        if other.tiles.len() < one.tiles.len() { other } else { one }
    }

    /// The same if the first tile is in this cell afterwards.
    fn changed_from(
        &self,
        grid: Grid,
        start: Cell,
        steps: impl Fn([i64; 2]) -> [i64; 2],
        tile: impl Fn(Tile) -> Tile,
    ) -> Stamp {
        let moved = |place: [i32; 2]| {
            let steps = steps(grid.steps_to(self.from, self.from.beside(place[0], place[1])));
            grid.beside(start, steps.map(|steps| steps as i32))
        };
        let cells: Vec<(Cell, Option<Tile>)> =
            places(self.size).map(moved).zip(self.tiles.iter().map(|old| old.map(&tile))).collect();
        // A block of hexagons leans to one side when it is turned. Without this, it would get
        // larger with every turn.
        let is_block = matches!(grid, Grid::Square | Grid::Isometric) || self.is_empty();
        let counted = || cells.iter().filter(|(_, tile)| is_block || tile.is_some());
        let low = counted().fold(Cell::new(i32::MAX, i32::MAX), |low, (cell, _)| {
            Cell::new(low.x.min(cell.x), low.y.min(cell.y))
        });
        let size = counted().fold([0; 2], |size: [i32; 2], (cell, _)| {
            [size[0].max(cell.x - low.x + 1), size[1].max(cell.y - low.y + 1)]
        });
        let tiles: BTreeMap<Cell, Tile> =
            cells.iter().filter_map(|(cell, tile)| Some((*cell, (*tile)?))).collect();
        let stamp = Stamp::new(size, |[x, y]| tiles.get(&low.beside(x, y)).copied());
        Stamp { from: first_like(grid, low), ..stamp }
    }
}

/// Every place in a block of tiles, row by row from the bottom.
fn places([width, height]: [i32; 2]) -> impl Iterator<Item = [i32; 2]> {
    (0..height).flat_map(move |y| (0..width).map(move |x| [x, y]))
}

impl Brush {
    /// How many tiles it has next to each other and above each other, and where they come from.
    fn block(&self) -> ([i32; 2], Cell) {
        match self {
            Brush::Kind(_) => ([1, 1], Cell::default()),
            Brush::Stamp(stamp) => (stamp.size, stamp.from),
        }
    }

    /// How many tiles it has.
    pub fn count(&self) -> u64 {
        let ([width, height], _) = self.block();
        u64::from(width.unsigned_abs()) * u64::from(height.unsigned_abs())
    }

    /// The lower left and the upper right of the cells that a click reaches.
    pub fn corners(&self, grid: Grid, at: Cell) -> [Cell; 2] {
        let (([width, height], from), origin) = (self.block(), self.origin(grid, at));
        let far = grid.moved(origin, from, from.beside(width - 1, height - 1));
        corners(origin, far)
    }

    /// Where its first tile comes with a click, so that its middle is under the mouse.
    pub fn origin(&self, grid: Grid, at: Cell) -> Cell {
        let ([width, height], from) = self.block();
        grid.moved(at, from.beside((width - 1) / 2, (height - 1) / 2), from)
    }

    /// The cells that a click reaches.
    pub fn reach(&self, grid: Grid, at: Cell) -> impl Iterator<Item = Cell> {
        let ((size, from), origin) = (self.block(), self.origin(grid, at));
        places(size).map(move |[x, y]| grid.moved(origin, from, from.beside(x, y)))
    }

    /// What it puts into some cells. The tiles of a stamp repeat, beginning at `origin`.
    pub fn paint(
        &self,
        grid: Grid,
        origin: Cell,
        cells: impl IntoIterator<Item = Cell>,
    ) -> Vec<(Cell, Paint)> {
        let paint = |cell: Cell| {
            let paint = match self {
                Brush::Kind(name) => Paint::Kind(name.clone()),
                Brush::Stamp(stamp) => {
                    let place = grid.moved(stamp.from, origin, cell);
                    Paint::Tile(stamp.at([place.x - stamp.from.x, place.y - stamp.from.y])?)
                }
            };
            Some((cell, paint))
        };
        cells.into_iter().filter_map(paint).collect()
    }
}

fn sorted(a: i32, b: i32) -> (i32, i32) {
    (a.min(b), a.max(b))
}

/// The lowest and the highest cell of the area between two corners.
pub fn corners(a: Cell, b: Cell) -> [Cell; 2] {
    let ((left, right), (low, high)) = (sorted(a.x, b.x), sorted(a.y, b.y));
    [Cell::new(left, low), Cell::new(right, high)]
}

/// How many cells an area has, without going through them.
pub fn count_between([low, high]: [Cell; 2]) -> u64 {
    let side = |from: i32, to: i32| u64::from(from.abs_diff(to)) + 1;
    side(low.x, high.x).saturating_mul(side(low.y, high.y))
}

/// Every cell between two corners.
pub fn all_between([low, high]: [Cell; 2]) -> impl Iterator<Item = Cell> {
    (low.y..=high.y).flat_map(move |y| (low.x..=high.x).map(move |x| Cell::new(x, y)))
}

/// Whether this computer can hold so many painted cells. It is better said than found out by
/// running out of memory.
pub fn has_room(cells: u64) -> bool {
    /// What a painted cell takes at most, while it is painted and afterwards. A map of 16
    /// million cells took about 40 bytes for each.
    const BYTES_PER_CELL: u64 = 48;
    let bytes = usize::try_from(cells.saturating_mul(BYTES_PER_CELL)).ok();
    let mut probe = Vec::<u8>::new();
    let fits = bytes.is_some_and(|bytes| probe.try_reserve_exact(bytes).is_ok());
    // Without this, the compiler may leave out a reservation that nothing uses.
    std::hint::black_box(&probe);
    fits
}

/// The cells on the way from one to another, so that a quick stroke has no gaps.
pub fn line(grid: Grid, from: Cell, to: Cell) -> Vec<Cell> {
    if grid != Grid::Square {
        return straight(grid, from, to);
    }
    let way = |from: i32, to: i32| i64::from(to) - i64::from(from);
    let [across, up] = [way(from.x, to.x), way(from.y, to.y)];
    let steps = across.abs().max(up.abs()).max(1);
    // Never further than `part`, which lies between two cells.
    let at =
        |part: i64, step: i64| ((part * step * 2 + steps * part.signum()) / (steps * 2)) as i32;
    (0..=steps).map(|step| from.beside(at(across, step), at(up, step))).collect()
}

/// The same for all other grids: whatever lies on the line between the middles of both.
fn straight(grid: Grid, from: Cell, to: Cell) -> Vec<Cell> {
    let (start, end) = (grid.middle(from), grid.middle(to));
    let steps = 4 * i64::from(grid.distance(from, to).max(1));
    let cell = |step: i64| {
        // Middles are counted in quarters.
        let [x, y] = [0, 1].map(|axis| {
            let way = i128::from(start[axis]) * i128::from(steps - step)
                + i128::from(end[axis]) * i128::from(step);
            // Between the two middles, so that it fits again.
            Fx::from_raw((way * i128::from(Fx::ONE.raw()) / i128::from(steps * 4)) as i64)
        });
        grid.cell_at(Vec2::new(x, y))
    };
    let mut cells: Vec<Cell> = (0..=steps).map(cell).collect();
    cells.dedup();
    cells
}

/// The cells around `start` that have the same in them, as far as the map goes. All
/// tiles of a kind count as the same. `go_on` is told now and then how many were found,
/// and says whether to go on. There is nothing if it said no.
pub fn alike(
    cells: &Cells,
    sheet: &Sheet,
    start: Cell,
    go_on: &mut dyn FnMut(usize) -> bool,
) -> Option<Vec<Cell>> {
    let Some([low, high]) = cells.bounds() else { return Some(Vec::new()) };
    let content = |cell: Cell| {
        let number = cells.get(cell)?.number;
        let kind = sheet.kind_of(number).map(|kind| kind.name.as_str());
        Some((kind, if kind.is_some() { 0 } else { number }))
    };
    let is_inside =
        |cell: Cell| (low.x..=high.x).contains(&cell.x) && (low.y..=high.y).contains(&cell.y);
    let wanted = content(start);
    let is_wanted = |cell: Cell| is_inside(cell) && content(cell) == wanted;
    // A map as a set of cells, which takes little room also for millions of them.
    let mut seen = Cells::default();
    let mut see = |cell: Cell| {
        let is_new = seen.get(cell).is_none() && is_wanted(cell);
        if is_new {
            seen.set(cell, Some(Tile::new(0)));
        }
        is_new
    };
    let mut found: Vec<Cell> = Some(start).filter(|start| see(*start)).into_iter().collect();
    // Those after this one still have to look at their neighbors.
    let mut next = 0;
    while let Some(&cell) = found.get(next) {
        if next.is_multiple_of(LOOKED_BETWEEN) && !go_on(found.len()) {
            return None;
        }
        next += 1;
        found.extend(sheet.grid.neighbors(cell).filter(|cell| see(*cell)));
    }
    Some(found)
}

/// How many cells [`alike`] looks at between two questions.
const LOOKED_BETWEEN: usize = 1 << 16;

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(rows: &[&str]) -> Stamp {
        let height = rows.len() as i32;
        let tile = |[x, y]: [i32; 2]| {
            let letter = rows[(height - 1 - y) as usize].as_bytes()[x as usize];
            (letter != b'.').then(|| Tile::new(i32::from(letter - b'0')))
        };
        Stamp::new([rows[0].len() as i32, height], tile)
    }

    /// The numbers of a map from top to bottom.
    fn rows(cells: &Cells, area: [Cell; 2]) -> Vec<String> {
        let letter = |cell| cells.get(cell).map_or('.', |tile| (b'0' + tile.number as u8) as char);
        let row = |y| (area[0].x..=area[1].x).map(|x| letter(Cell::new(x, y))).collect();
        (area[0].y..=area[1].y).rev().map(row).collect()
    }

    fn painted(brush: &Brush, origin: Cell, area: [Cell; 2]) -> Cells {
        let mut cells = Cells::default();
        let paints = brush.paint(Grid::Square, origin, all_between(area));
        lindworm_world::paint(&mut cells, None, &paints).unwrap();
        cells
    }

    #[test]
    fn a_stroke_across_a_very_large_map_is_a_line() {
        let [from, to] = [Cell::new(0, 0), Cell::new(40_000, 30_000)];
        let square = line(Grid::Square, from, to);
        assert_eq!((square.len(), square.last()), (40_001, Some(&to)));
        // A hundred million cells from the middle, where quarters of cells get large.
        let [from, to] = [Cell::new(100_000_000, 0), Cell::new(101_000_000, 0)];
        let hexagons = line(Grid::HexagonRows, from, to);
        assert_eq!((hexagons.first(), hexagons.last()), (Some(&from), Some(&to)));
    }

    #[test]
    fn a_stamp_looks_like_its_part_of_the_picture() {
        let sheet = Sheet { columns: 4, rows: 3, ..Sheet::new("land.png") };
        // From the lower left to the upper right corner, as someone may drag.
        assert_eq!(Stamp::of_picture(&sheet, 5, 2), stamp(&["12", "56"]));
        let area = [Cell::new(-1, 0), Cell::new(3, 2)];
        let cells = painted(&Brush::Stamp(stamp(&["12", "56"])), area[0], area);
        assert_eq!(rows(&cells, area), ["56565", "12121", "56565"]);
        let copy = Stamp::of_map(&cells, Grid::Square, Cell::new(1, 2), Cell::new(0, 1));
        assert_eq!(copy, stamp(&["65", "21"]));
    }

    #[test]
    fn stamps_turn_and_flip_with_their_tiles() {
        let first = stamp(&["12", "3."]);
        let turned = |stamp: &Stamp| stamp.turned(Grid::Square);
        let flipped = |stamp: &Stamp| stamp.flipped(Grid::Square);
        let once = turned(&first);
        assert_eq!(once.tiles.iter().flatten().map(|tile| tile.turns).collect::<Vec<_>>(), [1; 3]);
        let numbers = |stamp: &Stamp| -> Vec<Option<i32>> {
            stamp.tiles.iter().map(|tile| tile.map(|tile| tile.number)).collect()
        };
        // From the bottom: what was on the left is below now.
        assert_eq!(numbers(&once), [Some(1), Some(3), Some(2), None]);
        assert_eq!(numbers(&flipped(&first)), [None, Some(3), Some(2), Some(1)]);
        assert_eq!(turned(&turned(&turned(&once))), first);
        assert_eq!(flipped(&flipped(&first)), first);
        // Turning something in the mirror goes the other way.
        assert_eq!(flipped(&once), turned(&turned(&turned(&flipped(&first)))));
    }

    /// Where the tiles of a stamp are, seen from the one furthest to the left, if it is painted into
    /// an empty map.
    fn form(brush: &Brush, grid: Grid, at: Cell) -> Vec<([i64; 2], Tile)> {
        let mut cells = Cells::default();
        let paints = brush.paint(grid, brush.origin(grid, at), brush.reach(grid, at));
        lindworm_world::paint(&mut cells, None, &paints).unwrap();
        let mut form: Vec<_> = cells.iter().map(|(cell, tile)| (grid.middle(cell), tile)).collect();
        form.sort_by_key(|(place, _)| *place);
        let start = form[0].0;
        let place = |place: [i64; 2]| [0, 1].map(|axis| place[axis] - start[axis]);
        form.into_iter().map(|(at, tile)| (place(at), tile)).collect()
    }

    /// In maps with shifted rows, a stamp would come apart if it only went by the numbers of the
    /// cells.
    #[test]
    fn a_stamp_keeps_its_form_wherever_it_is_painted() {
        for grid in Grid::ALL {
            let mut map = Cells::default();
            for (number, [x, y]) in (0..).zip(places([4, 3])) {
                map.set(Cell::new(x + 3, y + 5), Some(Tile::new(number)));
            }
            for low in [[3, 5], [4, 5], [3, 6]] {
                let low = Cell::new(low[0], low[1]);
                let stamp = Stamp::of_map(&map, grid, low, low.beside(1, 1));
                let brush = Brush::Stamp(stamp.clone());
                let first = form(&brush, grid, Cell::new(0, 0));
                assert_eq!(first.len(), 4);
                for at in [[1, 0], [0, 1], [-3, -5], [7, 2]] {
                    let at = Cell::new(at[0], at[1]);
                    assert_eq!(form(&brush, grid, at), first, "{grid:?} {low:?} {at:?}");
                }
                // All the way around is where it began, and so is twice in the mirror.
                let turns = if grid.is_isometric() { 1 } else { grid.turns() };
                let around = (0..turns).fold(stamp.clone(), |stamp, _| stamp.turned(grid));
                let mirrored = stamp.flipped(grid);
                assert_eq!(around.tiles, stamp.tiles, "{grid:?}");
                for same in [around, mirrored.flipped(grid)] {
                    assert_eq!(form(&Brush::Stamp(same), grid, Cell::new(2, 2)), first, "{grid:?}");
                }
                let places = |form: &[([i64; 2], Tile)]| -> BTreeMap<i32, [i64; 2]> {
                    form.iter().map(|(place, tile)| (tile.number, *place)).collect()
                };
                // From one tile to another, only left and right change in a mirror.
                let there = places(&form(&Brush::Stamp(mirrored), grid, Cell::new(0, 0)));
                let (here, one) = (places(&first), first[0].1.number);
                for (number, place) in &here {
                    let way = |of: &BTreeMap<i32, [i64; 2]>| {
                        [of[number][0] - of[&one][0], of[number][1] - of[&one][1]]
                    };
                    let [x, y] = way(&here);
                    assert_eq!(way(&there), [-x, y], "{grid:?} {place:?}");
                }
            }
        }
    }

    #[test]
    fn strokes_go_straight_through_every_grid() {
        for grid in Grid::ALL {
            let from = Cell::new(2, -1);
            for to in [[9, 1], [-5, 6], [2, -1], [3, -9], [-4, -4]] {
                let to = Cell::new(to[0], to[1]);
                let line = line(grid, from, to);
                assert_eq!((line[0], *line.last().unwrap()), (from, to), "{grid:?}");
                let is_near = |pair: &[Cell]| grid.distance(pair[0], pair[1]) <= 2;
                assert!(line.windows(2).all(is_near), "{grid:?} {line:?}");
            }
        }
    }

    #[test]
    fn strokes_have_no_gaps() {
        let from = Cell::new(2, -1);
        for to in [[9, 1], [-5, 6], [2, -1], [3, -9], [-4, -4]] {
            let to = Cell::new(to[0], to[1]);
            let line = line(Grid::Square, from, to);
            assert_eq!((line[0], *line.last().unwrap()), (from, to));
            let is_near = |pair: &[Cell]| {
                (pair[0].x - pair[1].x).abs() <= 1 && (pair[0].y - pair[1].y).abs() <= 1
            };
            assert!(line.windows(2).all(is_near), "{line:?}");
        }
    }

    #[test]
    fn filling_stops_at_other_tiles_and_at_the_end_of_the_map() {
        let sheet = Sheet::new("land.png");
        let area = [Cell::new(0, 0), Cell::new(4, 2)];
        let mut cells = painted(&Brush::Stamp(stamp(&["11211", "1.2.1", "11211"])), area[0], area);
        let find = |cells: &Cells, x, y| alike(cells, &sheet, Cell::new(x, y), &mut |_| true);
        assert_eq!(find(&cells, 0, 0).map(|found| found.len()), Some(5));
        assert_eq!(find(&cells, 1, 1), Some(Vec::from([Cell::new(1, 1)])));
        assert_eq!(find(&cells, 9, 9), Some(Vec::new()));
        cells.set(Cell::new(0, 1), None);
        assert_eq!(find(&cells, 0, 1).map(|found| found.len()), Some(2));
        assert_eq!(find(&Cells::default(), 0, 0), Some(Vec::new()));
        let mut stop = |_| false;
        assert_eq!(alike(&cells, &sheet, Cell::new(0, 0), &mut stop), None);
    }
}
