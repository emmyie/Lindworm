use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Changes, EntityId, Pool, StateHash, StateHasher, Table, Watch, hash_fields};

use crate::Place;
use crate::rebuild::Rebuild;

/// Something in the world. What it is and does is up to its components.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Object {
    pub name: String,
    /// The object that this one is inside of, and moves along with.
    pub parent: Option<EntityId>,
    /// Which object of a scene it comes from. Objects that rules add have none.
    pub scene_id: Option<u32>,
    /// The object at the top of the copy, or the level, that it came with. Then
    /// `scene_id` is about the scene of that. Objects of the main scene have none.
    pub part_of: Option<EntityId>,
}
hash_fields!(Object { name, parent, scene_id, part_of });

/// Every object, without its components.
#[derive(Clone, Default)]
pub struct Objects {
    pool: Pool<Object>,
    removed: Vec<EntityId>,
    level: Option<EntityId>,
    /// The objects of the scene that is being added, by their IDs in it. Empty
    /// between two ticks.
    known: Known,
    /// The objects that were added in this tick, in their order. Empty between two ticks.
    new: Vec<EntityId>,
    /// Those of a level in regions whose values are put away, as one bit for each place in
    /// the pool. No zero words at the end.
    away: Vec<u64>,
    /// Only once somebody asked for [`Objects::children`].
    children: Option<Children>,
}

/// Which objects are inside of which. It saves looking at all of them each time, and is no
/// part of the state.
#[derive(Clone, Default)]
struct Children {
    watch: Watch,
    /// Those directly inside of each object.
    inside: BTreeMap<EntityId, BTreeSet<EntityId>>,
    /// What was noted for each place of the pool: the object, and what it was inside of.
    noted: BTreeMap<u32, (EntityId, EntityId)>,
}

impl Children {
    /// Takes over what became of the object at this place.
    fn look_at(&mut self, index: u32, pool: &Pool<Object>) {
        if let Some((id, parent)) = self.noted.remove(&index)
            && let Some(inside) = self.inside.get_mut(&parent)
        {
            inside.remove(&id);
            if inside.is_empty() {
                self.inside.remove(&parent);
            }
        }
        if let Some((id, Object { parent: Some(parent), .. })) = pool.at_index(index) {
            self.noted.insert(index, (id, *parent));
            self.inside.entry(*parent).or_default().insert(id);
        }
    }
}

/// The objects of the scene that is being added, by their IDs in it.
#[derive(Clone, Default)]
pub(crate) struct Known {
    pub own: BTreeMap<u32, EntityId>,
    /// Those of the scene around it, such as of a level whose region is added, in the order of
    /// their IDs.
    pub beside: Arc<[(u32, EntityId)]>,
}

impl Known {
    fn is_empty(&self) -> bool {
        self.own.is_empty() && self.beside.is_empty()
    }

    fn get(&self, scene_id: u32) -> Option<EntityId> {
        let beside = || {
            let place = self.beside.binary_search_by_key(&scene_id, |(known, _)| *known).ok()?;
            Some(self.beside[place].1)
        };
        self.own.get(&scene_id).copied().or_else(beside)
    }
}

impl Rebuild for Objects {
    fn rebuilt(&self) -> Objects {
        let Objects { pool, removed, level, known: _, new: _, away, children: _ } = self;
        // What is known is only there while a scene is added, and what is new during a tick.
        let (known, new) = (Known::default(), Vec::new());
        let pool = pool.without_shortcuts();
        let (removed, away) = (removed.clone(), away.clone());
        Objects { pool, removed, level: *level, known, new, away, children: None }
    }
}

impl StateHash for Objects {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Objects { pool, removed, level, known: _, new: _, away, children: _ } = self;
        pool.hash_into(hasher);
        removed.hash_into(hasher);
        level.hash_into(hasher);
        // Only if any object is away, so that other games keep the hashes that they stored.
        if !away.is_empty() {
            away.iter().for_each(|word| word.hash_into(hasher));
        }
    }
}

impl Objects {
    pub fn new() -> Objects {
        Objects::default()
    }

    /// The same as [`Table::follow`].
    pub fn follow(&mut self, now: &mut Objects, watch: &Watch) {
        let Objects { pool, removed, level, known, new, away, children: _ } = now;
        // It is found out again when somebody asks.
        self.children = None;
        self.away.clone_from(away);
        self.pool.follow(pool, watch);
        self.removed.clone_from(removed);
        self.level = *level;
        self.known.clone_from(known);
        self.new.clone_from(new);
    }

    /// Adds an object. Give it components by setting them in their tables.
    pub fn add(&mut self, name: &str) -> EntityId {
        let object = Object { name: name.to_owned(), parent: None, scene_id: None, part_of: None };
        let id = self.pool.add(object);
        self.new.push(id);
        id
    }

    /// Those that [`Objects::take_new`] would return.
    pub(crate) fn new_ones(&self) -> &[EntityId] {
        &self.new
    }

    /// The objects that were added since the last call, in their order.
    pub(crate) fn take_new(&mut self) -> Vec<EntityId> {
        core::mem::take(&mut self.new)
    }

    /// Removes an object and everything inside of it, once the current system is
    /// done. It is fine to remove an object twice.
    pub fn remove(&mut self, id: EntityId) {
        self.removed.push(id);
    }

    /// How many there are.
    pub(crate) fn count(&self) -> u32 {
        self.pool.count()
    }

    /// Whether any object goes with the next [`Objects::clean_up`].
    pub(crate) fn is_any_leaving(&self) -> bool {
        !self.removed.is_empty()
    }

    /// Which objects those are, with everything inside of them.
    pub(crate) fn leaving(&self) -> impl Fn(EntityId) -> bool {
        let mut removed = self.removed.clone();
        removed.sort();
        move |id| {
            let mut around = core::iter::once(id).chain(self.parents(id));
            self.get(id).is_some() && around.any(|id| removed.binary_search(&id).is_ok())
        }
    }

    pub fn get(&self, id: EntityId) -> Option<&Object> {
        self.pool.get(id)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Object> {
        self.pool.get_mut(id)
    }

    /// Every object, but not those that are [away](Objects::is_away).
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &Object)> {
        self.pool.iter().filter(|(id, _)| !self.is_marked(*id))
    }

    /// Every object, also those that are away.
    pub fn iter_all(&self) -> impl Iterator<Item = (EntityId, &Object)> {
        self.pool.iter()
    }

    /// Whether an object of a level in regions is put away with its region. It has no
    /// components meanwhile, but its ID stays what it is, and it comes back with them.
    pub fn is_away(&self, id: EntityId) -> bool {
        self.get(id).is_some() && self.is_marked(id)
    }

    fn is_marked(&self, id: EntityId) -> bool {
        let (word, bit) = crate::resting::place_of(id);
        self.away.get(word).is_some_and(|word| word & bit != 0)
    }

    pub(crate) fn set_away(&mut self, id: EntityId, is_away: bool) {
        let (word, bit) = crate::resting::place_of(id);
        if is_away {
            self.away.resize(self.away.len().max(word + 1), 0);
            self.away[word] |= bit;
        } else if let Some(word) = self.away.get_mut(word) {
            *word &= !bit;
            while self.away.last() == Some(&0) {
                self.away.pop();
            }
        }
    }

    /// The name, or nothing if the object is gone.
    pub fn name(&self, id: EntityId) -> &str {
        self.get(id).map_or("", |object| object.name.as_str())
    }

    /// The first object with this name.
    pub fn find(&self, name: &str) -> Option<EntityId> {
        self.iter().find(|(_, object)| object.name == name).map(|(id, _)| id)
    }

    /// The object with this id in the main scene.
    pub fn from_scene(&self, scene_id: u32) -> Option<EntityId> {
        let is_it = |object: &Object| object.scene_id == Some(scene_id) && object.part_of.is_none();
        self.iter().find(|(_, object)| is_it(object)).map(|(id, _)| id)
    }

    /// The object that has all objects of the level inside of it. It has the name of
    /// the scene.
    pub fn level(&self) -> Option<EntityId> {
        self.level.filter(|level| self.get(*level).is_some())
    }

    pub(crate) fn set_level(&mut self, level: EntityId) {
        self.level = Some(level);
    }

    /// Whether an object is a part of the main scene, or inside of a part of it.
    fn is_in_main(&self, id: EntityId) -> bool {
        let outermost = self.parents(id).last().unwrap_or(id);
        let object = self.get(outermost);
        object.is_some_and(|object| object.scene_id.is_some() && object.part_of.is_none())
    }

    /// Also leaves what `stays` names, with everything inside of it.
    pub(crate) fn remove_all_but_main(&mut self, stays: impl Fn(EntityId) -> bool) {
        let stays = |id| core::iter::once(id).chain(self.parents(id)).any(&stays);
        let ids = self.iter_all().map(|(id, _)| id);
        let ids = ids.filter(|id| !self.is_in_main(*id) && !stays(*id));
        let ids: Vec<EntityId> = ids.collect();
        self.removed.extend(ids);
    }

    /// Looks up IDs in this scene from now on. Returns the one before.
    pub(crate) fn know(&mut self, objects: Known) -> Known {
        core::mem::replace(&mut self.known, objects)
    }

    /// The object with this id in the scene that is being added.
    pub(crate) fn known(&self, scene_id: u32) -> Option<EntityId> {
        if self.known.is_empty() {
            return self.from_scene(scene_id);
        }
        self.known.get(scene_id)
    }

    /// The objects around this one, from the closest to the outermost.
    pub fn parents(&self, id: EntityId) -> impl Iterator<Item = EntityId> {
        let parent = |id: EntityId| self.get(id)?.parent;
        let parents = core::iter::successors(parent(id), move |id| parent(*id));
        // Rules could put an object inside itself, which must not go on forever.
        (0..self.pool.count()).zip(parents).map(|(_, parent)| parent)
    }

    /// The objects directly inside of this one, in the order of their IDs, without those
    /// that are [away](Objects::is_away). The first call looks at all objects, and later
    /// ones only at what has changed.
    pub fn children(&mut self, id: EntityId) -> Vec<EntityId> {
        self.note_children();
        let inside = self.children.iter().flat_map(|known| known.inside.get(&id)).flatten();
        inside.copied().filter(|child| !self.is_marked(*child)).collect()
    }

    fn note_children(&mut self) {
        let known = self.children.get_or_insert_with(Children::default);
        let mut changed = Vec::new();
        let noted = self.pool.noted(&known.watch);
        if !noted.is_some_and(|noted| noted.take(|index| changed.push(index))) {
            self.pool.watch(&known.watch);
            (known.inside, known.noted) = Default::default();
            changed = (0..self.pool.places()).collect();
        }
        changed.into_iter().for_each(|index| known.look_at(index, &self.pool));
    }

    /// Where an object is in the world, including every object it is inside of.
    pub fn place(&self, places: &Table<Place>, id: EntityId) -> Place {
        let own = places.get(id).cloned().unwrap_or_default();
        self.place_in(places, id, own)
    }

    /// Where an object is as seen from another one that it is inside of.
    pub(crate) fn place_within(
        &self,
        places: &Table<Place>,
        id: EntityId,
        outer: EntityId,
    ) -> Place {
        let around = core::iter::once(id).chain(self.parents(id));
        let around = around.take_while(|id| *id != outer).filter_map(|id| places.get(id));
        around.fold(Place::default(), |inner, outer| outer.of(&inner))
    }

    /// What the place of an object is relative to: that of everything around it.
    pub fn place_around(&self, places: &Table<Place>, id: EntityId) -> Place {
        self.place_in(places, id, Place::default())
    }

    fn place_in(&self, places: &Table<Place>, id: EntityId, own: Place) -> Place {
        self.parents(id).filter_map(|id| places.get(id)).fold(own, |inner, outer| outer.of(&inner))
    }

    /// Notes from now on which objects are new, gone or maybe inside of another one than now.
    pub(crate) fn watch(&mut self, watch: &Watch) {
        self.pool.watch(watch);
    }

    /// The same as [`Table::at_index`].
    pub(crate) fn at_index(&self, index: u32) -> Option<(EntityId, &Object)> {
        self.pool.at_index(index)
    }

    /// The same as [`Table::noted`].
    pub(crate) fn noted(&self, watch: &Watch) -> Option<&Changes> {
        self.pool.noted(watch)
    }

    /// The same as [`Pool::places`].
    pub(crate) fn places(&self) -> u32 {
        self.pool.places()
    }

    /// The same as [`Table::changes`].
    pub(crate) fn changes(&self, watch: &Watch) -> Option<&Changes> {
        self.pool.changes(watch)
    }

    /// Objects that rules add from now on never get an ID from `old`.
    pub(crate) fn continue_after(&mut self, old: &Objects) {
        self.pool.continue_after(&old.pool);
    }

    /// Carries out the removals. Returns whether anything is gone.
    ///
    /// The last removed one goes first, then everything inside of it, then the one
    /// removed before. This decides which slot is used again first.
    pub(crate) fn clean_up(&mut self) -> bool {
        // Searching all objects for what is inside of a removed one is quick for a few
        // removals, but takes too long for thousands of them. Past this many, an index
        // is made once, which pays off only then.
        const SEARCHES: u32 = 32;
        let mut removed = core::mem::take(&mut self.removed);
        let mut gone: u32 = 0;
        let mut index = None;
        while let Some(id) = removed.pop() {
            if self.pool.remove(id).is_none() {
                continue;
            }
            // Whoever comes to this place in the pool next is not away.
            self.set_away(id, false);
            gone += 1;
            if gone <= SEARCHES {
                self.search_inside(id, &mut removed);
            } else {
                let index = index.get_or_insert_with(|| self.by_parent());
                let start = index.partition_point(|(parent, _)| *parent < id);
                let inside = index[start..].iter().take_while(|(parent, _)| *parent == id);
                // Some may be gone by now. Nothing happens when their turn comes.
                removed.extend(inside.map(|(_, child)| *child));
            }
        }
        gone > 0
    }

    /// Adds what is inside of `id`, found by looking at all objects. It is a function of
    /// its own because its loop was slower as a part of the larger one.
    #[inline(never)]
    fn search_inside(&self, id: EntityId, found: &mut Vec<EntityId>) {
        let inside = self.iter_all().filter(|(_, object)| object.parent == Some(id));
        found.extend(inside.map(|(id, _)| id));
    }

    /// Every object that is inside of another one, as that one and itself. Sorted, so
    /// that those inside of the same one are next to each other, in the order of
    /// their IDs, which is the order in which `iter` finds them.
    fn by_parent(&self) -> Vec<(EntityId, EntityId)> {
        let inside = self.iter_all().filter_map(|(id, object)| Some((object.parent?, id)));
        let mut inside: Vec<(EntityId, EntityId)> = inside.collect();
        inside.sort();
        inside
    }
}

/// Lines that rules wrote during the current tick, for the person who makes the
/// game.
#[derive(Clone, Default)]
pub struct Log {
    pub(crate) lines: Vec<String>,
}
hash_fields!(Log { lines });

impl Rebuild for Log {
    fn rebuilt(&self) -> Log {
        Log { lines: self.lines.clone() }
    }
}

impl Log {
    /// The editor shows the line together with the tick.
    pub fn write(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::*;

    /// Removing as simply as it can be written: all objects are searched each time.
    fn plain_clean_up(objects: &mut Objects) -> bool {
        let mut removed = core::mem::take(&mut objects.removed);
        let mut any = false;
        while let Some(id) = removed.pop() {
            if objects.pool.remove(id).is_some() {
                any = true;
                let inside = objects.iter().filter(|(_, object)| object.parent == Some(id));
                removed.extend(inside.map(|(id, _)| id));
            }
        }
        any
    }

    fn hash(objects: &Objects) -> u64 {
        let mut hasher = StateHasher::default();
        objects.hash_into(&mut hasher);
        hasher.finish()
    }

    fn pick(rng: &mut Rng, ids: &[EntityId]) -> EntityId {
        let index = rng.below(ids.len() as u32);
        *ids.iter().zip(0..).find(|(_, at)| *at == index).expect("there is one").0
    }

    /// Adds objects, most of them inside of others: deep chains, wide groups and, with
    /// `any`, objects that are gone.
    fn add_some(objects: &mut Objects, rng: &mut Rng, any: &mut Vec<EntityId>, count: u32) {
        for _ in 0..count {
            let id = objects.add("");
            let parent = match rng.below(8) {
                0 => None,
                1..=3 => any.last().copied(),
                4 => any.first().copied(),
                _ if any.is_empty() => None,
                _ => Some(pick(rng, any)),
            };
            objects.get_mut(id).unwrap().parent = parent;
            any.push(id);
        }
        // Some go around in a circle, also with themselves alone.
        for _ in 0..rng.below(4) {
            if !any.is_empty() {
                let (id, parent) = (pick(rng, any), pick(rng, any));
                if let Some(object) = objects.get_mut(id) {
                    object.parent = Some(if rng.below(4) == 0 { id } else { parent });
                }
            }
        }
    }

    #[test]
    fn many_removals_free_the_slots_in_the_same_order_as_a_search_of_all_objects() {
        let mut long_rounds = 0;
        for seed in 0..500 {
            let mut rng = Rng::new(seed, 0);
            let mut objects = Objects::new();
            // Every ID there ever was, so that old ones are removed and are parents too.
            let mut any = Vec::new();
            // As the systems of a few ticks: each one removes and adds, and then the
            // next one uses the freed slots.
            for round in 0..6 {
                let count = rng.below(120);
                add_some(&mut objects, &mut rng, &mut any, count);
                if any.is_empty() {
                    continue;
                }
                // In any order, so a child goes before or after what it is in, and
                // some go twice.
                for _ in 0..rng.below(150) {
                    let id = pick(&mut rng, &any);
                    objects.remove(id);
                    if rng.below(8) == 0 {
                        objects.remove(id);
                    }
                }
                let count = rng.below(10);
                add_some(&mut objects, &mut rng, &mut any, count);

                let mut plain = objects.clone();
                let before = objects.pool.count();
                assert_eq!(objects.clean_up(), plain_clean_up(&mut plain));
                long_rounds += u32::from(before - objects.pool.count() > 32);
                assert_eq!(hash(&objects), hash(&plain), "seed {seed}, round {round}");
            }
        }
        assert!(long_rounds > 1000, "the index is hardly used: {long_rounds}");
    }

    #[test]
    fn children_are_what_a_look_at_all_objects_finds() {
        let mut rng = Rng::new(21, 0);
        let mut objects = Objects::new();
        let mut any = Vec::new();
        for round in 0..2000 {
            let count = rng.below(3);
            add_some(&mut objects, &mut rng, &mut any, count);
            if !any.is_empty() && rng.below(3) == 0 {
                objects.remove(pick(&mut rng, &any));
                objects.clean_up();
            }
            if !any.is_empty() && rng.below(20) == 0 {
                objects.set_away(pick(&mut rng, &any), rng.below(2) == 0);
            }
            if rng.below(300) == 0 {
                // A clone notes nothing yet, so it looks at everything once more.
                objects = objects.clone();
            }
            if any.is_empty() || rng.below(2) == 0 {
                continue;
            }
            let around = pick(&mut rng, &any);
            let inside = objects.iter().filter(|(_, object)| object.parent == Some(around));
            let expected: Vec<EntityId> = inside.map(|(id, _)| id).collect();
            assert_eq!(objects.children(around), expected, "round {round}");
        }
    }
}
