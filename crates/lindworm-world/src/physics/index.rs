//! Lets [`near`](super::near) look at a few colliders and not at all of them.
//!
//! The index is only there to save time. It is not a part of the state, a copy of a world
//! begins without it, and `near` gives the same answers with it, without it, and however
//! old it is. For this, it only ever says which colliders may be near. `near` then looks at
//! each of them the way they are now.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use lindworm_sim::{Changes, EntityId, Table, Watch};

use super::areas::{Area, Areas};
use super::near::reach_at_most;
use super::still::Still;
use crate::rebuild::Rebuild;
use crate::{Blocks, Collider, Objects, Place};

/// With fewer colliders than this, it is quicker to look at all of them.
const FEW: u32 = 64;

/// Making the index takes about as long as looking at each collider this many times.
const EFFORT: u32 = 8;

/// Finds the colliders around a place, if it was worth the time to prepare for that.
#[derive(Default)]
pub struct Index {
    made: Option<Made>,
    /// The systems that ask what is near, and about how often in a tick.
    askers: Vec<(&'static str, u32)>,
    /// How often somebody asked since the last system began. `near` only has a shared world,
    /// so this is the one thing that it can change there. An atomic number keeps it possible
    /// to share a world between threads. No answer depends on it.
    asked: AtomicU32,
    /// What physics knows about colliders that stand still.
    pub(super) still: Still,
}

impl Clone for Index {
    /// A copy of a world is most often only kept, so it has to be small and quick to make.
    fn clone(&self) -> Index {
        Index::default()
    }
}

/// A new one knows nothing about the world, and has to see again who asks.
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
    /// Makes the index, if this system will most likely save time with it.
    pub fn begin_system(self, name: &str) {
        let Indexed { objects, place, collider, index } = self;
        let asker = index.askers.iter().find(|(asker, _)| *asker == name);
        // With fewer questions than this, no number of colliders is worth the effort.
        let Some((_, times)) = asker.filter(|(_, times)| *times > EFFORT) else { return };
        let count = collider.iter().count() as u32;
        let world = Known { objects, place, collider };
        // How many colliders each question would have to look at without need.
        let unsure = match index.made.as_ref().and_then(|made| made.changed(world)) {
            Some(changed) => changed.colliders().len() as u32,
            None => count,
        };
        let effort = u64::from(EFFORT) * u64::from(count);
        if count < FEW || u64::from(*times) * u64::from(unsure) <= effort {
            return;
        }
        let made = Made::new(world);
        objects.watch(&made.watch);
        place.watch(&made.watch);
        collider.watch(&made.watch);
        index.made = Some(made);
    }
}

impl Index {
    /// Forgets the questions that bots and checks asked between two ticks.
    pub fn begin_tick(&mut self) {
        *self.asked.get_mut() = 0;
    }

    /// Notes how often the system asked.
    pub fn end_system(&mut self, name: &'static str) {
        let asked = core::mem::take(self.asked.get_mut());
        match self.askers.iter_mut().find(|(asker, _)| *asker == name) {
            // Some rules only ask in every tenth tick, or so. The index has to be there when
            // they do, so the number goes down slowly.
            Some((_, times)) => *times = asked.max(*times - times.div_ceil(8)),
            None if asked > 0 => self.askers.push((name, asked)),
            None => {}
        }
    }

    pub(super) fn note_question(&self) {
        self.asked.fetch_add(1, Ordering::Relaxed);
    }

    /// The colliders that may be in an area, some of them twice. Nothing if it could be any
    /// of them, or if there are so many that it is quicker to look at all of them in order.
    pub(super) fn maybe_in(&self, area: Area, blocks: &Blocks) -> Option<Vec<EntityId>> {
        let Blocks { objects, place, collider, .. } = *blocks;
        let made = self.made.as_ref()?;
        let mut found = made.changed(Known { objects, place, collider })?.colliders();
        found.extend(&made.strange);
        found.extend(made.areas.meeting(area));
        (found.len() as u32 <= made.count / 2).then_some(found)
    }
}

/// What decides where a collider is.
#[derive(Clone, Copy)]
struct Known<'a> {
    objects: &'a Objects,
    place: &'a Table<Place>,
    collider: &'a Table<Collider>,
}

/// The index, as it was when it was made.
struct Made {
    /// For the changes since then.
    watch: Watch,
    /// How many colliders there were.
    count: u32,
    areas: Areas,
    /// What is directly inside of an object. Only objects are here that have a collider, or
    /// something with a collider further inside.
    inside: Table<Vec<EntityId>>,
    /// Colliders inside of themselves, or of something that is gone. They can move without a
    /// change of any object around them, so they may always be anywhere.
    strange: Vec<EntityId>,
}

impl Made {
    fn new(world: Known) -> Made {
        let Known { objects, place, collider } = world;
        let mut areas = Vec::new();
        let mut inside = Table::new();
        let mut strange = Vec::new();
        for (id, collider) in collider.iter() {
            let outermost = objects.parents(id).last().unwrap_or(id);
            if objects.get(outermost).is_none_or(|object| object.parent.is_some()) {
                strange.push(id);
                continue;
            }
            put_inside(&mut inside, objects, id);
            let place = objects.place(place, id);
            let area = Area::around(place.position.into(), reach_at_most(collider, &place));
            areas.push((place.position, area, id));
        }
        let count = (areas.len() + strange.len()) as u32;
        Made { watch: Watch::default(), count, areas: Areas::new(areas), inside, strange }
    }

    /// What changed since the index was made. Nothing if that is not known, for example
    /// because a rule put another table in place of the old one.
    fn changed<'a>(&'a self, world: Known<'a>) -> Option<Changed<'a>> {
        let changes = [
            world.objects.changes(&self.watch)?,
            world.place.changes(&self.watch)?,
            world.collider.changes(&self.watch)?,
        ];
        Some(Changed { changes, inside: &self.inside, collider: world.collider })
    }
}

/// Notes what is inside of what, from an object to the outermost one around it.
fn put_inside(inside: &mut Table<Vec<EntityId>>, objects: &Objects, id: EntityId) {
    // If something is noted to be inside of it, then so is where it is itself.
    if inside.has(id) {
        return;
    }
    let mut inner = id;
    for outer in objects.parents(id) {
        if let Some(others) = inside.get_mut(outer) {
            others.push(inner);
            return;
        }
        inside.set(outer, Vec::from([inner]));
        inner = outer;
    }
}

/// What changed since the index was made, by places in the pool.
struct Changed<'a> {
    changes: [&'a Changes; 3],
    inside: &'a Table<Vec<EntityId>>,
    collider: &'a Table<Collider>,
}

impl Changed<'_> {
    fn has(&self, index: u32) -> bool {
        self.changes.iter().any(|changes| changes.has(index))
    }

    /// Every collider that may be somewhere else than before, or have another form.
    fn colliders(&self) -> Vec<EntityId> {
        let mut found = Vec::new();
        let words = self.changes.iter().map(|changes| changes.words()).max().unwrap_or(0);
        for word in 0..words {
            let mut bits = self.changes.iter().fold(0, |bits, changes| bits | changes.word(word));
            while bits != 0 {
                self.add_all_at(64 * word + bits.trailing_zeros(), &mut found);
                // Without the lowest one.
                bits &= bits - 1;
            }
        }
        found
    }

    /// Adds the collider at a place in the pool, and all that move along with it.
    ///
    /// Something that was put into another object since then has changed itself, so it is
    /// enough to know what was inside when the index was made. What is inside and changed as
    /// well has its own turn, together with all that is inside of it.
    fn add_all_at(&self, index: u32, found: &mut Vec<EntityId>) {
        found.extend(self.collider.at_index(index).map(|(id, _)| id));
        let Some((_, inside)) = self.inside.at_index(index) else { return };
        let mut waiting = inside.clone();
        while let Some(id) = waiting.pop() {
            if self.has(id.index()) {
                continue;
            }
            if self.collider.has(id) {
                found.push(id);
            }
            waiting.extend(self.inside.get(id).into_iter().flatten());
        }
    }
}
