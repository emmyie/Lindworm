//! The list of objects goes from a game to the editor in full only once, like maps. After that,
//! only the objects that are new or changed go, and the IDs of those that are gone, so that a
//! level with many objects costs little while they stay as they are. The game packs each list,
//! and the editor puts it together again. Both lists are in the order of the places in the pool.

use std::iter::Peekable;
use std::mem::take;
use std::slice::Iter;
use std::sync::Arc;
use std::vec::IntoIter;

use lindworm_world::EntityId;

use crate::ObjectInfo;

/// An object as the game has it, before anything of it is copied.
pub struct Listing<'a> {
    pub id: u64,
    pub scene_id: Option<u32>,
    pub part_of: Option<u64>,
    pub name: &'a str,
    pub parent: Option<u64>,
    pub far_away: bool,
}

impl Listing<'_> {
    fn is(&self, info: &ObjectInfo) -> bool {
        let ObjectInfo { id, scene_id, part_of, name, parent, far_away } = info;
        (self.id, self.scene_id, self.part_of, self.parent) == (*id, *scene_id, *part_of, *parent)
            && (self.name, self.far_away) == (name.as_str(), *far_away)
    }

    fn to_info(&self) -> ObjectInfo {
        let Listing { id, scene_id, part_of, name, parent, far_away } = *self;
        ObjectInfo { id, scene_id, part_of, name: name.to_owned(), parent, far_away }
    }
}

/// The list as it was last sent or received.
#[derive(Default)]
pub struct Listed(Arc<Vec<ObjectInfo>>);

fn place(id: u64) -> u32 {
    EntityId::from_bits(id).index()
}

/// Those of the last list whose places come before this one.
fn before(last: &mut Peekable<IntoIter<ObjectInfo>>, id: u64) -> Option<ObjectInfo> {
    last.next_if(|old| place(old.id) < place(id))
}

impl Listed {
    /// Returns what has to be sent: the objects that are new or changed, and the IDs of those
    /// that are gone.
    pub fn pack<'a>(
        &mut self,
        now: impl Iterator<Item = Listing<'a>>,
    ) -> (Vec<ObjectInfo>, Vec<u64>) {
        let mut last = Arc::unwrap_or_clone(take(&mut self.0)).into_iter().peekable();
        let (mut all, mut changed, mut gone) = (Vec::new(), Vec::new(), Vec::new());
        for object in now {
            while let Some(old) = before(&mut last, object.id) {
                gone.push(old.id);
            }
            match last.next_if(|old| place(old.id) == place(object.id)) {
                Some(old) if object.is(&old) => all.push(old),
                old => {
                    // Another object took its place.
                    gone.extend(old.map(|old| old.id).filter(|old| *old != object.id));
                    let new = object.to_info();
                    changed.push(new.clone());
                    all.push(new);
                }
            }
        }
        gone.extend(last.map(|old| old.id));
        self.0 = Arc::new(all);
        (changed, gone)
    }

    /// Puts the whole list together again. While nothing changes, it is the same list as before,
    /// and nothing is copied.
    pub fn unpack(&mut self, changed: Vec<ObjectInfo>, gone: &[u64]) -> Arc<Vec<ObjectInfo>> {
        if changed.is_empty() && gone.is_empty() {
            return self.0.clone();
        }
        let mut last = Arc::unwrap_or_clone(take(&mut self.0)).into_iter().peekable();
        let mut gone = gone.iter().peekable();
        let mut all = Vec::new();
        let keep = |all: &mut Vec<ObjectInfo>, gone: &mut Peekable<Iter<u64>>, old: ObjectInfo| {
            while gone.next_if(|id: &&u64| place(**id) < place(old.id)).is_some() {}
            if gone.next_if(|id| **id == old.id).is_none() {
                all.push(old);
            }
        };
        for new in changed {
            while let Some(old) = before(&mut last, new.id) {
                keep(&mut all, &mut gone, old);
            }
            last.next_if(|old| place(old.id) == place(new.id));
            all.push(new);
        }
        last.for_each(|old| keep(&mut all, &mut gone, old));
        self.0 = Arc::new(all);
        self.0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(place: u32, generation: u32) -> u64 {
        u64::from(generation) << 32 | u64::from(place)
    }

    /// What the editor puts together after each list of the game, and how much was sent.
    fn send(game: &mut Listed, editor: &mut Listed, now: &[(u64, &str)]) -> [usize; 2] {
        let listing = now.iter().map(|(id, name)| {
            let (scene_id, part_of, parent, far_away) = (None, None, None, false);
            Listing { id: *id, scene_id, part_of, name, parent, far_away }
        });
        let (changed, gone) = game.pack(listing);
        let sent = [changed.len(), gone.len()];
        let all = editor.unpack(changed, &gone);
        let all: Vec<(u64, &str)> = all.iter().map(|one| (one.id, one.name.as_str())).collect();
        assert_eq!(all, now);
        sent
    }

    #[test]
    fn only_what_changed_goes_through_and_comes_out_whole() {
        let (mut game, mut editor) = (Listed::default(), Listed::default());
        let first = [(id(0, 0), "a"), (id(1, 0), "b"), (id(3, 0), "d"), (id(5, 0), "f")];
        assert_eq!(send(&mut game, &mut editor, &first), [4, 0]);
        assert_eq!(send(&mut game, &mut editor, &first), [0, 0]);
        // One is gone, one has another name, one is new in the middle and one at the end.
        let next = [(id(1, 0), "B"), (id(2, 0), "c"), (id(3, 0), "d"), (id(6, 0), "g")];
        assert_eq!(send(&mut game, &mut editor, &next), [3, 2]);
        // Another object takes a place.
        let reused = [(id(1, 0), "B"), (id(2, 1), "c"), (id(3, 0), "d"), (id(6, 0), "g")];
        assert_eq!(send(&mut game, &mut editor, &reused), [1, 1]);
        assert_eq!(send(&mut game, &mut editor, &[]), [0, 4]);
        assert_eq!(send(&mut game, &mut editor, &first), [4, 0]);
    }
}
