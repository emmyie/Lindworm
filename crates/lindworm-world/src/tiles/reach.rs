//! Ways over the cells of one map, from side to side, with a price for each cell that the game
//! says, such as in a turn-based game.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use lindworm_sim::EntityId;

use super::{Cell, Grid, grid_of};
use crate::{Blocks, Project};

/// The most cells a search looks at. A game that asks for everything — points without end,
/// or a cost that lets every cell in — gets an answer that looks strange rather than a
/// search that never ends and fills the memory. No turn-based game comes near this: it is
/// a thousand times the reach of a piece with many points.
pub const MOST_ASKED: u32 = 1_048_576;

/// The cells that a way can lead over: those of the map that have tiles and one cell around
/// them, and those around the ends.
struct Board {
    grid: Grid,
    low: Cell,
    high: Cell,
}

impl Board {
    fn new(world: &impl Project, map: EntityId, ends: [Cell; 2]) -> Board {
        let Blocks { tiles, sheets, .. } = world.blocks();
        let tiles = &tiles[map];
        let [low, high] = tiles.cells.bounds().unwrap_or([ends[0]; 2]);
        let cells = [low, high, ends[0], ends[1]];
        let low =
            cells.iter().fold(low, |all, cell| Cell::new(all.x.min(cell.x), all.y.min(cell.y)));
        let high =
            cells.iter().fold(high, |all, cell| Cell::new(all.x.max(cell.x), all.y.max(cell.y)));
        let (low, high) = (low.beside(-1, -1), high.beside(1, 1));
        Board { grid: grid_of(sheets, tiles), low, high }
    }

    fn neighbors(&self, cell: Cell) -> impl Iterator<Item = Cell> {
        let is_on = |at: &Cell| {
            (self.low.x..=self.high.x).contains(&at.x) && (self.low.y..=self.high.y).contains(&at.y)
        };
        self.grid.neighbors(cell).filter(is_on)
    }
}

/// What a search knows of a cell: what it costs to get there, and where one comes from.
type Known = BTreeMap<Cell, (u64, Cell)>;

/// Takes over a step, if it is the cheapest way to where it leads.
fn take(known: &mut Known, to: Cell, far: u64, from: Cell) -> bool {
    let is_better = known.get(&to).is_none_or(|(old, _)| far < *old);
    if is_better {
        known.insert(to, (far, from));
    }
    is_better
}

/// The cheapest way between two cells, without the first one, or `None` if there is none.
/// The way stays on the board around the map and the ends. If the search looks at
/// [`MOST_ASKED`] cells, it gives up and says there is no way, rather than searching forever.
#[track_caller]
pub fn cell_route(
    world: &impl Project,
    map: EntityId,
    [from, to]: [Cell; 2],
    cost: impl Fn(Cell) -> Option<u32>,
) -> Option<Vec<Cell>> {
    let board = Board::new(world, map, [from, to]);
    // No step costs less than 1, so that no way is cheaper than it is long.
    let left = |cell: Cell| u64::from(board.grid.distance(cell, to).unsigned_abs());
    let mut known = Known::from([(from, (0, from))]);
    let mut open = BinaryHeap::from([Reverse((left(from), 0, from))]);
    let mut asked = 1u32;
    while let Some(Reverse((_, far, cell))) = open.pop() {
        if cell == to {
            let mut way = Vec::new();
            let mut at = to;
            while at != from {
                way.push(at);
                at = known.get(&at)?.1;
            }
            way.reverse();
            return Some(way);
        }
        if known.get(&cell).is_some_and(|(best, _)| *best < far) {
            continue;
        }
        for next in board.neighbors(cell) {
            let Some(price) = cost(next) else { continue };
            let far = far + u64::from(price.max(1));
            if take(&mut known, next, far, cell) {
                // Bounded by construction: the search stops at the bound.
                asked += 1;
                if asked >= MOST_ASKED {
                    return None;
                }
                open.push(Reverse((far + left(next), far, next)));
            }
        }
    }
    None
}

/// Every cell that can be reached from one cell with so many points, with what it takes to
/// get there, row by row from the lower left. Cells outside of the map are reached too, if
/// the cost lets them in. If the search looks at [`MOST_ASKED`] cells, it gives what it has
/// found, rather than searching forever.
#[track_caller]
pub fn cells_in_reach(
    world: &impl Project,
    map: EntityId,
    from: Cell,
    points: u32,
    cost: impl Fn(Cell) -> Option<u32>,
) -> Vec<(Cell, u32)> {
    let Blocks { tiles, sheets, .. } = world.blocks();
    // The points end the search, so it needs no board.
    let grid = grid_of(sheets, &tiles[map]);
    let mut known = Known::from([(from, (0, from))]);
    let mut open = BinaryHeap::from([Reverse((0, from))]);
    let mut asked = 1u32;
    'search: while let Some(Reverse((far, cell))) = open.pop() {
        if known.get(&cell).is_some_and(|(best, _)| *best < far) {
            continue;
        }
        for next in grid.neighbors(cell) {
            let Some(price) = cost(next) else { continue };
            let far = far + u64::from(price.max(1));
            if far <= u64::from(points) && take(&mut known, next, far, cell) {
                // Bounded by construction: the search stops at the bound.
                asked += 1;
                if asked >= MOST_ASKED {
                    break 'search;
                }
                open.push(Reverse((far, next)));
            }
        }
    }
    let reached = known.into_iter().filter(|(cell, _)| *cell != from);
    let mut reached: Vec<(Cell, u32)> =
        reached.filter_map(|(cell, (far, _))| Some((cell, u32::try_from(far).ok()?))).collect();
    reached.sort_by_key(|(cell, _)| (cell.y, cell.x));
    reached
}
