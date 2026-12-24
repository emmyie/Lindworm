#![expect(clippy::disallowed_types, reason = "turns u32 indices into usize")]

use alloc::vec::Vec;
use core::ops::{Index, IndexMut};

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

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.0.iter_mut()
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
