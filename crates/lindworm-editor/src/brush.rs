//! What tiles are painted with, and which cells of a map that reaches.

use std::collections::BTreeSet;

use lindworm_world::{Cell, Cells, Paint, Sheet, Tile};

/// A click into an area without edges must not go on forever.
/// The most cells that the bucket or a rectangle changes at once.
pub const MOST_AT_ONCE: usize = 100_000;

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
}

impl Stamp {
    fn new([width, height]: [i32; 2], tile: impl Fn([i32; 2]) -> Option<Tile>) -> Stamp {
        let places = (0..height).flat_map(|y| (0..width).map(move |x| [x, y]));
        Stamp { size: [width, height], tiles: places.map(tile).collect() }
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
    pub fn of_map(cells: &Cells, a: Cell, b: Cell) -> Stamp {
        let [low, high] = corners(a, b);
        let size = [high.x - low.x + 1, high.y - low.y + 1];
        Stamp::new(size, |[x, y]| cells.get(low.beside(x, y)))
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
    pub fn flipped(&self) -> Stamp {
        let [width, _] = self.size;
        Stamp::new(self.size, |[x, y]| {
            let tile = self.at([width - 1 - x, y])?;
            Some(Tile { flip: !tile.flip, turns: (4 - tile.turns) % 4, ..tile })
        })
    }

    /// Turned by a quarter, counterclockwise.
    pub fn turned(&self) -> Stamp {
        let [width, height] = self.size;
        Stamp::new([height, width], |[x, y]| {
            let tile = self.at([y, height - 1 - x])?;
            Some(Tile { turns: (tile.turns + 1) % 4, ..tile })
        })
    }
}

impl Brush {
    /// The cells that a click reaches, from the lowest to the highest.
    pub fn reach(&self, at: Cell) -> [Cell; 2] {
        let [width, height] = match self {
            Brush::Kind(_) => [1, 1],
            Brush::Stamp(stamp) => stamp.size,
        };
        let low = at.beside(-(width - 1) / 2, -(height - 1) / 2);
        [low, low.beside(width - 1, height - 1)]
    }

    /// What it puts into some cells. The tiles of a stamp repeat, beginning at `origin`.
    pub fn paint(&self, origin: Cell, cells: impl IntoIterator<Item = Cell>) -> Vec<(Cell, Paint)> {
        let paint = |cell: Cell| {
            let paint = match self {
                Brush::Kind(name) => Paint::Kind(name.clone()),
                Brush::Stamp(stamp) => {
                    Paint::Tile(stamp.at([cell.x - origin.x, cell.y - origin.y])?)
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

/// The cells on the way from one to another, so that a quick stroke has no gaps.
pub fn line(from: Cell, to: Cell) -> Vec<Cell> {
    let [across, up] = [to.x - from.x, to.y - from.y];
    let steps = across.abs().max(up.abs()).max(1);
    let at = |part: i32, step: i32| (part * step * 2 + steps * part.signum()) / (steps * 2);
    (0..=steps).map(|step| from.beside(at(across, step), at(up, step))).collect()
}

/// The cells around `start` that have the same in them, as far as the map goes. All
/// tiles of a kind count as the same.
pub fn alike(cells: &Cells, sheet: &Sheet, start: Cell) -> Vec<Cell> {
    let Some([low, high]) = cells.bounds() else { return Vec::new() };
    let content = |cell: Cell| {
        let number = cells.get(cell)?.number;
        let kind = sheet.kind_of(number).map(|kind| kind.name.as_str());
        Some((kind, if kind.is_some() { 0 } else { number }))
    };
    let is_inside =
        |cell: Cell| (low.x..=high.x).contains(&cell.x) && (low.y..=high.y).contains(&cell.y);
    let wanted = content(start);
    let mut found = BTreeSet::new();
    let mut open = vec![start];
    while let Some(cell) = open.pop() {
        if !is_inside(cell) || content(cell) != wanted || found.len() >= MOST_AT_ONCE {
            continue;
        }
        if found.insert(cell) {
            open.extend([[0, 1], [1, 0], [0, -1], [-1, 0]].map(|[x, y]| cell.beside(x, y)));
        }
    }
    found.into_iter().collect()
}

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
        let paints = brush.paint(origin, all_between(area));
        lindworm_world::paint(&mut cells, None, &paints).unwrap();
        cells
    }

    #[test]
    fn a_stamp_looks_like_its_part_of_the_picture() {
        let sheet = Sheet { columns: 4, rows: 3, ..Sheet::new("land.png") };
        // From the lower left to the upper right corner, as someone may drag.
        assert_eq!(Stamp::of_picture(&sheet, 5, 2), stamp(&["12", "56"]));
        let area = [Cell::new(-1, 0), Cell::new(3, 2)];
        let cells = painted(&Brush::Stamp(stamp(&["12", "56"])), area[0], area);
        assert_eq!(rows(&cells, area), ["56565", "12121", "56565"]);
        let copy = Stamp::of_map(&cells, Cell::new(1, 2), Cell::new(0, 1));
        assert_eq!(copy, stamp(&["65", "21"]));
    }

    #[test]
    fn stamps_turn_and_flip_with_their_tiles() {
        let first = stamp(&["12", "3."]);
        let turned = first.turned();
        assert_eq!(
            turned.tiles.iter().flatten().map(|tile| tile.turns).collect::<Vec<_>>(),
            [1; 3]
        );
        let numbers = |stamp: &Stamp| -> Vec<Option<i32>> {
            stamp.tiles.iter().map(|tile| tile.map(|tile| tile.number)).collect()
        };
        // From the bottom: what was on the left is below now.
        assert_eq!(numbers(&turned), [Some(1), Some(3), Some(2), None]);
        assert_eq!(numbers(&first.flipped()), [None, Some(3), Some(2), Some(1)]);
        assert_eq!(turned.turned().turned().turned(), first);
        assert_eq!(first.flipped().flipped(), first);
        // Turning something in the mirror goes the other way.
        assert_eq!(first.turned().flipped(), first.flipped().turned().turned().turned());
    }

    #[test]
    fn strokes_have_no_gaps() {
        let from = Cell::new(2, -1);
        for to in [[9, 1], [-5, 6], [2, -1], [3, -9], [-4, -4]] {
            let to = Cell::new(to[0], to[1]);
            let line = line(from, to);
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
        assert_eq!(alike(&cells, &sheet, Cell::new(0, 0)).len(), 5);
        assert_eq!(alike(&cells, &sheet, Cell::new(1, 1)), [Cell::new(1, 1)]);
        assert_eq!(alike(&cells, &sheet, Cell::new(9, 9)), []);
        cells.set(Cell::new(0, 1), None);
        assert_eq!(alike(&cells, &sheet, Cell::new(0, 1)).len(), 2);
        assert_eq!(alike(&Cells::default(), &sheet, Cell::new(0, 0)), []);
    }
}
