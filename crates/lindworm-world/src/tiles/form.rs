use alloc::vec::Vec;

use super::cells::{Cell, Tile};
use super::grid::Grid;

/// Which part of a tile is solid. It is always one piece without dents.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct TileForm(u8);

/// A corner in halves of a tile, from 0, 0 at the lower left to 2, 2. In a grid of diamonds,
/// these go along the sides of the diamond.
type HalfPoint = [i8; 2];

/// A corner in quarters of the width and height of a cell, seen from its middle.
type Corner = [i8; 2];

/// Every form with its corners, counterclockwise. The names say where the solid part
/// is. Those with two directions are slopes. `low` and `high` are the two halves of a
/// gentle slope, which is two tiles long.
///
/// The platforms at the end only stop what comes from above. The names of those that are
/// slopes say on which side they are high.
const FORMS: [(&str, &[HalfPoint]); 24] = [
    ("full", &[[0, 0], [2, 0], [2, 2], [0, 2]]),
    ("bottom", &[[0, 0], [2, 0], [2, 1], [0, 1]]),
    ("top", &[[0, 1], [2, 1], [2, 2], [0, 2]]),
    ("left", &[[0, 0], [1, 0], [1, 2], [0, 2]]),
    ("right", &[[1, 0], [2, 0], [2, 2], [1, 2]]),
    ("bottom-right", &[[0, 0], [2, 0], [2, 2]]),
    ("bottom-left", &[[0, 0], [2, 0], [0, 2]]),
    ("top-right", &[[2, 0], [2, 2], [0, 2]]),
    ("top-left", &[[0, 0], [2, 2], [0, 2]]),
    ("bottom-right-low", &[[0, 0], [2, 0], [2, 1]]),
    ("bottom-right-high", &[[0, 0], [2, 0], [2, 2], [0, 1]]),
    ("bottom-left-low", &[[0, 0], [2, 0], [0, 1]]),
    ("bottom-left-high", &[[0, 0], [2, 0], [2, 1], [0, 2]]),
    ("top-right-low", &[[2, 1], [2, 2], [0, 2]]),
    ("top-right-high", &[[0, 1], [2, 0], [2, 2], [0, 2]]),
    ("top-left-low", &[[0, 1], [2, 2], [0, 2]]),
    ("top-left-high", &[[0, 0], [2, 1], [2, 2], [0, 2]]),
    ("platform", &[[0, 0], [2, 0], [2, 2], [0, 2]]),
    ("platform-right", &[[0, 0], [2, 0], [2, 2]]),
    ("platform-left", &[[0, 0], [2, 0], [0, 2]]),
    ("platform-right-low", &[[0, 0], [2, 0], [2, 1]]),
    ("platform-right-high", &[[0, 0], [2, 0], [2, 2], [0, 1]]),
    ("platform-left-low", &[[0, 0], [2, 0], [0, 1]]),
    ("platform-left-high", &[[0, 0], [2, 0], [2, 1], [0, 2]]),
];

/// The place of the first platform among the [`FORMS`].
const FIRST_PLATFORM: u8 = 17;

impl TileForm {
    pub const FULL: TileForm = TileForm(0);

    pub fn all() -> impl Iterator<Item = TileForm> {
        (0..).zip(&FORMS).map(|(place, _)| TileForm(place))
    }

    pub fn name(self) -> &'static str {
        self.entry().0
    }

    pub fn named(name: &str) -> Option<TileForm> {
        TileForm::all().find(|form| form.name() == name)
    }

    /// Whether it only stops what comes from above.
    pub fn is_platform(self) -> bool {
        self.0 >= FIRST_PLATFORM
    }

    /// Its corners, counterclockwise.
    fn corners(self) -> &'static [HalfPoint] {
        self.entry().1
    }

    fn entry(self) -> &'static (&'static str, &'static [HalfPoint]) {
        let mut forms = FORMS.iter().zip(0..);
        forms.find(|(_, place)| *place == self.0).map_or(&FORMS[0], |(form, _)| form)
    }

    /// The solid part of a tile that is mirrored and turned, counterclockwise, in quarters of
    /// the width and height of its cell and seen from the middle. A hexagon is always solid as a
    /// whole.
    pub fn outline(self, tile: Tile, grid: Grid) -> Vec<[i8; 2]> {
        if grid.is_hexagon() {
            return grid.sides().iter().map(|(corner, _)| *corner).collect();
        }
        self.corners_of(tile, grid).into_iter().map(|corner| placed(grid, corner)).collect()
    }

    /// The corners of a tile that is mirrored and turned, counterclockwise.
    fn corners_of(self, tile: Tile, grid: Grid) -> Vec<HalfPoint> {
        let mut corners = self.corners().to_vec();
        if tile.flip {
            // The two directions of a diamond change places when left and right do.
            let flipped = |[x, y]: HalfPoint| match grid.is_isometric() {
                true => [2 - y, 2 - x],
                false => [2 - x, y],
            };
            corners.iter_mut().for_each(|corner| *corner = flipped(*corner));
            // In a mirror, counterclockwise is clockwise.
            corners.reverse();
        }
        for _ in 0..tile.turns {
            corners.iter_mut().for_each(|corner| *corner = [2 - corner[1], corner[0]]);
        }
        corners
    }
}

/// Where a corner is in the cell.
fn placed(grid: Grid, [x, y]: HalfPoint) -> Corner {
    toward(grid, [x - 1, y - 1])
}

/// The same for a direction.
fn toward(grid: Grid, [x, y]: HalfPoint) -> Corner {
    if grid.is_isometric() { [x + y, y - x] } else { [2 * x, 2 * y] }
}

/// The 16 directions that sides of solid parts can have, counterclockwise from the
/// right.
const WAYS: [HalfPoint; 16] = [
    [1, 0],
    [2, 1],
    [1, 1],
    [1, 2],
    [0, 1],
    [-1, 2],
    [-1, 1],
    [-2, 1],
    [-1, 0],
    [-2, -1],
    [-1, -1],
    [-1, -2],
    [0, -1],
    [1, -2],
    [1, -1],
    [2, -1],
];

/// Which directions are solid around a point. Bit 0 is what lies between the first of
/// the [`WAYS`] and the second, and so on.
type Around = u16;

/// A direction by its place in the list.
type Way = u8;

fn way(from: HalfPoint, to: HalfPoint) -> Way {
    let [x, y] = [to[0] - from[0], to[1] - from[1]];
    let is_same = |[a, b]: &HalfPoint| a * y == b * x && a * x + b * y > 0;
    WAYS.iter().zip(0..).find(|(way, _)| is_same(way)).map_or(0, |(_, place)| place)
}

fn vector(way: Way) -> HalfPoint {
    WAYS.iter().zip(0..).find(|(_, place)| *place == way % 16).map_or([1, 0], |(way, _)| *way)
}

/// Whether what lies counterclockwise next to a direction is solid.
fn is_solid(around: Around, way: Way) -> bool {
    around >> (way % 16) & 1 == 1
}

/// Every pair of corners that follow each other.
fn sides(corners: &[HalfPoint]) -> impl Iterator<Item = [HalfPoint; 2]> {
    let next = corners.iter().cycle().skip(1);
    corners.iter().zip(next).map(|(start, end)| [*start, *end])
}

/// What a solid part covers around a point of its tile.
fn around(corners: &[HalfPoint], point: HalfPoint) -> Around {
    // Each side leaves everything on its left. What is left of all of them is inside.
    sides(corners).fold(Around::MAX, |solid, [start, end]| {
        let along = [end[0] - start[0], end[1] - start[1]];
        let to = [point[0] - start[0], point[1] - start[1]];
        match along[0] * to[1] - along[1] * to[0] {
            0 => solid & 0xFF_u16.rotate_left(way(start, end).into()),
            1.. => solid,
            _ => 0,
        }
    })
}

/// A side of the solid part of a tile, seen among the tiles around it.
///
/// Its corners are in quarters of the width and height of the cell, seen from the middle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Edge {
    pub start: [i8; 2],
    pub end: [i8; 2],
    /// From the start to the end, as one of 16 directions, or as one of the six sides of a
    /// hexagon.
    pub way: u8,
    /// Whether something can touch it. If not, other tiles cover it.
    pub is_open: bool,
    /// Whether the side of another tile goes on straight, before the start and after
    /// the end.
    pub goes_on: [bool; 2],
    /// Where the solid parts around the start begin and end, counterclockwise, if they
    /// make a corner that sticks out and that belongs to this tile.
    pub corner: Option<[[i8; 2]; 2]>,
}

/// The sides of the solid part of a tile, or nothing if other tiles cover it.
///
/// Things that slide over a floor must not get caught where two tiles meet. So each
/// side has to know what the tiles next to it do.
///
/// `tile_at` gives the solid tile in a cell with its form, if there is one.
pub fn edges(
    grid: Grid,
    cell: Cell,
    tile_at: impl Fn(Cell) -> Option<(TileForm, Tile)>,
) -> Vec<Edge> {
    if grid.is_hexagon() {
        return hexagon_edges(grid, cell, |cell| tile_at(cell).is_some());
    }
    let corners_at = |cell| tile_at(cell).map(|(form, tile)| form.corners_of(tile, grid));
    let Some(own) = corners_at(cell) else { return Vec::new() };
    let mut near: Vec<([i8; 2], Vec<HalfPoint>)> = Vec::new();
    for up in -1..=1 {
        for right in -1..=1 {
            let corners = corners_at(grid.beside(cell, [right.into(), up.into()]));
            near.extend(corners.map(|corners| ([right, up], corners)));
        }
    }
    let solid_at = |[x, y]: HalfPoint| {
        near.iter().fold(0, |solid, ([right, up], corners)| {
            let point = [x - 2 * right, y - 2 * up];
            let is_inside = point.iter().all(|part| (0..=2).contains(part));
            solid | if is_inside { around(corners, point) } else { 0 }
        })
    };
    let edges = sides(&own).map(|[start, end]| {
        let way = way(start, end);
        let (at_start, at_end) = (solid_at(start), solid_at(end));
        // What lies on the outside of this side, seen from both of its ends.
        let is_open = [!is_solid(at_start, way + 15), !is_solid(at_end, way + 8)];
        let corner = corner(at_start, around(&own, start));
        Edge {
            start: placed(grid, start),
            end: placed(grid, end),
            way,
            is_open: is_open[0] || is_open[1],
            goes_on: [
                is_open[0] && at_start == 0xFF_u16.rotate_left(way.into()),
                is_open[1] && at_end == 0xFF_u16.rotate_left(way.into()),
            ],
            corner: corner.map(|ways| ways.map(|way| toward(grid, way))),
        }
    });
    if_free(edges.collect())
}

fn if_free(edges: Vec<Edge>) -> Vec<Edge> {
    let is_free = edges.iter().any(|edge| edge.is_open || edge.corner.is_some());
    if is_free { edges } else { Vec::new() }
}

/// The same for hexagons. Three of them meet at every corner, so it only sticks out if both
/// others are empty, and no side ever goes on straight in the next cell.
fn hexagon_edges(grid: Grid, cell: Cell, is_solid: impl Fn(Cell) -> bool) -> Vec<Edge> {
    if !is_solid(cell) {
        return Vec::new();
    }
    let sides = grid.sides().iter();
    let is_open = |steps: &[i32; 2]| !is_solid(grid.beside(cell, *steps));
    let sides: Vec<(Corner, bool)> = sides.map(|(start, steps)| (*start, is_open(steps))).collect();
    let next = sides.iter().cycle().skip(1);
    let before = sides.iter().cycle().skip(5);
    let edges = sides.iter().zip(next).zip(before).zip(0..);
    let edges = edges.map(|(((side, next), before), way)| {
        let ((start, is_open), (end, _), (last, was_open)) = (*side, *next, *before);
        let from_start = |to: Corner| [to[0] - start[0], to[1] - start[1]];
        let corner = (is_open && was_open).then(|| [from_start(end), from_start(last)]);
        Edge { start, end, way, is_open, goes_on: [false; 2], corner }
    });
    if_free(edges.collect())
}

/// Where the solid part around a point begins and ends, if it sticks out there. `own`
/// is the part of one tile, and the corner belongs to the tile at its beginning.
fn corner(solid: Around, own: Around) -> Option<[HalfPoint; 2]> {
    let begins = |way: &Way| is_solid(own, *way) && !is_solid(solid, way + 15);
    let first = (0..16).find(begins)?;
    let length = (0..16).take_while(|further| is_solid(solid, first + further)).count() as u8;
    // Eight of them are a straight side.
    (length < 8).then(|| [vector(first), vector(first + length)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(name: &str) -> TileForm {
        TileForm::named(name).unwrap()
    }

    /// Reads a drawing of tiles, from top to bottom, and gives the edges of one.
    fn edges_in(rows: &[&[&str]], cell: Cell) -> Vec<Edge> {
        edges(Grid::Square, cell, |cell| {
            let row = rows.iter().rev().zip(0..).find(|(_, y)| *y == cell.y)?.0;
            let name = row.iter().zip(0..).find(|(_, x)| *x == cell.x)?.0;
            TileForm::named(name).map(|form| (form, Tile::new(0)))
        })
    }

    fn open(edges: &[Edge]) -> Vec<u8> {
        edges.iter().filter(|edge| edge.is_open).map(|edge| edge.way).collect()
    }

    const RIGHTWARD: u8 = 0;
    const UPWARD: u8 = 4;
    const LEFTWARD: u8 = 8;
    const DOWNWARD: u8 = 12;

    #[test]
    fn all_forms_go_around_counterclockwise_however_they_are_turned() {
        for form in TileForm::all() {
            assert_eq!(TileForm::named(form.name()), Some(form));
            for (flip, turns) in [(false, 0), (true, 0), (false, 1), (true, 3)] {
                let corners = form.corners_of(Tile { flip, turns, ..Tile::new(0) }, Grid::Square);
                let area: i32 = sides(&corners)
                    .map(|[a, b]| i32::from(a[0] * b[1]) - i32::from(a[1] * b[0]))
                    .sum();
                assert!(area > 0, "{} {flip} {turns}", form.name());
                for [start, end] in sides(&corners) {
                    let [x, y] = vector(way(start, end));
                    let [right, up] = [end[0] - start[0], end[1] - start[1]];
                    assert!(x * up == y * right && x * right + y * up > 0, "{start:?} {end:?}");
                }
            }
        }
        let slope = |tile: Tile| form("bottom-right").corners_of(tile, Grid::Square);
        let turned = slope(Tile { turns: 1, ..Tile::new(0) });
        let mirrored = slope(Tile { flip: true, ..Tile::new(0) });
        let same = |a: &[HalfPoint], b: &[HalfPoint]| a.iter().all(|corner| b.contains(corner));
        assert!(same(&turned, form("top-right").corners()), "{turned:?}");
        assert!(same(&mirrored, form("bottom-left").corners()), "{mirrored:?}");
    }

    #[test]
    fn only_the_outside_of_a_floor_can_be_touched() {
        let floor: [&[&str]; 2] = [&["full"; 3], &["full"; 3]];
        let middle = edges_in(&floor, Cell::new(1, 1));
        assert_eq!(open(&middle), [LEFTWARD], "only its upper side");
        let top = middle.iter().find(|edge| edge.way == LEFTWARD).unwrap();
        assert_eq!(top.goes_on, [true, true]);
        assert!(middle.iter().all(|edge| edge.corner.is_none()));

        let end = edges_in(&floor, Cell::new(2, 1));
        assert_eq!(open(&end), [UPWARD, LEFTWARD]);
        let corner = end.iter().find_map(|edge| edge.corner);
        assert_eq!(corner, Some([[-2, 0], [0, -2]]), "it sticks out at the upper right");
        let block: [&[&str]; 3] = [&["full"; 3]; 3];
        assert_eq!(edges_in(&block, Cell::new(1, 1)), []);
    }

    #[test]
    fn slopes_and_floors_go_over_into_each_other() {
        let hill: [&[&str]; 2] = [&["", "bottom-right", "full", "bottom-left", ""], &["full"; 5]];
        let slope = edges_in(&hill, Cell::new(1, 1));
        assert_eq!(open(&slope), [way([2, 2], [0, 0])]);
        // Nothing sticks out at its foot, but it does at its upper end.
        let corners: Vec<_> =
            slope.iter().filter(|edge| edge.corner.is_some()).map(|edge| edge.start).collect();
        let next = edges_in(&hill, Cell::new(2, 1));
        let owned: Vec<_> =
            next.iter().filter(|edge| edge.corner.is_some()).map(|edge| edge.start).collect();
        assert_eq!((corners, owned), (Vec::from([[2, 2]]), Vec::from([[2, 2]])));

        let long: [&[&str]; 2] = [&["", "bottom-right"], &["bottom-right", "full"]];
        let lower = edges_in(&long, Cell::new(0, 0));
        let side = lower.iter().find(|edge| edge.start == [2, 2]).unwrap();
        assert_eq!(side.goes_on, [true, false], "the slope goes on in the next tile");
        let gentle: [&[&str]; 1] = [&["bottom-right-low", "bottom-right-high"]];
        let low = edges_in(&gentle, Cell::new(0, 0));
        assert_eq!(low.iter().find(|edge| edge.start == [2, 0]).unwrap().goes_on, [true, false]);
    }

    #[test]
    fn a_step_of_half_a_tile_can_be_touched() {
        let step: [&[&str]; 1] = [&["bottom", "full"]];
        let full = edges_in(&step, Cell::new(1, 0));
        assert!(open(&full).contains(&DOWNWARD), "its left side, above the half tile");
        let half = edges_in(&step, Cell::new(0, 0));
        assert!(!open(&half).contains(&UPWARD), "its right side is covered");
        assert!(open(&half).contains(&RIGHTWARD), "its lower side");
    }
}
