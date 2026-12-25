#![expect(clippy::disallowed_types, reason = "turns u32 indices into usize")]

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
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

    /// The place in the pool. Another entity can have it after this one is removed.
    pub const fn index(self) -> u32 {
        self.index
    }
}

crate::hash_fields!(EntityId { index, generation });

/// Tells the changes that somebody asked for from those that others asked for, with
/// [`Table::watch`]. Two of them are only the same if one is a clone of the other.
#[derive(Clone, Default)]
pub struct Watch(Arc<()>);

impl Watch {
    fn is(&self, other: &Watch) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Which places in a pool may have another value than when somebody began to watch.
pub struct Changes {
    watch: Watch,
    /// Whether everything may have changed. Then `words` says nothing.
    is_all: bool,
    /// One bit for each place, 64 in a word. What is missing at the end did not change.
    words: Vec<u64>,
}

impl Changes {
    fn note(&mut self, index: u32) {
        let word = (index / 64) as usize;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        self.words[word] |= 1 << (index % 64);
    }

    /// Whether the value at this place may have changed.
    pub fn has(&self, index: u32) -> bool {
        self.word(index / 64) & 1 << (index % 64) != 0
    }

    /// The same for 64 places at once. The lowest bit is for the place `64 * word`.
    pub fn word(&self, word: u32) -> u64 {
        self.words.get(word as usize).copied().unwrap_or(0)
    }

    /// How many words there are. All after them are 0.
    pub fn words(&self) -> u32 {
        self.words.len() as u32
    }
}

/// The [`Changes`] of a table or a pool, if somebody watches it. They are not a part of
/// the state: no hash has them, and a clone begins without them.
#[derive(Default)]
struct Watched(Option<Box<Changes>>);

impl Clone for Watched {
    fn clone(&self) -> Watched {
        Watched(None)
    }
}

impl Watched {
    fn start(&mut self, watch: &Watch) {
        let changes = Changes { watch: watch.clone(), is_all: false, words: Vec::new() };
        self.0 = Some(Box::new(changes));
    }

    #[inline]
    fn note(&mut self, index: u32) {
        if let Some(changes) = &mut self.0 {
            changes.note(index);
        }
    }

    fn note_all(&mut self) {
        if let Some(changes) = &mut self.0 {
            changes.is_all = true;
        }
    }

    fn since(&self, watch: &Watch) -> Option<&Changes> {
        self.0.as_deref().filter(|changes| changes.watch.is(watch) && !changes.is_all)
    }
}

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
    watched: Watched,
}

impl<T> Pool<T> {
    pub const fn new() -> Pool<T> {
        Pool { slots: Vec::new(), free: Vec::new(), watched: Watched(None) }
    }

    pub fn add(&mut self, value: T) -> EntityId {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            let generation = slot.next;
            *slot = Slot { generation, next: generation.wrapping_add(1), value: Some(value) };
            self.watched.note(index);
            return EntityId { index, generation };
        }
        let index = u32::try_from(self.slots.len()).expect("a pool holds over 4 billion entities");
        self.slots.push(Slot { generation: 0, next: 1, value: Some(value) });
        self.watched.note(index);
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
        self.watched.note(id.index);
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

    /// The same pool with nothing in it that only saves time, for a check of such
    /// shortcuts. Nobody watches it.
    pub fn without_shortcuts(&self) -> Pool<T>
    where
        T: Clone,
    {
        // All fields by name, so that a new one cannot be copied along without a thought.
        let Pool { slots, free, watched: _ } = self;
        Pool { slots: slots.clone(), free: free.clone(), watched: Watched(None) }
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
        self.watched.note(id.index);
        slot.value.as_mut().filter(|_| slot.generation == id.generation)
    }

    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.slots.iter().zip(0..).filter_map(|(slot, index)| {
            let id = EntityId { index, generation: slot.generation };
            slot.value.as_ref().map(|value| (id, value))
        })
    }

    /// The same as [`Table::watch`].
    pub fn watch(&mut self, watch: &Watch) {
        self.watched.start(watch);
    }

    /// The same as [`Table::changes`]. Added and removed entities are among them.
    pub fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.watched.since(watch)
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
        // Who watches is not a part of the state.
        let Pool { slots, free, watched: _ } = self;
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
    watched: Watched,
}

#[derive(Clone)]
struct Row<T> {
    generation: u32,
    value: T,
}

impl<T> Table<T> {
    pub const fn new() -> Table<T> {
        Table { rows: Vec::new(), length: 0, watched: Watched(None) }
    }

    /// Gives a value to an entity, in place of the one it had. Nothing happens if the
    /// value of a newer entity is in this slot, because then `id` is an old one.
    pub fn set(&mut self, id: EntityId, value: T) {
        self.watched.note(id.index);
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

    /// The same table with nothing in it that only saves time, like
    /// [`Pool::without_shortcuts`]. Its values are cloned.
    pub fn without_shortcuts(&self) -> Table<T>
    where
        T: Clone,
    {
        let Table { rows, length, watched: _ } = self;
        Table { rows: rows.clone(), length: *length, watched: Watched(None) }
    }

    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let row = self.rows.get_mut(id.index as usize)?;
        self.watched.note(id.index);
        let removed = row.take_if(|row| row.generation == id.generation);
        self.drop_empty_end();
        removed.map(|row| row.value)
    }

    /// Removes the values of all entities for which `keep` is false.
    pub fn retain(&mut self, mut keep: impl FnMut(EntityId) -> bool) {
        for (row, index) in self.rows.iter_mut().zip(0..) {
            let Some(Row { generation, .. }) = row else { continue };
            if !keep(EntityId { index, generation: *generation }) {
                *row = None;
                self.watched.note(index);
            }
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
        self.watched.note(id.index);
        (row.generation == id.generation).then_some(&mut row.value)
    }

    /// The value at a place in the pool, and the entity that it belongs to.
    pub fn at_index(&self, index: u32) -> Option<(EntityId, &T)> {
        let Row { generation, value } = self.rows.get(index as usize)?.as_ref()?;
        Some((EntityId { index, generation: *generation }, value))
    }

    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.rows.iter().zip(0..).filter_map(|(row, index)| {
            let Row { generation, value } = row.as_ref()?;
            Some((EntityId { index, generation: *generation }, value))
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (EntityId, &mut T)> {
        self.watched.note_all();
        self.rows.iter_mut().zip(0..).filter_map(|(row, index)| {
            let Row { generation, value } = row.as_mut()?;
            Some((EntityId { index, generation: *generation }, value))
        })
    }

    /// A copy of the current IDs, for loops that need to change the table.
    pub fn ids(&self) -> Vec<EntityId> {
        self.iter().map(|(id, _)| id).collect()
    }

    /// Notes from now on which values may have changed, for something that is worked out
    /// from them. It forgets what was noted for another watch.
    pub fn watch(&mut self, watch: &Watch) {
        self.watched.start(watch);
    }

    /// What may have changed since [`Table::watch`] was called with this watch. Nothing,
    /// if everything may have, for example because this is another table than then.
    pub fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.watched.since(watch)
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
        // Who watches is not a part of the state.
        let Table { rows, length, watched: _ } = self;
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

    fn changed(changes: Option<&Changes>) -> Option<Vec<u32>> {
        let changes = changes?;
        Some((0..64 * changes.words()).filter(|index| changes.has(*index)).collect())
    }

    #[test]
    fn a_watched_table_notes_every_way_to_change_it() {
        let mut pool = Pool::new();
        let ids: Vec<EntityId> = (0..200).map(|number| pool.add(number)).collect();
        let mut table = Table::new();
        ids.iter().for_each(|id| table.set(*id, 0));
        let watch = Watch::default();
        assert_eq!(changed(table.changes(&watch)), None, "nobody watches");

        table.watch(&watch);
        assert_eq!(changed(table.changes(&watch)), Some(Vec::new()));
        table[ids[3]] += 1;
        *table.get_mut(ids[70]).unwrap() += 1;
        table.set(ids[64], 1);
        table.remove(ids[199]);
        table.retain(|id| id != ids[130]);
        assert_eq!(changed(table.changes(&watch)), Some([3, 64, 70, 130, 199].to_vec()));
        assert_eq!(changed(table.changes(&Watch::default())), None, "of somebody else");
        assert_eq!(changed(table.clone().changes(&watch)), None, "a clone is not watched");

        let _ = table.iter_mut();
        assert_eq!(changed(table.changes(&watch)), None, "everything may have changed");
        table.watch(&watch);
        assert_eq!(changed(table.changes(&watch)), Some(Vec::new()));
    }

    #[test]
    fn a_watched_pool_notes_every_way_to_change_it() {
        let mut pool = Pool::new();
        let ids = ['a', 'b', 'c', 'd'].map(|name| pool.add(name));
        pool.remove(ids[3]);
        let watch = Watch::default();
        pool.watch(&watch);
        assert_eq!(changed(pool.changes(&watch)), Some(Vec::new()));
        pool.remove(ids[1]);
        assert_eq!(changed(pool.changes(&watch)), Some([1].to_vec()));
        pool.add('e');
        pool.add('f');
        *pool.get_mut(ids[0]).unwrap() = 'g';
        pool.add('h');
        assert_eq!(changed(pool.changes(&watch)), Some([0, 1, 3, 4].to_vec()));
        assert_eq!(changed(pool.clone().changes(&watch)), None);
    }

    #[test]
    fn a_table_knows_who_is_at_a_place() {
        let mut pool = Pool::new();
        let mut table = Table::new();
        let old = pool.add('a');
        pool.remove(old);
        let new = pool.add('b');
        table.set(new, 1);
        assert_eq!((new.index(), table.at_index(0)), (0, Some((new, &1))));
        assert_eq!(table.at_index(1), None);
    }

    #[test]
    fn ids_survive_being_sent_as_one_number() {
        let id = EntityId { index: 7, generation: 3 };
        assert_eq!(EntityId::from_bits(id.to_bits()), id);
    }
}
