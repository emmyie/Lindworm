use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};

use lindworm_world::{Part, Scene, SceneObject};

use crate::document::numbered;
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
        let ids: HashSet<u32> = self.with_contents(ids).into_iter().collect();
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
        // Each of the new ones needs a name that the others do not have either.
        let names = self.scene().objects.iter().map(|object| object.name.clone());
        let mut taken: HashSet<String> = names.collect();
        for object in &mut copied.objects {
            object.id = new_ids[&object.id];
            match object.parent.and_then(|old| new_ids.get(&old)) {
                Some(new) => object.parent = Some(*new),
                None => {
                    object.parent = parent;
                    object.name = numbered(&object.name, |name| taken.contains(name));
                    outermost.push(object.id);
                    taken.insert(object.name.clone());
                }
            }
            // The copy of an object that points to another copied one points to
            // that copy.
            relink(object, &new_ids);
        }
        let end = self.scene().objects.len();
        let objects = (end..).zip(copied.objects).collect::<Vec<_>>();
        (!objects.is_empty()).then_some((Change::Insert(objects), outermost))
    }

    /// Why a copied text cannot be pasted here: a scene would get inside of itself.
    pub fn cycle_in(&self, text: &str) -> Option<String> {
        let copied = Scene::parse(text).ok()?;
        let mut sources = copied.objects.iter().filter_map(|object| object.from.as_deref());
        let steps = self.all().others.len();
        let found = sources.find(|from| self.contains(from, self.name(), steps))?;
        self.can_place(found).err()
    }

    /// The object with everything that it has. A copy also has what its scene gives
    /// it, which can be a copy in turn. Only the position is always its own.
    pub fn whole<'a>(&'a self, object: &'a SceneObject) -> Cow<'a, SceneObject> {
        if object.from.is_none() {
            return Cow::Borrowed(object);
        }
        let mut parts = Vec::new();
        let sources: Vec<&SceneObject> = self.sources(object).collect();
        for source in sources.iter().rev() {
            overlay(&mut parts, &source.parts);
        }
        remove_position(&mut parts);
        overlay(&mut parts, &object.parts);
        Cow::Owned(SceneObject { parts, ..object.clone() })
    }

    /// Whether a copy has this component because its scene has it. It cannot be
    /// removed from the copy.
    pub fn from_scene(&self, object: &SceneObject, component: &str) -> bool {
        self.sources(object).any(|source| source.part(component).is_some())
    }

    /// The name of the scene in which the value of a field is written: the scene of
    /// the object, or for a value that a copy takes over, the scene that has it. A
    /// reference in the value is about the objects of that scene.
    pub fn written_in<'a>(
        &'a self,
        mut scene: &'a str,
        id: u32,
        component: &str,
        field: &str,
    ) -> &'a str {
        let mut object = self.get(scene).and_then(|found| found.get(id));
        for _ in 0..self.all().others.len() {
            let Some(found) = object else { break };
            let is_here = found.part(component).and_then(|part| part.field(field)).is_some();
            let Some(from) = found.from.as_deref().filter(|_| !is_here) else { break };
            scene = from;
            object = self.get(from).and_then(Scene::top);
        }
        scene
    }

    /// The objects that a copy takes its values from: the one at the top of its
    /// scene, then if that is a copy too, the one at the top of the next, and so on.
    fn sources<'a>(&'a self, object: &SceneObject) -> impl Iterator<Item = &'a SceneObject> {
        let top = |from: &Option<String>| self.get(from.as_deref()?)?.top();
        // A damaged file could have a scene inside of itself.
        let steps = self.all().others.len();
        std::iter::successors(top(&object.from), move |source| top(&source.from)).take(steps)
    }

    /// A copy only has the parts with values of its own. The first such value
    /// therefore brings its part along, and the last one takes it away again.
    pub(crate) fn fit_to_copy(&self, change: Change) -> Change {
        let Change::SetField { object, component, field, value } = &change else { return change };
        let found = self.object(*object).filter(|found| self.from_scene(found, component));
        let Some(found) = found else { return change };
        match (found.part(component), value) {
            (None, Some(value)) => {
                let fields = vec![(field.clone(), value.clone())];
                let part = Part { component: component.clone(), fields };
                // A place belongs at the top.
                let place = if component == "place" { 0 } else { found.parts.len() };
                Change::AddPart { object: *object, place, part }
            }
            (Some(part), None) if part.fields.iter().all(|(name, _)| name == field) => {
                Change::RemovePart { object: *object, component: component.clone() }
            }
            _ => change,
        }
    }

    /// Turns a copy of a scene into ordinary objects with the same values. Returns
    /// nothing if it is no copy, or if its scene cannot be placed.
    pub fn unlink(&self, id: u32) -> Option<Vec<Change>> {
        let place = self.scene().objects.iter().position(|object| object.id == id)?;
        let copy = &self.scene().objects[place];
        let source = self.get(copy.from.as_deref()?)?;
        let top = source.top()?.id;
        let new_id = |old: u32| if old == top { id } else { self.new_id() };
        let new_ids: HashMap<u32, u32> =
            source.objects.iter().map(|object| (object.id, new_id(object.id))).collect();
        let mut objects = source.objects.clone();
        for object in &mut objects {
            object.id = new_ids[&object.id];
            object.parent = object.parent.and_then(|old| new_ids.get(&old).copied());
            relink(object, &new_ids);
        }
        let mut first = objects.remove(objects.iter().position(|object| object.id == id)?);
        remove_position(&mut first.parts);
        overlay(&mut first.parts, &copy.parts);
        first.name.clone_from(&copy.name);
        first.parent = copy.parent;
        let end = self.scene().objects.len();
        Some(vec![
            Change::Remove(vec![id]),
            Change::Insert(vec![(place, first)]),
            Change::Insert((end..).zip(objects).collect()),
        ])
    }

    /// A reference that would break if `top` and what is inside of it went into
    /// another scene: the object that has it, and the one that it points to.
    /// References to `top` itself stay, because a copy can take its place.
    pub fn link_across(&self, top: u32) -> Option<(&SceneObject, &SceneObject)> {
        let inside: HashSet<u32> = self.with_contents(&[top]).into_iter().collect();
        self.scene().objects.iter().find_map(|object| {
            let values = object.parts.iter().flat_map(|part| &part.fields);
            let mut targets = values.filter_map(|(_, value)| self.scene().get(reference(value)?));
            let is_inside = inside.contains(&object.id);
            let breaks = |target: &&SceneObject| {
                target.id != top && inside.contains(&target.id) != is_inside
            };
            targets.find(breaks).map(|target| (object, target))
        })
    }
}

/// The id that a value could be a reference to.
fn reference(value: &str) -> Option<u32> {
    // Shorter numbers are ordinary values.
    u32::from_str_radix(value, 16).ok().filter(|_| value.len() == 8)
}

fn relink(object: &mut SceneObject, new_ids: &HashMap<u32, u32>) {
    for (_, value) in object.parts.iter_mut().flat_map(|part| &mut part.fields) {
        if let Some(new) = reference(value).and_then(|id| new_ids.get(&id)) {
            *value = format!("{new:08x}");
        }
    }
}

/// Puts the values of `own` on top of `parts`.
fn overlay(parts: &mut Vec<Part>, own: &[Part]) {
    for part in own {
        match parts.iter_mut().find(|other| other.component == part.component) {
            Some(other) => {
                other.fields.retain(|(name, _)| part.field(name).is_none());
                other.fields.extend_from_slice(&part.fields);
                // The same scene must always be written in the same way.
                other.fields.sort();
            }
            None => parts.push(part.clone()),
        }
    }
}

/// Every copy has a position of its own.
fn remove_position(parts: &mut [Part]) {
    for part in parts.iter_mut().filter(|part| part.component == "place") {
        part.fields.retain(|(name, _)| name != "position");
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

    const COPIES: &str = "lindworm-scene 1

object 00000001 Gate
  from red
  place
    position 4 0

scene portal

object 00000001 Portal
  place
    position 9 9
  shape
    color 111111
    size 1 2
  door
    to 00000002

object 00000002 Sign
  in 00000001
  door
    back 00000001

scene red

object 00000001 Red portal
  from portal
  place
    angle 45
  shape
    color ff0000
";

    fn copies() -> Document {
        Document::new(Scene::parse(COPIES).unwrap())
    }

    fn field(object: &SceneObject, component: &str, field: &str) -> Option<String> {
        object.part(component)?.field(field).map(str::to_owned)
    }

    fn set(value: Option<&str>) -> Change {
        Change::SetField {
            object: 1,
            component: "shape".to_owned(),
            field: "size".to_owned(),
            value: value.map(str::to_owned),
        }
    }

    /// A copy of a copy takes each value from the closest scene that has it.
    #[test]
    fn values_come_through_a_chain_of_copies() {
        let document = copies();
        let gate = document.scene().get(1).unwrap();
        let whole = document.whole(gate);
        assert_eq!(field(&whole, "shape", "color").as_deref(), Some("ff0000"));
        assert_eq!(field(&whole, "shape", "size").as_deref(), Some("1 2"));
        assert_eq!(field(&whole, "place", "angle").as_deref(), Some("45"));
        assert_eq!(field(&whole, "place", "position").as_deref(), Some("4 0"));
        assert!(document.from_scene(gate, "door") && !document.from_scene(gate, "text"));
        assert_eq!(document.written_in("main", 1, "shape", "color"), "red");
        assert_eq!(document.written_in("main", 1, "door", "to"), "portal");
        assert_eq!(document.written_in("main", 1, "place", "position"), "main");
    }

    #[test]
    fn a_copy_only_keeps_the_parts_with_values_of_its_own() {
        let mut document = copies();
        let before = document.scene().write();
        assert!(document.apply_during(1, "Resize", [set(Some("3 3"))]));
        assert!(document.apply_during(1, "Resize", [set(Some("5 5"))]));
        let gate = |document: &Document| document.scene().get(1).unwrap().clone();
        assert_eq!(field(&gate(&document), "shape", "size").as_deref(), Some("5 5"));
        assert_eq!(field(&gate(&document), "shape", "color"), None);
        let after = document.scene().write();
        document.undo();
        assert_eq!(document.scene().write(), before, "one gesture brought the part");
        document.redo();
        assert_eq!(document.scene().write(), after);
        document.apply("Use the value of the scene", [set(None)]);
        assert_eq!(gate(&document).part("shape"), None);
        document.undo();
        assert_eq!(document.scene().write(), after);
    }

    #[test]
    fn unlinking_keeps_the_values_and_the_references() {
        let mut document = copies();
        let unlink = |document: &mut Document| {
            let changes = document.unlink(1).unwrap();
            document.apply("Unlink", changes);
            document.scene().objects.clone()
        };
        let still_a_copy = unlink(&mut document);
        assert_eq!(still_a_copy.len(), 1);
        assert_eq!(still_a_copy[0].from.as_deref(), Some("portal"), "one scene at a time");

        let objects = unlink(&mut document);
        let [gate, sign] = objects.as_slice() else { panic!("two objects") };
        assert_eq!((gate.id, gate.name.as_str(), gate.from.as_deref()), (1, "Gate", None));
        assert_eq!(field(gate, "place", "position").as_deref(), Some("4 0"));
        assert_eq!(field(gate, "place", "angle").as_deref(), Some("45"));
        assert_eq!(field(gate, "shape", "color").as_deref(), Some("ff0000"));
        assert_eq!(field(gate, "door", "to"), Some(format!("{:08x}", sign.id)));
        assert_eq!((sign.parent, field(sign, "door", "back")), (Some(1), Some("00000001".into())));
        assert_ne!(sign.id, 2, "a new id, so that the same scene can be unlinked twice");
    }

    #[test]
    fn a_scene_cannot_be_pasted_into_itself() {
        let mut document = copies();
        let text = document.copy(&[1]);
        assert_eq!(document.cycle_in(&text), None);
        document.open("portal");
        assert_eq!(
            document.cycle_in(&text).as_deref(),
            Some("red already has portal inside of it.")
        );
    }

    #[test]
    fn other_texts_cannot_be_pasted() {
        let document = Document::new(Scene::default());
        assert!(document.paste("hello", None).is_none());
        assert!(document.paste("lindworm-scene 1\n", None).is_none());
    }
}
