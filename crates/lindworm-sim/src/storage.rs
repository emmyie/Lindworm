#![expect(clippy::disallowed_types, reason = "the only module that turns u32 indices into usize")]

use alloc::vec::Vec;
use core::fmt;

use crate::{StateHash, StateHasher};

pub(crate) fn at<T>(items: &[T], index: u32) -> &T {
    &items[index as usize]
}

/// Names one entity in a [`Pool`]. An ID stays invalid after its entity is
/// removed, even when the slot is used again.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntityId {
    index: u32,
    generation: u32,
}

impl fmt::Debug for EntityId {
    /// The place in the pool, then how many entities used that place before.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}.{}", self.index, self.generation)
    }
}

crate::hash_fields!(EntityId { index, generation });

#[derive(Clone, Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// Entities of one kind, always visited in the same order.
///
/// Spawns and removals wait until [`Pool::apply_changes`], so a list never
/// changes while a system walks through it:
///
/// ```
/// use lindworm_sim::Pool;
///
/// let mut enemies = Pool::new();
/// enemies.spawn_later("bat");
/// assert!(enemies.is_empty());
///
/// enemies.apply_changes();
/// assert!(!enemies.is_empty());
/// ```
#[derive(Clone)]
pub struct Pool<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    to_remove: Vec<EntityId>,
    to_spawn: Vec<T>,
}

impl<T: fmt::Debug> fmt::Debug for Pool<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<T> Pool<T> {
    pub const fn new() -> Pool<T> {
        Pool { slots: Vec::new(), free: Vec::new(), to_remove: Vec::new(), to_spawn: Vec::new() }
    }

    pub fn spawn_later(&mut self, value: T) {
        self.to_spawn.push(value);
    }

    /// It is fine to remove an entity twice, or one that is already gone.
    pub fn remove_later(&mut self, id: EntityId) {
        self.to_remove.push(id);
    }

    /// Carries out waiting removals, then waiting spawns, in the order they
    /// were requested. Call it from one system, once per tick.
    pub fn apply_changes(&mut self) {
        let Pool { slots, free, to_remove, to_spawn } = self;
        for id in to_remove.drain(..) {
            if let Some(slot) = slots.get_mut(id.index as usize)
                && slot.generation == id.generation
                && slot.value.take().is_some()
            {
                slot.generation = slot.generation.wrapping_add(1);
                free.push(id.index);
            }
        }
        for value in to_spawn.drain(..) {
            match free.pop() {
                Some(index) => slots[index as usize].value = Some(value),
                None => slots.push(Slot { generation: 0, value: Some(value) }),
            }
        }
    }

    pub fn get(&self, id: EntityId) -> Option<&T> {
        let slot = self.slots.get(id.index as usize)?;
        slot.value.as_ref().filter(|_| slot.generation == id.generation)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        slot.value.as_mut().filter(|_| slot.generation == id.generation)
    }

    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.slots.iter().zip(0..).filter_map(|(slot, index)| {
            let id = EntityId { index, generation: slot.generation };
            slot.value.as_ref().map(|value| (id, value))
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (EntityId, &mut T)> {
        self.slots.iter_mut().zip(0..).filter_map(|(slot, index)| {
            let id = EntityId { index, generation: slot.generation };
            slot.value.as_mut().map(|value| (id, value))
        })
    }

    /// A copy of the current IDs, for loops that need to change the pool.
    pub fn ids(&self) -> Vec<EntityId> {
        self.iter().map(|(id, _)| id).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
}

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Pool::new()
    }
}

impl<T: StateHash> StateHash for Slot<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Slot { generation, value } = self;
        generation.hash_into(hasher);
        value.hash_into(hasher);
    }
}

impl<T: StateHash> StateHash for Pool<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Pool { slots, free, to_remove, to_spawn } = self;
        slots.hash_into(hasher);
        free.hash_into(hasher);
        to_remove.hash_into(hasher);
        to_spawn.hash_into(hasher);
    }
}

impl<T: StateHash> StateHash for [T] {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let length =
            u32::try_from(self.len()).expect("a list in the state has over 4 billion items");
        length.hash_into(hasher);
        for item in self {
            item.hash_into(hasher);
        }
    }
}

impl<T: StateHash, const N: usize> StateHash for [T; N] {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.as_slice().hash_into(hasher);
    }
}

impl<T: StateHash> StateHash for Vec<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.as_slice().hash_into(hasher);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(values: &[char]) -> Pool<char> {
        let mut pool = Pool::new();
        values.iter().for_each(|value| pool.spawn_later(*value));
        pool.apply_changes();
        pool
    }

    fn values(pool: &Pool<char>) -> Vec<char> {
        pool.iter().map(|(_, value)| *value).collect()
    }

    #[test]
    fn changes_wait_until_applied() {
        let mut pool = pool(&['a', 'b']);
        pool.remove_later(pool.ids()[0]);
        pool.spawn_later('c');
        assert_eq!(values(&pool), ['a', 'b']);
        pool.apply_changes();
        assert_eq!(values(&pool), ['c', 'b'], "the freed slot is used again");
    }

    #[test]
    fn old_ids_do_not_reach_the_new_entity() {
        let mut pool = pool(&['a']);
        let old = pool.ids()[0];
        pool.remove_later(old);
        pool.remove_later(old);
        pool.spawn_later('b');
        pool.spawn_later('c');
        pool.apply_changes();
        assert_eq!(pool.get(old), None);
        assert_eq!(pool.get_mut(old), None);
        assert_eq!(values(&pool), ['b', 'c'], "removing twice frees the slot once");
    }
}
