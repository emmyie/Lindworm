//! Charts: small pictures of parts of maps, which are drawn instead of their tiles once a cell is
//! only a few pixels on the screen. One pixel of a chart is the mean of the tiles of one cell, or
//! of a square of cells further out. Only what changed is made again.

use std::collections::BTreeMap;
use std::sync::Arc;

use lindworm_draw::{Atlas, Canvas, Color, Shape, Spot};
use lindworm_link::{Drawn, MapInfo};
use lindworm_world::{Cell, Cells, Grid, Quarters, Tile};

/// Cells at most this many pixels wide or high are shown by charts only, and from twice as many
/// by tiles only. In between, the one fades into the other.
const FAR: f32 = 2.0;
/// The width and height of one chart, in pixels.
const SIDE: u32 = 16;
/// The width and height of the atlas of all charts, in charts. A screen has room for fewer.
const ACROSS: u32 = 128;
/// The levels of charts. In one of level 0, a pixel is a cell. In each level after that, it is a
/// square of four times as many cells to each side.
const LEVELS: u32 = 3;
/// About how many chunks of maps are looked at for one picture, so that no frame takes long. The
/// rest follows in the next ones.
const MOST_CHUNKS: u32 = 8192;

/// How strongly the charts and the tiles of a map are drawn, from 0 to 1. Nothing is drawn with 0.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Detail {
    pub charts: f32,
    pub tiles: f32,
}

/// The level in which a pixel of a chart is at least one of the screen.
fn level_for(cell: f32) -> u32 {
    let coarser = [1.0, 0.25].into_iter().take_while(|limit| cell < *limit);
    coarser.count() as u32
}

/// How the tiles of a map look: their picture and its frames, and what it says about them.
#[derive(PartialEq)]
struct Look {
    picture: Arc<str>,
    frames: [i32; 2],
    important: Vec<i32>,
    map_colors: Vec<(i32, [u8; 4])>,
}

/// How a tile is shown in a chart.
#[derive(Clone, Copy)]
pub(crate) struct Shade {
    /// Multiplied with its opacity.
    pub color: [u8; 4],
    /// Whether it stays visible where a pixel stands for many cells.
    pub is_important: bool,
}

/// Which chart: that of an object, of a level, and of a block, counted in blocks up and to the
/// right.
type Place = (u64, u32, [i32; 2]);

struct Chart {
    spot: Spot,
    /// The chunks of the block that have to be looked at again, row by row from the bottom.
    stale: Vec<bool>,
    pixels: Vec<u8>,
    /// Whether any of the pixels shows something.
    shows: bool,
    /// The last picture that showed it.
    seen: u64,
}

#[derive(Default)]
pub(crate) struct Charts {
    atlas: Option<Atlas>,
    charts: BTreeMap<Place, Chart>,
    /// All that was seen of each map. It shares its chunks with the map, so it costs little.
    known: BTreeMap<u64, Cells>,
    /// The maps and views that have nothing to add to what is known since it last changed. A
    /// split screen or a small map in a corner shows a map more than once, each view with its
    /// own part of it.
    taken: BTreeMap<u64, Vec<(Cells, [Quarters; 2])>>,
    /// What the tiles of each map looked like. With another look, all of it is made again.
    looks: BTreeMap<u64, Look>,
    /// Spots of charts that are gone.
    free: Vec<Spot>,
    /// How many spots were ever used.
    used: u32,
    /// How many pixels of the screen one unit of the area that is drawn into has, or 0 for 1.
    scale: f32,
    /// Counts the pictures.
    picture: u64,
    /// How many chunks were looked at for this picture.
    looked: u32,
    /// How often a map was compared with what is known of it.
    #[cfg(test)]
    compared: u32,
}

/// So many views of a map are remembered.
const VIEWS_KEPT: usize = 8;

impl Charts {
    /// Begins another picture, into an area that has this many pixels of the screen per unit.
    /// How wide a pixel of the screen is in the world, or 0 if nobody knows.
    pub fn pixel(&self, canvas: &Canvas) -> f32 {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        canvas.pixel / scale
    }

    pub fn begin(&mut self, scale: f32) {
        self.scale = scale;
        self.picture += 1;
        self.looked = 0;
    }

    /// Forgets all charts, such as after a picture of tiles changed.
    pub fn clear(&mut self) {
        let (atlas, scale, picture) = (self.atlas.take(), self.scale, self.picture);
        *self = Charts { atlas, scale, picture, ..Charts::default() };
    }

    /// How many pixels of the screen a cell of a map has to each side.
    fn pixels_of_a_cell(&self, canvas: &Canvas, item: &Drawn) -> f32 {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        2.0 * item.half[0].min(item.half[1]) / canvas.pixel * scale
    }

    /// How strongly the charts and the tiles of a map are drawn. Charts fade in behind the tiles
    /// first, so that only the holes of tiles change, and then the tiles fade out in front of
    /// them.
    pub fn detail(&self, canvas: &Canvas, item: &Drawn) -> Detail {
        let cell = self.pixels_of_a_cell(canvas, item);
        // Without a size of a pixel, nobody knows how large a cell is on the screen.
        let gone = if canvas.pixel > 0.0 { (2.0 - cell / FAR).clamp(0.0, 1.0) } else { 0.0 };
        Detail { charts: (gone * 2.0).min(1.0), tiles: (2.0 - gone * 2.0).min(1.0) }
    }

    /// Where the charts are, if there are any.
    pub fn atlas(&mut self) -> Option<&mut Atlas> {
        self.atlas.as_mut()
    }

    /// Draws the charts of the part of a map that is in `seen`, which is counted from the place of
    /// the map. `color` gives the mean color of a tile.
    pub fn paint(
        &mut self,
        canvas: &mut Canvas,
        item: &Drawn,
        map: &MapInfo,
        seen: [Quarters; 2],
        strength: f32,
        shade: &mut dyn FnMut(Tile) -> Shade,
    ) {
        self.follow_look(item.object, map);
        self.take_over(item.object, map, seen);
        let level = level_for(self.pixels_of_a_cell(canvas, item));
        let across = Cells::CHUNK_SIDE << (2 * level);
        let [least, most] = map.grid.around(seen[0], seen[1]);
        let Some([low, high]) = self.known.get(&item.object).and_then(Cells::room) else { return };
        let [left, bottom] = [least.x.max(low.x), least.y.max(low.y)];
        let [right, top] = [most.x.min(high.x), most.y.min(high.y)];
        if left > right || bottom > top {
            return;
        }
        let tint = Color(item.color).opacity(strength);
        // The box around the cells of a block is the same seen from its first cell for all of
        // them, as they start at even rows and columns.
        let origin = map.grid.middle(Cell::new(0, 0));
        let room = map.grid.room([Cell::new(0, 0), Cell::new(across - 1, across - 1)]);
        let shape = shapes(item, map, across, tint);
        for row in bottom.div_euclid(across)..=top.div_euclid(across) {
            for column in left.div_euclid(across)..=right.div_euclid(across) {
                let first = Cell::new(column * across, row * across);
                // The cells of a box around a view that is slanted to them can be far from it.
                let middle = map.grid.middle(first);
                let [start, end] =
                    room.map(|far| [0, 1].map(|axis| far[axis] - origin[axis] + middle[axis]));
                if (0..2).any(|axis| start[axis] > seen[1][axis] || end[axis] < seen[0][axis]) {
                    continue;
                }
                let place = (item.object, level, [row, column]);
                if let Some(spot) = self.chart(place, shade) {
                    canvas.shapes.push(shape(first, spot));
                }
            }
        }
    }

    /// Forgets the charts of a map whose tiles look different now.
    fn follow_look(&mut self, object: u64, map: &MapInfo) {
        let frames = [map.frame.columns, map.frame.rows];
        let old = self.looks.get(&object);
        let is_same = old.is_some_and(|old| {
            old.picture == map.frame.picture
                && old.frames == frames
                && old.important == map.important
                && old.map_colors == map.map_colors
        });
        if is_same {
            return;
        }
        if old.is_some() {
            self.forget(object);
        }
        let look = Look {
            picture: map.frame.picture.clone(),
            frames,
            important: map.important.clone(),
            map_colors: map.map_colors.clone(),
        };
        self.looks.insert(object, look);
    }

    /// Makes room for the charts of a map, which all have to be made again.
    fn forget(&mut self, object: u64) {
        let free = &mut self.free;
        self.charts.retain(|place, chart| {
            if place.0 == object {
                free.push(chart.spot);
            }
            place.0 != object
        });
        self.known.remove(&object);
        self.taken.remove(&object);
    }

    /// Takes over what changed in a map since it was seen the last time.
    fn take_over(&mut self, object: u64, map: &MapInfo, seen: [Quarters; 2]) {
        // Between two ticks, most frames have the same maps and views.
        let taken = self.taken.entry(object).or_default();
        let is_taken = |(cells, view): &&mut (Cells, _)| *view == seen && *cells == map.cells;
        if let Some((cells, _)) = taken.iter_mut().find(is_taken) {
            // The newest copy: comparing with what is shared takes no time.
            cells.clone_from(&map.cells);
            return;
        }
        #[cfg(test)]
        {
            self.compared += 1;
        }
        let known = self.known.entry(object).or_default();
        let around = map.grid.around(seen[0], seen[1]);
        // Only chunks of the picture or in view can be new or gone, so only that part of all that
        // was seen is compared.
        let [low, high] = map.cells.room().map_or(around, |[low, high]| {
            let lower = Cell::new(low.x.min(around[0].x), low.y.min(around[0].y));
            [lower, Cell::new(high.x.max(around[1].x), high.y.max(around[1].y))]
        });
        // A map that was loaded again is equal but held apart, and would be compared cell by
        // cell from then on.
        known.share_with(&map.cells);
        let (changed, mut gone) = map.cells.changed_since(&known.only(low, high));
        // Those that are not in view were left out of the picture, and are still there.
        gone.retain(|first| is_in_view(map.grid, *first, seen, around));
        let is_same = changed.is_empty() && gone.is_empty();
        let taken = self.taken.entry(object).or_default();
        if !is_same {
            taken.clear();
        } else if taken.len() == VIEWS_KEPT {
            taken.remove(0);
        }
        taken.push((map.cells.clone(), seen));
        if is_same {
            return;
        }
        known.apply(&changed, &gone);
        for first in changed.chunks().map(|(first, _)| first).chain(gone) {
            let [row, column] = [first.y, first.x].map(|at| at.div_euclid(Cells::CHUNK_SIDE));
            for level in 0..LEVELS {
                let chunks = 1 << (2 * level);
                let block = [row, column].map(|at| at.div_euclid(chunks));
                if let Some(chart) = self.charts.get_mut(&(object, level, block)) {
                    let [up, right] = [row, column].map(|at| at.rem_euclid(chunks));
                    chart.stale[(up * chunks + right) as usize] = true;
                }
            }
        }
    }

    /// Where the chart of a block is, with all that changed in it taken over as far as there is
    /// time for it. Nothing if there is nothing to see.
    fn chart(&mut self, place: Place, shade: &mut dyn FnMut(Tile) -> Shade) -> Option<Spot> {
        let (object, level, [row, column]) = place;
        let chunks = 1i32 << (2 * level);
        let across = Cells::CHUNK_SIDE * chunks;
        let first = Cell::new(column * across, row * across);
        let known = self.known.get(&object)?;
        if !self.charts.contains_key(&place) {
            known.chunks_within(first, first.beside(across - 1, across - 1)).next()?;
            let chart = Chart {
                spot: self.spot()?,
                stale: vec![true; (chunks * chunks) as usize],
                pixels: vec![0; (SIDE * SIDE * 4) as usize],
                shows: false,
                seen: self.picture,
            };
            self.charts.insert(place, chart);
        }
        let known = self.known.get(&object)?;
        let chart = self.charts.get_mut(&place)?;
        chart.seen = self.picture;
        let mut is_new = false;
        for (index, is_stale) in (0..).zip(&mut chart.stale) {
            if !*is_stale || self.looked >= MOST_CHUNKS {
                continue;
            }
            let part = [index % chunks, index / chunks];
            let at = first.beside(part[0] * Cells::CHUNK_SIDE, part[1] * Cells::CHUNK_SIDE);
            let chunk = known.chunks_within(at, at).next().map(|(_, tiles)| tiles);
            chart_chunk(&mut chart.pixels, chunks as u32, part.map(|at| at as u32), chunk, shade);
            (*is_stale, is_new) = (false, true);
            self.looked += 1;
        }
        if is_new {
            self.atlas.as_mut()?.write(chart.spot, &chart.pixels);
            chart.shows = chart.pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
        }
        chart.shows.then_some(chart.spot)
    }

    /// A spot for another chart. If all are taken, those that the last picture did not show make
    /// room.
    fn spot(&mut self) -> Option<Spot> {
        self.atlas.get_or_insert_with(|| Atlas::new(ACROSS * SIDE, 4));
        if let Some(spot) = self.free.pop() {
            return Some(spot);
        }
        if self.used < ACROSS * ACROSS {
            let [column, row] = [self.used % ACROSS, self.used / ACROSS];
            self.used += 1;
            let (left, top) = (column * SIDE, row * SIDE);
            return Some(Spot { left, top, width: SIDE, height: SIDE, page: 0 });
        }
        let (old, free) = (self.picture.saturating_sub(1), &mut self.free);
        self.charts.retain(|_, chart| {
            let is_kept = chart.seen >= old;
            if !is_kept {
                free.push(chart.spot);
            }
            is_kept
        });
        self.free.pop()
    }
}

/// Whether a part of the chunk from the cell `first` on is in `seen`. `around` is what
/// [`Grid::around`] says of `seen`. It rules out most chunks of a large map at once.
fn is_in_view(grid: Grid, first: Cell, seen: [Quarters; 2], around: [Cell; 2]) -> bool {
    let last = first.beside(Cells::CHUNK_SIDE - 1, Cells::CHUNK_SIDE - 1);
    let [least, most] = around;
    if last.x < least.x || first.x > most.x || last.y < least.y || first.y > most.y {
        return false;
    }
    let [start, end] = grid.room([first, last]);
    (0..2).all(|axis| start[axis] <= seen[1][axis] && end[axis] >= seen[0][axis])
}

/// Writes the pixels of one chunk into those of a chart of `chunks` chunks to each side. The chunk
/// is the one `part` to the right and up. Without tiles, it is empty.
fn chart_chunk(
    pixels: &mut [u8],
    chunks: u32,
    [right, up]: [u32; 2],
    tiles: Option<&[u32]>,
    shade: &mut dyn FnMut(Tile) -> Shade,
) {
    // How many pixels of the chart the chunk has to each side, and how many cells each stands for.
    let (own, cells) = (SIDE / chunks, chunks);
    for y in 0..own {
        for x in 0..own {
            let (mut sum, mut marked, mut count) = ([0u32; 4], [0u32; 4], 0);
            let square = (y * cells..(y + 1) * cells)
                .flat_map(|row| (x * cells..(x + 1) * cells).map(move |column| (row, column)));
            let found = square.filter_map(|(row, column)| {
                Tile::from_bits(tiles?[(row * SIDE + column) as usize])
            });
            for tile in found {
                let Shade { color, is_important } = shade(tile);
                sum = std::array::from_fn(|part| sum[part] + u32::from(color[part]));
                if is_important {
                    marked = std::array::from_fn(|part| marked[part] + u32::from(color[part]));
                    count += 1;
                }
            }
            let mut mean = sum.map(|part| ((part + cells * cells / 2) / (cells * cells)) as u8);
            if cells > 1 && count > 0 {
                mean = kept(mean, marked.map(|part| part / count), count, cells * cells);
            }
            // The first row of pixels is the top one.
            let at = ((SIDE - 1 - up * own - y) * SIDE + right * own + x) as usize * 4;
            pixels[at..at + 4].copy_from_slice(&mean);
        }
    }
}

/// What stays visible of important tiles, `count` of `all` in a pixel of a chart, whose mean
/// color is `marked`: they are laid over the `mean` of all, at least half as strong as they are.
/// All colors are multiplied with their opacity.
fn kept(mean: [u8; 4], marked: [u32; 4], count: u32, all: u32) -> [u8; 4] {
    let share = (count as f32 / all as f32).max(0.5);
    let covered = share * marked[3] as f32 / 255.0;
    std::array::from_fn(|part| {
        let over = marked[part] as f32 * share + f32::from(mean[part]) * (1.0 - covered);
        over.round().min(255.0) as u8
    })
}

/// Makes the shapes of the charts of squares of `across` cells, from the lower left cell of each.
/// They are all turned and sized alike, which is worked out once.
fn shapes<'a>(
    item: &'a Drawn,
    map: &'a MapInfo,
    across: i32,
    color: Color,
) -> impl Fn(Cell, Spot) -> Shape + 'a {
    let middle = |cell| map.grid.middle(cell);
    let origin = middle(Cell::new(0, 0));
    // How far it is from one cell to the next, to the right and up. Rows or columns that are
    // shifted against each other are shifted back every second time.
    let step = |other: Cell| [0, 1].map(|axis| (middle(other)[axis] - origin[axis]) as f32 / 2.0);
    let (right, up) = (step(Cell::new(2, 0)), step(Cell::new(0, 2)));
    let (sine, cosine) = item.angle.sin_cos();
    let [wide, high] = item.half.map(|half| half / 2.0);
    let world = move |[x, y]: [f32; 2]| {
        let [x, y] = [x * wide, y * high];
        [x * cosine - y * sine, x * sine + y * cosine]
    };
    let half = across as f32 / 2.0;
    // From the middle of the first cell to that of the square.
    let inward = [0, 1].map(|axis| (right[axis] + up[axis]) * (half - 0.5));
    let side = world(right.map(|way| way * half));
    let down = world(up.map(|way| -way * half));
    move |first, spot| {
        let start = map.grid.middle(first);
        let center =
            world([0, 1].map(|axis| (start[axis] - map.start[axis]) as f32 + inward[axis]));
        let center = [item.center[0] + center[0], item.center[1] + center[1]];
        Shape::chart(center, side, down, spot, color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(cells: &Cells, grid: Grid) -> MapInfo {
        MapInfo { cells: cells.clone(), grid, ..MapInfo::default() }
    }

    fn item() -> Drawn {
        Drawn {
            object: 1,
            center: [0.0; 2],
            angle: 0.0,
            half: [0.5; 2],
            color: [255; 4],
            glow: 0.0,
            look: lindworm_link::DrawnLook::TileRow(0),
            area: None,
            repeat: [0.0; 2],
            stays: false,
        }
    }

    #[test]
    fn a_map_that_two_views_show_is_compared_once() {
        let mut cells = Cells::default();
        cells.set(Cell::new(3, 3), Some(Tile::new(1)));
        cells.set(Cell::new(60, 3), Some(Tile::new(1)));
        let mut charts = Charts::default();
        let frames = |charts: &mut Charts, cells: &Cells| {
            for _ in 0..3 {
                // Each view gets its own part of the map, put together anew in every tick.
                let near = cells.only(Cell::new(0, 0), Cell::new(9, 9));
                charts.take_over(1, &map(&near, Grid::Square), [[-9, -9], [9, 9]]);
                charts.take_over(1, &map(cells, Grid::Square), [[-900, -900], [900, 900]]);
            }
            charts.compared
        };
        let settled = frames(&mut charts, &cells);
        assert!(settled <= 3, "{settled}");
        assert_eq!(frames(&mut charts, &cells), settled);
        cells.set(Cell::new(4, 3), Some(Tile::new(2)));
        assert!(frames(&mut charts, &cells) > settled);
        // A change that is taken back is not mistaken for what was seen before it.
        cells.set(Cell::new(4, 3), None);
        frames(&mut charts, &cells);
        assert_eq!(charts.known[&1].get(Cell::new(4, 3)), None);
    }

    /// So that the box of one block can be moved to where another one is.
    #[test]
    fn all_blocks_of_a_size_have_their_cells_alike() {
        for grid in Grid::ALL {
            for across in [16, 64, 256] {
                let alike = |column: i32, row: i32| {
                    let first = Cell::new(column * across, row * across);
                    let middle = grid.middle(first);
                    let room = grid.room([first, first.beside(across - 1, across - 1)]);
                    room.map(|far| [far[0] - middle[0], far[1] - middle[1]])
                };
                for [column, row] in [[1, 0], [0, 1], [-3, -5], [7, -2]] {
                    assert_eq!(alike(column, row), alike(0, 0), "{grid:?} {across}");
                }
            }
        }
    }

    #[test]
    fn the_quick_look_leaves_out_no_chunk_that_is_in_view() {
        let grids = [
            Grid::Square,
            Grid::HexagonRows,
            Grid::HexagonColumns,
            Grid::IsometricRows,
            Grid::Isometric,
        ];
        let chunks = |from: i32, to: i32| (from..=to).map(|at| at * Cells::CHUNK_SIDE);
        for grid in grids {
            for seen in [[[-9, -9], [9, 9]], [[37, -250], [251, -70]], [[-300, 80], [-299, 81]]] {
                let around = grid.around(seen[0], seen[1]);
                let mut found = 0;
                for y in chunks(-12, 12) {
                    for x in chunks(-12, 12) {
                        let first = Cell::new(x, y);
                        let last = first.beside(Cells::CHUNK_SIDE - 1, Cells::CHUNK_SIDE - 1);
                        let [start, end] = grid.room([first, last]);
                        let is_there = (0..2)
                            .all(|axis| start[axis] <= seen[1][axis] && end[axis] >= seen[0][axis]);
                        // A box around a chunk is larger than the chunk. What it says of a
                        // place without cells near it does not matter.
                        let reaches = (0..Cells::CHUNK_SIDE).any(|up| {
                            (0..Cells::CHUNK_SIDE).any(|right| {
                                let [start, end] = grid.room([first.beside(right, up); 2]);
                                (0..2).all(|axis| {
                                    start[axis] <= seen[1][axis] && end[axis] >= seen[0][axis]
                                })
                            })
                        });
                        let is_found = is_in_view(grid, first, seen, around);
                        assert!(is_found || !reaches, "{grid:?} {seen:?} {first:?}");
                        assert!(!is_found || is_there, "{grid:?} {seen:?} {first:?}");
                        found += u32::from(is_found);
                    }
                }
                assert!(found > 0, "{grid:?} {seen:?}");
            }
        }
    }

    /// Red for tile 1, and green for tile 2. Tile 3 is blue and important.
    fn shade(tile: Tile) -> Shade {
        let color = match tile.number {
            1 => [200, 0, 0, 255],
            2 => [0, 200, 0, 255],
            _ => [0, 0, 200, 255],
        };
        Shade { color, is_important: tile.number == 3 }
    }

    fn painted(charts: &mut Charts, cells: &Cells, pixel: f32) -> (Canvas, Vec<[u8; 4]>) {
        let mut canvas = Canvas::new([1000.0; 2]);
        canvas.pixel = pixel;
        charts.begin(1.0);
        let seen = [[-100_000; 2], [100_000; 2]];
        let map = map(cells, Grid::Square);
        charts.paint(&mut canvas, &item(), &map, seen, 1.0, &mut shade);
        // The pixel of the first chart that shows the first cell, at its lower left.
        let pixels = canvas.shapes.iter().map(|shape| {
            let spot = shape.spot.map(|at| at as u32);
            let chart = charts
                .charts
                .values()
                .find(|chart| [chart.spot.left, chart.spot.top] == [spot[0], spot[1]]);
            let at = (15 * 16) * 4;
            let pixels = &chart.unwrap().pixels[at..at + 4];
            [pixels[0], pixels[1], pixels[2], pixels[3]]
        });
        let pixels = pixels.collect();
        (canvas, pixels)
    }

    #[test]
    fn a_chart_covers_its_cells_and_changes_with_them() {
        let mut cells = Cells::default();
        cells.set(Cell::new(0, 0), Some(Tile::new(1)));
        cells.set(Cell::new(16, 0), Some(Tile::new(2)));
        let mut charts = Charts::default();
        let (canvas, pixels) = painted(&mut charts, &cells, 1.0);
        let centers: Vec<_> = canvas.shapes.iter().map(|shape| shape.center).collect();
        assert_eq!(centers, [[8.0, 8.0], [24.0, 8.0]], "two chunks of 16 cells of 1 unit");
        assert_eq!(pixels, [[200, 0, 0, 255], [0, 200, 0, 255]]);
        cells.set(Cell::new(0, 0), Some(Tile::new(2)));
        assert_eq!(painted(&mut charts, &cells, 1.0).1, [[0, 200, 0, 255]; 2]);
        cells.set(Cell::new(16, 0), None);
        assert_eq!(painted(&mut charts, &cells, 1.0).1, [[0, 200, 0, 255]]);
    }

    #[test]
    fn further_out_a_pixel_is_the_mean_of_more_cells() {
        let mut cells = Cells::default();
        for x in 0..4 {
            for y in 0..2 {
                cells.set(Cell::new(x, y), Some(Tile::new(1)));
            }
        }
        let mut charts = Charts::default();
        // A cell is half a pixel: one pixel of a chart is 4 x 4 cells, half of which are red.
        let (canvas, pixels) = painted(&mut charts, &cells, 2.0);
        assert_eq!(pixels, [[100, 0, 0, 128]]);
        assert_eq!(canvas.shapes[0].center, [32.0, 32.0], "64 cells to each side");
    }

    #[test]
    fn an_important_tile_is_not_lost_in_a_pixel_of_many() {
        let mut cells = Cells::default();
        cells.set(Cell::new(0, 0), Some(Tile::new(3)));
        for x in 1..4 {
            cells.set(Cell::new(x, 0), Some(Tile::new(1)));
        }
        // One pixel is 4 x 4 cells, of which one is important and three are not.
        let pixels = painted(&mut Charts::default(), &cells, 2.0).1;
        // The mean is faint, and the important one covers half of it.
        assert_eq!(pixels, [[19, 0, 107, 160]]);
    }

    #[test]
    fn tiles_and_charts_fade_into_each_other_without_a_jump() {
        let mut canvas = Canvas::new([1.0; 2]);
        let detail_at = |canvas: &mut Canvas, cell: f32| {
            canvas.pixel = 1.0 / cell;
            Charts::default().detail(canvas, &item())
        };
        assert_eq!(detail_at(&mut canvas, 4.0), Detail { charts: 0.0, tiles: 1.0 });
        assert_eq!(detail_at(&mut canvas, 3.0), Detail { charts: 1.0, tiles: 1.0 });
        assert_eq!(detail_at(&mut canvas, 2.5), Detail { charts: 1.0, tiles: 0.5 });
        assert_eq!(detail_at(&mut canvas, 2.0), Detail { charts: 1.0, tiles: 0.0 });
        canvas.pixel = 0.0;
        let far = Detail { charts: 0.0, tiles: 1.0 };
        assert_eq!(Charts::default().detail(&canvas, &item()), far);
    }
}
