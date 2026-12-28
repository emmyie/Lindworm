//! Where the points of ways are: one for each cell of a map, and further on in every direction.
//! In the numbers of its lattice, every grid has cells that are either squares or hexagons.

use lindworm_sim::{Fx, Vec2};

use crate::tiles::{Grid, cell_in, center_in};
use crate::{Cell, Place};

use super::walls::PARTS;

/// A point of ways: how many of the two steps of the grid it is from the cell 0, 0, as in
/// [`Grid::beside`].
pub type Node = [i32; 2];

/// What a step to a neighbor across a side counts, and what one across a corner of a square
/// counts.
pub const STRAIGHT: u32 = 10;
pub const DIAGONAL: u32 = 14;

/// The neighbors of a square, the four across its sides first.
pub const SQUARE: [(Node, u32); 8] = [
    ([1, 0], STRAIGHT),
    ([0, 1], STRAIGHT),
    ([-1, 0], STRAIGHT),
    ([0, -1], STRAIGHT),
    ([1, 1], DIAGONAL),
    ([-1, 1], DIAGONAL),
    ([-1, -1], DIAGONAL),
    ([1, -1], DIAGONAL),
];

/// The neighbors of a hexagon, counterclockwise.
pub const HEXAGON: [(Node, u32); 6] = [
    ([1, 0], STRAIGHT),
    ([0, 1], STRAIGHT),
    ([-1, 1], STRAIGHT),
    ([-1, 0], STRAIGHT),
    ([0, -1], STRAIGHT),
    ([1, -1], STRAIGHT),
];

/// The grid that ways go over: that of a map, or squares where there is no map.
#[derive(Clone, PartialEq, Debug)]
pub struct Lattice {
    pub grid: Grid,
    /// That of the map, without any mirroring.
    pub place: Place,
    /// Width and height of a cell.
    pub size: Vec2,
    /// The way from a point to the next along each of the two steps of the grid.
    ahead: [Vec2; 2],
    /// How wide a cell is where it is narrowest.
    narrowest: Fx,
}

impl Lattice {
    pub fn new(grid: Grid, place: Place, size: Vec2) -> Lattice {
        let mut lattice = Lattice { grid, place, size, ahead: [Vec2::ZERO; 2], narrowest: Fx::ONE };
        let first = lattice.middle([0, 0]);
        lattice.ahead = [[1, 0], [0, 1]].map(|step| lattice.middle(step) - first);
        lattice.narrowest = narrowest(lattice.ahead, grid.is_hexagon());
        lattice
    }

    /// Squares of this width, for a game without maps.
    pub fn of_squares(side: Fx) -> Lattice {
        Lattice::new(Grid::Square, Place::default(), Vec2::new(side, side))
    }

    /// Width and height of a cell, if the cells are squares or rectangles that stand upright,
    /// as a game that is seen from the side has them.
    pub fn upright(&self) -> Option<Vec2> {
        let [one, other] = self.ahead;
        let is_upright = self.grid == Grid::Square && one.y == Fx::ZERO && other.x == Fx::ZERO;
        let is_forward = one.x > Fx::ZERO && other.y > Fx::ZERO;
        (is_upright && is_forward).then(|| Vec2::new(one.x, other.y))
    }

    pub fn narrowest(&self) -> Fx {
        self.narrowest
    }

    /// Where a place is between the points, in [`PARTS`] of a step.
    pub fn between(&self, at: Vec2) -> [i64; 2] {
        let node = self.node(at);
        let off = self.parts(at - self.middle(node));
        [0, 1].map(|axis| i64::from(node[axis]) * PARTS + off[axis])
    }

    /// The step from a line in the direction `way` to its side, at a right angle in the world
    /// and this far, in [`PARTS`] of a step.
    pub fn aside(&self, way: Vec2, far: Fx) -> [i64; 2] {
        let direction = way.normalized_or(Vec2::ZERO);
        self.parts(Vec2::new(-direction.y * far, direction.x * far))
    }

    /// A way in the world as so much of each of the two steps.
    fn parts(&self, way: Vec2) -> [i64; 2] {
        let [one, other] = self.ahead;
        let cross = |a: Vec2, b: Vec2| {
            i128::from(a.x.raw()) * i128::from(b.y.raw())
                - i128::from(a.y.raw()) * i128::from(b.x.raw())
        };
        let whole = cross(one, other);
        if whole == 0 {
            return [0, 0];
        }
        [cross(way, other), cross(one, way)].map(|part| (part * i128::from(PARTS) / whole) as i64)
    }

    pub fn is_hexagon(&self) -> bool {
        self.grid.is_hexagon()
    }

    /// The point whose cell a place in the world is in.
    pub fn node(&self, at: Vec2) -> Node {
        self.node_of(cell_in(self.grid, &self.place, self.size, at))
    }

    pub fn node_of(&self, cell: Cell) -> Node {
        let most = i64::from(i32::MAX / 2);
        self.grid.way_to(cell).map(|at| at.clamp(-most, most) as i32)
    }

    pub fn cell(&self, node: Node) -> Cell {
        self.grid.at_end_of(node.map(i64::from))
    }

    /// Where the middle of the cell of a point is in the world.
    pub fn middle(&self, node: Node) -> Vec2 {
        center_in(self.grid, &self.place, self.size, self.cell(node))
    }

    /// The steps to the neighbors of a point, and what each of them counts.
    pub fn steps(&self) -> &'static [(Node, u32)] {
        if self.is_hexagon() { &HEXAGON } else { &SQUARE }
    }

    /// How far it is at least from one point to another, if nothing is in the way.
    pub fn far(&self, from: Node, to: Node) -> u32 {
        let [x, y] = [0, 1].map(|axis| i64::from(to[axis]) - i64::from(from[axis]));
        let far = if self.is_hexagon() {
            u64::from(STRAIGHT) * x.abs().max(y.abs()).max((x + y).abs()).unsigned_abs()
        } else {
            let (long, short) =
                (x.unsigned_abs().max(y.unsigned_abs()), x.unsigned_abs().min(y.unsigned_abs()));
            u64::from(STRAIGHT) * long + u64::from(DIAGONAL - STRAIGHT) * short
        };
        far.min(u64::from(u32::MAX)) as u32
    }
}

/// How wide a cell is where it is narrowest, from the steps to two of its neighbors.
fn narrowest([one, other]: [Vec2; 2], is_hexagon: bool) -> Fx {
    if is_hexagon {
        return one.length().min(other.length()).min((other - one).length());
    }
    // The height of the cell over its longer side.
    let area = one.x * other.y - one.y * other.x;
    let area = area.max(-area);
    let longest = one.length().max(other.length());
    if longest > Fx::ZERO { area / longest } else { Fx::ONE }
}
