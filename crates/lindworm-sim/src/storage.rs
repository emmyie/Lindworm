#![expect(clippy::disallowed_types, reason = "turns u32 indices into usize")]

use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::fmt;
use core::ops::{Index, IndexMut};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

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
/// [`Table::watch`]. Two of them are only the same if one is a clone of the other. Once it is
/// dropped, nobody notes anything for it any more.
#[derive(Clone, Default)]
pub struct Watch(Arc<()>);

/// Which places in a pool may have another value than when somebody began to watch.
///
/// The numbers are atomic so that [`Changes::take`] works with a world that is only shared.
pub struct Changes {
    /// Does not keep the watch alive.
    watch: Weak<()>,
    /// Whether everything may have changed. Then `words` does not say all of it.
    is_all: AtomicBool,
    /// One bit for each place, 64 in a word. What is missing at the end did not change.
    words: Vec<AtomicU64>,
    /// One bit for each word that has any, so that a few changes are found quickly among
    /// millions of places.
    groups: Vec<AtomicU64>,
}

impl Changes {
    fn new(watch: &Watch) -> Changes {
        let (words, groups) = (Vec::new(), Vec::new());
        Changes { watch: Arc::downgrade(&watch.0), is_all: AtomicBool::new(false), words, groups }
    }

    fn is_for(&self, watch: &Watch) -> bool {
        core::ptr::eq(self.watch.as_ptr(), Arc::as_ptr(&watch.0))
    }

    fn note(&mut self, index: u32) {
        let word = (index / 64) as usize;
        if word >= self.words.len() {
            self.words.resize_with(word + 1, AtomicU64::default);
            self.groups.resize_with(word / 64 + 1, AtomicU64::default);
        }
        *self.words[word].get_mut() |= 1 << (index % 64);
        *self.groups[word / 64].get_mut() |= 1 << (word % 64);
    }

    /// Whether the value at this place may have changed.
    pub fn has(&self, index: u32) -> bool {
        self.word(index / 64) & 1 << (index % 64) != 0
    }

    /// The same for 64 places at once. The lowest bit is for the place `64 * word`.
    pub fn word(&self, word: u32) -> u64 {
        self.words.get(word as usize).map_or(0, |word| word.load(Relaxed))
    }

    /// How many words there are. All after them are 0.
    pub fn words(&self) -> u32 {
        self.words.len() as u32
    }

    /// The places that [`Changes::has`], in their order.
    pub fn places(&self) -> impl Iterator<Item = u32> {
        let groups = (0..).zip(&self.groups);
        let words = groups.flat_map(|(number, group)| bits(64 * number, group.load(Relaxed)));
        words.flat_map(|word| bits(64 * word, self.word(word)))
    }

    /// Calls `found` for each place that changed, and forgets it. From then on, only what
    /// changes after this counts. Returns whether these are all of them. If not, everything may
    /// have changed.
    ///
    /// If two threads do this at the same time, each change goes to only one of them.
    pub fn take(&self, mut found: impl FnMut(u32)) -> bool {
        for (number, group) in (0..).zip(&self.groups) {
            // Most have none, and only to read is quicker.
            if group.load(Relaxed) == 0 {
                continue;
            }
            for word in bits(64 * number, group.swap(0, Relaxed)) {
                let places = self.words[word as usize].swap(0, Relaxed);
                bits(64 * word, places).for_each(&mut found);
            }
        }
        !(self.is_all.load(Relaxed) | self.is_all.swap(false, Relaxed))
    }
}

/// The places of the bits in a word, whose lowest one is for the place `first`.
fn bits(first: u32, mut word: u64) -> impl Iterator<Item = u32> {
    core::iter::from_fn(move || {
        let bit = (word != 0).then_some(word.trailing_zeros())?;
        word &= word - 1;
        Some(first + bit)
    })
}

/// The [`Changes`] of a table or a pool, for each who watches it. They are not a part of
/// the state: no hash has them, and a clone begins without them.
#[derive(Default)]
struct Watched(Vec<Changes>);

impl Clone for Watched {
    fn clone(&self) -> Watched {
        Watched(Vec::new())
    }
}

impl Watched {
    fn start(&mut self, watch: &Watch) {
        self.0.retain(|changes| changes.watch.strong_count() > 0);
        match self.of(watch) {
            Some(changes) => _ = changes.take(|_| {}),
            None => self.0.push(Changes::new(watch)),
        }
    }

    #[inline]
    fn note(&mut self, index: u32) {
        for changes in &mut self.0 {
            changes.note(index);
        }
    }

    fn note_all(&mut self) {
        for changes in &mut self.0 {
            *changes.is_all.get_mut() = true;
        }
    }

    fn of(&self, watch: &Watch) -> Option<&Changes> {
        self.0.iter().find(|changes| changes.is_for(watch))
    }

    fn since(&self, watch: &Watch) -> Option<&Changes> {
        self.of(watch).filter(|changes| !changes.is_all.load(Relaxed))
    }
}

/// Copies the places that changed, and all of them if nobody knows which ones. What did not
/// change is not even looked at.
fn follow<T: Clone>(rows: &mut Vec<T>, now: &[T], changes: Option<&Changes>) {
    rows.truncate(now.len());
    let (known, new) = now.split_at(rows.len());
    match changes {
        Some(changes) => {
            let places = changes.places().map(|place| place as usize);
            for place in places.take_while(|place| *place < known.len()) {
                rows[place].clone_from(&known[place]);
            }
        }
        None => rows.clone_from_slice(known),
    }
    rows.extend_from_slice(new);
}

struct Slot<T> {
    generation: u32,
    /// The generation of the next entity here.
    next: u32,
    value: Option<T>,
}

impl<T: Clone> Clone for Slot<T> {
    fn clone(&self) -> Slot<T> {
        let Slot { generation, next, value } = self;
        Slot { generation: *generation, next: *next, value: value.clone() }
    }

    /// Keeps the memory of the value, such as that of a name.
    fn clone_from(&mut self, source: &Slot<T>) {
        let Slot { generation, next, value } = source;
        (self.generation, self.next) = (*generation, *next);
        self.value.clone_from(value);
    }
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
        Pool { slots: Vec::new(), free: Vec::new(), watched: Watched(Vec::new()) }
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
        // Any place may have another generation or be free now.
        self.watched.note_all();
    }

    /// The same pool with nothing in it that only saves time, for a check of such
    /// shortcuts. Nobody watches it.
    pub fn without_shortcuts(&self) -> Pool<T>
    where
        T: Clone,
    {
        // All fields by name, so that a new one cannot be copied along without a thought.
        let Pool { slots, free, watched: _ } = self;
        Pool { slots: slots.clone(), free: free.clone(), watched: Watched(Vec::new()) }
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

    /// The same as [`Table::at_index`].
    pub fn at_index(&self, index: u32) -> Option<(EntityId, &T)> {
        let Slot { generation, value, .. } = self.slots.get(index as usize)?;
        Some((EntityId { index, generation: *generation }, value.as_ref()?))
    }

    /// The same as [`Table::watch`].
    pub fn watch(&mut self, watch: &Watch) {
        self.watched.start(watch);
    }

    /// The same as [`Table::changes`]. Added and removed entities are among them.
    pub fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.watched.since(watch)
    }

    /// The same as [`Table::noted`].
    pub fn noted(&self, watch: &Watch) -> Option<&Changes> {
        self.watched.of(watch)
    }

    /// How many places there are, also those of entities that are gone. The index of every
    /// entity is lower.
    pub fn places(&self) -> u32 {
        self.slots.len() as u32
    }

    /// The same as [`Table::follow`].
    pub fn follow(&mut self, now: &mut Pool<T>, watch: &Watch)
    where
        T: Clone,
    {
        let changes = now.changes(watch);
        if changes.is_none_or(|changes| changes.places().next().is_some()) {
            self.free.clone_from(&now.free);
        }
        follow(&mut self.slots, &now.slots, changes);
        self.watched.note_all();
        now.watch(watch);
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
    /// One bit for each row, set if it has a value. A table with few values can reach far,
    /// and rules go through such tables in loops over many objects.
    filled: Vec<u64>,
    /// How many rows there would be if empty ones were kept at the end. The hash has
    /// them all.
    length: usize,
    watched: Watched,
    /// Places that loops leave out for now, one bit for each. See [`Table::hide`].
    hidden: Option<Arc<Vec<u64>>>,
}

struct Row<T> {
    generation: u32,
    value: T,
}

impl<T: Clone> Clone for Row<T> {
    fn clone(&self) -> Row<T> {
        Row { generation: self.generation, value: self.value.clone() }
    }

    /// Keeps the memory of the value, if it has any.
    fn clone_from(&mut self, source: &Row<T>) {
        self.generation = source.generation;
        self.value.clone_from(&source.value);
    }
}

impl<T> Table<T> {
    pub const fn new() -> Table<T> {
        let watched = Watched(Vec::new());
        Table { rows: Vec::new(), filled: Vec::new(), length: 0, watched, hidden: None }
    }

    /// Gives a value to an entity, in place of the one it had. Nothing happens if the
    /// value of a newer entity is in this slot, because then `id` is an old one.
    pub fn set(&mut self, id: EntityId, value: T) {
        self.watched.note(id.index);
        let index = id.index as usize;
        if index >= self.rows.len() {
            self.rows.resize_with(index + 1, || None);
            self.filled.resize(self.rows.len().div_ceil(64), 0);
            self.length = self.length.max(index + 1);
        }
        let row = &mut self.rows[index];
        if row.as_ref().is_some_and(|row| row.generation > id.generation) {
            return;
        }
        *row = Some(Row { generation: id.generation, value });
        self.filled[index / 64] |= 1 << (index % 64);
    }

    /// Roughly how much memory a copy takes, without what its values keep elsewhere.
    pub fn bytes(&self) -> u64 {
        (self.rows.len() * size_of::<Option<Row<T>>>() + self.filled.len() * size_of::<u64>())
            as u64
    }

    /// The same table with nothing in it that only saves time, like
    /// [`Pool::without_shortcuts`]. Its values are cloned.
    pub fn without_shortcuts(&self) -> Table<T>
    where
        T: Clone,
    {
        let Table { rows, filled, length, watched: _, hidden: _ } = self;
        let (rows, filled, length) = (rows.clone(), filled.clone(), *length);
        Table { rows, filled, length, watched: Watched(Vec::new()), hidden: None }
    }

    pub fn remove(&mut self, id: EntityId) -> Option<T> {
        let row = self.rows.get_mut(id.index as usize)?;
        self.watched.note(id.index);
        let removed = row.take_if(|row| row.generation == id.generation);
        if removed.is_some() {
            self.filled[id.index as usize / 64] &= !(1 << (id.index % 64));
        }
        self.drop_empty_end();
        removed.map(|row| row.value)
    }

    /// Removes the values of all entities for which `keep` is false.
    pub fn retain(&mut self, mut keep: impl FnMut(EntityId) -> bool) {
        for (row, index) in self.rows.iter_mut().zip(0..) {
            let Some(Row { generation, .. }) = row else { continue };
            if !keep(EntityId { index, generation: *generation }) {
                *row = None;
                self.filled[index as usize / 64] &= !(1 << (index % 64));
                self.watched.note(index);
            }
        }
        self.drop_empty_end();
    }

    fn drop_empty_end(&mut self) {
        while self.rows.last().is_some_and(Option::is_none) {
            self.rows.pop();
        }
        self.filled.truncate(self.rows.len().div_ceil(64));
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

    /// Leaves these places out of [`Table::iter`], [`Table::iter_mut`] and [`Table::ids`],
    /// until it is called with nothing. One bit for each place. All else still finds them.
    /// The engine does this with objects that rest, while the rules of a game run.
    pub fn hide(&mut self, places: Option<Arc<Vec<u64>>>) {
        self.hidden = places;
    }

    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.iter_but(self.hidden.as_deref())
    }

    /// Like [`Table::iter`], with what rests as well.
    pub fn iter_all(&self) -> impl Iterator<Item = (EntityId, &T)> {
        self.iter_but(None)
    }

    fn iter_but<'a>(
        &'a self,
        hidden: Option<&'a Vec<u64>>,
    ) -> impl Iterator<Item = (EntityId, &'a T)> {
        let blocks = self.rows.chunks(64).zip(&self.filled).zip((0..).step_by(64));
        let some =
            blocks.map(move |((rows, filled), first)| (rows, shown(*filled, hidden, first), first));
        let some = some.filter(|(_, shown, _)| *shown != 0);
        let rows = some.flat_map(|(rows, shown, first)| {
            rows.iter().zip(first..).filter(move |(_, index)| shown & (1 << (index % 64)) != 0)
        });
        rows.filter_map(|(row, index)| {
            let Row { generation, value } = row.as_ref()?;
            Some((EntityId { index, generation: *generation }, value))
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (EntityId, &mut T)> {
        self.watched.note_all();
        rows_mut(&mut self.rows, &self.filled, self.hidden.as_deref())
    }

    /// Like [`Table::iter_mut`], with what rests as well.
    pub fn iter_all_mut(&mut self) -> impl Iterator<Item = (EntityId, &mut T)> {
        self.watched.note_all();
        rows_mut(&mut self.rows, &self.filled, None)
    }

    /// A copy of the current IDs, for loops that need to change the table. Like
    /// [`Table::iter`], it leaves out what rests.
    pub fn ids(&self) -> Vec<EntityId> {
        self.iter().map(|(id, _)| id).collect()
    }

    /// Like [`Table::ids`], with what rests as well, for a rule that has to count all.
    pub fn ids_all(&self) -> Vec<EntityId> {
        self.iter_all().map(|(id, _)| id).collect()
    }

    /// One bit for each place that has a value, 64 to a word.
    pub fn filled(&self) -> &[u64] {
        &self.filled
    }

    /// How many places there are, also without a value. The index of every entity that has one
    /// is lower.
    pub fn places(&self) -> u32 {
        self.rows.len() as u32
    }

    /// Notes from now on which values may have changed, for something that is worked out
    /// from them. Any number of others can watch as well.
    pub fn watch(&mut self, watch: &Watch) {
        self.watched.start(watch);
    }

    /// What may have changed since [`Table::watch`] was called with this watch. Nothing,
    /// if everything may have, for example because this is another table than then.
    pub fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.watched.since(watch)
    }

    /// The same, also if everything may have changed, for [`Changes::take`].
    pub fn noted(&self, watch: &Watch) -> Option<&Changes> {
        self.watched.of(watch)
    }

    /// Makes this the same as `now`, and watches that from now on. If this is what the last call
    /// with this watch made, and nobody changed it since, only what changed in `now` is copied.
    /// [`Before`](crate::Before) makes sure of that.
    pub fn follow(&mut self, now: &mut Table<T>, watch: &Watch)
    where
        T: Clone,
    {
        follow(&mut self.rows, &now.rows, now.changes(watch));
        self.filled.clone_from(&now.filled);
        self.length = now.length;
        self.hidden = None;
        self.watched.note_all();
        now.watch(watch);
    }
}

/// Which of the 64 places from `first` on a loop goes through.
fn shown(filled: u64, hidden: Option<&Vec<u64>>, first: u32) -> u64 {
    let hidden = hidden.and_then(|hidden| hidden.get(first as usize / 64));
    filled & !hidden.copied().unwrap_or(0)
}

fn rows_mut<'a, T>(
    rows: &'a mut [Option<Row<T>>],
    filled: &'a [u64],
    hidden: Option<&'a Vec<u64>>,
) -> impl Iterator<Item = (EntityId, &'a mut T)> {
    let blocks = rows.chunks_mut(64).zip(filled).zip((0..).step_by(64));
    let some =
        blocks.map(move |((rows, filled), first)| (rows, shown(*filled, hidden, first), first));
    let some = some.filter(|(_, shown, _)| *shown != 0);
    let rows = some.flat_map(|(rows, shown, first)| {
        rows.iter_mut().zip(first..).filter(move |(_, index)| shown & (1 << (index % 64)) != 0)
    });
    rows.filter_map(|(row, index)| {
        let Row { generation, value } = row.as_mut()?;
        Some((EntityId { index, generation: *generation }, value))
    })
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
        let Table { rows, filled: _, length, watched: _, hidden: _ } = self;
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
    use alloc::string::ToString;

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
    fn what_follows_is_always_the_same_as_a_copy() {
        let hash = |pool: &Pool<u32>, table: &Table<String>| {
            let mut hasher = StateHasher::default();
            pool.hash_into(&mut hasher);
            table.hash_into(&mut hasher);
            hasher.finish()
        };
        let mut random = crate::Rng::new(1, 0);
        let (mut pool, mut table) = (Pool::new(), Table::new());
        let (mut old_pool, mut old_table) = (Pool::new(), Table::new());
        let watch = Watch::default();
        let mut ids: Vec<EntityId> = Vec::new();
        for round in 0..2000_u32 {
            for _ in 0..random.below(4) {
                let id = ids.get(random.below(ids.len().max(1) as u32) as usize).copied();
                match (random.below(9), id) {
                    // Grows for a while, and then shrinks.
                    (0..5, _) if round % 400 < 200 => ids.push(pool.add(round)),
                    (0 | 1, Some(id)) => _ = pool.remove(id),
                    (2, Some(id)) => pool.get_mut(id).into_iter().for_each(|value| *value += 1),
                    (3 | 4, Some(id)) => _ = table.remove(id),
                    (5 | 6, Some(id)) => table.set(id, round.to_string()),
                    (7, Some(id)) => table.get_mut(id).into_iter().for_each(|text| text.push('a')),
                    (_, Some(_)) if round % 50 == 0 => table.retain(|id| pool.get(id).is_some()),
                    (_, Some(_)) if round % 70 == 0 => {
                        table.iter_mut().for_each(|(_, text)| text.push('b'));
                    }
                    // As a rule that puts another table in place of the old one.
                    (_, Some(_)) if round % 90 == 0 => table = table.clone(),
                    _ => {}
                }
            }
            old_pool.follow(&mut pool, &watch);
            old_table.follow(&mut table, &watch);
            assert_eq!(hash(&old_pool, &old_table), hash(&pool, &table), "round {round}");
            assert_eq!(old_table.rows.len(), table.rows.len());
            assert_eq!(listed(&table), looked_up(&table), "round {round}");
            assert_eq!(listed(&old_table), looked_up(&old_table), "round {round}");
        }
        assert!(ids.len() > 200);
    }

    /// What going through a table finds.
    fn listed<T: Clone>(table: &Table<T>) -> Vec<(EntityId, T)> {
        table.iter().map(|(id, value)| (id, value.clone())).collect()
    }

    /// What asking for each place finds.
    fn looked_up<T: Clone>(table: &Table<T>) -> Vec<(EntityId, T)> {
        let found = (0..table.places()).filter_map(|place| table.at_index(place));
        found.map(|(id, value)| (id, value.clone())).collect()
    }

    /// Long empty stretches are passed over, but nothing with a value.
    #[test]
    fn loops_leave_out_hidden_places_and_all_else_finds_them() {
        let mut pool = Pool::new();
        let ids: Vec<EntityId> = (0..200).map(|number| pool.add(number)).collect();
        let mut table = Table::new();
        for place in [0, 1, 63, 64, 130, 199] {
            table.set(ids[place], place);
        }
        // 1, 64 and the whole block of 130.
        let hidden = alloc::sync::Arc::new(alloc::vec![1 << 1, 1, u64::MAX]);
        table.hide(Some(hidden));
        let seen = |table: &Table<usize>| table.iter().map(|(_, value)| *value).collect::<Vec<_>>();
        assert_eq!(seen(&table), [0, 63, 199]);
        assert_eq!(table.ids(), [ids[0], ids[63], ids[199]]);
        for (_, value) in table.iter_mut() {
            *value += 1000;
        }
        assert_eq!(
            table.iter_all().map(|(_, value)| *value).collect::<Vec<_>>(),
            [1000, 1, 1063, 64, 130, 1199]
        );
        assert_eq!((table.ids_all().len(), table.get(ids[64])), (6, Some(&64)));
        table.iter_all_mut().for_each(|(_, value)| *value += 1);
        assert_eq!(table[ids[130]], 131);
        assert_eq!(seen(&table.without_shortcuts()).len(), 6, "a copy without shortcuts");
        table.hide(None);
        assert_eq!(seen(&table).len(), 6);
    }

    #[test]
    fn a_table_with_few_values_far_apart_finds_them_all() {
        let mut pool = Pool::new();
        let ids: Vec<EntityId> = (0..1000).map(|number| pool.add(number)).collect();
        let mut table = Table::new();
        for at in [999, 0, 64, 63, 127, 128, 500] {
            table.set(ids[at], at);
        }
        let values = |table: &Table<usize>| table.iter().map(|(_, at)| *at).collect::<Vec<_>>();
        assert_eq!(values(&table), [0, 63, 64, 127, 128, 500, 999]);
        for (_, value) in table.iter_mut() {
            *value += 1;
        }
        assert_eq!(values(&table), [1, 64, 65, 128, 129, 501, 1000]);
        table.remove(ids[63]);
        table.remove(ids[999]);
        table.retain(|id| id != ids[128]);
        assert_eq!(values(&table), [1, 65, 128, 501]);
        assert_eq!((table.places(), table.filled.len()), (501, 8));
        table.set(ids[999], 7);
        assert_eq!(values(&table), [1, 65, 128, 501, 7]);
        assert_eq!(listed(&table), looked_up(&table));
    }

    #[test]
    fn several_can_watch_and_only_as_long_as_they_want_to() {
        let mut pool = Pool::new();
        let ids = ['a', 'b', 'c'].map(|name| pool.add(name));
        let mut table = Table::new();
        ids.iter().for_each(|id| table.set(*id, 0));
        let (first, second) = (Watch::default(), Watch::default());
        table.watch(&first);
        table[ids[0]] = 1;
        table.watch(&second);
        table[ids[1]] = 1;
        assert_eq!(changed(table.changes(&first)), Some([0, 1].to_vec()));
        assert_eq!(changed(table.changes(&second)), Some([1].to_vec()));
        table.watch(&first);
        assert_eq!(changed(table.changes(&first)), Some(Vec::new()));
        assert_eq!(changed(table.changes(&second)), Some([1].to_vec()));

        drop(first);
        table.watch(&second);
        assert_eq!(table.watched.0.len(), 1);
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
        assert_eq!((pool.at_index(0), pool.at_index(1)), (Some((new, &'b')), None));
        pool.remove(new);
        assert_eq!(pool.at_index(0), None);
    }

    #[test]
    fn ids_survive_being_sent_as_one_number() {
        let id = EntityId { index: 7, generation: 3 };
        assert_eq!(EntityId::from_bits(id.to_bits()), id);
    }
}
