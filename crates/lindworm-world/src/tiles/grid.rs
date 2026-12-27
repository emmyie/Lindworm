//! How the cells of a map lie next to each other. Everything that asks where a cell is, or
//! which cell is somewhere, finds out here.

use lindworm_sim::Vec2;

use super::cells::Cell;
use super::kind::Joints;
use crate::physics::fine::{Fine, Fine2};

/// How the cells of all maps with a picture lie next to each other.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Grid {
    #[default]
    Square,
    /// Hexagons with a point at the top, in rows. Every second row is half a cell further
    /// right.
    HexagonRows,
    /// Hexagons with a flat top, in columns. Every second column is half a cell further up.
    HexagonColumns,
    /// Diamonds, for a view from above at an angle. `x` goes to the right and down, and `y` to
    /// the right and up. The left corner of the cell 0, 0 is at the place of the map.
    Isometric,
    /// The same diamonds in rows. Every second row is half a cell further right.
    IsometricRows,
}

/// A place on a map in quarters of the width and the height of a cell, as whole numbers, so
/// that nothing gets lost. In every grid, all middles and corners of cells are at one.
pub type Quarters = [i64; 2];

/// A side of a cell: where it begins, in quarters from the middle of the cell, and how to get
/// to the cell behind it, for [`Grid::beside`].
pub type CellSide = ([i8; 2], [i32; 2]);

/// The cells of a map that are at the same height, from left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CellRow {
    first: Cell,
    /// From one of them to the next.
    step: [i32; 2],
    /// Where the middle of the first one is, and how far it is to that of the next.
    left: i64,
    width: i64,
}

impl Grid {
    pub const ALL: [Grid; 5] = [
        Grid::Square,
        Grid::HexagonRows,
        Grid::HexagonColumns,
        Grid::Isometric,
        Grid::IsometricRows,
    ];

    /// The name in the file of a picture.
    pub fn name(self) -> &'static str {
        match self {
            Grid::Square => "square",
            Grid::HexagonRows => "hexagon-rows",
            Grid::HexagonColumns => "hexagon-columns",
            Grid::Isometric => "isometric",
            Grid::IsometricRows => "isometric-rows",
        }
    }

    pub fn named(name: &str) -> Option<Grid> {
        Grid::ALL.into_iter().find(|grid| grid.name() == name)
    }

    #[inline]
    pub fn is_hexagon(self) -> bool {
        matches!(self, Grid::HexagonRows | Grid::HexagonColumns)
    }

    pub fn is_isometric(self) -> bool {
        matches!(self, Grid::Isometric | Grid::IsometricRows)
    }

    /// How often a tile can be turned before it is upright again.
    #[inline]
    pub fn turns(self) -> u8 {
        if self.is_hexagon() { 6 } else { 4 }
    }

    /// The sides of a cell, counterclockwise. Each one ends where the next one begins.
    pub fn sides(self) -> &'static [CellSide] {
        match self {
            Grid::Square => {
                &[([-2, -2], [0, -1]), ([2, -2], [1, 0]), ([2, 2], [0, 1]), ([-2, 2], [-1, 0])]
            }
            Grid::HexagonRows => &[
                ([0, -2], [1, -1]),
                ([2, -1], [1, 0]),
                ([2, 1], [0, 1]),
                ([0, 2], [-1, 1]),
                ([-2, 1], [-1, 0]),
                ([-2, -1], [0, -1]),
            ],
            Grid::HexagonColumns => &[
                ([-1, -2], [0, -1]),
                ([1, -2], [1, -1]),
                ([2, 0], [1, 0]),
                ([1, 2], [0, 1]),
                ([-1, 2], [-1, 1]),
                ([-2, 0], [-1, 0]),
            ],
            Grid::Isometric | Grid::IsometricRows => {
                &[([0, -2], [1, 0]), ([2, 0], [0, 1]), ([0, 2], [-1, 0]), ([-2, 0], [0, -1])]
            }
        }
    }

    /// The places of [`Joints`] that there are around a cell. A hexagon has no cells that only
    /// touch one of its corners.
    pub fn places(self) -> impl Iterator<Item = [i32; 2]> {
        let is_there = move |[right, up]: &[i32; 2]| !self.is_hexagon() || right * up != 1;
        Joints::PLACES.into_iter().filter(is_there)
    }

    /// The two steps that lead from any cell to all others: `[1, 0]` and `[0, 1]` in
    /// [`Grid::beside`].
    #[inline]
    fn steps(self) -> [Quarters; 2] {
        match self {
            Grid::Square => [[4, 0], [0, 4]],
            Grid::HexagonRows => [[4, 0], [2, 3]],
            Grid::HexagonColumns => [[3, 2], [0, 4]],
            Grid::Isometric | Grid::IsometricRows => [[2, -2], [2, 2]],
        }
    }

    /// How many of these steps lead to a cell from the cell 0, 0. In a grid whose rows or
    /// columns are shifted, these are other numbers than those of the cell.
    #[inline]
    pub(crate) fn way_to(self, cell: Cell) -> [i64; 2] {
        let [x, y] = [cell.x, cell.y].map(i64::from);
        match self {
            Grid::Square | Grid::Isometric => [x, y],
            Grid::HexagonRows => [x - (y - (y & 1)) / 2, y],
            Grid::HexagonColumns => [x, y - (x - (x & 1)) / 2],
            Grid::IsometricRows => {
                let both = 2 * x + (y & 1);
                [(both - y) / 2, (both + y) / 2]
            }
        }
    }

    /// The reverse of [`Grid::way_to`].
    pub(crate) fn at_end_of(self, [one, other]: [i64; 2]) -> Cell {
        let [x, y] = match self {
            Grid::Square | Grid::Isometric => [one, other],
            Grid::HexagonRows => [one + (other - (other & 1)) / 2, other],
            Grid::HexagonColumns => [one, other + (one - (one & 1)) / 2],
            Grid::IsometricRows => {
                let row = other - one;
                [(one + other - (row & 1)) / 2, row]
            }
        };
        let [x, y] = [x, y].map(|at| at.clamp(i32::MIN.into(), i32::MAX.into()) as i32);
        Cell::new(x, y)
    }

    /// The cell that lies as seen from `origin` like `to` lies as seen from `from`. In a grid
    /// with shifted rows, only adding the numbers would bend what is moved.
    pub fn moved(self, origin: Cell, from: Cell, to: Cell) -> Cell {
        let [origin, from, to] = [origin, from, to].map(|cell| self.way_to(cell));
        self.at_end_of([0, 1].map(|axis| origin[axis] + to[axis] - from[axis]))
    }

    /// The cell that is this many of the two steps of the grid further. In a square grid,
    /// these are to the right and up.
    pub fn beside(self, cell: Cell, steps: [i32; 2]) -> Cell {
        let way = self.way_to(cell);
        self.at_end_of([0, 1].map(|axis| way[axis] + i64::from(steps[axis])))
    }

    /// The reverse of [`Grid::beside`]: the steps from one cell to another.
    pub fn steps_to(self, from: Cell, to: Cell) -> [i64; 2] {
        let [from, to] = [from, to].map(|cell| self.way_to(cell));
        [to[0] - from[0], to[1] - from[1]]
    }

    /// The cells that have a side in common with this one.
    pub fn neighbors(self, cell: Cell) -> impl Iterator<Item = Cell> {
        self.sides().iter().map(move |(_, steps)| self.beside(cell, *steps))
    }

    /// Over how many sides of cells the shortest way from one cell to another leads.
    pub fn distance(self, from: Cell, to: Cell) -> i32 {
        let [one, other] = self.steps_to(from, to);
        let steps = if self.is_hexagon() {
            one.abs().max(other.abs()).max((one + other).abs())
        } else {
            one.abs() + other.abs()
        };
        steps.min(i32::MAX.into()) as i32
    }

    /// Where the middle of a cell is, seen from the place of the map.
    #[inline]
    pub fn middle(self, cell: Cell) -> Quarters {
        let ([one, other], [first, second]) = (self.way_to(cell), self.steps());
        let start = if self == Grid::Isometric { [2, 0] } else { [2, 2] };
        [0, 1].map(|axis| start[axis] + one * first[axis] + other * second[axis])
    }

    /// The cell at a place that is this many widths and heights of a cell away from the map.
    pub fn cell_at(self, place: Vec2) -> Cell {
        self.cell_under(place.into())
    }

    pub(crate) fn cell_under(self, Fine2 { x, y }: Fine2) -> Cell {
        let half = Fine::ratio(1, 2);
        let way = |x: Fine, y: Fine| [x - y, x + y].map(|at| at.floor().into());
        match self {
            Grid::Square => Cell::new(x.floor(), y.floor()),
            Grid::Isometric => self.at_end_of(way(x, y)),
            Grid::IsometricRows => self.at_end_of(way(x, y - half)),
            Grid::HexagonRows => {
                let (row, place, below) = in_row(x, y);
                let cell = Cell::new(place, row);
                below.map_or(cell, |is_right| {
                    self.beside(cell, if is_right { [1, -1] } else { [0, -1] })
                })
            }
            // The same on its side.
            Grid::HexagonColumns => {
                let (column, place, before) = in_row(y, x);
                let cell = Cell::new(column, place);
                before
                    .map_or(cell, |is_up| self.beside(cell, if is_up { [-1, 1] } else { [-1, 0] }))
            }
        }
    }

    /// The lowest and the highest numbers of all cells that reach into a box. Not every cell
    /// between them does, which [`Grid::reaches`] tells.
    pub fn around(self, low: Quarters, high: Quarters) -> [Cell; 2] {
        // This is where the middles of those cells can be.
        let ([left, bottom], [right, top]) = (low.map(|at| at - 2), high.map(|at| at + 2));
        let shifted = |low: i64, high: i64| [(low - 4).div_euclid(4), (high - 2).div_euclid(4)];
        let every = |low: i64, high: i64, step: i64| {
            [(low - 2).div_euclid(step), (high - 2).div_euclid(step)]
        };
        let (x, y) = match self {
            Grid::Square => (every(left, right, 4), every(bottom, top, 4)),
            Grid::HexagonRows => (shifted(left, right), every(bottom, top, 3)),
            Grid::HexagonColumns => (every(left, right, 3), shifted(bottom, top)),
            Grid::IsometricRows => (shifted(left, right), every(bottom, top, 2)),
            Grid::Isometric => {
                (every(left - top, right - bottom, 4), every(left + bottom, right + top, 4))
            }
        };
        [0, 1].map(|end: i32| {
            let end = |ends: [i64; 2]| if end == 0 { ends[0] } else { ends[1] };
            let [x, y] = [end(x), end(y)];
            Cell::new(
                x.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
                y.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
            )
        })
    }

    /// Whether the box around a cell reaches into another box.
    pub fn reaches(self, cell: Cell, low: Quarters, high: Quarters) -> bool {
        let middle = self.middle(cell);
        (0..2).zip(middle).all(|(axis, at)| {
            let (low, high) = if axis == 0 { (low[0], high[0]) } else { (low[1], high[1]) };
            at + 2 >= low && at - 2 <= high
        })
    }

    /// A box around all cells from `low` to `high`.
    pub fn room(self, [low, high]: [Cell; 2]) -> [Quarters; 2] {
        if self == Grid::Square {
            let [start, end] = [low, high].map(|cell| self.middle(cell));
            return [start.map(|at| at - 2), end.map(|at| at + 2)];
        }
        // Where rows are shifted, the one after the first and the one before the last can reach
        // further.
        let near = |low: i32, high: i32| {
            [low, high, low.saturating_add(1).min(high), high.saturating_sub(1).max(low)]
        };
        let (mut start, mut end) = ([i64::MAX; 2], [i64::MIN; 2]);
        for x in near(low.x, high.x) {
            for y in near(low.y, high.y) {
                let [x, y] = self.middle(Cell::new(x, y));
                start = [start[0].min(x - 2), start[1].min(y - 2)];
                end = [end[0].max(x + 2), end[1].max(y + 2)];
            }
        }
        [start, end]
    }

    /// The cells whose middle is at this height, if there are any.
    pub fn row(self, height: i64) -> Option<CellRow> {
        let whole = |height: i64, step: i64| {
            (height.rem_euclid(step) == 0).then(|| i32::try_from(height / step).ok()).flatten()
        };
        let (first, step) = match self {
            Grid::Square => (Cell::new(0, whole(height - 2, 4)?), [1, 0]),
            Grid::HexagonRows => (Cell::new(0, whole(height - 2, 3)?), [1, 0]),
            Grid::IsometricRows => (Cell::new(0, whole(height - 2, 2)?), [1, 0]),
            Grid::Isometric => (Cell::new(0, whole(height, 2)?), [1, 1]),
            Grid::HexagonColumns => match whole(height - 2, 4) {
                Some(y) => (Cell::new(0, y), [2, 0]),
                None => (Cell::new(1, whole(height - 4, 4)?), [2, 0]),
            },
        };
        let left = self.middle(first)[0];
        let width = self.middle(first.beside(step[0], step[1]))[0] - left;
        Some(CellRow { first, step, left, width })
    }
}

impl CellRow {
    /// Those with their middle between two places.
    pub fn between(self, left: i64, right: i64) -> impl Iterator<Item = Cell> {
        let first = (left - self.left + self.width - 1).div_euclid(self.width);
        let last = (right - self.left).div_euclid(self.width);
        let [across, up] = self.step.map(i64::from);
        let Cell { x, y } = self.first;
        let at = |start: i32, step: i64| i32::try_from(i64::from(start) + step).ok();
        (first..=last)
            .filter_map(move |place| Some(Cell::new(at(x, across * place)?, at(y, up * place)?)))
    }
}

/// Finds the hexagon at a place, if they are in rows: the row, the place in the row, and
/// whether it is in fact one of the row below, there the one on the left or on the right.
/// `along` and `up` are in widths and heights of a hexagon.
fn in_row(along: Fine, up: Fine) -> (i32, i32, Option<bool>) {
    let (one, half) = (Fine::ONE, Fine::ratio(1, 2));
    // A row is three quarters high. In the lowest one of them are the points of its hexagons,
    // and between those the ones from the row below.
    let quarters = up * Fine::ratio(4, 1);
    let row = quarters.over(Fine::ratio(3, 1)).floor();
    let height = quarters - Fine::ratio(3 * i64::from(row), 1);
    let along = if row & 1 == 1 { along - half } else { along };
    let place = along.floor();
    let part = along - Fine::ratio(place.into(), 1);
    let is_below = height < (part + part - one).abs();
    (row, place, is_below.then_some(part >= half))
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::vec::Vec;

    use lindworm_sim::{Fx, Rng};

    use super::*;

    fn all(reach: i32) -> impl Iterator<Item = Cell> {
        (-reach..=reach).flat_map(move |y| (-reach..=reach).map(move |x| Cell::new(x, y)))
    }

    /// Whether a place is in a cell, also at its edge. Both are in quarters, the place in this
    /// many parts of one.
    fn has(grid: Grid, cell: Cell, place: [i64; 2], parts: i64) -> bool {
        let middle = grid.middle(cell);
        let corners: Vec<_> = grid.sides().iter().map(|(corner, _)| corner).collect();
        corners.iter().zip(corners.iter().cycle().skip(1)).all(|(start, end)| {
            let start = [0, 1].map(|axis| (middle[axis] + i64::from(start[axis])) * parts);
            let end = [0, 1].map(|axis| (middle[axis] + i64::from(end[axis])) * parts);
            let along = [end[0] - start[0], end[1] - start[1]];
            let to = [place[0] - start[0], place[1] - start[1]];
            along[0] * to[1] - along[1] * to[0] >= 0
        })
    }

    #[test]
    fn every_place_is_in_the_cell_that_is_found_there() {
        const PARTS: i64 = 16;
        for grid in Grid::ALL {
            let at = |place: [i64; 2]| {
                let [x, y] = place.map(|at| Fx::ratio(at as i32, 4 * PARTS as i32));
                grid.cell_at(Vec2::new(x, y))
            };
            for cell in all(9) {
                assert_eq!(at(grid.middle(cell).map(|at| at * PARTS)), cell, "{grid:?}");
            }
            let mut random = Rng::new(3, 0);
            for _ in 0..20_000 {
                let place = [0; 2].map(|_: i32| i64::from(random.below(2400)) - 1200);
                let cell = at(place);
                assert!(has(grid, cell, place, PARTS), "{grid:?} {place:?} {cell:?}");
            }
        }
    }

    #[test]
    fn cells_with_a_common_side_know_each_other() {
        for grid in Grid::ALL {
            for cell in all(4) {
                let sides = grid.sides();
                let corners = |cell: Cell| {
                    let middle = grid.middle(cell);
                    let at = |(corner, _): &CellSide| {
                        [0, 1].map(|axis| middle[axis] + i64::from(corner[axis]))
                    };
                    sides.iter().map(at).collect::<Vec<_>>()
                };
                let own = corners(cell);
                for (place, other) in grid.neighbors(cell).enumerate() {
                    let ends = [own[place], own[(place + 1) % own.len()]];
                    let theirs = corners(other);
                    assert!(ends.iter().all(|end| theirs.contains(end)), "{grid:?} {cell:?}");
                    assert!(grid.neighbors(other).any(|back| back == cell));
                    assert!(grid.places().any(|steps| grid.beside(cell, steps) == other));
                }
            }
        }
    }

    /// Going from neighbor to neighbor gives the same distances.
    #[test]
    fn distances_are_the_steps_of_the_shortest_way() {
        for grid in Grid::ALL {
            for start in [Cell::new(0, 0), Cell::new(1, 3), Cell::new(-2, -1)] {
                let mut known = BTreeSet::from([start]);
                let mut edge = Vec::from([start]);
                for steps in 0..6 {
                    assert!(edge.iter().all(|cell| grid.distance(start, *cell) == steps));
                    assert!(edge.iter().all(|cell| grid.distance(*cell, start) == steps));
                    let next = edge.iter().flat_map(|cell| grid.neighbors(*cell));
                    let next: BTreeSet<Cell> = next.filter(|cell| !known.contains(cell)).collect();
                    known.extend(next.iter().copied());
                    edge = next.into_iter().collect();
                }
            }
        }
    }

    #[test]
    fn what_is_moved_keeps_its_form() {
        for grid in Grid::ALL {
            for (cell, to) in all(3).zip(all(3).skip(5)) {
                let (origin, from) = (Cell::new(5, 7), Cell::new(-1, 2));
                let moved = grid.moved(origin, from, grid.moved(cell, Cell::default(), to));
                let apart = |a: Cell, b: Cell| {
                    let (a, b) = (grid.middle(a), grid.middle(b));
                    [b[0] - a[0], b[1] - a[1]]
                };
                let before = grid.moved(cell, Cell::default(), to);
                assert_eq!(apart(origin, moved), apart(from, before), "{grid:?}");
                assert_eq!(grid.beside(cell, [0, 0]), cell);
            }
        }
    }

    #[test]
    fn all_cells_in_a_box_are_found() {
        let mut random = Rng::new(5, 0);
        for grid in Grid::ALL {
            for _ in 0..300 {
                let low = [0; 2].map(|_: i32| i64::from(random.below(40)) - 20);
                let high = low.map(|low| low + i64::from(random.below(25)));
                let [first, last] = grid.around(low, high);
                for cell in all(20).filter(|cell| grid.reaches(*cell, low, high)) {
                    let is_between = (first.x..=last.x).contains(&cell.x)
                        && (first.y..=last.y).contains(&cell.y);
                    assert!(is_between, "{grid:?} {cell:?} {low:?} {high:?}");
                }
            }
            for [left, bottom, right, top] in
                [[-3, 1, 4, 6], [2, 2, 2, 5], [-5, 3, -1, 3], [0, 0, 0, 0]]
            {
                let [low, high] = grid.room([Cell::new(left, bottom), Cell::new(right, top)]);
                let inside = all(8).filter(|cell| {
                    (left..=right).contains(&cell.x) && (bottom..=top).contains(&cell.y)
                });
                let middles: Vec<Quarters> = inside.map(|cell| grid.middle(cell)).collect();
                for axis in 0..2 {
                    let places = middles.iter().map(|middle| middle[axis]);
                    let ends = (places.clone().min(), places.max());
                    assert_eq!(ends, (Some(low[axis] + 2), Some(high[axis] - 2)), "{grid:?}");
                }
            }
        }
    }

    #[test]
    fn rows_go_through_every_cell_once() {
        for grid in Grid::ALL {
            let mut found = Vec::new();
            for height in -30..=30 {
                let Some(row) = grid.row(height) else { continue };
                let cells: Vec<Cell> = row.between(-30, 30).collect();
                assert!(cells.iter().all(|cell| grid.middle(*cell)[1] == height), "{grid:?}");
                assert!(cells.is_sorted_by_key(|cell| grid.middle(*cell)[0]));
                found.extend(cells);
            }
            let is_near = |cell: &Cell| grid.middle(*cell).iter().all(|at| at.abs() <= 30);
            let wanted: BTreeSet<Cell> = all(40).filter(is_near).collect();
            assert_eq!(found.len(), wanted.len(), "{grid:?}");
            assert_eq!(found.into_iter().collect::<BTreeSet<_>>(), wanted, "{grid:?}");
        }
    }

    #[test]
    fn grids_are_known_by_their_names() {
        for grid in Grid::ALL {
            assert_eq!(Grid::named(grid.name()), Some(grid));
        }
        assert_eq!(Grid::named("round"), None);
    }
}
