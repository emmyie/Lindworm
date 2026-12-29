#![expect(clippy::disallowed_types, reason = "turns u32 indices into usize")]

use alloc::vec::Vec;
use core::ops::{Index, IndexMut};

use lindworm_sim::{Changes, StateHash, StateHasher};

/// A list with indices that are the same on every platform.
#[derive(Clone)]
pub struct List<T>(Vec<T>);

impl<T> List<T> {
    pub const fn new() -> List<T> {
        List(Vec::new())
    }

    /// Returns the index of the new item.
    pub fn push(&mut self, item: T) -> u32 {
        self.0.push(item);
        (self.0.len() - 1) as u32
    }

    pub fn count(&self) -> u32 {
        self.0.len() as u32
    }

    pub fn get(&self, index: u32) -> Option<&T> {
        self.0.get(index as usize)
    }

    /// Puts an item before the one at this index.
    pub fn insert(&mut self, index: u32, item: T) {
        self.0.insert(index as usize, item);
    }

    pub fn remove(&mut self, index: u32) -> T {
        self.0.remove(index as usize)
    }

    /// Makes it this long, with copies of one item.
    pub fn fill(&mut self, count: u32, item: T)
    where
        T: Clone,
    {
        self.0.clear();
        self.0.resize(count as usize, item);
    }

    /// Takes out the last item.
    pub fn pop(&mut self) -> Option<T> {
        self.0.pop()
    }

    /// Leaves it empty, but keeps its memory.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Gives memory back if it has much more than it needs now.
    pub fn trimmed(mut self) -> List<T> {
        // Keep at least some memory, so that an empty list does not shrink to nothing.
        self.0.shrink_to((4 * self.0.len()).max(64));
        self
    }

    /// Moves all of these to the end, which is quicker than one after the other.
    pub fn append(&mut self, items: &mut Vec<T>) {
        self.0.append(items);
    }

    /// Adds all of these at the end.
    pub fn extend(&mut self, items: impl IntoIterator<Item = T>) {
        self.0.extend(items);
    }

    /// Everything in it, which leaves it empty.
    pub fn take(&mut self) -> impl Iterator<Item = T> + use<T> {
        core::mem::take(&mut self.0).into_iter()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.0.iter_mut()
    }
}

impl<T: StateHash> StateHash for List<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}

impl<T> Default for List<T> {
    fn default() -> List<T> {
        List::new()
    }
}

impl<T> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> List<T> {
        List(items.into_iter().collect())
    }
}

impl<T> Index<u32> for List<T> {
    type Output = T;
    fn index(&self, index: u32) -> &T {
        &self.0[index as usize]
    }
}

impl<T> IndexMut<u32> for List<T> {
    fn index_mut(&mut self, index: u32) -> &mut T {
        &mut self.0[index as usize]
    }
}

/// The item at a place in a list that is no [`List`].
pub fn at<T>(items: &[T], index: u32) -> Option<&T> {
    items.get(index as usize)
}

/// Sorts by a number that is below `end`, and those with the same number by a key. Where only a few
/// have the same number, this takes much less time than comparing them all, because it counts
/// them first. The result is the same as that of a stable sort by both.
pub fn sorted_by_number<T: Copy, K: Ord>(
    items: &[T],
    end: u32,
    number: impl Fn(&T) -> u32,
    mut key: impl FnMut(&T) -> K,
) -> Vec<T> {
    let mut sorted = items.to_vec();
    let mut places: Vec<usize> = (0..end).map(|_| 0).collect();
    items.iter().for_each(|item| places[number(item) as usize] += 1);
    let mut count = 0;
    for place in &mut places {
        // Where those with this number start, for now.
        count += core::mem::replace(place, count);
    }
    for item in items {
        let place = &mut places[number(item) as usize];
        sorted[*place] = *item;
        *place += 1;
    }
    let mut start = 0;
    for end in places {
        if end > start + 1 {
            sorted[start..end].sort_by_key(&mut key);
        }
        start = end;
    }
    sorted
}

/// Places in a pool, each of which is marked or not. They come in their order.
#[derive(Default)]
pub struct Marks(Vec<u64>);

impl Marks {
    /// Returns whether it was not marked before.
    pub fn add(&mut self, index: u32) -> bool {
        let word = (index / 64) as usize;
        if word >= self.0.len() {
            self.0.resize(word + 1, 0);
        }
        let bit = 1 << (index % 64);
        let is_new = self.0[word] & bit == 0;
        self.0[word] |= bit;
        is_new
    }

    pub fn add_all(&mut self, changes: &Changes) {
        if self.0.len() < changes.words() as usize {
            self.0.resize(changes.words() as usize, 0);
        }
        for (word, number) in self.0.iter_mut().zip(0..) {
            *word |= changes.word(number);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|word| *word == 0)
    }

    pub fn has(&self, index: u32) -> bool {
        self.0.get((index / 64) as usize).is_some_and(|word| word & 1 << (index % 64) != 0)
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> {
        (0..).zip(&self.0).flat_map(|(number, word)| {
            let mut left = *word;
            core::iter::from_fn(move || {
                let bit = (left != 0).then_some(left.trailing_zeros())?;
                left &= left - 1;
                Some(number * 64 + bit)
            })
        })
    }
}

/// One of them, for tests in which everything happens at random.
#[cfg(test)]
pub fn one_of<T: Copy>(random: &mut lindworm_sim::Rng, all: &[T]) -> Option<T> {
    all.get(random.below(all.len().max(1) as u32) as usize).copied()
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::*;

    #[test]
    fn counting_sorts_like_comparing() {
        let mut rng = Rng::new(5, 1);
        for count in [0, 1, 2, 50, 3000] {
            for end in [1, 7, 4000] {
                // The last number tells equal ones apart, to see that they keep their order.
                let items: Vec<[u32; 3]> =
                    (0..count).map(|at| [rng.below(end), rng.below(3), at]).collect();
                let mut expected = items.clone();
                expected.sort_by_key(|[number, key, _]| (*number, *key));
                let sorted = sorted_by_number(&items, end, |item| item[0], |item| item[1]);
                assert_eq!(sorted, expected, "{count} items with numbers below {end}");
            }
        }
    }
}
