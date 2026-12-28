//! Texts of the scenes that no player reads, because something else is in their place.

use std::collections::{HashMap, HashSet};

use lindworm_world::{MAIN, Scene, SceneObject};

use crate::code::mentions::{CodeMentions, Named};

/// Fields with an object whose text something else fills.
const FILLED: [&str; 2] = ["value_text", "hint_text"];

pub struct Unseen<'a> {
    /// All but the main one, by name.
    others: HashMap<&'a str, &'a Scene>,
    /// The copies of each scene.
    copies: HashMap<&'a str, Vec<&'a SceneObject>>,
}

impl<'a> Unseen<'a> {
    pub fn new(all: &'a Scene, code: &CodeMentions) -> Unseen<'a> {
        let mut copies: HashMap<&str, Vec<&SceneObject>> = HashMap::new();
        let others: HashMap<&str, &Scene> =
            all.others.iter().map(|(name, scene)| (name.as_str(), scene)).collect();
        for scene in std::iter::once(all).chain(others.values().copied()) {
            for object in &scene.objects {
                if let Some(from) = &object.from {
                    copies.entry(from).or_default().push(object);
                }
            }
        }
        // A rule adds it as it is.
        for (_, mention) in code.iter().filter(|(_, mention)| mention.what == Named::Scene) {
            copies.remove(mention.name.as_str());
        }
        Unseen { others, copies }
    }

    /// The objects with a text that says what a button or something else puts there.
    pub fn filled(scene: &Scene) -> HashSet<u32> {
        let mut filled = HashSet::new();
        for part in scene.objects.iter().flat_map(|object| &object.parts) {
            let has_label = part.field("label").is_some_and(|label| !label.is_empty());
            let label = has_label.then_some("label_text");
            let fields = FILLED.into_iter().chain(label).filter_map(|field| part.field(field));
            filled.extend(fields.filter_map(|id| u32::from_str_radix(id, 16).ok()));
        }
        filled
    }

    /// Whether nobody reads what a field of an object says.
    pub fn hides(&self, scene: &str, object: &SceneObject, [component, field]: [&str; 2]) -> bool {
        if self.is_not_shown(object, [component, field]) {
            return true;
        }
        let copies = self.copies.get(scene).filter(|_| scene != MAIN && object.parent.is_none());
        copies.is_some_and(|copies| {
            copies.iter().all(|copy| {
                let own = copy.part(component).and_then(|part| part.field(field));
                own.is_some() || self.is_not_shown(copy, [component, field])
            })
        })
    }

    /// A list of languages has their names in it, and a key on the screen has its letter.
    fn is_not_shown(&self, object: &SceneObject, field: [&str; 2]) -> bool {
        match field {
            ["picker", "choices"] => self.value(object, ["picker", "sets"]) == Some("Language"),
            ["button", "label"] => self.value(object, ["button", "does"]) == Some("Type"),
            _ => false,
        }
    }

    /// What an object says itself, or what the scene says that it is a copy of.
    fn value<'b>(
        &'b self,
        object: &'b SceneObject,
        [component, field]: [&str; 2],
    ) -> Option<&'b str> {
        let mut object = object;
        // Scenes cannot be inside of each other forever, but a damaged file can say so.
        for _ in 0..=self.others.len() {
            let own = object.part(component).and_then(|part| part.field(field));
            if own.is_some() {
                return own;
            }
            let scene = self.others.get(object.from.as_deref()?)?;
            object = scene.objects.iter().find(|object| object.parent.is_none())?;
        }
        None
    }
}
