//! Where the points of ways are: one for each cell of a map, and further on in every direction.
//! In the numbers of its lattice, every grid has cells that are either squares or hexagons.

use lindworm_sim::{Fx, Vec2};

use crate::tiles::{Grid, cell_in, center_in};
use crate::{Cell, Place};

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
}

impl Lattice {
    /// Squares of this width, for a game without maps.
    pub fn of_squares(side: Fx) -> Lattice {
        Lattice { grid: Grid::Square, place: Place::default(), size: Vec2::new(side, side) }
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
