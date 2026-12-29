#![expect(clippy::disallowed_types, reason = "turns places in a chunk into usize")]

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

use lindworm_sim::{StateHash, StateHasher, hash_fields};

use super::chunks::{Chunk, Chunks, Key, SIDE};
use crate::{FieldValue, Kind, Objects, Sheet};

/// Cells further away than this do not exist. Four times as much still fits into the numbers of
/// the physics, which count hexagons and diamonds in quarters.
pub(crate) const FURTHEST: i32 = 500_000_000;
/// A map holds at most this many chunks, which is what memory it takes: a chunk is
/// 1 KB, and up to 4 KB more for the block and the field around it when no other
/// chunk shares them. 131,072 chunks are therefore at most about 670 MB, however
/// sparsely they are filled. A chunk holds 256 cells, so this bounds the cells a
/// map fills at 33,554,432 as well, and with them the work of reading one file.
/// Empty runs only move where the next word starts and take no chunk. A map that
/// is painted or generated rather than parsed is not held to this, but one over
/// it is refused when it is read back.
const MOST_CHUNKS: u32 = 131_072;

/// One square of the grid of a map. `x` goes right and `y` goes up, and the lower
/// left corner of the cell 0, 0 is where the object is. How it is with hexagons and diamonds
/// says [`Grid`](crate::Grid).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Debug)]
pub struct Cell {
    pub x: i32,
    pub y: i32,
}
hash_fields!(Cell { x, y });

impl Cell {
    pub const fn new(x: i32, y: i32) -> Cell {
        Cell { x, y }
    }

    /// The cell that is this many further to the right and further up.
    pub const fn beside(self, right: i32, up: i32) -> Cell {
        Cell { x: self.x.saturating_add(right), y: self.y.saturating_add(up) }
    }
}

/// A tile, the way it was placed: first mirrored, and then turned.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Tile {
    /// Which frame of the picture it is. They are counted from 0, from left to right
    /// and then from top to bottom.
    pub number: i32,
    /// Whether left and right are swapped.
    pub flip: bool,
    /// Quarter turns counterclockwise, from 0 to 3. A hexagon is turned by a sixth each time,
    /// from 0 to 5.
    pub turns: u8,
}

/// How many of the low bits in [`Tile::to_bits`] hold the number, plus 1.
const NUMBER_BITS: u32 = 28;

impl Tile {
    pub const fn new(number: i32) -> Tile {
        Tile { number, flip: false, turns: 0 }
    }

    /// Everything in 32 bits. 0 is for an empty cell: 28 bits for the number from 1,
    /// one for `flip`, and three for `turns`.
    pub const fn to_bits(self) -> u32 {
        let most = Sheet::MOST * Sheet::MOST - 1;
        let number = if self.number < 0 {
            0
        } else if self.number > most {
            most
        } else {
            self.number
        };
        let turns = (self.turns % 6) as u32;
        (number as u32 + 1) | (self.flip as u32) << NUMBER_BITS | turns << (NUMBER_BITS + 1)
    }

    /// The reverse of [`Tile::to_bits`].
    pub const fn from_bits(bits: u32) -> Option<Tile> {
        let number = bits & ((1 << NUMBER_BITS) - 1);
        if number == 0 {
            return None;
        }
        let flip = bits >> NUMBER_BITS & 1 == 1;
        let turns = (bits >> (NUMBER_BITS + 1)) as u8;
        // Bits that no writer makes are refused, so that they cannot sit in a map and come
        // back changed. `to_bits` clamps the number to one below the square of
        // [`Sheet::MOST`] and writes the turns modulo 6; [`Tile::parse`] refuses the number
        // from the square on and the turns from 6 on. The stored word is the number plus
        // one, so its bound is the square itself.
        if number > (Sheet::MOST * Sheet::MOST) as u32 || turns >= 6 {
            return None;
        }
        Some(Tile { number: number as i32 - 1, flip, turns })
    }

    /// Such as `7`, or `7ft2` if it is mirrored and turned twice.
    pub fn write(self) -> String {
        let mut text = String::new();
        self.write_to(&mut text);
        text
    }

    /// [`Tile::write`] at the end of a text, for maps, which would otherwise make one
    /// for every run of tiles.
    fn write_to(self, text: &mut String) {
        let flip = if self.flip { "f" } else { "" };
        // Writing into a text cannot fail.
        let _ = write!(text, "{}{flip}", self.number);
        if self.turns != 0 {
            let _ = write!(text, "t{}", self.turns);
        }
    }

    /// The reverse of [`Tile::write`].
    pub fn parse(text: &str) -> Option<Tile> {
        let (text, turns) = match text.split_once('t') {
            Some((text, turns)) => (text, turns.parse().ok().filter(|turns| *turns < 6)?),
            None => (text, 0),
        };
        let (number, flip) = match text.strip_suffix('f') {
            Some(number) => (number, true),
            None => (text, false),
        };
        let number = number.parse().ok()?;
        (0..Sheet::MOST * Sheet::MOST).contains(&number).then_some(Tile { number, flip, turns })
    }
}

/// A chunk with its row and column.
type Keyed<'a> = (Key, &'a Chunk);

/// Writes the line of one row of cells, which goes through all chunks of one row of
/// chunks, from left to right. Nothing is written if the row has no tiles.
fn write_row(text: &mut String, band: &[Keyed], line: i32) {
    let Some(([row, _], _)) = band.first() else { return };
    let y = row * SIDE + line;
    // The cell after the last tile, and the run of equal tiles that ends there.
    let mut next = None;
    let mut run = (0_u32, 0_i32);
    for ([_, column], chunk) in band {
        let cells = &chunk[(line * SIDE) as usize..((line + 1) * SIDE) as usize];
        for (x, &bits) in (column * SIDE..).zip(cells) {
            if bits == 0 {
                continue;
            }
            match next {
                None => {
                    let _ = write!(text, "\n{x} {y}");
                }
                Some(next) if x > next => {
                    write_run(text, run);
                    write_run(text, (0, x - next));
                    run = (0, 0);
                }
                Some(_) => {}
            }
            if run.0 == bits {
                run.1 += 1;
            } else {
                write_run(text, run);
                run = (bits, 1);
            }
            next = Some(x + 1);
        }
    }
    write_run(text, run);
}

/// Writes `count` times the same tile, or that many empty cells for `bits` of 0.
fn write_run(text: &mut String, (bits, count): (u32, i32)) {
    if count == 0 {
        return;
    }
    text.push(' ');
    match Tile::from_bits(bits) {
        Some(tile) => tile.write_to(text),
        None => text.push('.'),
    }
    if count != 1 {
        let _ = write!(text, "*{count}");
    }
}

/// Which tile is in which cell.
///
/// They are kept in chunks of 16 x 16 cells. Copies share all chunks until one of
/// them changes, so that a snapshot of a large map costs almost nothing.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Cells {
    /// None of them is empty, so that equal maps are always stored in the same way.
    chunks: Chunks,
}

/// The chunk of a cell, and its place there.
fn locate(cell: Cell) -> (Key, usize) {
    let place = cell.y.rem_euclid(SIDE) * SIDE + cell.x.rem_euclid(SIDE);
    ([cell.y.div_euclid(SIDE), cell.x.div_euclid(SIDE)], place as usize)
}

/// All cells of a chunk, in the order in which they are stored.
fn cells_of([row, column]: Key) -> impl Iterator<Item = Cell> {
    (0..SIDE * SIDE)
        .map(move |place| Cell::new(column * SIDE + place % SIDE, row * SIDE + place / SIDE))
}

/// Puts the tiles of one line into the chunks. The same as [`Cells::set`] for one cell
/// after the other, but a chunk is looked up only once while the line goes through it,
/// because a map is parsed again at every restart.
fn parse_row(chunks: &mut Chunks, line: &str, most: u32) -> Option<()> {
    let mut words = line.split_whitespace();
    let mut cell = Cell::new(words.next()?.parse().ok()?, words.next()?.parse().ok()?);
    // The chunk that was written last, and where it is.
    let mut last: Option<(Key, &mut Chunk)> = None;
    for word in words {
        let (name, count) = match word.split_once('*') {
            Some((name, count)) => (name, count.parse().ok().filter(|count| *count >= 0)?),
            None => (word, 1),
        };
        let tile = if name == "." { None } else { Some(Tile::parse(name)?) };
        let end = cell.beside(count, 0);
        if let Some(tile) = tile
            && count > 0
        {
            // Both ends are enough, because all cells between them are then too.
            if !Cells::is_possible(cell) || !Cells::is_possible(cell.beside(count - 1, 0)) {
                return None;
            }
            while cell.x < end.x {
                let (key, place) = locate(cell);
                let chunk = match last.take() {
                    Some((at, chunk)) if at == key => chunk,
                    _ => {
                        // A new chunk takes memory even for one filled cell, so their
                        // number is bounded too, and not only the number of cells.
                        if chunks.get(key).is_none() && chunks.len() >= most {
                            return None;
                        }
                        chunks.edit(key)
                    }
                };
                let here = (end.x - cell.x).min(SIDE - cell.x.rem_euclid(SIDE));
                chunk[place..place + here as usize].fill(tile.to_bits());
                last = Some((key, chunk));
                cell = cell.beside(here, 0);
            }
        }
        cell = end;
    }
    Some(())
}

impl Cells {
    /// Whether a map can have a tile there.
    pub fn is_possible(cell: Cell) -> bool {
        let is_near = |value: i32| (-FURTHEST..FURTHEST).contains(&value);
        is_near(cell.x) && is_near(cell.y)
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// How many cells have a tile.
    pub fn len(&self) -> usize {
        self.chunks.iter().map(tiles_in).sum()
    }

    pub fn get(&self, cell: Cell) -> Option<Tile> {
        Tile::from_bits(self.bits(cell))
    }

    /// The [`Tile::to_bits`] in a cell, or 0.
    pub(crate) fn bits(&self, cell: Cell) -> u32 {
        let (chunk, place) = locate(cell);
        self.chunks.get(chunk).map_or(0, |chunk| chunk[place])
    }

    /// Places a tile, or takes it away. Nothing happens in cells that are too far
    /// away.
    pub fn set(&mut self, cell: Cell, tile: Option<Tile>) {
        let bits = tile.map_or(0, Tile::to_bits);
        // Looking first keeps the chunks shared if nothing changes.
        if self.get(cell).map_or(0, Tile::to_bits) == bits || !Cells::is_possible(cell) {
            return;
        }
        let (key, place) = locate(cell);
        let chunk = self.chunks.edit(key);
        chunk[place] = bits;
        if bits == 0 && chunk.iter().all(|bits| *bits == 0) {
            self.chunks.remove(key);
        }
    }

    /// Every cell with a tile.
    pub fn iter(&self) -> impl Iterator<Item = (Cell, Tile)> {
        self.chunks.iter().flat_map(|(key, chunk)| filled(key, chunk))
    }

    /// Every cell with a tile from the lower left cell `low` to the upper right cell
    /// `high`, both included.
    pub fn within(&self, low: Cell, high: Cell) -> impl Iterator<Item = (Cell, Tile)> {
        let chunks = self.chunks.within(locate(low).0, locate(high).0);
        chunks.flat_map(move |(key, chunk)| filled_within(key, chunk, low, high))
    }

    /// The lower left and the upper right cell of a box around all tiles.
    pub fn bounds(&self) -> Option<[Cell; 2]> {
        // Every chunk has a tile, so only those at an edge can have the outermost ones.
        // The editor asks several times in a frame, also about large maps.
        let [[bottom, left], [top, right]] = self.chunks.edges()?;
        // How far into the chunks of an edge the first tile is, from the edge inwards.
        // `place` gives the place in a chunk of the cell this far in and this far along.
        let inwards = |[low, high]: [Key; 2], place: fn(i32, i32) -> i32| {
            let mut found = SIDE - 1;
            for (_, chunk) in self.chunks.within(low, high) {
                let has_tile = |far| (0..SIDE).any(|along| chunk[place(far, along) as usize] != 0);
                found = (0..found).find(|far| has_tile(*far)).unwrap_or(found);
                if found == 0 {
                    break;
                }
            }
            found
        };
        let end = SIDE - 1;
        let from_left = inwards([[bottom, left], [top, left]], |far, row| row * SIDE + far);
        let from_right =
            inwards([[bottom, right], [top, right]], |far, row| row * SIDE + (SIDE - 1 - far));
        let from_bottom =
            inwards([[bottom, left], [bottom, right]], |far, column| far * SIDE + column);
        let from_top =
            inwards([[top, left], [top, right]], |far, column| (SIDE - 1 - far) * SIDE + column);
        let low = corner([bottom, left]).beside(from_left, from_bottom);
        let high = corner([top, right]).beside(end - from_right, end - from_top);
        Some([low, high])
    }

    /// Like [`Cells::bounds`], but of whole chunks. It takes no time at all.
    pub fn room(&self) -> Option<[Cell; 2]> {
        let [low, high] = self.chunks.edges()?.map(corner);
        Some([low, high.beside(SIDE - 1, SIDE - 1)])
    }

    /// The tiles of the chunks that have a part from the lower left cell `low` to the upper
    /// right cell `high`, shared with these, so that it costs next to nothing.
    pub fn only(&self, low: Cell, high: Cell) -> Cells {
        Cells { chunks: self.chunks.only(locate(low).0, locate(high).0) }
    }

    /// Every chunk for drawing that has a part from the lower left cell `low` to the upper right
    /// cell `high`: its lower left cell, and [`Tile::to_bits`] for each cell, row by row from the
    /// bottom.
    pub fn chunks_within(&self, low: Cell, high: Cell) -> impl Iterator<Item = (Cell, &[u32])> {
        let chunks = self.chunks.within(locate(low).0, locate(high).0);
        chunks.map(|(key, chunk)| (corner(key), &chunk[..]))
    }

    /// [`Cells::chunks_within`] for all chunks.
    pub fn chunks(&self) -> impl Iterator<Item = (Cell, &[u32])> {
        self.chunks.iter().map(|(key, chunk)| (corner(key), &chunk[..]))
    }

    /// Where these cells are not the same as `old`: the lowest and the highest cell of each
    /// chunk with a difference. What both share takes no time.
    pub(crate) fn differing(&self, old: &Cells) -> impl Iterator<Item = [Cell; 2]> + use<> {
        self.chunks.differing(&old.chunks).into_iter().map(|[row, column]| {
            let low = Cell::new(column * SIDE, row * SIDE);
            [low, Cell::new(low.x + (SIDE - 1), low.y + (SIDE - 1))]
        })
    }

    /// What is different from `old`: the chunks that changed or are new, shared with these, and
    /// the lower left cells of those that are gone. What both share takes no time. With
    /// [`Cells::apply`], `old` can be made into these.
    pub fn changed_since(&self, old: &Cells) -> (Cells, Vec<Cell>) {
        let (mut changed, mut gone) = (Chunks::default(), Vec::new());
        for key in self.chunks.differing(&old.chunks) {
            match self.chunks.shared(key) {
                Some(chunk) => changed.put(key, chunk.clone()),
                None => gone.push(corner(key)),
            }
        }
        (Cells { chunks: changed }, gone)
    }

    /// Shares the chunks of `other` that are equal to its own but held apart, as after a level
    /// was loaded again. Until then, comparing the two looks at every cell of them.
    pub fn share_with(&mut self, other: &Cells) {
        self.chunks.share_with(&other.chunks);
    }

    /// Takes over what [`Cells::changed_since`] found.
    pub fn apply(&mut self, changed: &Cells, gone: &[Cell]) {
        for cell in gone {
            self.chunks.remove(locate(*cell).0);
        }
        for key in changed.chunks.keys() {
            if let Some(chunk) = changed.chunks.shared(key) {
                self.chunks.put(key, chunk.clone());
            }
        }
    }

    /// How many [`Cells::chunks`] there are.
    pub fn count_chunks(&self) -> u32 {
        self.chunks.len()
    }

    /// The reverse of [`Cells::chunks`], or nothing if they make no sense.
    pub fn from_chunks(chunks: impl IntoIterator<Item = (Cell, Vec<u32>)>) -> Option<Cells> {
        Self::from_chunks_within(chunks, MOST_CHUNKS)
    }

    /// The same with the bound given, so that a test reaches it without memory.
    fn from_chunks_within(
        chunks: impl IntoIterator<Item = (Cell, Vec<u32>)>,
        most: u32,
    ) -> Option<Cells> {
        let mut cells = Cells::default();
        for (first, tiles) in chunks {
            let (key, place) = locate(first);
            let tiles: Chunk = tiles.try_into().ok()?;
            let is_empty = tiles.iter().all(|bits| *bits == 0);
            if place != 0 || is_empty || !Cells::is_possible(first) {
                return None;
            }
            // A word that no writer makes is refused with the whole map, so that it cannot
            // sit in a chunk where reading skips it and writing drops it silently.
            if tiles.iter().any(|bits| *bits != 0 && Tile::from_bits(*bits).is_none()) {
                return None;
            }
            // As when parsing, a new chunk counts towards the bound, and not only cells.
            if cells.chunks.get(key).is_none() && cells.chunks.len() >= most {
                return None;
            }
            *cells.chunks.edit(key) = tiles;
        }
        Some(cells)
    }

    /// How many cells are next to each other in a chunk.
    pub const CHUNK_SIDE: i32 = SIDE;

    /// The text of a scene file: one line for each row with tiles, from top to bottom.
    /// It starts with the first cell, and then come the tiles. `.` is an empty cell, and
    /// `7*4` stands for four times the same.
    pub fn write(&self) -> String {
        // Straight from the chunks, because the editor writes a map while somebody paints it.
        let chunks: Vec<Keyed> = self.chunks.iter().collect();
        let mut text = String::new();
        // The chunks of one row of chunks follow each other, from left to right.
        for band in chunks.chunk_by(|([one, _], _), ([other, _], _)| one == other).rev() {
            write_band(&mut text, band);
        }
        text
    }

    /// The reverse of [`Cells::write`], or nothing if the text makes no sense.
    pub fn parse(text: &str) -> Option<Cells> {
        Self::parse_within(text, MOST_CHUNKS)
    }

    /// The same with the bound given, so that a test reaches it without memory.
    fn parse_within(text: &str, most: u32) -> Option<Cells> {
        let mut chunks = Chunks::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            parse_row(&mut chunks, line, most)?;
        }
        chunks.share_plain();
        Some(Cells { chunks })
    }
}

/// Writes a map as [`Cells::write`] does, again and again while somebody paints it. Only the
/// rows of chunks that changed since the last time are written anew, so that it takes little
/// time also for a large map.
#[derive(Clone, Default, Debug)]
pub struct CellsWriter {
    last: Cells,
    /// The text and the number of tiles of each row of chunks that has any.
    bands: BTreeMap<i32, (String, usize)>,
}

impl CellsWriter {
    pub fn write(&mut self, cells: &Cells) -> String {
        let differing = cells.differing(&self.last);
        let changed: BTreeSet<i32> = differing.map(|[low, _]| low.y.div_euclid(SIDE)).collect();
        for row in changed {
            let chunks = cells.chunks.within([row, i32::MIN], [row, i32::MAX]);
            let band: Vec<Keyed> = chunks.collect();
            if band.is_empty() {
                self.bands.remove(&row);
                continue;
            }
            let mut text = String::new();
            write_band(&mut text, &band);
            self.bands.insert(row, (text, band.iter().map(|chunk| tiles_in(*chunk)).sum()));
        }
        self.last = cells.clone();
        // Room for all of it at once. Growing on the way would copy a large map over and over.
        let length = self.bands.values().map(|(text, _)| text.len()).sum();
        let mut text = String::with_capacity(length);
        self.bands.values().rev().for_each(|(band, _)| text.push_str(band));
        text
    }

    /// How many tiles the map has that was written last.
    pub fn tiles(&self) -> usize {
        self.bands.values().map(|(_, tiles)| tiles).sum()
    }
}

/// The lines of one row of chunks, from top to bottom.
fn write_band(text: &mut String, band: &[Keyed]) {
    for line in (0..SIDE).rev() {
        write_row(text, band, line);
    }
}

fn tiles_in((_, chunk): Keyed) -> usize {
    chunk.iter().filter(|bits| **bits != 0).count()
}

/// The lower left cell of a chunk.
fn corner([row, column]: Key) -> Cell {
    Cell::new(column * SIDE, row * SIDE)
}

fn filled(key: Key, chunk: &Chunk) -> impl Iterator<Item = (Cell, Tile)> {
    let tiles = chunk.iter().map(|bits| Tile::from_bits(*bits));
    cells_of(key).zip(tiles).filter_map(|(cell, tile)| Some((cell, tile?)))
}

/// Looks up cells that are close to each other, which mostly are in the same chunk.
pub(crate) struct Reader<'a> {
    cells: &'a Cells,
    /// The last chunk, and where it is.
    key: Key,
    chunk: Option<&'a Chunk>,
}

impl<'a> Reader<'a> {
    pub fn new(cells: &'a Cells) -> Reader<'a> {
        let key = [0; 2];
        Reader { cells, key, chunk: cells.chunks.get(key) }
    }

    /// The same as [`Cells::bits`].
    pub fn bits(&mut self, cell: Cell) -> u32 {
        let (key, place) = locate(cell);
        if key != self.key {
            (self.key, self.chunk) = (key, self.cells.chunks.get(key));
        }
        self.chunk.map_or(0, |chunk| chunk[place])
    }
}

/// Like [`filled`], but only for the cells from `low` to `high`. It does not look at
/// the others, because what something is close to are a few cells of a chunk.
fn filled_within(
    [row, column]: Key,
    chunk: &Chunk,
    low: Cell,
    high: Cell,
) -> impl Iterator<Item = (Cell, Tile)> {
    let part = |low: i32, high: i32, first: i32| low.max(first)..=high.min(first + SIDE - 1);
    let across = part(low.x, high.x, column * SIDE);
    part(low.y, high.y, row * SIDE).flat_map(move |y| {
        across.clone().filter_map(move |x| {
            let cell = Cell::new(x, y);
            let (_, place) = locate(cell);
            Some((cell, Tile::from_bits(chunk[place])?))
        })
    })
}

impl StateHash for Cells {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.chunks.len().hash_into(hasher);
        for (key, chunk) in self.chunks.iter() {
            key.iter().for_each(|part| part.hash_into(hasher));
            hasher.write_many(&chunk[..]);
        }
    }
}

impl FieldValue for Cells {
    const KIND: Kind = Kind::Tiles;

    fn to_text(&self, _: &Objects) -> String {
        self.write()
    }

    fn from_text(text: &str, _: &Objects) -> Option<Cells> {
        Cells::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::vec;

    use lindworm_sim::Rng;

    use super::*;

    /// [`Cells::write`] the plain way: from a list of all cells.
    fn written_plainly(cells: &Cells) -> String {
        let mut rows: BTreeMap<i32, BTreeMap<i32, Tile>> = BTreeMap::new();
        for (cell, tile) in cells.iter() {
            rows.entry(cell.y).or_default().insert(cell.x, tile);
        }
        let mut text = String::new();
        for (y, row) in rows.iter().rev() {
            let mut next = row.keys().next().copied().unwrap_or(0);
            text += &format!("\n{next} {y}");
            let mut runs: Vec<(Option<Tile>, i32)> = Vec::new();
            for (x, tile) in row {
                if *x > next {
                    runs.push((None, x - next));
                }
                match runs.last_mut() {
                    Some((last, count)) if *last == Some(*tile) => *count += 1,
                    _ => runs.push((Some(*tile), 1)),
                }
                next = x + 1;
            }
            for (tile, count) in runs {
                text += " ";
                text += &tile.map_or_else(|| ".".into(), Tile::write);
                if count != 1 {
                    text += &format!("*{count}");
                }
            }
        }
        text
    }

    /// Writing, counting and measuring work on chunks, and have to give what a list of
    /// all cells gives.
    #[test]
    fn chunks_give_what_a_list_of_all_cells_gives() {
        let mut random = Rng::new(7, 3);
        let mut below = |most: i32| random.below(most as u32) as i32;
        // Around the middle, where cells are negative, and at both limits.
        let middles = [0, -FURTHEST + 40, FURTHEST - 40];
        let tiles = [Tile::new(0), Tile::new(7), Tile { flip: true, ..Tile::new(7) }];
        for round in 0..600 {
            let mut cells = Cells::default();
            let middle = Cell::new(middles[below(3) as usize], middles[below(3) as usize]);
            // From one chunk to many of them with gaps.
            let spread = 1 + below(100);
            for _ in 0..below(1 + round) {
                let cell = middle.beside(below(spread) - spread / 2, below(spread) - spread / 2);
                let mut tile = tiles[below(3) as usize];
                if below(8) == 0 {
                    tile.turns = below(4) as u8;
                }
                // Runs, so that equal tiles also meet across the borders of chunks.
                for along in 0..1 + below(20) {
                    cells.set(cell.beside(along, 0), Some(tile));
                }
            }
            // The outermost ones too, sometimes.
            if round % 50 == 0 {
                cells.set(Cell::new(-FURTHEST, -FURTHEST), Some(Tile::new(4095)));
                cells.set(Cell::new(FURTHEST - 1, FURTHEST - 1), Some(Tile::new(1)));
            }
            let text = cells.write();
            assert_eq!(text, written_plainly(&cells), "round {round}");
            assert_eq!(Cells::parse(&text).as_ref(), Some(&cells), "round {round}");
            assert_eq!(cells.len(), cells.iter().count(), "round {round}");
            let around = |[low, high]: [Cell; 2], (cell, _): (Cell, Tile)| {
                [
                    Cell::new(low.x.min(cell.x), low.y.min(cell.y)),
                    Cell::new(high.x.max(cell.x), high.y.max(cell.y)),
                ]
            };
            let start = cells.iter().next();
            let bounds = start.map(|(first, _)| cells.iter().fold([first; 2], around));
            assert_eq!(cells.bounds(), bounds, "round {round}");
            let side = |at: i32, more: i32| at.div_euclid(SIDE) * SIDE + more;
            let room = bounds.map(|[low, high]| {
                let high = Cell::new(side(high.x, SIDE - 1), side(high.y, SIDE - 1));
                [Cell::new(side(low.x, 0), side(low.y, 0)), high]
            });
            assert_eq!(cells.room(), room, "round {round}");
            let chunks = cells.chunks().map(|(first, tiles)| (first, tiles.to_vec()));
            assert_eq!(Cells::from_chunks(chunks).as_ref(), Some(&cells), "round {round}");
        }
    }

    #[test]
    fn a_writer_that_follows_a_map_writes_the_same_as_a_fresh_one() {
        let mut random = Rng::new(5, 9);
        let mut below = |most: i32| random.below(most as u32) as i32;
        let mut writer = CellsWriter::default();
        let mut cells = Cells::default();
        for step in 0..400 {
            // A dab here and there, sometimes with the eraser, so that rows come and go.
            let at = Cell::new(below(200) - 100, below(200) - 100);
            let tile = (below(3) != 0).then(|| Tile::new(below(4)));
            let wide = 1 + below(30);
            for x in 0..wide {
                for y in 0..1 + below(20) {
                    cells.set(at.beside(x, y), tile);
                }
            }
            // Now and then a map that has nothing in common with the last one.
            if step % 90 == 89 {
                cells = Cells::default();
            }
            assert_eq!(writer.write(&cells), cells.write(), "step {step}");
            assert_eq!(writer.tiles(), cells.len(), "step {step}");
        }
    }

    #[test]
    fn every_tile_fits_into_32_bits() {
        let mut known = alloc::collections::BTreeSet::new();
        let most = Sheet::MOST * Sheet::MOST - 1;
        for number in (0..5000).chain(65_530..65_540).chain([most - 1, most]) {
            for (flip, turns) in [false, true].into_iter().flat_map(|f| (0..6).map(move |t| (f, t)))
            {
                let tile = Tile { number, flip, turns };
                assert_eq!(Tile::from_bits(tile.to_bits()), Some(tile));
                assert_eq!(Tile::parse(&tile.write()), Some(tile));
                assert!(known.insert(tile.to_bits()), "{tile:?} is like another one");
            }
        }
        // Stored maps and hashes know them by these numbers.
        let bits = |number, flip, turns| Tile { number, flip, turns }.to_bits();
        assert_eq!([bits(0, false, 0), bits(4095, true, 3)], [1, 0x7000_1000]);
        assert_eq!(Tile::from_bits(0), None);
        assert_eq!(Tile::parse(&format!("{most}")), Some(Tile::new(most)));
        assert_eq!(Tile::parse(&format!("{}", most + 1)), None);
        assert_eq!(Tile::parse("3t6"), None);
    }

    /// Bits that no writer makes are refused, so that they cannot come back changed: the
    /// number above the square of [`Sheet::MOST`], which `to_bits` clamps and `parse`
    /// refuses, and the turns 6 and 7, which `to_bits` writes modulo 6. A chunk holding
    /// one is refused whole.
    #[test]
    fn bits_that_no_writer_makes_are_refused() {
        let too_many = (Sheet::MOST * Sheet::MOST + 1) as u32;
        assert_eq!(Tile::from_bits(too_many), None);
        assert_eq!(Tile::from_bits(too_many | 1u32 << NUMBER_BITS), None, "with the flip");
        for turns in [6u32, 7] {
            let bits = Tile::new(1).to_bits() | (turns << (NUMBER_BITS + 1));
            assert_eq!(Tile::from_bits(bits), None, "turns {turns}");
        }
        let mut sound = vec![0u32; 256];
        sound[0] = Tile::new(1).to_bits();
        assert!(Cells::from_chunks([(Cell::new(0, 0), sound)]).is_some());
        let mut garbage = vec![0u32; 256];
        garbage[0] = Tile::new(1).to_bits();
        garbage[3] = too_many;
        assert_eq!(Cells::from_chunks([(Cell::new(0, 0), garbage)]), None);
    }

    /// What [`Cells::parse`] has to give: one cell after the other.
    fn one_by_one(text: &str) -> Option<Cells> {
        let mut cells = Cells::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let mut words = line.split_whitespace();
            let mut cell = Cell::new(words.next()?.parse().ok()?, words.next()?.parse().ok()?);
            for word in words {
                let (name, count) = match word.split_once('*') {
                    Some((name, count)) => (name, count.parse().ok().filter(|count| *count >= 0)?),
                    None => (word, 1),
                };
                let tile = if name == "." { None } else { Some(Tile::parse(name)?) };
                if tile.is_none() {
                    cell = cell.beside(count, 0);
                    continue;
                }
                for _ in 0..count {
                    if !Cells::is_possible(cell) {
                        return None;
                    }
                    cells.set(cell, tile);
                    cell = cell.beside(1, 0);
                }
            }
        }
        Some(cells)
    }

    /// Rows that come twice and overwrite each other, runs across the borders of
    /// chunks, the limits of the coordinates, and broken words.
    #[test]
    fn parsing_is_like_setting_cell_by_cell() {
        let mut random = Rng::new(11, 0);
        let mut pick = |all: &[&'static str]| all[random.below(all.len() as u32) as usize];
        let starts = ["-40", "-17", "-16", "-1", "0", "15", "31"];
        let far =
            ["-500000001", "-500000000", "499999980", "499999999", "-2147483648", "2147483647"];
        let rows = ["-17", "-16", "-1", "0", "1", "15", "16"];
        let tiles = [".", "0", "1", "7f", "7ft2", "4095", "3t1"];
        let counts = ["", "", "", "*0", "*2", "*15", "*16", "*17", "*40"];
        // Broken ones, and runs that go past the limits.
        let odd = [
            "x",
            "4096",
            "3t4",
            "3*",
            "*3",
            "1*2147483648",
            "-1",
            "1*-1",
            "1*65535",
            ".*999999999",
        ];
        let rarely = |pick: &mut dyn FnMut(&[&'static str]) -> &'static str, of: u32| {
            (0..of).all(|_| pick(&["yes", "no", "no", "no"]) == "yes")
        };
        let mut good = 0;
        for _ in 0..4_000 {
            let mut text = String::new();
            for _ in 0..6 {
                let x = if rarely(&mut pick, 3) { pick(&far) } else { pick(&starts) };
                let y = if rarely(&mut pick, 4) { pick(&far) } else { pick(&rows) };
                text += &format!("\n{x} {y}");
                for _ in 0..8 {
                    if rarely(&mut pick, 4) {
                        text += &format!(" {}", pick(&odd));
                    } else {
                        text += &format!(" {}{}", pick(&tiles), pick(&counts));
                    }
                }
            }
            let (found, expected) = (Cells::parse(&text), one_by_one(&text));
            assert_eq!(found, expected, "{text}");
            let hash = |cells: &Cells| {
                let mut hasher = StateHasher::new();
                cells.hash_into(&mut hasher);
                hasher.finish()
            };
            assert_eq!(found.as_ref().map(hash), expected.as_ref().map(hash), "{text}");
            good += u32::from(found.is_some());
        }
        // Both ways out have to be met often.
        assert!((500..3_500).contains(&good), "{good}");
    }

    #[test]
    fn a_map_is_written_as_someone_would_draw_it() {
        let mut cells = Cells::default();
        for x in -3..3 {
            cells.set(Cell::new(x, 1), Some(Tile::new(4)));
        }
        cells.set(Cell::new(-20, 0), Some(Tile { flip: true, ..Tile::new(9) }));
        cells.set(Cell::new(40, 0), Some(Tile { turns: 1, ..Tile::new(9) }));
        let text = "\n-3 1 4*6\n-20 0 9f .*59 9t1";
        assert_eq!(cells.write(), text);
        assert_eq!(Cells::parse(text), Some(cells));
        assert_eq!(Cells::parse(""), Some(Cells::default()));
        for wrong in ["1", "a 1 2", "0 0 x", "0 0 3*", "0 0 -1", "500000000 0 1"] {
            assert_eq!(Cells::parse(wrong), None, "{wrong}");
        }
    }

    /// Compared with a plain list, with negative cells and the borders of chunks.
    #[test]
    fn cells_are_found_again_and_leave_nothing_behind() {
        let mut random = Rng::new(5, 0);
        let mut cells = Cells::default();
        let mut plain: BTreeMap<[i32; 2], Tile> = BTreeMap::new();
        let mut number = |most: i32| random.below(most as u32) as i32;
        for _ in 0..4_000 {
            let cell = Cell::new(number(50) - 25, number(50) - 25);
            let tile = (number(3) > 0).then(|| Tile::new(number(40)));
            cells.set(cell, tile);
            match tile {
                Some(tile) => plain.insert([cell.y, cell.x], tile),
                None => plain.remove(&[cell.y, cell.x]),
            };
        }
        let sorted = |found: &mut dyn Iterator<Item = (Cell, Tile)>| {
            let mut found: Vec<_> = found.map(|(cell, tile)| ([cell.y, cell.x], tile)).collect();
            found.sort_by_key(|(cell, _)| *cell);
            found
        };
        assert_eq!(sorted(&mut cells.iter()), plain.clone().into_iter().collect::<Vec<_>>());
        let (low, high) = (Cell::new(-17, -2), Cell::new(16, 9));
        let is_inside = |[y, x]: &[i32; 2]| (-17..=16).contains(x) && (-2..=9).contains(y);
        let expected: Vec<_> = plain.iter().filter(|(cell, _)| is_inside(cell)).collect();
        let found = sorted(&mut cells.within(low, high));
        assert_eq!(found.iter().map(|(cell, tile)| (cell, tile)).collect::<Vec<_>>(), expected);
        // Boxes of all sizes, also empty ones and ones that reach far beyond the map,
        // with the order in which all cells are gone through.
        let ends = [i32::MIN, -40000, -33, -17, -16, -1, 0, 1, 15, 16, 24, 40000, i32::MAX];
        for _ in 0..2_000 {
            let mut end = || match number(2) {
                0 => ends[number(ends.len() as i32) as usize],
                _ => number(60) - 30,
            };
            let (low, high) = (Cell::new(end(), end()), Cell::new(end(), end()));
            let is_inside = |(cell, _): &(Cell, Tile)| {
                (low.x..=high.x).contains(&cell.x) && (low.y..=high.y).contains(&cell.y)
            };
            let expected: Vec<_> = cells.iter().filter(is_inside).collect();
            assert_eq!(cells.within(low, high).collect::<Vec<_>>(), expected, "{low:?} {high:?}");
        }
        for cell in plain.keys() {
            cells.set(Cell::new(cell[1], cell[0]), None);
        }
        assert_eq!(cells, Cells::default());
    }

    #[test]
    fn a_reader_finds_what_the_map_has() {
        let mut random = Rng::new(9, 0);
        // Around the corner between four chunks, so that it changes the chunk again and again.
        let mut near = || Cell::new(random.below(40) as i32 - 20, random.below(40) as i32 - 20);
        let mut cells = Cells::default();
        for number in 0..300 {
            cells.set(near(), Some(Tile::new(number % 9)));
        }
        let mut reader = Reader::new(&cells);
        for _ in 0..2000 {
            let cell = near();
            assert_eq!(reader.bits(cell), cells.bits(cell), "{cell:?}");
        }
    }

    /// A map that would hold more chunks than are allowed is refused when the text
    /// is parsed, before the filling goes on, so that no file can fill memory
    /// until it ends. A map within the bound is let through, so that what was
    /// written is read back, and an empty run only moves where the next word
    /// starts. The bound is given to the parsing here, so that reaching it in a
    /// test takes no memory.
    #[test]
    fn a_map_too_large_is_refused() {
        // The number is a choice, and this says which one was made.
        assert_eq!(MOST_CHUNKS, 131_072);
        let most = 64;
        // One row fills 16 cells of each chunk it crosses, so this many cells
        // in one row need more chunks than a map may hold.
        let too_large = format!("0 0 7*{}", most * 16 + 1);
        assert!(Cells::parse_within(&too_large, most).is_none());
        // Many words together count towards the same total.
        let words = ["7*300"; 5].join(" ");
        assert!(Cells::parse_within(&format!("0 0 {words}"), most).is_none());
        // Cells spread far apart fill a new chunk each, and the empty runs between
        // them are free, so the number of chunks is bounded as well. Each is 4096
        // cells from the next, which is a field of chunks away, so that no two of
        // them share a block or a field.
        let scattered =
            |n: i32| (0..n).map(|i| format!("{} 0 7", i * 4096)).collect::<Vec<_>>().join("\n");
        assert!(Cells::parse_within(&scattered(most as i32 + 1), most).is_none());
        let sparse = Cells::parse_within(&scattered(most as i32), most).unwrap();
        assert_eq!(Cells::parse_within(&sparse.write(), most).as_ref(), Some(&sparse));
        // The same bound holds for a map that comes in chunks, as over the pipe.
        let chunks = (0..most as i32 + 1)
            .map(|i| (Cell::new(i * 4096, 0), vec![1; 256]))
            .collect::<Vec<_>>();
        assert!(Cells::from_chunks_within(chunks, most).is_none());
        // Within the bound, a long run round-trips through the real parsing.
        let mut cells = Cells::default();
        for x in 0..200_000 {
            cells.set(Cell::new(x, 0), Some(Tile::new(7)));
        }
        assert_eq!(Cells::parse(&cells.write()).as_ref(), Some(&cells));
        assert!(Cells::parse("0 0 .*999999999").is_some());
    }
}
