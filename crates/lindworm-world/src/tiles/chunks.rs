//! Keeps the chunks of a map, so that the work never depends on how large the map is.
#![expect(clippy::disallowed_types, reason = "turns places in a list into usize")]

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

/// Width and height of a chunk in cells.
pub const SIDE: i32 = 16;
/// How many chunks lie next to each other in a block, and how many blocks in a field.
const WIDE: i32 = 16;
/// The key of a chunk without this many of its bits is that of its block.
const BLOCK: u32 = 4;
/// The same for the field.
const FIELD: u32 = 8;

/// [`Tile::to_bits`](super::Tile::to_bits) for each cell, row by row from the bottom.
pub type Chunk = [u32; (SIDE * SIDE) as usize];
/// The row and the column of a chunk, a block or a field.
pub type Key = [i32; 2];

/// A square of 16 x 16 smaller parts.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Square<T>([Option<Arc<T>>; (WIDE * WIDE) as usize]);

type Block = Square<Chunk>;
type Field = Square<Block>;

/// The chunks of a map by row and column.
///
/// 16 x 16 of them are a block, and 16 x 16 blocks are a field. Copies share all of them. After
/// a copy, the first change of a chunk only has to copy that one, the block and the field around
/// it, and the short list of fields.
#[derive(Clone, Eq, Default, Debug)]
pub struct Chunks {
    /// By row and column, and sorted by them. None of the squares is empty, so that equal maps
    /// are always stored in the same way.
    fields: Arc<Vec<(Key, Arc<Field>)>>,
    count: u32,
    /// The lowest row and column with a chunk, and the highest ones.
    edges: Option<[Key; 2]>,
}

/// The derived comparison would walk every cell of both maps even where they share all of
/// their chunks, which is the common case between two frames. What is shared takes no time.
impl PartialEq for Chunks {
    fn eq(&self, other: &Self) -> bool {
        self.count == other.count
            && self.edges == other.edges
            && (Arc::ptr_eq(&self.fields, &other.fields) || self.fields == other.fields)
    }
}

impl<T: Clone> Square<T> {
    fn new() -> Arc<Square<T>> {
        Arc::new(Square([const { None }; (WIDE * WIDE) as usize]))
    }

    fn get(&self, key: Key) -> Option<&Arc<T>> {
        self.0[Self::place(key)].as_ref()
    }

    /// The part there. If there is none yet, `new` makes one.
    fn edit(&mut self, key: Key, new: impl FnOnce() -> Arc<T>) -> &mut T {
        Arc::make_mut(self.slot(key, new))
    }

    /// The same for the place of the part.
    fn slot(&mut self, key: Key, new: impl FnOnce() -> Arc<T>) -> &mut Arc<T> {
        self.0[Self::place(key)].get_or_insert_with(new)
    }

    fn remove(&mut self, key: Key) {
        self.0[Self::place(key)] = None;
    }

    fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    fn place([row, column]: Key) -> usize {
        (row.rem_euclid(WIDE) * WIDE + column.rem_euclid(WIDE)) as usize
    }

    /// A square of what `keep` gives for the parts of this one, which has the key `own`. Nothing
    /// if it gives nothing for all of them.
    fn cut(
        &self,
        own: Key,
        mut keep: impl FnMut(Key, &Arc<T>) -> Option<Arc<T>>,
    ) -> Option<Arc<Square<T>>> {
        let [row, column] = own.map(|at| at * WIDE);
        let mut found = Square([const { None }; (WIDE * WIDE) as usize]);
        let mut is_empty = true;
        for (place, (part, found)) in (0..).zip(self.0.iter().zip(&mut found.0)) {
            if let Some(part) = part {
                *found = keep([row + place / WIDE, column + place % WIDE], part);
                is_empty &= found.is_none();
            }
        }
        (!is_empty).then(|| Arc::new(found))
    }

    fn len(&self) -> u32 {
        self.0.iter().filter(|part| part.is_some()).count() as u32
    }

    /// All parts with their keys. `own` is the key of this square.
    fn parts(&self, own: Key) -> impl Iterator<Item = (Key, &T)> {
        let [row, column] = own.map(|at| at * WIDE);
        (0..).zip(&self.0).filter_map(move |(place, part)| {
            Some(([row + place / WIDE, column + place % WIDE], &**part.as_ref()?))
        })
    }
}

/// How much of a square is from one row and column to another.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Nothing,
    Some,
    All,
}

impl Part {
    /// Of the square with this key, which is `2.pow(bits)` chunks wide and high.
    fn of(key: Key, bits: u32, [low, high]: [Key; 2]) -> Part {
        let first = key.map(|at| at << bits);
        let last = first.map(|at| at + ((1 << bits) - 1));
        if (0..2).any(|axis| first[axis] > high[axis] || last[axis] < low[axis]) {
            Part::Nothing
        } else if (0..2).all(|axis| first[axis] >= low[axis] && last[axis] <= high[axis]) {
            Part::All
        } else {
            Part::Some
        }
    }
}

/// The parts of two squares with the same key that they do not share. Either square can be missing.
fn unshared<T: Clone>(
    own: Key,
    squares: [Option<&Square<T>>; 2],
) -> impl Iterator<Item = (Key, [Option<&T>; 2])> {
    let [row, column] = own.map(|at| at * WIDE);
    (0..WIDE * WIDE).filter_map(move |place| {
        let key = [row + place / WIDE, column + place % WIDE];
        let [one, other] = squares.map(|square| square?.get(key));
        let is_shared = match (one, other) {
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            (one, other) => one.is_none() && other.is_none(),
        };
        (!is_shared).then_some((key, [one, other].map(|part| part.map(|part| &**part))))
    })
}

fn shifted(key: Key, bits: u32) -> Key {
    key.map(|at| at >> bits)
}

/// The part of `wanted` that belongs to a square whose first row or column is `first`.
fn part(first: i32, wide: i32, [low, high]: [i32; 2]) -> RangeInclusive<i32> {
    low.max(first)..=high.min(first + (wide - 1))
}

/// The fields whose row, for `axis` 0, or column is from `low` to `high`. The list has to be
/// sorted by that number.
fn sorted_part<T>(fields: &[(Key, T)], axis: usize, [low, high]: [i32; 2]) -> &[(Key, T)] {
    let start = fields.partition_point(|(key, _)| key[axis] < low);
    let end = fields.partition_point(|(key, _)| key[axis] <= high);
    fields.get(start..end).unwrap_or(&[])
}

impl Chunks {
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn len(&self) -> u32 {
        self.count
    }

    /// The lowest row and column with a chunk, and the highest ones.
    pub fn edges(&self) -> Option<[Key; 2]> {
        self.edges
    }

    /// The chunks that are not the same in both of them, or only in one.
    pub fn differing(&self, other: &Chunks) -> Vec<Key> {
        self.compare(other, |_| ())
    }

    /// Takes the chunks of `other` for its own where both have equal ones that are held apart.
    pub fn share_with(&mut self, other: &Chunks) {
        let mut twice = Vec::new();
        self.compare(other, |key| twice.push(key));
        for key in twice {
            if let Some(chunk) = other.shared(key) {
                self.put(key, chunk.clone());
            }
        }
    }

    /// [`Chunks::differing`], which also tells of each chunk that is in both, equal, but not
    /// shared.
    fn compare(&self, other: &Chunks, mut held_twice: impl FnMut(Key)) -> Vec<Key> {
        if Arc::ptr_eq(&self.fields, &other.fields) {
            return Vec::new();
        }
        let mut keys: Vec<Key> =
            self.fields.iter().chain(other.fields.iter()).map(|(key, _)| *key).collect();
        keys.sort();
        keys.dedup();
        let field = |chunks: &'_ Chunks, key: Key| {
            let place = chunks.fields.binary_search_by_key(&key, |(key, _)| *key).ok()?;
            Some(Arc::clone(&chunks.fields[place].1))
        };
        let mut found = Vec::new();
        for key in keys {
            let fields = [self, other].map(|chunks| field(chunks, key));
            if let [Some(one), Some(other)] = &fields
                && Arc::ptr_eq(one, other)
            {
                continue;
            }
            for (key, blocks) in unshared(key, fields.each_ref().map(Option::as_deref)) {
                let chunks = unshared(key, blocks);
                for (key, [one, other]) in chunks {
                    if one != other {
                        found.push(key);
                    } else {
                        held_twice(key);
                    }
                }
            }
        }
        found
    }

    /// The place of the field around a chunk, or where in the list it would have to be.
    fn find(&self, key: Key) -> Result<usize, usize> {
        self.fields.binary_search_by_key(&shifted(key, FIELD), |(key, _)| *key)
    }

    pub fn get(&self, key: Key) -> Option<&Chunk> {
        let (_, field) = &self.fields[self.find(key).ok()?];
        Some(&**field.get(shifted(key, BLOCK))?.get(key)?)
    }

    /// A chunk to change, which is new and empty if there was none. Whoever leaves it empty has to
    /// [`remove`](Chunks::remove) it.
    pub fn edit(&mut self, key: Key) -> &mut Chunk {
        Arc::make_mut(self.slot(key))
    }

    /// The same for the place of the chunk, which it can be shared from.
    fn slot(&mut self, key: Key) -> &mut Arc<Chunk> {
        let place = self.find(key);
        let fields = Arc::make_mut(&mut self.fields);
        let place = place.unwrap_or_else(|place| {
            fields.insert(place, (shifted(key, FIELD), Square::new()));
            place
        });
        let field = Arc::make_mut(&mut fields[place].1);
        let block = field.edit(shifted(key, BLOCK), Square::new);
        if block.get(key).is_none() {
            self.count += 1;
            let [low, high] = self.edges.unwrap_or([key; 2]);
            let low = [0, 1].map(|axis| low[axis].min(key[axis]));
            let high = [0, 1].map(|axis| high[axis].max(key[axis]));
            self.edges = Some([low, high]);
        }
        block.slot(key, || Arc::new([0; (SIDE * SIDE) as usize]))
    }

    /// The chunk with this key, to share it.
    pub fn shared(&self, key: Key) -> Option<&Arc<Chunk>> {
        let (_, field) = &self.fields[self.find(key).ok()?];
        field.get(shifted(key, BLOCK))?.get(key)
    }

    /// Takes a chunk that may be shared with others.
    pub fn put(&mut self, key: Key, chunk: Arc<Chunk>) {
        *self.slot(key) = chunk;
    }

    /// The keys of all chunks, in their order.
    pub fn keys(&self) -> impl Iterator<Item = Key> {
        self.iter().map(|(key, _)| key)
    }

    /// The chunks from the row and column `low` to `high`, both included. They are shared with
    /// these, not copied.
    pub fn only(&self, low: Key, high: Key) -> Chunks {
        // All of them, as for a camera that shows the whole map. Putting a large map together
        // chunk by chunk, in every frame, would take most of it.
        let is_all = self.edges.is_none_or(|[least, most]| {
            (0..2).all(|axis| low[axis] <= least[axis] && high[axis] >= most[axis])
        });
        if is_all {
            return self.clone();
        }
        // Whole fields and blocks of them that are inside are shared as they are, and only those
        // at the edges are put together anew.
        let part = |key: Key, bits: u32| Part::of(key, bits, [low, high]);
        let mut count = 0;
        let mut counted = |block: &Block| count += block.len();
        let fields = self.fields.iter().filter_map(|(key, field)| {
            let field = match part(*key, FIELD) {
                Part::Nothing => None,
                Part::All => {
                    field.parts(*key).for_each(|(_, block)| counted(block));
                    Some(field.clone())
                }
                Part::Some => field.cut(*key, |key, block| {
                    let block = match part(key, BLOCK) {
                        Part::Nothing => None,
                        Part::All => Some(block.clone()),
                        Part::Some => block.cut(key, |key, chunk| {
                            (part(key, 0) == Part::All).then(|| chunk.clone())
                        }),
                    };
                    block.inspect(|block| counted(block))
                }),
            };
            field.map(|field| (*key, field))
        });
        let fields = Arc::new(fields.collect());
        let mut found = Chunks { fields, count, edges: None };
        found.edges = found.find_edges();
        found
    }

    pub fn remove(&mut self, key: Key) {
        let place = self.find(key).ok().filter(|_| self.get(key).is_some());
        let Some(place) = place else { return };
        let fields = Arc::make_mut(&mut self.fields);
        let field = Arc::make_mut(&mut fields[place].1);
        let block = field.edit(shifted(key, BLOCK), Square::new);
        block.remove(key);
        if block.is_empty() {
            field.remove(shifted(key, BLOCK));
        }
        if field.is_empty() {
            fields.remove(place);
        }
        self.count -= 1;
        let is_at_edge = |edge: Key| edge[0] == key[0] || edge[1] == key[1];
        if self.edges.is_some_and(|edges| edges.into_iter().any(is_at_edge)) {
            self.edges = self.find_edges();
        }
    }

    fn find_edges(&self) -> Option<[Key; 2]> {
        let low = [self.least(|key| key[0])?, self.least(|key| key[1])?];
        // Turning all bits around swaps small and large, also for the smallest number.
        let high = [self.least(|key| !key[0])?, self.least(|key| !key[1])?];
        Some([low, high.map(|at| !at)])
    }

    /// The least `side` of any chunk, which is its row or its column, or either one turned around.
    /// It only looks into the squares at that edge.
    fn least(&self, side: impl Fn(Key) -> i32) -> Option<i32> {
        let fields = || self.fields.iter().map(|(key, field)| (*key, &**field));
        let edge = fields().map(|(key, _)| side(key)).min()?;
        let fields = fields().filter(|(key, _)| side(*key) == edge);
        let blocks = || fields.clone().flat_map(|(key, field)| field.parts(key));
        let edge = blocks().map(|(key, _)| side(key)).min()?;
        let blocks = blocks().filter(|(key, _)| side(*key) == edge);
        blocks.flat_map(|(key, block)| block.parts(key)).map(|(key, _)| side(key)).min()
    }

    /// All chunks, row by row from the bottom and from left to right.
    pub fn iter(&self) -> impl Iterator<Item = (Key, &Chunk)> {
        self.within([i32::MIN; 2], [i32::MAX; 2])
    }

    /// The chunks from the row and column `low` to `high`, both included, in the same order.
    pub fn within(&self, low: Key, high: Key) -> impl Iterator<Item = (Key, &Chunk)> {
        self.shared_within(low, high).map(|(key, chunk)| (key, &**chunk))
    }

    fn shared_within(&self, low: Key, high: Key) -> impl Iterator<Item = (Key, &Arc<Chunk>)> {
        // Nothing is beyond the edges, and an empty map has no rows at all.
        let [least, most] = self.edges.unwrap_or([[0; 2], [-1; 2]]);
        let [rows, columns] =
            [0, 1].map(|axis| [low[axis].max(least[axis]), high[axis].min(most[axis])]);
        let fields = sorted_part(&self.fields, 0, shifted(rows, FIELD));
        let bands = fields.chunk_by(|(one, _), (other, _)| one[0] == other[0]);
        bands.flat_map(move |band| {
            let first = band[0].0[0] << FIELD;
            let band = sorted_part(band, 1, shifted(columns, FIELD));
            let rows = part(first, WIDE * WIDE, rows);
            rows.flat_map(move |row| within_row(band, row, columns))
        })
    }

    /// Lets chunks in which all cells are the same share one. A large map of a few kinds of land
    /// often has more of these than of all others.
    pub fn share_plain(&mut self) {
        let mut known: BTreeMap<u32, Arc<Chunk>> = BTreeMap::new();
        for (_, field) in Arc::make_mut(&mut self.fields) {
            for block in Arc::make_mut(field).0.iter_mut().flatten() {
                for chunk in Arc::make_mut(block).0.iter_mut().flatten() {
                    let first = chunk[0];
                    if chunk.iter().all(|bits| *bits == first) {
                        *chunk = known.entry(first).or_insert_with(|| chunk.clone()).clone();
                    }
                }
            }
        }
    }
}

/// The chunks of one row, from left to right. The fields have to be in that row.
fn within_row(
    fields: &[(Key, Arc<Field>)],
    row: i32,
    columns: [i32; 2],
) -> impl Iterator<Item = (Key, &Arc<Chunk>)> {
    let blocks = fields.iter().flat_map(move |([_, own], field)| {
        let columns = part(own << BLOCK, WIDE, shifted(columns, BLOCK));
        columns.filter_map(move |column| Some((column, field.get([row >> BLOCK, column])?)))
    });
    blocks.flat_map(move |(own, block)| {
        let columns = part(own << BLOCK, WIDE, columns);
        columns.filter_map(move |column| Some(([row, column], block.get([row, column])?)))
    })
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use lindworm_sim::Rng;

    use super::*;

    #[test]
    fn all_chunks_of_a_map_are_shared_and_not_put_together_anew() {
        let mut chunks = Chunks::default();
        [[-3, 5], [0, 0], [40, -40]].into_iter().for_each(|key| chunks.edit(key)[0] = 1);
        let all = chunks.only([-3, -40], [40, 5]);
        assert!(Arc::ptr_eq(&all.fields, &chunks.fields));
        // One row less at any side is a part of it, and only that part.
        for [low, high] in [[[-2, -40], [40, 5]], [[-3, -40], [40, 4]]] {
            assert_eq!(chunks.only(low, high).len(), 2, "{low:?} to {high:?}");
        }
    }

    /// Compared with a plain ordered map, with keys in many fields, at both ends of the numbers,
    /// and on all sides of the middle.
    #[test]
    fn a_cut_is_the_same_as_putting_its_chunks_together_one_by_one() {
        let mut random = Rng::new(11, 0);
        let mut number = |most: i32| random.below(most as u32) as i32;
        for round in 0..200 {
            // Spread over several blocks and fields, with some of them full.
            let mut chunks = Chunks::default();
            let spread = [8, 40, 300, 2000][number(4) as usize];
            for _ in 0..number(400) {
                let key = [number(spread) - spread / 2, number(spread) - spread / 2];
                chunks.edit(key)[0] = 1 + number(9).cast_unsigned();
            }
            let end = |from: i32, wide: i32| from + wide;
            let low = [number(spread) - spread / 2, number(spread) - spread / 2];
            let high = [end(low[0], number(spread)), end(low[1], number(spread))];
            let mut one_by_one = Chunks::default();
            for (key, chunk) in chunks.shared_within(low, high) {
                one_by_one.put(key, chunk.clone());
            }
            let cut = chunks.only(low, high);
            assert_eq!(cut, one_by_one, "{round}: {low:?} to {high:?}");
        }
    }

    #[test]
    fn chunks_are_kept_like_in_one_ordered_map() {
        let mut random = Rng::new(3, 0);
        let mut number = |most: i32| random.below(most as u32) as i32;
        for round in 0..150 {
            let (mut chunks, mut plain) = (Chunks::default(), BTreeMap::<Key, Chunk>::new());
            let spread = [3, 40, 700][number(3) as usize];
            let mut near = |ends: i32| match number(ends) {
                0 => i32::MIN + number(3),
                1 => i32::MAX - number(3),
                _ => number(spread) - spread / 2,
            };
            for step in 0..200 {
                let key = [near(60), near(60)];
                // More and more goes away in the second half.
                if step > 100 && near(9) % 3 != 0 {
                    let old = plain.keys().nth(step % plain.len().max(1)).copied().unwrap_or(key);
                    chunks.remove(old);
                    plain.remove(&old);
                } else {
                    chunks.edit(key)[step] = 1 + step as u32;
                    plain.entry(key).or_insert([0; 256])[step] = 1 + step as u32;
                }
                if step % 20 != 0 {
                    continue;
                }
                let all: Vec<_> = plain.iter().map(|(key, chunk)| (*key, chunk)).collect();
                assert_eq!(chunks.iter().collect::<Vec<_>>(), all, "round {round}");
                assert_eq!(chunks.len() as usize, plain.len());
                let ends = |at: usize| {
                    let keys = || plain.keys().map(|key| key[at]);
                    Some([keys().min()?, keys().max()?])
                };
                let edges = ends(0)
                    .zip(ends(1))
                    .map(|(rows, columns)| [[rows[0], columns[0]], [rows[1], columns[1]]]);
                assert_eq!(chunks.edges(), edges, "round {round}");
                let (low, high) = ([near(9), near(9)], [near(9), near(9)]);
                let is_inside =
                    |key: &Key| (0..2).all(|at| (low[at]..=high[at]).contains(&key[at]));
                let inside: Vec<_> = all.into_iter().filter(|(key, _)| is_inside(key)).collect();
                assert_eq!(
                    chunks.within(low, high).collect::<Vec<_>>(),
                    inside,
                    "{low:?} {high:?}"
                );
            }
            // The way there makes no difference.
            let mut again = Chunks::default();
            plain.iter().rev().for_each(|(key, chunk)| *again.edit(*key) = *chunk);
            assert!(chunks == again, "round {round}");
        }
    }

    #[test]
    fn it_finds_the_chunks_that_are_not_the_same() {
        let mut random = Rng::new(5, 0);
        let mut now = Chunks::default();
        for _ in 0..200 {
            let mut old = now.clone();
            if random.below(4) == 0 {
                // The same chunks, but in no memory that both share.
                old = Chunks::default();
                now.iter().for_each(|(key, chunk)| *old.edit(key) = *chunk);
            }
            let mut touched = Vec::new();
            for _ in 0..random.below(5) {
                // Close together or in another field.
                let far = if random.below(3) == 0 { 600 } else { 3 };
                let key = [(); 2].map(|()| random.below(far) as i32 - far as i32 / 2);
                touched.push(key);
                if random.below(3) == 0 && now.get(key).is_some() {
                    now.remove(key);
                } else {
                    now.edit(key)[7] = 1 + random.below(3);
                }
            }
            touched.sort();
            touched.dedup();
            touched.retain(|key| now.get(*key) != old.get(*key));
            for (one, other) in [(&now, &old), (&old, &now)] {
                let mut found = one.differing(other);
                found.sort();
                assert_eq!(found, touched);
            }
        }
    }

    #[test]
    fn equal_chunks_that_are_held_apart_are_shared() {
        let (mut one, mut other) = (Chunks::default(), Chunks::default());
        // Far enough apart to be in several blocks and fields.
        let keys = [[0, 0], [0, 1], [40, -3], [900, -70]];
        for (number, key) in (1..).zip(keys) {
            *one.edit(key) = [number; 256];
            *other.edit(key) = [number; 256];
        }
        other.edit([0, 1])[0] = 9;
        one.edit([5, 5])[0] = 5;
        one.share_with(&other);
        let is_shared = |key| match (one.shared(key), other.shared(key)) {
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            _ => false,
        };
        assert_eq!(keys.map(is_shared), [true, false, true, true]);
        // Nothing changes in what they hold.
        assert_eq!(one.get([0, 1]), Some(&[2; 256]));
        assert_eq!(one.get([5, 5]).map(|chunk| chunk[0]), Some(5));
        assert_eq!(one.len(), 5);
    }

    #[test]
    fn a_change_stays_out_of_copies_and_of_chunks_that_look_the_same() {
        let mut chunks = Chunks::default();
        for key in [[0, 0], [0, 1], [900, -70]] {
            *chunks.edit(key) = [7; 256];
        }
        chunks.edit([5, 5])[3] = 7;
        let before = chunks.clone();
        chunks.share_plain();
        assert!(chunks == before);
        let at = |key| core::ptr::from_ref(chunks.get(key).unwrap());
        assert_eq!([at([0, 1]), at([900, -70])], [at([0, 0]); 2]);
        let copy = chunks.clone();
        chunks.edit([0, 1])[2] = 9;
        assert_eq!(copy.get([0, 1]), Some(&[7; 256]));
        assert_eq!(chunks.get([0, 0]), Some(&[7; 256]));
        assert_eq!(chunks.get([0, 1]).map(|chunk| chunk[2]), Some(9));
    }
}
