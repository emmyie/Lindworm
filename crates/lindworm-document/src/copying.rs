use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use lindworm_world::{Scene, SceneObject};

use crate::{Change, Document};

impl Document {
    /// An id that no object has.
    pub fn new_id(&self) -> u32 {
        // Random, so that two people who add objects in their own copies of the
        // file do not end up with the same ones.
        let random = || RandomState::new().hash_one(0) as u32;
        std::iter::repeat_with(random)
            .find(|id| *id != 0 && self.scene().get(*id).is_none())
            .expect("the search only ends with an id")
    }

    /// These objects and what is inside of them, as the text of a scene.
    pub fn copy(&self, ids: &[u32]) -> String {
        let ids = self.with_contents(ids);
        let objects = self.scene().objects.iter().filter(|object| ids.contains(&object.id));
        Scene { objects: objects.cloned().collect(), ..Scene::default() }.write()
    }

    /// Turns a copied text into new objects, to be put at the end of `parent`.
    /// Returns the change, and the ids of the outermost new objects.
    ///
    /// Returns nothing if the text is something else.
    pub fn paste(&self, text: &str, parent: Option<u32>) -> Option<(Change, Vec<u32>)> {
        let mut copied = Scene::parse(text).ok()?;
        let mut new_ids: HashMap<u32, u32> = HashMap::new();
        for object in &copied.objects {
            new_ids.insert(object.id, self.new_id());
        }
        let mut outermost = Vec::new();
        let mut names = Document::new(self.scene().clone());
        for object in &mut copied.objects {
            object.id = new_ids[&object.id];
            match object.parent.and_then(|old| new_ids.get(&old)) {
                Some(new) => object.parent = Some(*new),
                None => {
                    object.parent = parent;
                    object.name = names.free_name(&object.name);
                    outermost.push(object.id);
                    names.remember_name(object);
                }
            }
            for (_, value) in object.parts.iter_mut().flat_map(|part| &mut part.fields) {
                // The copy of an object that points to another copied one points
                // to that copy.
                let id = (value.len() == 8).then(|| u32::from_str_radix(value, 16).ok()).flatten();
                if let Some(new) = id.and_then(|id| new_ids.get(&id)) {
                    *value = format!("{new:08x}");
                }
            }
        }
        let end = self.scene().objects.len();
        let objects = (end..).zip(copied.objects).collect::<Vec<_>>();
        (!objects.is_empty()).then_some((Change::Insert(objects), outermost))
    }

    fn remember_name(&mut self, object: &SceneObject) {
        self.apply("", [Change::Insert(vec![(0, object.clone())])]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "lindworm-scene 1

object 00000001 Moth
  moth
    target 00000003
    friend 00000002

object 00000002 Wing
  in 00000001
  shape
    size 1 2

object 00000003 Lantern
";

    #[test]
    fn copies_are_new_objects_that_belong_together() {
        let mut document = Document::new(Scene::parse(SCENE).unwrap());
        let text = document.copy(&[1]);
        let (change, outermost) = document.paste(&text, None).unwrap();
        document.apply("Paste", [change]);
        let [.., moth, wing] = document.scene().objects.as_slice() else { panic!("two more") };
        assert_eq!((moth.name.as_str(), wing.name.as_str()), ("Moth 2", "Wing"));
        assert_eq!((outermost, wing.parent), (vec![moth.id], Some(moth.id)));
        let field = |name| moth.part("moth").and_then(|part| part.field(name)).unwrap();
        assert_eq!(field("target"), "00000003", "what was not copied stays the same");
        assert_eq!(field("friend"), format!("{:08x}", wing.id));
    }

    #[test]
    fn other_texts_cannot_be_pasted() {
        let document = Document::default();
        assert!(document.paste("hello", None).is_none());
        assert!(document.paste("lindworm-scene 1\n", None).is_none());
    }
}
