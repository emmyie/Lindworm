//! Knows what is inside of which object, without going through all of them in every tick.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Table, Watch};

use super::list::{List, Marks};
use crate::Objects;

/// What is directly inside of each object, the way it was when somebody last asked.
#[derive(Default, Clone)]
pub struct Inside {
    /// The object around each one that is inside of another, and its place in the list there.
    outer: Table<(EntityId, u32)>,
    inner: Table<List<EntityId>>,
}

impl Inside {
    pub fn new(objects: &Objects) -> Inside {
        let mut inside = Inside::default();
        for (id, object) in objects.iter() {
            if let Some(outer) = object.parent {
                inside.put(id, outer);
            }
        }
        inside
    }

    /// Takes over what changed, and marks everything that may be somewhere else because of
    /// that: what `changed`, and all that is inside of it. Nothing, if it is not known which
    /// objects changed.
    pub fn follow(&mut self, objects: &Objects, watch: &Watch, changed: Marks) -> Option<Marks> {
        let changes = objects.changes(watch)?;
        let words = (0..changes.words()).filter(|word| changes.word(*word) != 0);
        for index in words.flat_map(|word| 64 * word..64 * (word + 1)) {
            if changes.has(index) {
                self.look_at(index, objects);
            }
        }
        // What was inside of an object that is gone went with it, and so it changed as well.
        let mut open: Vec<EntityId> = Vec::new();
        let changes = (0..64 * changes.words()).filter(|index| changes.has(*index));
        let mut found = Marks::default();
        for index in changed.iter().chain(changes) {
            if found.add(index) {
                open.extend(self.inner_at(index));
            }
        }
        while let Some(id) = open.pop() {
            if found.add(id.index()) {
                open.extend(self.inner_at(id.index()));
            }
        }
        Some(found)
    }

    fn inner_at(&self, index: u32) -> impl Iterator<Item = EntityId> {
        self.inner.at_index(index).into_iter().flat_map(|(_, inner)| inner.iter()).copied()
    }

    fn look_at(&mut self, index: u32, objects: &Objects) {
        let now = objects.at_index(index);
        let old = self.outer.at_index(index).map(|(id, (outer, _))| (id, *outer));
        let new = now.and_then(|(id, object)| Some((id, object.parent?)));
        if old != new {
            if let Some((id, _)) = old {
                self.take_out(id);
            }
            if let Some((id, outer)) = new {
                self.put(id, outer);
            }
        }
        let known = self.inner.at_index(index).map(|(id, _)| id);
        if let Some(gone) = known.filter(|known| now.is_none_or(|(id, _)| id != *known)) {
            self.inner.remove(gone);
        }
    }

    fn put(&mut self, id: EntityId, outer: EntityId) {
        if !self.inner.has(outer) {
            self.inner.set(outer, List::new());
        }
        // Nothing, if `outer` is older than what has its place now.
        let Some(others) = self.inner.get_mut(outer) else { return };
        self.outer.set(id, (outer, others.push(id)));
    }

    fn take_out(&mut self, id: EntityId) {
        let Some((outer, place)) = self.outer.remove(id) else { return };
        // The list may be gone together with the object that it belonged to.
        let Some(others) = self.inner.get_mut(outer) else { return };
        let Some(last) = others.pop().filter(|last| *last != id) else { return };
        others[place] = last;
        if let Some((_, known)) = self.outer.get_mut(last) {
            *known = place;
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use lindworm_sim::Rng;

    use super::super::list::one_of;
    use super::*;

    /// All that is in one of these places, or inside of what is there.
    fn expected(objects: &Objects, starts: &[u32]) -> Vec<u32> {
        let is_in = |id: EntityId| {
            let mut around = core::iter::once(id).chain(objects.parents(id));
            around.any(|id| starts.contains(&id.index()) && objects.get(id).is_some())
        };
        objects.iter().map(|(id, _)| id).filter(|id| is_in(*id)).map(EntityId::index).collect()
    }

    #[test]
    fn it_marks_all_that_is_inside_of_what_changed() {
        let mut random = Rng::new(9, 0);
        let mut objects = Objects::new();
        let mut inside = Inside::new(&objects);
        let watch = Watch::default();
        objects.watch(&watch);
        let mut most = 0;
        for round in 0..3000_u32 {
            let ids: Vec<EntityId> = objects.iter().map(|(id, _)| id).collect();
            let pick = |random: &mut Rng| one_of(random, &ids);
            let mut touched = Vec::new();
            for _ in 0..random.below(4) {
                let (one, other) = (pick(&mut random), pick(&mut random));
                match (random.below(8), one) {
                    (0..4, _) if round % 600 < 400 => {
                        let id = objects.add("it");
                        objects.get_mut(id).unwrap().parent = other;
                        touched.push(id.index());
                    }
                    (4 | 5, Some(id)) => {
                        // Never into itself, which would make a ring.
                        let is_ring = |other: EntityId| {
                            other == id || objects.parents(other).any(|outer| outer == id)
                        };
                        let outer = other.filter(|other| !is_ring(*other));
                        let Some(object) = objects.get_mut(id) else { continue };
                        object.parent = outer;
                        touched.push(id.index());
                    }
                    (_, Some(id)) if random.below(2) == 0 => {
                        objects.remove(id);
                        objects.clean_up();
                    }
                    _ => {}
                }
            }
            // Something that did not change, but moved.
            let moved = pick(&mut random).filter(|id| objects.get(*id).is_some());
            let mut marks = Marks::default();
            moved.into_iter().for_each(|id| _ = marks.add(id.index()));
            touched.extend(moved.map(|id| id.index()));
            let found = inside.follow(&objects, &watch, marks).unwrap();
            objects.watch(&watch);
            for index in expected(&objects, &touched) {
                assert!(found.has(index), "{index} in round {round}");
            }
            most = most.max(found.iter().count());

            // As if it were made anew.
            let sorted = |inside: &Inside| -> Vec<_> {
                // Nobody asks what is inside of an object that is gone.
                let known = inside.inner.iter().filter(|(id, _)| objects.get(*id).is_some());
                let pairs = known.flat_map(|(id, list)| list.iter().map(move |inner| (id, *inner)));
                let mut pairs: Vec<_> = pairs.collect();
                pairs.sort();
                pairs
            };
            assert_eq!(sorted(&inside), sorted(&Inside::new(&objects)), "round {round}");
        }
        assert!(most > 20, "only {most}");
    }

    #[test]
    fn what_was_inside_of_something_that_is_gone_is_marked_too() {
        let mut objects = Objects::new();
        let (outer, inner) = (objects.add("outer"), objects.add("inner"));
        objects.get_mut(inner).unwrap().parent = Some(outer);
        let mut inside = Inside::new(&objects);
        let watch = Watch::default();
        objects.watch(&watch);
        objects.remove(outer);
        objects.clean_up();
        let found = inside.follow(&objects, &watch, Marks::default()).unwrap();
        assert_eq!(found.iter().collect::<Vec<_>>(), vec![0, 1]);
        assert!(Inside::default().follow(&objects, &Watch::default(), Marks::default()).is_none());
    }
}
