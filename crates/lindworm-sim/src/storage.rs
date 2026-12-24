#![expect(clippy::disallowed_types, reason = "turns u32 indices into usize")]

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::{Index, IndexMut};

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

impl EntityId {
    /// Both parts in one number, to send it to another program.
    pub const fn to_bits(self) -> u64 {
        (self.generation as u64) << 32 | self.index as u64
    }

    /// The reverse of [`EntityId::to_bits`].
    pub const fn from_bits(bits: u64) -> EntityId {
        EntityId { index: bits as u32, generation: (bits >> 32) as u32 }
    }
}

crate::hash_fields!(EntityId { index, generation });

#[derive(Clone)]
struct Slot<T> {
    generation: u32,
    /// The generation of the next entity here.
    next: u32,
    value: Option<T>,
}

/// Entities of one kind, always visited in the same order.
#[derive(Clone)]
pub struct Pool<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

impl<T> Pool<T> {
    pub const fn new() -> Pool<T> {
        Pool { slots: Vec::new(), free: Vec::new() }
    }

    pub fn add(&mut self, value: T) -> EntityId {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            let generation = slot.next;
            *slot = Slot { generation, next: generation.wrapping_add(1), value: Some(value) };
            return EntityId { index, generation };
        }
        let index = u32::try_from(self.slots.len()).expect("a pool holds over 4 billion entities");
        self.slots.push(Slot { generation: 0, next: 1, value: Some(value) });
        EntityId { index, generation: 0 }
    }

    /// Returns the entity, unless it was already gone.
    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        let value = slot.value.take()?;
        self.free.push(id.index);
        Some(value)
    }

    /// Makes sure that an entity added from now on never gets an ID from `old`.
    /// Entities that are already in this pool keep theirs.
    pub fn continue_after(&mut self, old: &Pool<T>) {
        for (slot, old) in self.slots.iter_mut().zip(&old.slots) {
            slot.next = slot.next.max(old.next);
        }
        let start = self.slots.len();
        for old in old.slots.iter().skip(start) {
            self.slots.push(Slot { generation: old.generation, next: old.next, value: None });
        }
        // The last one is used first.
        self.free.extend((start as u32..self.slots.len() as u32).rev());
    }

    /// How many entities there are. Unlike counting them one by one, it takes the
    /// same short time for any number.
    pub fn count(&self) -> u32 {
        // Every place without an entity is in `free`.
        (self.slots.len() - self.free.len()) as u32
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
}

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Pool::new()
    }
}

impl<T: StateHash> StateHash for Slot<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Slot { generation, next, value } = self;
        generation.hash_into(hasher);
        next.hash_into(hasher);
        value.hash_into(hasher);
    }
}

impl<T: StateHash> StateHash for Pool<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Pool { slots, free } = self;
        slots.hash_into(hasher);
        free.hash_into(hasher);
    }
}

impl<T: StateHash> StateHash for [T] {
    fn hash_into(&self, hasher: &mut StateHasher) {
        hash_list(self.len(), self.iter(), hasher);
    }
}

fn hash_list<'a, T: StateHash + 'a>(
    length: usize,
    items: impl Iterator<Item = &'a T>,
    hasher: &mut StateHasher,
) {
    let length = u32::try_from(length).expect("a list in the state has over 4 billion items");
    length.hash_into(hasher);
    for item in items {
        item.hash_into(hasher);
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

/// Values that belong to entities of a [`Pool`]. An entity has at most one.
///
/// Keep one table for each kind of value. Rules can then change one table while
/// they read another:
///
/// ```
/// use lindworm_sim::{Pool, Table};
///
/// let mut names = Pool::new();
/// let (mut health, mut damage) = (Table::new(), Table::new());
/// let bat = names.add("bat");
/// health.set(bat, 10);
/// damage.set(bat, 3);
///
/// for (id, health) in health.iter_mut() {
///     *health -= damage.get(id).unwrap_or(&0);
/// }
/// assert_eq!(health[bat], 7);
/// ```
#[derive(Clone)]
pub struct Table<T> {
    /// By the index of the entity. The last one has a value, because every snapshot of a
    /// game copies all of them, and most tables have few values.
    rows: Vec<Option<Row<T>>>,
    /// How many rows there would be if empty ones were kept at the end. The hash has
    /// them all.
    length: usize,
}

#[derive(Clone)]
struct Row<T> {
    generation: u32,
    value: T,
}

impl<T> Table<T> {
    pub const fn new() -> Table<T> {
        Table { rows: Vec::new(), length: 0 }
    }

    /// Gives a value to an entity, in place of the one it had. Nothing happens if the
    /// value of a newer entity is in this slot, because then `id` is an old one.
    pub fn set(&mut self, id: EntityId, value: T) {
        let index = id.index as usize;
        if index >= self.rows.len() {
            self.rows.resize_with(index + 1, || None);
            self.length = self.length.max(index + 1);
        }
        let row = &mut self.rows[index];
        if row.as_ref().is_some_and(|row| row.generation > id.generation) {
            return;
        }
        *row = Some(Row { generation: id.generation, value });
    }

    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let row = self.rows.get_mut(id.index as usize)?;
        let removed = row.take_if(|row| row.generation == id.generation);
        self.drop_empty_end();
        removed.map(|row| row.value)
    }

    /// Removes the values of all entities for which `keep` is false.
    pub fn retain(&mut self, mut keep: impl FnMut(EntityId) -> bool) {
        for (row, index) in self.rows.iter_mut().zip(0..) {
            row.take_if(|row| !keep(EntityId { index, generation: row.generation }));
        }
        self.drop_empty_end();
    }

    fn drop_empty_end(&mut self) {
        while self.rows.last().is_some_and(Option::is_none) {
            self.rows.pop();
        }
    }

    pub fn has(&self, id: EntityId) -> bool {
        self.get(id).is_some()
    }

    pub fn get(&self, id: EntityId) -> Option<&T> {
        let row = self.rows.get(id.index as usize)?.as_ref()?;
        (row.generation == id.generation).then_some(&row.value)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut T> {
        let row = self.rows.get_mut(id.index as usize)?.as_mut()?;
        (row.generation == id.generation).then_some(&mut row.value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.rows.iter().zip(0..).filter_map(|(row, index)| {
            let Row { generation, value } = row.as_ref()?;
            Some((EntityId { index, generation: *generation }, value))
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (EntityId, &mut T)> {
        self.rows.iter_mut().zip(0..).filter_map(|(row, index)| {
            let Row { generation, value } = row.as_mut()?;
            Some((EntityId { index, generation: *generation }, value))
        })
    }

    /// A copy of the current IDs, for loops that need to change the table.
    pub fn ids(&self) -> Vec<EntityId> {
        self.iter().map(|(id, _)| id).collect()
    }
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Table::new()
    }
}

impl<T> Index<EntityId> for Table<T> {
    type Output = T;

    /// # Panics
    ///
    /// If the entity has no such value. Use [`Table::get`] if that can happen.
    #[track_caller]
    fn index(&self, id: EntityId) -> &T {
        // A closure would hide the line that asked for the value.
        match self.get(id) {
            Some(value) => value,
            None => missing::<T>(id),
        }
    }
}

impl<T> IndexMut<EntityId> for Table<T> {
    #[track_caller]
    fn index_mut(&mut self, id: EntityId) -> &mut T {
        match self.get_mut(id) {
            Some(value) => value,
            None => missing::<T>(id),
        }
    }
}

#[track_caller]
fn missing<T>(id: EntityId) -> ! {
    let path = core::any::type_name::<T>();
    let name = path.rsplit("::").next().unwrap_or(path);
    panic!("{id:?} has no {name}. Use `get` instead of `[]` if that can happen.")
}

impl<T: StateHash> StateHash for Row<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Row { generation, value } = self;
        generation.hash_into(hasher);
        value.hash_into(hasher);
    }
}

impl<T: StateHash> StateHash for Table<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Table { rows, length } = self;
        let empty = (rows.len()..*length).map(|_| &None);
        hash_list(*length, rows.iter().chain(empty), hasher);
    }
}

impl StateHash for String {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.as_bytes().hash_into(hasher);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_ids_do_not_reach_the_new_entity() {
        let mut pool = Pool::new();
        let old = pool.add('a');
        assert_eq!((pool.remove(old), pool.remove(old)), (Some('a'), None));
        pool.add('b');
        pool.add('c');
        assert_eq!(pool.get(old), None);
        assert_eq!(pool.get_mut(old), None);
        let values: Vec<char> = pool.iter().map(|(_, value)| *value).collect();
        assert_eq!(values, ['b', 'c'], "removing twice frees the slot once");
        assert_eq!(pool.count(), 2);
    }

    #[test]
    fn a_pool_can_continue_after_another_one() {
        let mut old = Pool::new();
        let mut used = ['a', 'b', 'c', 'd'].map(|name| old.add(name)).to_vec();
        // The place of the first one is used again.
        old.remove(used[0]);
        used.push(old.add('e'));
        old.remove(used[2]);

        let mut new = Pool::new();
        let first = new.add('a');
        assert_eq!(first, used[0]);
        new.continue_after(&old);
        new.remove(first);
        let added = ['v', 'w', 'x', 'y', 'z'].map(|name| new.add(name));
        assert!(added.iter().all(|id| !used.contains(id)), "{added:?}");
        assert_eq!((new.iter().count(), new.count()), (5, 5));
    }

    #[test]
    fn a_table_does_not_give_old_values_to_a_new_entity() {
        let mut pool = Pool::new();
        let mut table = Table::new();
        let (first, second) = (pool.add('a'), pool.add('b'));
        table.set(second, 2);
        table.set(first, 1);
        assert_eq!(table.iter().map(|(_, value)| *value).collect::<Vec<_>>(), [1, 2]);

        pool.remove(first);
        let new = pool.add('c');
        assert_eq!(table.get(new), None);
        assert_eq!(table.get_mut(new), None);
        assert_eq!(table.remove(new), None);
        table.retain(|id| pool.get(id).is_some());
        assert_eq!(table.ids(), [second]);
        table.set(new, 3);
        assert_eq!((table.get(first), table[new]), (None, 3));
    }

    #[test]
    fn setting_a_value_with_an_old_id_leaves_the_new_entity_alone() {
        let mut pool = Pool::new();
        let mut table = Table::new();
        let old = pool.add('a');
        table.set(old, 1);
        pool.remove(old);
        let new = pool.add('b');
        table.set(new, 2);
        table.set(old, 3);
        assert_eq!((table.get(new), table.get(old)), (Some(&2), None));
        table.set(new, 4);
        assert_eq!(table[new], 4);
    }

    #[test]
    fn a_table_ends_with_a_value_and_has_the_same_hash() {
        let hash = |value: &dyn Fn(&mut StateHasher)| {
            let mut hasher = StateHasher::default();
            value(&mut hasher);
            hasher.finish()
        };
        let mut pool = Pool::new();
        let ids = ['a', 'b', 'c', 'd', 'e'].map(|name| pool.add(name));
        let mut table = Table::new();
        // What a table was before it dropped its empty end.
        let mut rows: Vec<Option<Row<u32>>> = Vec::new();
        let mut check = |table: &mut Table<u32>, place: usize, value: Option<u32>, stored| {
            rows.resize_with(rows.len().max(place + 1), || None);
            rows[place] = value.map(|value| Row { generation: ids[place].generation, value });
            match value {
                Some(value) => table.set(ids[place], value),
                None => assert!(table.remove(ids[place]).is_some()),
            }
            assert_eq!(table.rows.len(), stored);
            assert_eq!(
                hash(&|hasher| table.hash_into(hasher)),
                hash(&|hasher| rows.hash_into(hasher))
            );
        };
        check(&mut table, 1, Some(5), 2);
        check(&mut table, 4, Some(6), 5);
        check(&mut table, 3, Some(7), 5);
        check(&mut table, 4, None, 4);
        check(&mut table, 1, None, 4);
        check(&mut table, 3, None, 0);
        check(&mut table, 2, Some(8), 3);
        table.retain(|_| false);
        assert_eq!((table.rows.len(), table.length), (0, 5));
    }

    #[test]
    fn ids_survive_being_sent_as_one_number() {
        let id = EntityId { index: 7, generation: 3 };
        assert_eq!(EntityId::from_bits(id.to_bits()), id);
    }
}
