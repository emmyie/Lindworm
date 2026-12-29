//! Lets [`near`](super::near) look at a few colliders and not at all of them.
//!
//! The index is only there to save time. It is not a part of the state, a copy of a world
//! begins without it, and `near` gives the same answers with it and without it. For this, it
//! only ever says which colliders may be near. `near` then looks at each of them the way they
//! are now.
//!
//! Rules often ask and change something in turn, thousands of times. So each question first
//! takes over what changed since the one before. `near` only has a shared world, so the index
//! is made of atomic numbers, with a lock around them for two threads that ask at once.

use alloc::vec::Vec;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use lindworm_sim::{EntityId, Table, Watch};

use super::area::Area;
use super::lists::{Family, Lists};
use super::near::reach_at_most;
use super::still::Still;
use crate::rebuild::Rebuild;
use crate::{Blocks, Collider, Objects, Place};

/// With fewer objects than this, it is quicker to look at all of them.
const FEW: u32 = 64;

/// There is room for at least this many more objects than there are when a system begins, for
/// one that builds a level and asks for a free place each time. It takes 0.4 MB.
const MORE: u32 = 4096;

/// After this many ticks without any question, the memory is given back. It is ten seconds.
const PATIENCE: u32 = 600;

/// Nobody has taken over the changes since the world is shared.
const NOT_YET: u8 = 0;
const CURRENT: u8 = 1;
/// It is quicker to look at all colliders, or there is no other way.
const UNUSABLE: u8 = 2;

/// Finds the colliders around a place.
#[derive(Default)]
pub struct Index {
    nearby: Option<Nearby>,
    /// For how many ticks nobody has asked. A copy goes on from this, because it most likely has
    /// the same rules.
    quiet: u32,
    is_asked: AtomicBool,
    /// Set while the world is only read, by many threads at once. Then the first question takes
    /// over what changed, and all later ones search without the lock. It says how far that is.
    shared: Option<AtomicU8>,
    /// What physics knows about colliders that stand still.
    pub(super) still: Still,
}

impl Clone for Index {
    /// A copy of a world is most often only kept, so it has to be small and quick to make.
    fn clone(&self) -> Index {
        Index { quiet: self.quiet, ..Index::default() }
    }
}

/// A new one knows nothing about the world, and has to see again whether somebody asks.
impl Rebuild for Index {
    fn rebuilt(&self) -> Index {
        Index::default()
    }
}

/// What the index is made from. They can be changed here because they have to note their
/// changes from then on.
pub struct Indexed<'a> {
    pub objects: &'a mut Objects,
    pub place: &'a mut Table<Place>,
    pub collider: &'a mut Table<Collider>,
    pub index: &'a mut Index,
}

impl Indexed<'_> {
    /// Makes sure that there is room for all objects. Call it before every system, because
    /// nothing can grow while one runs.
    pub fn begin_system(self) {
        let Indexed { objects, place, collider, index } = self;
        let count = objects.places().max(place.places()).max(collider.places());
        if index.quiet >= PATIENCE && !*index.is_asked.get_mut() {
            index.nearby = None;
            return;
        }
        let is_known = |watch: &Watch| {
            let (place, collider) = (place.noted(watch), collider.noted(watch));
            objects.noted(watch).is_some() && place.is_some() && collider.is_some()
        };
        let old = index.nearby.take().filter(|nearby| nearby.room >= count);
        let nearby = match old {
            Some(nearby) if is_known(&nearby.watch) => {
                index.nearby = Some(nearby);
                return;
            }
            // A rule put another table in the place of an old one.
            Some(nearby) => Nearby { is_new: AtomicBool::new(true), ..nearby },
            None => Nearby::new(count + MORE.max(count / 4)),
        };
        objects.watch(&nearby.watch);
        place.watch(&nearby.watch);
        collider.watch(&nearby.watch);
        index.nearby = Some(nearby);
    }
}

impl Index {
    pub fn begin_tick(&mut self) {
        let is_asked = core::mem::take(self.is_asked.get_mut());
        self.quiet = if is_asked { 0 } else { self.quiet.saturating_add(1) };
    }

    /// Says that from now on the world is only read, or that this is over.
    pub fn share(&mut self, is_shared: bool) {
        self.shared = is_shared.then(AtomicU8::default);
    }

    /// Brings the index up to date. Returns a lock if other threads could change it while it is
    /// searched, and nothing at all if it cannot be used.
    fn current<'a>(&self, nearby: &'a Nearby, blocks: &Blocks) -> Option<Option<Lock<'a>>> {
        let Some(shared) = &self.shared else {
            let lock = Lock::wait_for(&nearby.lock);
            nearby.take_over(blocks)?;
            return Some(Some(lock));
        };
        if shared.load(Ordering::Acquire) == NOT_YET {
            let _lock = Lock::wait_for(&nearby.lock);
            if shared.load(Ordering::Relaxed) == NOT_YET {
                let is_usable = nearby.take_over(blocks).is_some();
                let now = if is_usable { CURRENT } else { UNUSABLE };
                shared.store(now, Ordering::Release);
            }
        }
        // Acquire pairs with the Release store above: if this reads CURRENT, all writes
        // to the nearby index that happened before the store are visible here.
        (shared.load(Ordering::Acquire) == CURRENT).then_some(None)
    }

    #[cfg(test)]
    pub(super) fn has_room(&self) -> bool {
        self.nearby.is_some()
    }

    /// The colliders that may be in one of these areas, in the order of their places in the
    /// pool. Nothing if it could be any of them, or if it is quicker to look at all.
    pub(super) fn maybe_in(
        &self,
        areas: impl Iterator<Item = Area>,
        blocks: &Blocks,
    ) -> Option<Vec<EntityId>> {
        // Only to read is quicker, if this is one of many questions.
        if !self.is_asked.load(Ordering::Relaxed) {
            self.is_asked.store(true, Ordering::Relaxed);
        }
        let nearby = self.nearby.as_ref()?;
        let mut found = Vec::new();
        {
            let _lock = self.current(nearby, blocks)?;
            for area in areas {
                nearby.lists.meeting(&area, |index| found.push(index)).then_some(())?;
            }
        }
        found.sort();
        found.dedup();
        let colliders = found.into_iter().filter_map(|index| blocks.collider.at_index(index));
        Some(colliders.map(|(id, _)| id).collect())
    }
}

/// Where all colliders were at the last question.
struct Nearby {
    /// For the changes since then.
    watch: Watch,
    /// Whether it has to look at everything once, because it cannot know the changes.
    is_new: AtomicBool,
    lock: AtomicBool,
    /// There is only room for objects with a lower place in the pool.
    room: u32,
    lists: Lists,
    family: Family,
}

impl Nearby {
    fn new(room: u32) -> Nearby {
        Nearby {
            watch: Watch::default(),
            is_new: AtomicBool::new(true),
            lock: AtomicBool::new(false),
            room,
            lists: Lists::new(room),
            family: Family::new(room),
        }
    }

    /// Takes over what changed since the last time. Nothing if it is quicker without, or if this
    /// is not possible before the next system.
    fn take_over(&self, world: &Blocks) -> Option<()> {
        let Blocks { objects, place, collider, .. } = *world;
        let changes =
            [objects.noted(&self.watch)?, place.noted(&self.watch)?, collider.noted(&self.watch)?];
        let count = objects.places().max(place.places()).max(collider.places());
        if count < FEW || count > self.room {
            return None;
        }
        let mut changed = Vec::new();
        let mut is_known = !self.is_new.swap(false, Ordering::Relaxed);
        for changes in changes {
            is_known &= changes.take(|index| changed.push(index));
        }
        if !is_known {
            changed = (0..count).collect();
        }
        for index in &changed {
            let outer = objects.at_index(*index).and_then(|(_, object)| object.parent);
            self.family.put(*index, outer.map(EntityId::index).filter(|outer| *outer < count));
        }
        for index in changed {
            self.family.with_inner(index, |index| self.put(index, world));
        }
        Some(())
    }

    fn put(&self, index: u32, world: &Blocks) {
        let Blocks { objects, place, collider, .. } = *world;
        let Some((id, own)) = collider.at_index(index) else {
            self.lists.take_out(index);
            return;
        };
        // What is inside of itself, or of something that is gone, can be somewhere else without
        // a change of any object around it.
        let outermost = objects.parents(id).last().unwrap_or(id);
        if objects.get(outermost).is_none_or(|object| object.parent.is_some()) {
            self.lists.put(index, None);
            return;
        }
        let place = objects.place(place, id);
        let middle = own.placed(&place).position;
        let area = Area::around(middle.into(), reach_at_most(own, &place));
        self.lists.put(index, Some(&area));
    }
}

/// Keeps other threads out until it is dropped.
struct Lock<'a>(&'a AtomicBool);

impl Lock<'_> {
    fn wait_for(is_taken: &AtomicBool) -> Lock<'_> {
        while is_taken.swap(true, Ordering::Acquire) {
            spin_loop();
        }
        Lock(is_taken)
    }
}

impl Drop for Lock<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
