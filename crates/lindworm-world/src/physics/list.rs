#![expect(clippy::disallowed_types, reason = "turns u32 indices into usize")]

use alloc::vec::Vec;
use core::ops::{Index, IndexMut};

use lindworm_sim::Changes;

/// A list with indices that are the same on every platform.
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

    /// Takes out the last item.
    pub fn pop(&mut self) -> Option<T> {
        self.0.pop()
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

    pub fn has(&self, index: u32) -> bool {
        self.0.get((index / 64) as usize).is_some_and(|word| word & 1 << (index % 64) != 0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|word| *word == 0)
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
