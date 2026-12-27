//! The tiles of maps, which the graphics card places itself. Which tile is in which place is kept
//! from one picture to the next, so painting a large map again costs next to nothing.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::Shape;

/// Tiles in rows and columns, as a map shows them on the screen.
#[derive(Clone, PartialEq, Debug)]
pub struct Tiles {
    /// Which tile is in each place.
    pub field: Arc<Field>,
    /// What the tiles look like, each as if the middle of its cell were at the middle of the
    /// world. A place of the field says `n` for `looks[n - 1]`, and 0 for none.
    pub looks: Vec<Shape>,
    /// Where the middles of their cells are.
    pub places: Places,
    /// The columns of the first and of the second row that can be seen.
    pub columns: [Range<u32>; 2],
    /// The left, the bottom, the right and the top of where the middle of a cell can be so that
    /// its tile is seen.
    pub within: [f32; 4],
}

/// Where the middles of the cells are. They are counted in whole steps from `origin`, so that
/// a cell is at exactly the same place whatever else is in the field.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Places {
    /// Where the steps are counted from.
    pub origin: [f32; 2],
    /// How long a step is to the right and up, before it is turned.
    pub step: [f32; 2],
    /// Cosine and sine of the angle the rows are turned by, counterclockwise.
    pub turn: [f32; 2],
    /// The steps to the cell in the first column of the first row.
    pub first: [i64; 2],
    /// Steps to the right from one column to the next.
    pub across: i64,
    /// Steps down from one row to the next.
    pub down: i64,
    /// Steps to the right by which every second row is further on.
    pub shift: i64,
}

impl Places {
    /// The middle of the cell in a column of a row.
    pub fn middle(&self, column: u32, row: u32) -> [f32; 2] {
        let shift = i64::from(row % 2) * self.shift;
        let x = self.first[0] + i64::from(column) * self.across + shift;
        let y = self.first[1] - i64::from(row) * self.down;
        let [x, y] = [x as f32 * self.step[0], y as f32 * self.step[1]];
        let [cosine, sine] = self.turn;
        [self.origin[0] + x * cosine - y * sine, self.origin[1] + x * sine + y * cosine]
    }
}

/// The places of [`Tiles`], row by row. It never changes: other places get another number.
#[derive(Debug)]
pub struct Field {
    id: u64,
    version: u64,
    /// How many columns there are.
    pub width: u32,
    pub places: Vec<u32>,
}

impl Field {
    pub fn new(width: u32, places: Vec<u32>) -> Field {
        let id = next_number();
        Field { id, version: id, width, places }
    }

    /// Stays the same through changes, so that what was made for a field can be used again.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Two fields with the same version have the same places.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Changes some places. It then has another version.
    pub fn change(&mut self) -> &mut [u32] {
        self.version = next_number();
        &mut self.places
    }
}

impl Clone for Field {
    fn clone(&self) -> Field {
        let (id, version, width) = (self.id, self.version, self.width);
        Field { id, version, width, places: self.places.clone() }
    }
}

impl PartialEq for Field {
    fn eq(&self, other: &Field) -> bool {
        self.version == other.version
    }
}

fn next_number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Some rows of [`Tiles`], drawn before the shape with this place in the canvas.
#[derive(Clone, PartialEq, Debug)]
pub struct TileRun {
    pub before: usize,
    /// Which of the tiles of the canvas.
    pub tiles: usize,
    pub rows: Range<u32>,
}

impl Tiles {
    /// Adds the shapes of the tiles in some rows that can be seen, in the order they are drawn.
    pub(crate) fn expand(&self, rows: Range<u32>, shapes: &mut Vec<Shape>) {
        let [left, bottom, right, top] = self.within;
        for row in rows {
            let second = (row % 2) as usize;
            for column in self.columns[second].clone() {
                let number = self.field.places[(row * self.field.width + column) as usize];
                let Some(place) = (number as usize).checked_sub(1) else { continue };
                let cell = self.places.middle(column, row);
                if cell[0] < left || cell[0] > right || cell[1] < bottom || cell[1] > top {
                    continue;
                }
                if let Some(look) = self.looks.get(place) {
                    let center = [cell[0] + look.center[0], cell[1] + look.center[1]];
                    shapes.push(Shape { center, ..*look });
                }
            }
        }
    }
}
