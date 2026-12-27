use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use lindworm_world::{MAIN, Scene, SceneObject};

use crate::change::Sets;
use crate::patch::Patch;
use crate::places::Places;
use crate::{Change, words};

/// All scenes of a game, and every step that led to them. One of them is open, and
/// most of the functions are about that one.
pub struct Document {
    /// The main scene, with the others and the sheets in it.
    all: Scene,
    /// The name of the scene that is open.
    open: String,
    undo: Vec<Step>,
    redo: Vec<Step>,
    revision: u64,
    last_revision: u64,
    /// What the code says. See [`Document::know_words_of_code`].
    words_of_code: HashSet<String>,
    places: RefCell<Places>,
}

/// What each object is in. It answers for many objects at once without a search for
/// each of them.
struct Nesting(HashMap<u32, u32>);

impl Nesting {
    /// An object, what it is in, what that is in, and so on.
    fn from(&self, id: u32) -> impl Iterator<Item = u32> {
        // A damaged file could have an object inside itself.
        let steps = self.0.len() + 1;
        std::iter::successors(Some(id), |id| self.0.get(id).copied()).take(steps)
    }
}

/// What makes a scene the same as another one of the same name.
fn replace_scene(name: &str, old: &Scene, new: &Scene) -> Option<Change> {
    let mut changes = Vec::new();
    if old.objects != new.objects {
        let gone = old.objects.iter().map(|object| object.id).collect();
        let new = new.objects.iter().cloned().enumerate().collect();
        changes.extend([Change::Remove(gone), Change::Insert(new)]);
    }
    if old.regions != new.regions {
        changes.push(Change::SetRegions(new.regions));
    }
    (!changes.is_empty()).then(|| Change::In { scene: name.to_owned(), changes })
}

/// What the user sees as one edit. It is in the list for undo or in the one for
/// redo. Crossing over to the other one applies its changes, and swaps them for
/// those that lead back.
struct Step {
    name: String,
    /// What to apply to cross over, each with the scene that was open.
    changes: Vec<(String, Kept)>,
    /// While it can be undone, the revision before the step, and while it can be
    /// redone, the one after it.
    revision: u64,
    gesture: Option<u64>,
    tag: Option<u64>,
}

/// A change in a step.
enum Kept {
    Change(Change),
    /// A long value that goes back to what differs from what it is when the step is crossed,
    /// which takes far less room than all of it.
    Long {
        object: u32,
        component: String,
        field: String,
        patch: Patch,
    },
}

/// Values that are longer are kept as what differs.
const LONG: usize = 1 << 16;

/// The step that undo or redo would take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NextStep<'a> {
    pub name: &'a str,
    /// See [`Document::apply_tagged`].
    pub tag: Option<u64>,
}

impl Document {
    /// Opens the main scene.
    pub fn new(all: Scene) -> Document {
        Document {
            all,
            open: MAIN.to_owned(),
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            last_revision: 0,
            words_of_code: HashSet::new(),
            places: RefCell::default(),
        }
    }

    /// The scene that is open. The settings of the game, the actions, the sheets and the tables
    /// are only in [`Document::all`].
    pub fn scene(&self) -> &Scene {
        self.get(&self.open).unwrap_or(&self.all)
    }

    /// The open scene as if it were the main one, to show what is in it.
    pub fn alone(&self) -> Scene {
        let all = &self.all;
        Scene {
            game: all.game.clone(),
            chosen: all.chosen.clone(),
            actions: all.actions.clone(),
            sheets: all.sheets.clone(),
            tables: all.tables.clone(),
            languages: all.languages.clone(),
            objects: self.scene().objects.clone(),
            others: all.others.clone(),
            // The editor has all of a level, and shows it as one that is whole.
            level: None,
            regions: 0,
            land: None,
        }
    }

    /// The main scene, with the settings of the game, the actions, the sheets and the other
    /// scenes in it.
    pub fn all(&self) -> &Scene {
        &self.all
    }

    pub fn get(&self, name: &str) -> Option<&Scene> {
        if name == MAIN { Some(&self.all) } else { self.all.other(name) }
    }

    /// Every scene with its name, from the main scene on.
    pub fn scenes(&self) -> impl Iterator<Item = (&str, &Scene)> {
        let others = self.all.others.iter().map(|(name, scene)| (name.as_str(), scene));
        std::iter::once((MAIN, &self.all)).chain(others)
    }

    /// The object with this id in the open scene.
    pub fn object(&self, id: u32) -> Option<&SceneObject> {
        let scene = self.scene();
        let place = self.places.borrow_mut().of(&self.open, scene, id)?;
        scene.objects.get(place)
    }

    /// The name of the scene that is open.
    pub fn name(&self) -> &str {
        &self.open
    }

    /// Goes to another scene, which is no step. Returns whether it exists.
    pub fn open(&mut self, name: &str) -> bool {
        let exists = self.get(name).is_some();
        if exists {
            name.clone_into(&mut self.open);
        }
        exists
    }

    /// A number for the current content. It changes with every edit, and going
    /// back to an earlier state also brings back its number.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Tells what the code says to the player. A translation of that stays when an object
    /// says something else.
    pub fn know_words_of_code(&mut self, words: HashSet<String>) {
        self.words_of_code = words;
    }

    /// Makes changes that are undone together. `name` says what they do, such as
    /// "Move 3 objects". Returns whether anything changed.
    pub fn apply(&mut self, name: &str, changes: impl IntoIterator<Item = Change>) -> bool {
        self.apply_step(name, changes, None)
    }

    /// Puts other scenes, sheets, tables, actions and settings of the game in place of all
    /// these, as one step.
    pub fn replace(&mut self, name: &str, all: Scene) -> bool {
        let old = &self.all;
        let mut changes =
            vec![Change::SetActions(all.actions.clone()), Change::SetGame(all.game.clone())];
        for sheet in old.sheets.iter().filter(|sheet| all.sheet(&sheet.picture).is_none()) {
            changes.push(Change::SetSheet { picture: sheet.picture.clone(), sheet: None });
        }
        for sheet in &all.sheets {
            let picture = sheet.picture.clone();
            changes.push(Change::SetSheet { picture, sheet: Some(sheet.clone()) });
        }
        for table in old.tables.iter().filter(|table| all.table(&table.name).is_none()) {
            changes.push(Change::SetTable { name: table.name.clone(), table: None });
        }
        for table in &all.tables {
            changes.push(Change::SetTable { name: table.name.clone(), table: Some(table.clone()) });
        }
        let gone = old.languages.iter().filter(|old| all.language(&old.code).is_none());
        let gone = gone.map(|old| (old.code.clone(), None));
        let new = all.languages.iter().map(|new| (new.code.clone(), Some(new.clone())));
        for (code, language) in gone.chain(new) {
            changes.push(Change::SetLanguage { code, language });
        }
        for (gone, _) in old.others.iter().filter(|(name, _)| all.other(name).is_none()) {
            changes.push(Change::RemoveScene { name: gone.clone() });
        }
        changes.extend(replace_scene(MAIN, old, &all));
        for (name, new) in all.others {
            match old.other(&name) {
                Some(old) => changes.extend(replace_scene(&name, old, &new)),
                None => changes.push(Change::AddScene { name, scene: Box::new(new) }),
            }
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
        // Nothing is added to the last step any more.
        let goes_on = gesture.is_some() && self.undo.last().is_some_and(|l| l.gesture == gesture);
        if !goes_on && let Some(mut last) = self.undo.pop() {
            self.shorten(&mut last);
            self.undo.push(last);
        }
        let mut inverse = Vec::new();
        let mut changed = Vec::new();
        for change in changes {
            let change = self.fit_to_copy(change);
            let scene = self.open.clone();
            words::changed_by(&self.all, &scene, &change, self.places.get_mut(), &mut changed);
            inverse.extend(self.make(&scene, change).map(|change| (scene, change)));
        }
        for change in words::carry(&self.all, &changed, &self.words_of_code) {
            let scene = self.open.clone();
            inverse.extend(self.make(&scene, change).map(|change| (scene, change)));
        }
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
                // What was set before in this step keeps its older way back.
                let known: HashSet<(&str, Sets)> = (last.changes.iter())
                    .filter_map(|(scene, kept)| match kept {
                        Kept::Change(change) => Some((scene.as_str(), change.sets()?)),
                        Kept::Long { .. } => None,
                    })
                    .collect();
                inverse.retain(|(scene, new)| {
                    new.sets().is_none_or(|sets| !known.contains(&(scene.as_str(), sets)))
                });
                let inverse = inverse.into_iter().map(|(scene, new)| (scene, Kept::Change(new)));
                last.changes.splice(0..0, inverse.collect::<Vec<_>>());
            }
            _ => self.undo.push(Step {
                name: name.to_owned(),
                changes: inverse
                    .into_iter()
                    .map(|(scene, change)| (scene, Kept::Change(change)))
                    .collect(),
                revision: before,
                gesture,
                tag: None,
            }),
        }
        true
    }

    /// Makes one change. If the open scene gets another name or goes away, another
    /// one is open afterwards. Returns what undoes it.
    fn make(&mut self, scene: &str, change: Change) -> Option<Change> {
        let inverse = change.apply(&mut self.all, scene, self.places.get_mut())?;
        match &inverse {
            Change::RenameScene { name, new } if *new == self.open => self.open.clone_from(name),
            Change::AddScene { name, .. } if *name == self.open => MAIN.clone_into(&mut self.open),
            _ => {}
        }
        Some(inverse)
    }

    /// Takes back the last step, and returns its name. Afterwards, a scene that it
    /// changed is open.
    pub fn undo(&mut self) -> Option<String> {
        let step = self.undo.pop()?;
        let (step, name) = self.cross(step);
        self.redo.push(step);
        Some(name)
    }

    /// Takes back what a gesture changed, as if it had not been made, so that there
    /// is nothing to redo. Returns whether the gesture had changed anything.
    pub fn give_up(&mut self, gesture: u64) -> bool {
        let Some(step) = self.undo.pop_if(|step| step.gesture == Some(gesture)) else {
            return false;
        };
        self.cross(step);
        true
    }

    pub fn redo(&mut self) -> Option<String> {
        let step = self.redo.pop()?;
        let (step, name) = self.cross(step);
        self.undo.push(step);
        Some(name)
    }

    fn cross(&mut self, step: Step) -> (Step, String) {
        let mut changes = Vec::new();
        for (scene, kept) in step.changes {
            let Some(change) = self.change_of(&scene, kept) else { continue };
            changes.extend(self.make(&scene, change).map(|change| (scene, change)));
        }
        changes.reverse();
        self.show_changed(&changes);
        let revision = std::mem::replace(&mut self.revision, step.revision);
        let changes = changes.into_iter().map(|(scene, change)| (scene, Kept::Change(change)));
        let name = step.name.clone();
        let mut crossed = Step {
            name: step.name,
            changes: changes.collect(),
            revision,
            // A gesture is over once it was undone.
            gesture: None,
            tag: step.tag,
        };
        self.shorten(&mut crossed);
        (crossed, name)
    }

    fn change_of(&self, scene: &str, kept: Kept) -> Option<Change> {
        match kept {
            Kept::Change(change) => Some(change),
            Kept::Long { object, component, field, patch } => {
                let now = self.value(scene, object, &component, &field)?;
                let value = Some(patch.apply(now));
                Some(Change::SetField { object, component, field, value })
            }
        }
    }

    /// The text of a field, as it is now.
    fn value(&self, scene: &str, object: u32, component: &str, field: &str) -> Option<&str> {
        let within = self.get(scene)?;
        let place = self.places.borrow_mut().of(scene, within, object)?;
        within.objects.get(place)?.part(component)?.field(field)
    }

    /// Keeps the long values of a step to which nothing is added as what differs from now.
    fn shorten(&self, step: &mut Step) {
        step.gesture = None;
        let long: Vec<usize> = (step.changes.iter().enumerate())
            .filter_map(|(at, (_, kept))| match kept {
                Kept::Change(Change::SetField { value: Some(old), .. }) if old.len() > LONG => {
                    Some(at)
                }
                _ => None,
            })
            .collect();
        for at in long {
            let (scene, Kept::Change(change)) = &step.changes[at] else { continue };
            // With two changes of one field, only one could be worked out from the other.
            let is_again = |(other, kept): &&(String, Kept)| {
                other == scene
                    && matches!(kept, Kept::Change(other) if other.sets() == change.sets())
            };
            let Change::SetField { object, component, field, value: Some(old) } = change else {
                continue;
            };
            let Some(now) = self.value(scene, *object, component, field) else { continue };
            if step.changes.iter().filter(is_again).count() > 1 {
                continue;
            }
            let patch = Patch::new(old, now);
            if patch.size() < old.len() / 2 {
                let (object, component, field) = (*object, component.clone(), field.clone());
                step.changes[at].1 = Kept::Long { object, component, field, patch };
            }
        }
    }

    /// Opens a scene that was just changed, unless the open one is among them.
    fn show_changed(&mut self, undone: &[(String, Change)]) {
        let changed = undone.iter().filter_map(|(scene, change)| match change {
            Change::SetSheet { .. }
            | Change::SetTable { .. }
            | Change::SetLanguage { .. }
            | Change::SetGame(_) => None,
            Change::In { scene, .. } => Some(scene),
            Change::AddScene { name, .. }
            | Change::RemoveScene { name }
            | Change::RenameScene { name, .. } => Some(name),
            _ => Some(scene),
        });
        let changed: Vec<String> =
            changed.filter(|name| self.get(name).is_some()).cloned().collect();
        if let Some(first) = changed.first()
            && !changed.contains(&self.open)
        {
            self.open.clone_from(first);
        }
    }

    pub fn next_undo(&self) -> Option<NextStep<'_>> {
        self.undo.last().map(|step| NextStep { name: &step.name, tag: step.tag })
    }

    pub fn next_redo(&self) -> Option<NextStep<'_>> {
        self.redo.last().map(|step| NextStep { name: &step.name, tag: step.tag })
    }

    /// The objects directly inside of `parent`, or those on the outside.
    pub fn children(&self, parent: Option<u32>) -> impl Iterator<Item = &SceneObject> {
        self.scene().objects.iter().filter(move |object| self.parent(object.id) == parent)
    }

    /// The object around this one. An object whose parent is missing counts as
    /// being on the outside, so that it can always be found.
    pub fn parent(&self, id: u32) -> Option<u32> {
        let parent = self.object(id)?.parent?;
        self.object(parent).map(|parent| parent.id)
    }

    /// Whether `id` is `outer`, or somewhere inside of it.
    pub fn is_inside(&self, id: u32, outer: u32) -> bool {
        // A damaged file could have an object inside itself.
        let steps = self.scene().objects.len();
        std::iter::successors(Some(id), |id| self.parent(*id)).take(steps + 1).any(|id| id == outer)
    }

    /// The objects among `ids` that are not inside of another one of them, in the
    /// order of the scene.
    pub fn outermost(&self, ids: &[u32]) -> Vec<u32> {
        let ids: HashSet<u32> = ids.iter().copied().collect();
        let nesting = self.nesting();
        let is_inner =
            |id: u32| nesting.from(id).skip(1).any(|outer| outer != id && ids.contains(&outer));
        let objects = self.scene().objects.iter().map(|object| object.id);
        objects.filter(|id| ids.contains(id) && !is_inner(*id)).collect()
    }

    /// These objects and everything inside of them, in the order of the scene.
    pub fn with_contents(&self, ids: &[u32]) -> Vec<u32> {
        let ids: HashSet<u32> = ids.iter().copied().collect();
        let nesting = self.nesting();
        let objects = self.scene().objects.iter().map(|object| object.id);
        objects.filter(|id| nesting.from(*id).any(|outer| ids.contains(&outer))).collect()
    }

    fn nesting(&self) -> Nesting {
        let objects = &self.scene().objects;
        let there: HashSet<u32> = objects.iter().map(|object| object.id).collect();
        let parent = |object: &SceneObject| object.parent.filter(|parent| there.contains(parent));
        Nesting(objects.iter().filter_map(|object| Some((object.id, parent(object)?))).collect())
    }

    /// Whether a copy of a scene can be put into the scene that is open.
    ///
    /// # Errors
    ///
    /// If it cannot, with the reason.
    pub fn can_place(&self, name: &str) -> Result<(), String> {
        let scene = self.get(name).ok_or_else(|| format!("There is no scene called {name}."))?;
        if name == MAIN {
            return Err("The main scene cannot be inside of another one.".to_owned());
        }
        if self.contains(name, &self.open, self.all.others.len()) {
            return Err(if name == self.open {
                "A scene cannot be inside of itself.".to_owned()
            } else {
                format!("{name} already has {} inside of it.", self.open)
            });
        }
        if scene.top().is_none() {
            return Err(format!("{name} needs exactly one object that all others are inside of."));
        }
        Ok(())
    }

    /// Whether a scene is another one, or has it inside of it. No more than `steps`
    /// scenes can be inside of each other.
    pub(crate) fn contains(&self, name: &str, wanted: &str, steps: usize) -> bool {
        let objects = self.get(name).map_or(&[][..], |scene| &scene.objects);
        let mut inside = objects.iter().filter_map(|object| object.from.as_deref());
        name == wanted || steps > 0 && inside.any(|name| self.contains(name, wanted, steps - 1))
    }

    /// `name`, or `name 2` and so on if there already is such an object.
    pub fn free_name(&self, name: &str) -> String {
        numbered(name, |name| self.scene().objects.iter().any(|object| object.name == name))
    }
}

/// The name, or if it is taken the same with a number.
pub(crate) fn numbered(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    if !is_taken(name) {
        return name.to_owned();
    }
    let base = name.trim_end_matches(|letter: char| letter.is_ascii_digit()).trim_end();
    let base = if base.is_empty() { name } else { base };
    let mut numbered = (2..).map(|number| format!("{base} {number}"));
    numbered.find(|name| !is_taken(name)).expect("the search only ends with a name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lindworm_world::{Clip, DataTable, Language, Part, Sheet};

    fn object(id: u32, parent: Option<u32>) -> SceneObject {
        let part = Part { component: "place".to_owned(), fields: Vec::new() };
        let name = format!("Object {id}");
        SceneObject { id, name, from: None, parent, parts: vec![part] }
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
        assert_eq!(document.all().sheets, []);
        document.undo();
        assert_eq!(document.all().sheets, [sheet(8)]);
        document.undo();
        assert_eq!(document.all().sheets, []);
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
            Change::SetTable { name: "moths".to_owned(), table: Some(DataTable::new("")) },
            Change::SetLanguage { code: "nl".to_owned(), language: Some(Language::new("")) },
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
    fn a_gesture_that_is_given_up_cannot_be_redone() {
        let mut document = document();
        let rename = |name: &str| Change::Rename { object: 1, name: name.to_owned() };
        document.apply("Rename", [rename("Sun")]);
        let before = (document.scene().clone(), document.revision());
        document.apply_during(3, "Move", [set(1, "position", "1 2")]);
        document.apply_during(3, "Move", [set(1, "position", "3 4")]);

        assert!(!document.give_up(2), "another gesture made no changes");
        assert!(document.give_up(3));
        assert_eq!((document.scene(), document.revision()), (&before.0, before.1));
        assert_eq!(document.next_redo(), None);
        assert_eq!(document.next_undo().map(|step| step.name), Some("Rename"));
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
    fn many_objects_are_looked_at_like_a_single_one() {
        // Every fifth is on the outside, 13 is in something that is gone, and 1, 2 and 4
        // are in a circle.
        let parent = |id: u32| match id {
            1 | 2 => Some(id * 2),
            4 => Some(1),
            13 => Some(99),
            _ if id.is_multiple_of(5) => None,
            _ => Some(id * 7 % 40 + 1),
        };
        let objects = (1..=40).map(|id| object(id, parent(id))).collect();
        let document = Document::new(Scene { objects, ..Scene::default() });
        for step in 1..12 {
            let ids: Vec<u32> = (1..100).step_by(step).collect();
            let all = || document.scene().objects.iter().map(|object| object.id);
            let is_in = |id: u32, outer: &u32| document.is_inside(id, *outer);
            let inside = all().filter(|id| ids.iter().any(|outer| is_in(*id, outer)));
            assert_eq!(document.with_contents(&ids), inside.collect::<Vec<_>>());
            let is_inner = |id: u32| ids.iter().any(|outer| *outer != id && is_in(id, outer));
            let outer = all().filter(|id| ids.contains(id) && !is_inner(*id));
            assert_eq!(document.outermost(&ids), outer.collect::<Vec<_>>());
        }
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

    fn rename(object: u32, name: &str) -> Change {
        Change::Rename { object, name: name.to_owned() }
    }

    fn names(document: &Document) -> Vec<&str> {
        document.scenes().map(|(name, _)| name).collect()
    }

    /// `document()` with the scenes `gate`, `room` and `level`, which has a room with a
    /// gate inside of it.
    fn several() -> Document {
        let copy = |from: &str| SceneObject { from: Some(from.to_owned()), ..object(2, Some(1)) };
        let scene = |objects| Scene { objects, ..Scene::default() };
        let mut document = document();
        let add = |name: &str, scene: Scene| {
            let (name, scene) = (name.to_owned(), Box::new(scene));
            Change::AddScene { name, scene }
        };
        let changes = [
            add("room", scene(vec![object(1, None), copy("gate")])),
            add("level", scene(vec![object(1, None), copy("room"), object(3, None)])),
            add("gate", scene(vec![object(1, None)])),
        ];
        assert!(document.apply("Add", changes));
        document
    }

    #[test]
    fn undo_goes_to_the_scene_that_it_changes() {
        let mut document = several();
        assert_eq!(
            (names(&document), document.name()),
            (vec!["main", "gate", "level", "room"], "main")
        );
        document.apply("Main", [rename(1, "Sun")]);
        assert!(document.open("gate") && !document.open("gone"));
        document.apply("Gate", [rename(1, "Moon")]);
        document.open("room");
        assert_eq!(document.scene().objects[0].name, "Object 1");
        document.undo();
        assert_eq!((document.name(), &*document.scene().objects[0].name), ("gate", "Object 1"));
        document.undo();
        assert_eq!((document.name(), &*document.scene().objects[0].name), ("main", "Object 1"));
        document.redo();
        document.redo();
        assert_eq!((document.name(), &*document.scene().objects[0].name), ("gate", "Moon"));
    }

    #[test]
    fn scenes_come_and_go_as_steps() {
        let mut document = several();
        document.open("gate");
        let new = "doors/gate".to_owned();
        let source = Change::SetSource { object: 2, from: Some(new.clone()) };
        let changes = [
            Change::RenameScene { name: "gate".to_owned(), new },
            Change::In { scene: "room".to_owned(), changes: vec![source, rename(2, "Door")] },
        ];
        let before = document.all().clone();
        assert!(document.apply("Rename", changes));
        assert_eq!((document.name(), names(&document)[1]), ("doors/gate", "doors/gate"));
        let door = &document.get("room").unwrap().objects[1];
        assert_eq!((door.from.as_deref(), &*door.name), (Some("doors/gate"), "Door"));

        assert!(document.apply("Remove", [Change::RemoveScene { name: "doors/gate".to_owned() }]));
        assert_eq!(document.name(), "main", "the open one is gone");
        document.undo();
        assert_eq!(document.name(), "doors/gate");
        document.undo();
        assert_eq!((document.name(), document.all()), ("gate", &before));

        let taken = Change::RenameScene { name: "gate".to_owned(), new: "room".to_owned() };
        let main = Change::RemoveScene { name: "main".to_owned() };
        assert!(!document.apply("Impossible", [taken, main]));
    }

    #[test]
    fn everything_can_be_replaced_at_once() {
        let mut document = several();
        let before = document.all().clone();
        let mut new = before.clone();
        new.others.remove(0);
        new.others[0].1.objects.pop();
        new.others.push(("yard".to_owned(), Scene::default()));
        new.sheets.push(sheet(3));
        assert!(document.replace("Replace", new.clone()));
        assert_eq!(document.all(), &new);
        assert!(!document.replace("Replace", new));
        document.undo();
        assert_eq!(document.all(), &before);
    }

    #[test]
    fn a_scene_never_gets_into_itself() {
        let mut document = several();
        assert_eq!(document.can_place("room"), Ok(()));
        assert!(document.can_place("level").unwrap_err().contains("exactly one object"));
        assert!(document.can_place("main").is_err() && document.can_place("gone").is_err());
        document.open("gate");
        assert_eq!(document.can_place("gate").unwrap_err(), "A scene cannot be inside of itself.");
        assert_eq!(
            document.can_place("level").unwrap_err(),
            "level already has gate inside of it."
        );
    }
}
