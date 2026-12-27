//! Which tile is in each place of the rows and columns of a map that can be seen. The graphics
//! card draws the map from that. It is kept from one picture to the next, and only what changed
//! in the map is written again.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use lindworm_draw::Field;
use lindworm_world::{Cell, Cells, Grid, Quarters};

/// Rows and columns are added in blocks of this many, so that a camera that moves a little
/// shows the same ones.
const BLOCK: i64 = 32;

/// More than any screen shows. A map in several views, or with several copies, has several.
const MOST_KEPT: usize = 64;

#[derive(Default)]
pub(crate) struct Fields {
    kept: Vec<Kept>,
    /// Counts the pictures.
    picture: u64,
}

pub(crate) struct Kept {
    object: u64,
    grid: Grid,
    window: Window,
    /// The map as the field has it.
    cells: Cells,
    field: Arc<Field>,
    /// The tiles in the field, as [`lindworm_world::Tile::to_bits`] gives them. A place says
    /// `n` for the one at `n - 1`.
    tiles: Vec<u32>,
    numbers: BTreeMap<u32, u32>,
    used: u64,
}

/// A rectangle of rows and columns of cells, as they are on the screen. Lengths are in quarters
/// of a cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Window {
    /// The height of the middles in the first row, which is the upmost one.
    pub top: i64,
    /// From the middles of one row to those of the next one below.
    pub apart: i64,
    /// The middle of the first column in the first and in the second row.
    pub left: [i64; 2],
    /// From one column to the next.
    pub width: i64,
    pub columns: u32,
    pub rows: u32,
}

impl Window {
    /// The rows and columns of all cells with their middle from `low` to `high`, and some more.
    pub fn around(grid: Grid, low: Quarters, high: Quarters) -> Option<Window> {
        let first = (0..8).find(|height| grid.row(*height).is_some())?;
        let apart = (1..8).find(|more| grid.row(first + more).is_some())?;
        // Rows are counted from the one at `first`, upwards.
        let lowest = (low[1] - first).div_euclid(apart).div_euclid(BLOCK) * BLOCK;
        let highest = (high[1] - first).div_euclid(apart).div_euclid(BLOCK) * BLOCK + BLOCK - 1;
        let top = first + highest * apart;
        // The first two cells near the left side tell where a row has its cells.
        let start_of = |height: i64| {
            let mut middles = grid.row(height)?.between(-16, 16).map(|cell| grid.middle(cell)[0]);
            let (one, next) = (middles.next()?, middles.next()?);
            Some((one.rem_euclid(next - one), next - one))
        };
        let ((one, width), (other, _)) = (start_of(top)?, start_of(top - apart)?);
        let block = width * BLOCK;
        let start = low[0].div_euclid(block) * block;
        let end = high[0].div_euclid(block) * block + block;
        let columns = u32::try_from((end - start) / width).ok()?;
        let rows = u32::try_from(highest - lowest + 1).ok()?;
        columns.checked_mul(rows)?;
        let left = [start + one, start + other];
        Some(Window { top, apart, left, width, columns, rows })
    }

    /// Whether the two have their rows and columns in the same way, so that one is the other
    /// moved by whole blocks.
    fn is_like(&self, other: Window) -> bool {
        let shift = |window: &Window| window.left[1] - window.left[0];
        (self.apart, self.width, shift(self)) == (other.apart, other.width, shift(&other))
    }

    /// The row with its middles at a height.
    pub fn row_at(&self, height: i64) -> Option<u32> {
        let down = self.top - height;
        let row = u32::try_from(down.div_euclid(self.apart)).ok()?;
        (down.rem_euclid(self.apart) == 0 && row < self.rows).then_some(row)
    }

    /// The place in the field of the cell with its middle here.
    fn place(&self, [x, y]: Quarters) -> Option<usize> {
        let row = self.row_at(y)?;
        let right = x - self.left[(row % 2) as usize];
        let column = u32::try_from(right.div_euclid(self.width)).ok()?;
        (column < self.columns).then(|| (row * self.columns + column) as usize)
    }

    /// The rows with their middles from one height to another.
    pub fn rows_between(&self, low: i64, high: i64) -> Range<u32> {
        let row = |down: i64| down.clamp(0, i64::from(self.rows)) as u32;
        let first = row((self.top - high + self.apart - 1).div_euclid(self.apart));
        let end = row((self.top - low).div_euclid(self.apart) + 1);
        first..end.max(first)
    }

    /// The columns of the first and of the second row with their middles from one place to
    /// another.
    pub fn columns_between(&self, low: i64, high: i64) -> [Range<u32>; 2] {
        self.left.map(|left| {
            let column = |right: i64| right.clamp(0, i64::from(self.columns)) as u32;
            let first = column((low - left + self.width - 1).div_euclid(self.width));
            let end = column((high - left).div_euclid(self.width) + 1);
            first..end.max(first)
        })
    }

    /// A box around the middles of all its cells.
    fn corners(&self) -> [Quarters; 2] {
        let bottom = self.top - (i64::from(self.rows) - 1) * self.apart;
        let right = self.left[0].max(self.left[1]) + (i64::from(self.columns) - 1) * self.width;
        [[self.left[0].min(self.left[1]), bottom], [right, self.top]]
    }
}

impl Fields {
    /// Call it before the views of each new picture are drawn. What the last picture did not
    /// use is let go.
    pub fn begin(&mut self) {
        let last = self.picture;
        self.kept.retain(|kept| kept.used >= last);
        self.picture += 1;
    }

    /// The field of a map in a window, and the tiles that its numbers stand for.
    pub fn field(
        &mut self,
        object: u64,
        grid: Grid,
        cells: &Cells,
        window: Window,
    ) -> (&Arc<Field>, &[u32]) {
        let picture = self.picture;
        let found = self.kept.iter().position(|kept| {
            let is_free = kept.used < picture || kept.cells == *cells;
            kept.object == object && kept.grid == grid && kept.window == window && is_free
        });
        let place = match found {
            Some(place) => {
                self.kept[place].take_over(cells);
                place
            }
            None => {
                // A camera that moved on shows most of the cells of the last picture again.
                let before = self.kept.iter().find(|kept| {
                    let is_of_it = kept.object == object && kept.grid == grid;
                    is_of_it && kept.used + 1 == picture && kept.window.is_like(window)
                });
                let new = match before {
                    Some(before) => before.moved(window, cells),
                    None => Kept::new(object, grid, window, cells),
                };
                if self.kept.len() >= MOST_KEPT {
                    // There are MOST_KEPT at least, so there is an oldest one.
                    let oldest = (0..self.kept.len())
                        .min_by_key(|place| self.kept[*place].used)
                        .expect("there is one at least");
                    self.kept.swap_remove(oldest);
                }
                self.kept.push(new);
                self.kept.len() - 1
            }
        };
        let kept = &mut self.kept[place];
        kept.used = picture;
        (&kept.field, &kept.tiles)
    }
}

impl Kept {
    fn new(object: u64, grid: Grid, window: Window, cells: &Cells) -> Kept {
        let places = vec![0; (window.columns * window.rows) as usize];
        Kept::fill(object, grid, window, cells, places, (Vec::new(), BTreeMap::new()), None)
    }

    /// The field for another window that [`Window::is_like`] this one. What both show is copied,
    /// and only the rest is looked up in the map.
    fn moved(&self, window: Window, cells: &Cells) -> Kept {
        let old = self.window;
        let mut places = vec![0; (window.columns * window.rows) as usize];
        // From a row and a column of the new window to the same cell in this one. Windows move
        // by whole blocks, so that rows stay even or odd.
        let down = (old.top - window.top) / window.apart;
        let across = (window.left[0] - old.left[0]) / window.width;
        // Those of the new window that the old one has as well.
        let shared = |by: i64, new: u32, old: u32| {
            let first = (-by).clamp(0, i64::from(new));
            first..(i64::from(old) - by).clamp(first, i64::from(new))
        };
        let columns = shared(across, window.columns, old.columns);
        let count = (columns.end - columns.start) as usize;
        // Without a shared column, there is nothing to take from any row.
        let rows = shared(down, window.rows, old.rows).filter(|_| count > 0);
        for row in rows {
            let to = (row * i64::from(window.columns) + columns.start) as usize;
            let from = ((row + down) * i64::from(old.columns) + columns.start + across) as usize;
            places[to..to + count].copy_from_slice(&self.field.places[from..from + count]);
        }
        let known = (self.tiles.clone(), self.numbers.clone());
        let mut kept = Kept::fill(self.object, self.grid, window, cells, places, known, Some(old));
        // The copied part is of the map as this one has it.
        kept.cells = self.cells.clone();
        kept.take_over(cells);
        kept
    }

    /// Writes all chunks of a window into its places, but for those that are wholly inside
    /// `done`, whose places are written already.
    fn fill(
        object: u64,
        grid: Grid,
        window: Window,
        cells: &Cells,
        mut places: Vec<u32>,
        (mut tiles, mut numbers): (Vec<u32>, BTreeMap<u32, u32>),
        done: Option<Window>,
    ) -> Kept {
        let [low, high] = window.corners();
        let [least, most] = grid.around(low, high);
        let mut writer = Writer::new(grid, window, &mut places, &mut tiles, &mut numbers);
        for (first, chunk) in cells.chunks_within(least, most) {
            if done.is_none_or(|done| writer.part(done, first) != Part::All) {
                writer.write(first, Some(chunk));
            }
        }
        let field = Arc::new(Field::new(window.columns, places));
        let cells = cells.clone();
        Kept { object, grid, window, cells, field, tiles, numbers, used: 0 }
    }

    /// Writes what changed in the map since the last time.
    fn take_over(&mut self, cells: &Cells) {
        let (changed, gone) = cells.changed_since(&self.cells);
        // Also without a change: an equal map that is held apart is compared cell by cell.
        self.cells = cells.clone();
        if changed.count_chunks() == 0 && gone.is_empty() {
            return;
        }
        let places = Arc::make_mut(&mut self.field).change();
        let (tiles, numbers) = (&mut self.tiles, &mut self.numbers);
        let mut writer = Writer::new(self.grid, self.window, places, tiles, numbers);
        for first in gone {
            writer.write(first, None);
        }
        if let Some([least, most]) = changed.room() {
            for (first, chunk) in changed.chunks_within(least, most) {
                writer.write(first, Some(chunk));
            }
        }
    }
}

/// How many of the cells of a chunk are in a window.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Nothing,
    Some,
    All,
}

const SIDE: i32 = Cells::CHUNK_SIDE;
const IN_CHUNK: usize = (SIDE * SIDE) as usize;

/// Writes chunks of a map into a field.
struct Writer<'a> {
    grid: Grid,
    window: Window,
    places: &'a mut [u32],
    tiles: &'a mut Vec<u32>,
    numbers: &'a mut BTreeMap<u32, u32>,
    /// The numbers of the tiles that were just looked up, which spares most searches.
    last: [(u32, u32); 64],
    /// How many places each cell of a chunk is from its first one, if that is in a row with an
    /// even or an odd number. It is the same for all chunks, which start at even rows and
    /// columns.
    steps: [[isize; IN_CHUNK]; 2],
    /// The lowest and the highest of the middles of a chunk, seen from that of its first cell.
    reach: [Quarters; 2],
}

impl<'a> Writer<'a> {
    fn new(
        grid: Grid,
        window: Window,
        places: &'a mut [u32],
        tiles: &'a mut Vec<u32>,
        numbers: &'a mut BTreeMap<u32, u32>,
    ) -> Writer<'a> {
        let first = grid.middle(Cell::new(0, 0));
        let from_first: [Quarters; IN_CHUNK] = std::array::from_fn(|at| {
            let middle = grid.middle(Cell::new(at as i32 % SIDE, at as i32 / SIDE));
            [middle[0] - first[0], middle[1] - first[1]]
        });
        let reach = [i64::min, i64::max].map(|further| {
            [0, 1].map(|axis| from_first.iter().map(|at| at[axis]).fold(0, further))
        });
        let steps = [0, 1].map(|row: usize| {
            from_first.map(|[right, up]| {
                let down = -up / window.apart;
                let other = (row as i64 + down).rem_euclid(2) as usize;
                let across = (right + window.left[row] - window.left[other]) / window.width;
                (down * i64::from(window.columns) + across) as isize
            })
        });
        let last = [(0, 0); 64];
        Writer { grid, window, places, tiles, numbers, last, steps, reach }
    }

    /// How much of the chunk with `first` as its lower left cell is in a window.
    fn part(&self, window: Window, first: Cell) -> Part {
        let middle = self.grid.middle(first);
        let [low, high] = self.reach.map(|far| [middle[0] + far[0], middle[1] + far[1]]);
        let [[left, bottom], [right, top]] = window.corners();
        if high[0] < left || low[0] > right || high[1] < bottom || low[1] > top {
            return Part::Nothing;
        }
        // Where all of it is inside, each row has room for it, though one kind starts further
        // right than the other.
        let apart = window.left[0].abs_diff(window.left[1]) as i64;
        let [least, most] = [left + apart, right - apart];
        if low[0] >= least && high[0] <= most && low[1] >= bottom && high[1] <= top {
            Part::All
        } else {
            Part::Some
        }
    }

    /// The chunk with `first` as its lower left cell. Nothing if it has no tiles now.
    fn write(&mut self, first: Cell, chunk: Option<&[u32]>) {
        let window = self.window;
        let tile = |at: usize| chunk.map_or(0, |chunk| chunk[at]);
        match self.part(window, first) {
            Part::Nothing => {}
            Part::All => {
                let middle = self.grid.middle(first);
                let row = ((window.top - middle[1]) / window.apart) as usize;
                let column = (middle[0] - window.left[row % 2]) / window.width;
                let start = (row * window.columns as usize) as isize + column as isize;
                for at in 0..IN_CHUNK {
                    let number = self.number(tile(at));
                    self.places[(start + self.steps[row % 2][at]) as usize] = number;
                }
            }
            Part::Some => {
                for at in 0..IN_CHUNK {
                    let cell = first.beside(at as i32 % SIDE, at as i32 / SIDE);
                    let Some(place) = window.place(self.grid.middle(cell)) else { continue };
                    let number = self.number(tile(at));
                    self.places[place] = number;
                }
            }
        }
    }

    /// What a place says for a tile with these bits, which are 0 for no tile.
    #[inline]
    fn number(&mut self, bits: u32) -> u32 {
        if bits == 0 {
            return 0;
        }
        let slot = &mut self.last[(bits % 64) as usize];
        if slot.0 == bits {
            return slot.1;
        }
        let next = self.tiles.len() as u32 + 1;
        let tiles = &mut *self.tiles;
        let number = *self.numbers.entry(bits).or_insert_with(|| {
            tiles.push(bits);
            next
        });
        *slot = (bits, number);
        number
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::Tile;

    use super::*;

    /// Some cells, scattered around the middle of the world, so that they are in several chunks.
    fn scattered(seed: i32) -> Cells {
        let mut cells = Cells::default();
        for number in 0..900_i32 {
            let [x, y] = [number * 37 % 91 - 45, number * 53 % 77 - 38];
            cells.set(Cell::new(x, y), Some(Tile::new((number + seed) % 7)));
        }
        cells
    }

    /// What is in the field at the place of each cell with its middle in the window.
    fn read(grid: Grid, window: Window, field: &Field, tiles: &[u32], cell: Cell) -> Option<u32> {
        let place = window.place(grid.middle(cell))?;
        let number = field.places[place] as usize;
        Some(number.checked_sub(1).map_or(0, |place| tiles[place]))
    }

    fn check(grid: Grid, window: Window, field: &Field, tiles: &[u32], cells: &Cells) {
        let mut seen = 0;
        for (x, y) in (-60..60).flat_map(|y| (-60..60).map(move |x| (x, y))) {
            let cell = Cell::new(x, y);
            if let Some(found) = read(grid, window, field, tiles, cell) {
                let wanted = cells.get(cell).map_or(0, Tile::to_bits);
                assert_eq!(found, wanted, "{grid:?}, {cell:?}");
                seen += 1;
            }
        }
        assert!(seen > 500, "{grid:?}: {seen} cells are in {window:?}");
    }

    /// Chunks that are all inside of the window are written by another way than those at its
    /// sides.
    #[test]
    fn chunks_inside_and_at_the_sides_are_written_right() {
        let mut cells = Cells::default();
        for number in 0..40_000_i32 {
            let [x, y] = [number % 200 - 100, number / 200 - 100];
            if number % 7 != 0 {
                cells.set(Cell::new(x, y), Some(Tile::new(number % 11)));
            }
        }
        for grid in Grid::ALL {
            for [low, high] in [[[-300, -200], [260, 190]], [[5, -90], [600, 500]]] {
                let window = Window::around(grid, low, high).unwrap();
                let kept = Kept::new(1, grid, window, &cells);
                let mut seen = 0;
                for (x, y) in (-400..400).flat_map(|y| (-400..400).map(move |x| (x, y))) {
                    let cell = Cell::new(x, y);
                    if let Some(found) = read(grid, window, &kept.field, &kept.tiles, cell) {
                        let wanted = cells.get(cell).map_or(0, Tile::to_bits);
                        assert_eq!(found, wanted, "{grid:?}, {cell:?}");
                        seen += 1;
                    }
                }
                assert_eq!(seen, window.columns * window.rows, "{grid:?}: every place");
            }
        }
    }

    /// A window that takes over from the one before has the same in its places as one that is
    /// made from nothing, also where the map changed meanwhile.
    #[test]
    fn a_moved_window_is_written_like_a_new_one() {
        let mut cells = Cells::default();
        for number in 0..40_000_i32 {
            let [x, y] = [number % 200 - 100, number / 200 - 100];
            if number % 5 != 0 {
                cells.set(Cell::new(x, y), Some(Tile::new(number % 11)));
            }
        }
        let shows = |grid, window: Window, kept: &Kept, cells: &Cells| {
            let mut seen = 0;
            for (x, y) in (-300..300).flat_map(|y| (-300..300).map(move |x| (x, y))) {
                let cell = Cell::new(x, y);
                if let Some(found) = read(grid, window, &kept.field, &kept.tiles, cell) {
                    let wanted = cells.get(cell).map_or(0, Tile::to_bits);
                    assert_eq!(found, wanted, "{grid:?}, {cell:?} in {window:?}");
                    seen += 1;
                }
            }
            assert_eq!(seen, window.columns * window.rows, "{grid:?}: every place");
        };
        for grid in Grid::ALL {
            let around = |[x, y]: [i64; 2]| {
                Window::around(grid, [x - 200, y - 130], [x + 190, y + 140]).unwrap()
            };
            let mut cells = cells.clone();
            let mut kept = Kept::new(1, grid, around([0, 0]), &cells);
            let ways = [[140, 0], [0, 150], [-290, -20], [-260, -270], [900, 0], [2, 1]];
            let mut at = [0, 0];
            for (round, way) in (0..).zip(ways) {
                at = [at[0] + way[0], at[1] + way[1]];
                cells.set(Cell::new(round, round), Some(Tile::new(12)));
                cells.set(Cell::new(at[0] as i32 / 4, at[1] as i32 / 4), None);
                let window = around(at);
                assert!(kept.window.is_like(window), "{grid:?}");
                kept = kept.moved(window, &cells);
                shows(grid, window, &kept, &cells);
            }
        }
    }

    #[test]
    fn every_cell_has_its_own_place_in_every_grid() {
        for grid in Grid::ALL {
            let window = Window::around(grid, [-70, -50], [90, 60]).unwrap();
            let mut taken = std::collections::BTreeSet::new();
            let cells = (-200..200).flat_map(|y| (-200..200).map(move |x| Cell::new(x, y)));
            for cell in cells {
                if let Some(place) = window.place(grid.middle(cell)) {
                    assert!(taken.insert(place), "{grid:?}: two cells at {place}");
                }
            }
            // And every place has a cell.
            assert_eq!(taken.len(), (window.columns * window.rows) as usize, "{grid:?}");
        }
    }

    #[test]
    fn a_changed_map_is_written_like_a_new_one() {
        for grid in Grid::ALL {
            let window = Window::around(grid, [-70, -50], [90, 60]).unwrap();
            let mut fields = Fields::default();
            let mut cells = scattered(0);
            fields.begin();
            let (field, tiles) = fields.field(1, grid, &cells, window);
            check(grid, window, field, tiles, &cells);
            let first = field.version();

            // Nothing changed, so nothing is written.
            fields.begin();
            let (field, _) = fields.field(1, grid, &cells.clone(), window);
            assert_eq!(field.version(), first);

            // A new tile, one less, and a whole chunk gone.
            cells.set(Cell::new(1, 2), Some(Tile::new(50)));
            cells.set(Cell::new(-3, 4), None);
            for (x, y) in (16..32).flat_map(|y| (16..32).map(move |x| (x, y))) {
                cells.set(Cell::new(x, y), None);
            }
            fields.begin();
            let (field, tiles) = fields.field(1, grid, &cells, window);
            assert_ne!(field.version(), first);
            check(grid, window, field, tiles, &cells);
        }
    }

    #[test]
    fn a_camera_that_moves_a_little_keeps_its_field() {
        let one = Window::around(Grid::Isometric, [-100, -60], [100, 60]).unwrap();
        let other = Window::around(Grid::Isometric, [-97, -62], [103, 58]).unwrap();
        assert_eq!(one, other);
        let far = Window::around(Grid::Isometric, [200, -60], [400, 60]).unwrap();
        assert_ne!(one, far);
    }

    #[test]
    fn what_the_last_picture_did_not_show_is_let_go() {
        let window = Window::around(Grid::Square, [-20, -20], [20, 20]).unwrap();
        let mut fields = Fields::default();
        let cells = scattered(1);
        fields.begin();
        fields.field(1, Grid::Square, &cells, window);
        fields.field(2, Grid::Square, &cells, window);
        fields.begin();
        fields.field(1, Grid::Square, &cells, window);
        fields.begin();
        assert_eq!(fields.kept.len(), 1);
    }
}
