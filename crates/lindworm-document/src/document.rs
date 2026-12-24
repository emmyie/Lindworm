use lindworm_world::{Scene, SceneObject};

use crate::Change;

/// A scene, and every step that led to it.
#[derive(Default)]
pub struct Document {
    scene: Scene,
    undo: Vec<Step>,
    redo: Vec<Step>,
    revision: u64,
    last_revision: u64,
}

/// What the user sees as one edit.
struct Step {
    name: String,
    /// What to apply to go to the other side of this step.
    changes: Vec<Change>,
    /// The revision on the other side.
    revision: u64,
    gesture: Option<u64>,
    tag: Option<u64>,
}

/// The step that undo or redo would take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NextStep<'a> {
    pub name: &'a str,
    /// See [`Document::apply_tagged`].
    pub tag: Option<u64>,
}

impl Document {
    pub fn new(scene: Scene) -> Document {
        Document { scene, ..Document::default() }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// A number for the current content. It changes with every edit, and going
    /// back to an earlier state also brings back its number.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Makes changes that are undone together. `name` says what they do, such as
    /// "Move 3 objects". Returns whether anything changed.
    pub fn apply(&mut self, name: &str, changes: impl IntoIterator<Item = Change>) -> bool {
        self.apply_step(name, changes, None)
    }

    /// Puts another scene in place of this one, as one step.
    pub fn replace(&mut self, name: &str, scene: Scene) -> bool {
        if scene == self.scene {
            return false;
        }
        let mut changes = Vec::new();
        for old in self.scene.sheets.iter().filter(|old| scene.sheet(&old.picture).is_none()) {
            changes.push(Change::SetSheet { picture: old.picture.clone(), sheet: None });
        }
        for sheet in scene.sheets {
            changes.push(Change::SetSheet { picture: sheet.picture.clone(), sheet: Some(sheet) });
        }
        if scene.objects != self.scene.objects {
            let old = self.scene.objects.iter().map(|object| object.id).collect();
            let new = scene.objects.into_iter().enumerate().collect();
            changes.extend([Change::Remove(old), Change::Insert(new)]);
        }
        self.apply(name, changes)
    }

    /// Like [`Document::apply`], for something that goes on for a while, such as
    /// dragging. All changes in a row with the same `gesture` are undone at once.
    pub fn apply_during(
        &mut self,
        gesture: u64,
        name: &str,
        changes: impl IntoIterator<Item = Change>,
    ) -> bool {
        self.apply_step(name, changes, Some(gesture))
    }

    /// Like [`Document::apply`], for something that also happens outside of the
    /// scene, such as to a file. It is a step even without any changes. Whoever
    /// calls undo or redo finds `tag` in the [`NextStep`] and does the rest.
    pub fn apply_tagged(
        &mut self,
        tag: u64,
        name: &str,
        changes: impl IntoIterator<Item = Change>,
    ) {
        if !self.apply_step(name, changes, None) {
            self.redo.clear();
            self.undo.push(Step {
                name: name.to_owned(),
                changes: Vec::new(),
                revision: self.revision,
                gesture: None,
                tag: None,
            });
        }
        if let Some(step) = self.undo.last_mut() {
            step.tag = Some(tag);
        }
    }

    fn apply_step(
        &mut self,
        name: &str,
        changes: impl IntoIterator<Item = Change>,
        gesture: Option<u64>,
    ) -> bool {
        let mut inverse: Vec<Change> =
            changes.into_iter().filter_map(|change| change.apply(&mut self.scene)).collect();
        if inverse.is_empty() {
            return false;
        }
        inverse.reverse();
        let before = self.revision;
        self.last_revision += 1;
        self.revision = self.last_revision;
        self.redo.clear();
        match self.undo.last_mut() {
            Some(last) if gesture.is_some() && last.gesture == gesture => {
                name.clone_into(&mut last.name);
                inverse.retain(|new| !last.changes.iter().any(|old| old.sets_the_same(new)));
                last.changes.splice(0..0, inverse);
            }
            _ => self.undo.push(Step {
                name: name.to_owned(),
                changes: inverse,
                revision: before,
                gesture,
                tag: None,
            }),
        }
        true
    }

    /// Takes back the last step, and returns its name.
    pub fn undo(&mut self) -> Option<String> {
        let step = self.undo.pop()?;
        let (step, name) = self.cross(step);
        self.redo.push(step);
        Some(name)
    }

    pub fn redo(&mut self) -> Option<String> {
        let step = self.redo.pop()?;
        let (step, name) = self.cross(step);
        self.undo.push(step);
        Some(name)
    }

    fn cross(&mut self, step: Step) -> (Step, String) {
        let changes = step.changes.into_iter();
        let mut changes: Vec<Change> =
            changes.filter_map(|change| change.apply(&mut self.scene)).collect();
        changes.reverse();
        let revision = std::mem::replace(&mut self.revision, step.revision);
        // A gesture is over once it was undone.
        let name = step.name.clone();
        (Step { name: step.name, changes, revision, gesture: None, tag: step.tag }, name)
    }

    pub fn next_undo(&self) -> Option<NextStep<'_>> {
        self.undo.last().map(|step| NextStep { name: &step.name, tag: step.tag })
    }

    pub fn next_redo(&self) -> Option<NextStep<'_>> {
        self.redo.last().map(|step| NextStep { name: &step.name, tag: step.tag })
    }

    /// The objects directly inside of `parent`, or those on the outside.
    pub fn children(&self, parent: Option<u32>) -> impl Iterator<Item = &SceneObject> {
        self.scene.objects.iter().filter(move |object| self.parent(object.id) == parent)
    }

    /// The object around this one. An object whose parent is missing counts as
    /// being on the outside, so that it can always be found.
    pub fn parent(&self, id: u32) -> Option<u32> {
        let parent = self.scene.get(id)?.parent?;
        self.scene.get(parent).map(|parent| parent.id)
    }

    /// Whether `id` is `outer`, or somewhere inside of it.
    pub fn is_inside(&self, id: u32, outer: u32) -> bool {
        // A damaged file could have an object inside itself.
        let steps = self.scene.objects.len();
        std::iter::successors(Some(id), |id| self.parent(*id)).take(steps + 1).any(|id| id == outer)
    }

    /// The objects among `ids` that are not inside of another one of them, in the
    /// order of the scene.
    pub fn outermost(&self, ids: &[u32]) -> Vec<u32> {
        let is_inner = |id: u32| ids.iter().any(|outer| *outer != id && self.is_inside(id, *outer));
        let objects = self.scene.objects.iter().map(|object| object.id);
        objects.filter(|id| ids.contains(id) && !is_inner(*id)).collect()
    }

    /// These objects and everything inside of them, in the order of the scene.
    pub fn with_contents(&self, ids: &[u32]) -> Vec<u32> {
        let objects = self.scene.objects.iter().map(|object| object.id);
        objects.filter(|id| ids.iter().any(|outer| self.is_inside(*id, *outer))).collect()
    }

    /// `name`, or `name 2` and so on if there already is such an object.
    pub fn free_name(&self, name: &str) -> String {
        let is_taken = |name: &str| self.scene.objects.iter().any(|object| object.name == name);
        if !is_taken(name) {
            return name.to_owned();
        }
        let base = name.trim_end_matches(|letter: char| letter.is_ascii_digit()).trim_end();
        let base = if base.is_empty() { name } else { base };
        (2..)
            .map(|number| format!("{base} {number}"))
            .find(|name| !is_taken(name))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lindworm_world::{Clip, Part, Sheet};

    fn object(id: u32, parent: Option<u32>) -> SceneObject {
        let part = Part { component: "place".to_owned(), fields: Vec::new() };
        SceneObject { id, name: format!("Object {id}"), parent, parts: vec![part] }
    }

    /// 1 holds 2, which holds 3. 4 is on the outside.
    fn document() -> Document {
        let objects =
            vec![object(1, None), object(2, Some(1)), object(3, Some(2)), object(4, None)];
        Document::new(Scene { objects, ..Scene::default() })
    }

    fn sheet(columns: i32) -> Sheet {
        let clips = vec![Clip::new("fly", 0, columns - 1)];
        Sheet { columns, clips, ..Sheet::new("moth.png") }
    }

    #[test]
    fn a_plain_picture_leaves_nothing_behind() {
        let mut document = document();
        let picture = || "moth.png".to_owned();
        let plain = Change::SetSheet { picture: picture(), sheet: Some(Sheet::new("moth.png")) };
        assert!(!document.apply("Cut", [plain.clone()]));
        for columns in 2..9 {
            let cut = Change::SetSheet { picture: picture(), sheet: Some(sheet(columns)) };
            assert!(document.apply_during(3, "Cut", [cut]));
        }
        assert!(document.apply("Join", [plain]));
        assert_eq!(document.scene().sheets, []);
        document.undo();
        assert_eq!(document.scene().sheets, [sheet(8)]);
        document.undo();
        assert_eq!(document.scene().sheets, []);
    }

    fn set(object: u32, field: &str, value: &str) -> Change {
        Change::SetField {
            object,
            component: "place".to_owned(),
            field: field.to_owned(),
            value: Some(value.to_owned()),
        }
    }

    #[test]
    fn every_change_can_be_undone_and_repeated() {
        let part = Part { component: "moth".to_owned(), fields: Vec::new() };
        let changes = [
            Change::Insert(vec![(0, object(8, None)), (3, object(9, Some(4)))]),
            Change::Remove(vec![2, 3]),
            Change::Rename { object: 4, name: "Moon".to_owned() },
            Change::Move { object: 1, parent: Some(4), place: 3 },
            Change::AddPart { object: 1, place: 0, part },
            Change::RemovePart { object: 1, component: "place".to_owned() },
            set(1, "position", "1 2"),
            Change::SetSheet { picture: "moth.png".to_owned(), sheet: Some(sheet(4)) },
        ];
        for change in changes {
            let mut document = document();
            let before = document.scene().clone();
            assert!(document.apply("Test", [change.clone()]), "{change:?}");
            let after = document.scene().clone();
            assert_ne!(before, after);
            assert_eq!(document.undo().as_deref(), Some("Test"));
            assert_eq!((document.scene(), document.revision()), (&before, 0), "{change:?}");
            assert_eq!(document.redo().as_deref(), Some("Test"));
            assert_eq!((document.scene(), document.revision()), (&after, 1), "{change:?}");
        }
    }

    #[test]
    fn changes_that_do_nothing_leave_no_step() {
        let mut document = document();
        assert!(!document.apply("Test", [Change::Remove(vec![77])]));
        assert!(
            !document.apply("Test", [Change::Rename { object: 1, name: "Object 1".to_owned() }])
        );
        assert!(document.apply("Set", [set(1, "position", "1 2")]));
        assert!(!document.apply("Set", [set(1, "position", "1 2")]));
        document.undo();
        assert_eq!(document.next_undo(), None);
        assert_eq!(document.next_redo(), Some(NextStep { name: "Set", tag: None }));
    }

    #[test]
    fn steps_can_stand_for_something_outside_of_the_scene() {
        let mut document = document();
        let before = document.revision();
        document.apply_tagged(7, "Delete a file", []);
        assert_eq!(document.revision(), before, "the scene is still the same");
        let rename = Change::Rename { object: 1, name: "Sun".to_owned() };
        document.apply_tagged(8, "Rename both", [rename]);
        for tag in [8, 7] {
            assert_eq!(document.next_undo().and_then(|step| step.tag), Some(tag));
            document.undo();
        }
        assert_eq!(document.revision(), before);
        assert_eq!(document.next_redo(), Some(NextStep { name: "Delete a file", tag: Some(7) }));
        document.redo();
        assert_eq!(document.next_undo().and_then(|step| step.tag), Some(7));
        assert_eq!(document.next_redo().and_then(|step| step.tag), Some(8));
    }

    #[test]
    fn one_gesture_is_one_step() {
        let mut document = document();
        document.apply("Rename", [Change::Rename { object: 1, name: "Sun".to_owned() }]);
        for x in 1..50 {
            let both =
                [set(1, "position", &format!("{x} 0")), set(4, "position", &format!("{x} 1"))];
            document.apply_during(7, "Move 2 objects", both);
        }
        assert_eq!(document.undo.last().map(|step| step.changes.len()), Some(2));
        document.undo();
        let position = |document: &Document| {
            let place = document.scene().get(1).and_then(|object| object.part("place"));
            place.and_then(|part| part.field("position")).map(str::to_owned)
        };
        assert_eq!(position(&document), None);
        document.redo();
        assert_eq!(position(&document).as_deref(), Some("49 0"));
        document.apply_during(7, "Move", [set(1, "position", "9 9")]);
        document.undo();
        assert_eq!(position(&document).as_deref(), Some("49 0"), "an undone gesture is over");
    }

    #[test]
    fn a_copy_that_is_dragged_away_is_one_step() {
        let mut document = document();
        let before = document.scene().write();
        let (copy, new) = document.paste(&document.copy(&[1]), None).unwrap();
        document.apply_during(7, "Duplicate", [copy]);
        for x in 1..5 {
            document.apply_during(7, "Duplicate", [set(new[0], "position", &format!("{x} 0"))]);
        }
        let after = document.scene().write();
        document.undo();
        assert_eq!(document.scene().write(), before);
        document.redo();
        assert_eq!(document.scene().write(), after);
    }

    #[test]
    fn the_tree_follows_the_parents() {
        let document = document();
        assert_eq!(document.with_contents(&[2]), [2, 3]);
        assert_eq!(document.outermost(&[3, 1, 4]), [1, 4]);
        assert!(document.is_inside(3, 1) && !document.is_inside(1, 3));
        assert_eq!(document.children(None).map(|object| object.id).collect::<Vec<_>>(), [1, 4]);
    }

    #[test]
    fn damaged_trees_do_no_harm() {
        let circle = vec![object(1, Some(2)), object(2, Some(1)), object(3, Some(99))];
        let document = Document::new(Scene { objects: circle, ..Scene::default() });
        assert!(!document.is_inside(1, 3));
        assert_eq!(document.parent(3), None, "a missing parent is no parent");
        assert_eq!(document.with_contents(&[1]), [1, 2]);
    }

    #[test]
    fn names_get_a_free_number() {
        let document = document();
        assert_eq!(document.free_name("Moon"), "Moon");
        assert_eq!(document.free_name("Object 1"), "Object 5");
    }
}
