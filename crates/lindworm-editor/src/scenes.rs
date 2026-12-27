//! What the user does with scenes: making them, going from one to another and playing
//! them.
//!
//! Scenes are a part of the document. Their files follow when everything is saved.

use std::collections::{HashMap, HashSet};

use lindworm_document::{Change, Document, scene_file};
use lindworm_link::{Moment, ObjectInfo};
use lindworm_world::{Chosen, MAIN, Scene, SceneObject};

use crate::actions::part;
use crate::filing::checked_name;
use crate::names::title;
use crate::outline::At;
use crate::project::files::{is_inside, join, name};
use crate::project::{FileEntry, SCENES};
use crate::stage::vector;
use crate::workspace::{Screen, Workspace};

/// The side of the regions of a level that was just made one that is loaded in them.
pub const USUAL_REGION: i32 = 128;

/// The name of the scene in this file of the project.
pub fn scene_name(path: &str) -> Option<&str> {
    path.strip_prefix(SCENES)?.strip_prefix('/')?.strip_suffix(".scene")
}

/// The file of a scene, relative to the project.
pub fn scene_path(name: &str) -> String {
    join(SCENES, &scene_file(name))
}

impl Workspace {
    /// Shows a scene in the middle of the window.
    pub fn show_scene(&mut self, name: &str) {
        if self.document.open(name) {
            self.screen = Screen::Scene;
            self.update_stage();
        }
    }

    /// Takes a scene off the row of tabs. The last one stays.
    pub fn close_scene(&mut self, place: usize) {
        if self.open_scenes.len() < 2 || place >= self.open_scenes.len() {
            return;
        }
        let closed = self.open_scenes.remove(place);
        if closed == self.document.name() {
            let next = self.open_scenes[place.min(self.open_scenes.len() - 1)].clone();
            self.show_scene(&next);
        }
    }

    /// Makes a scene with one object, so that it can be placed in others right away.
    /// Returns its name.
    pub fn new_scene(&mut self, typed: &str, folder: &str) -> Result<String, String> {
        let name = self.free_scene_name(typed, folder)?;
        let object = SceneObject {
            id: self.document.new_id(),
            name: title(&typed.trim().replace([' ', '-'], "_")),
            from: None,
            parent: None,
            parts: vec![part("place", &[])],
        };
        let scene = Scene { objects: vec![object], ..Scene::default() };
        let change = Change::AddScene { name: name.clone(), scene: Box::new(scene) };
        self.change_scenes(&format!("Make the scene {name}"), vec![change]);
        self.show_scene(&name);
        Ok(name)
    }

    /// Puts a copy of a scene into the open one, and selects it. `position` is
    /// relative to the parent.
    pub fn place_copy(&mut self, scene: &str, parent: Option<u32>, position: At) {
        if let Err(problem) = self.document.can_place(scene) {
            return self.complain(problem);
        }
        let Some(top) = self.document.get(scene).and_then(Scene::top) else { return };
        let object = SceneObject {
            id: self.document.new_id(),
            name: self.document.free_name(&top.name),
            from: Some(scene.to_owned()),
            parent,
            parts: vec![part("place", &[("position", &vector(position))])],
        };
        let id = object.id;
        let end = self.document.scene().objects.len();
        let change = Change::Insert(vec![(end, object)]);
        self.document.apply(&format!("Place {scene}"), [change]);
        self.select(Some(id));
    }

    /// Makes a scene of the selected object with its contents, and puts a copy of
    /// it in their place, as one step. Returns the name of the scene.
    pub fn make_scene_from_selection(&mut self) -> Result<String, String> {
        let object = self.first_selected().ok_or("Select an object first.")?.clone();
        if let Some((from, to)) = self.document.link_across(object.id) {
            return Err(format!(
                "{} points at {}, and only one of them would be in the new scene.",
                from.name, to.name
            ));
        }
        let name = self.scene_name_for(&object.name)?;
        let inside = self.document.with_contents(&[object.id]);
        let inside: HashSet<u32> = inside.into_iter().collect();
        let objects = &self.document.scene().objects;
        let mut moved: Vec<SceneObject> =
            objects.iter().filter(|other| inside.contains(&other.id)).cloned().collect();
        for top in moved.iter_mut().filter(|other| other.id == object.id) {
            top.parent = None;
            for place in top.parts.iter_mut().filter(|part| part.component == "place") {
                place.fields.retain(|(field, _)| field != "position");
            }
        }
        // The copy takes over the id, so that what points at the object still does.
        let mut copy =
            SceneObject { from: Some(name.clone()), parts: Vec::new(), ..object.clone() };
        if let Some(place) = object.part("place") {
            let position = place.field("position").map(|position| ("position", position));
            copy.parts.push(part("place", position.as_slice()));
        }
        let kept_before = objects.iter().take_while(|other| other.id != object.id);
        let place = kept_before.filter(|other| !inside.contains(&other.id)).count();
        let scene = Scene { objects: moved, ..Scene::default() };
        let changes = vec![
            Change::AddScene { name: name.clone(), scene: Box::new(scene) },
            Change::Remove(inside.into_iter().collect()),
            Change::Insert(vec![(place, copy)]),
        ];
        self.change_scenes(&format!("Make the scene {name}"), changes);
        self.select(Some(object.id));
        self.say_with_undo(format!("{} is now a copy of the scene {name}", object.name));
        Ok(name)
    }

    /// A name that no scene has yet, after the name of an object.
    fn scene_name_for(&self, object: &str) -> Result<String, String> {
        let base = checked_name(object)
            .map_err(|problem| format!("A scene cannot be called like {object}. {problem}"))?;
        let numbered = (2..100).map(|number| format!("{base} {number}"));
        let mut names = std::iter::once(base.to_owned()).chain(numbered);
        let free = names.find_map(|name| self.free_scene_name(&name, SCENES).ok());
        free.ok_or_else(|| format!("There are too many scenes called {base}."))
    }

    /// Turns the selected copy into ordinary objects with the same values.
    pub fn unlink_selected(&mut self) {
        let Some(&id) = self.selection.first() else { return };
        let Some(changes) = self.document.unlink(id) else {
            let problem = "Its scene is gone, or has more than one object at the top.";
            return self.complain(problem);
        };
        let name = self.selection_name();
        self.document.apply(&format!("Unlink {name}"), changes);
        self.say_with_undo(format!("{name} is no longer a copy"));
    }

    /// Where an object of the running game is written: the name of the scene, and
    /// the object in it. There is nothing for what the rules made themselves.
    ///
    /// For one object. A list of them needs [`Origins`].
    pub fn written(&self, moment: &Moment, object: &ObjectInfo) -> Option<(&str, &SceneObject)> {
        written_in(&Unsorted { document: &self.document, moment }, moment.level, object)
    }

    /// Goes to where the object that is watched in the running game is written.
    pub fn show_written(&mut self) {
        let Some((scene, object)) = self.watched_elsewhere() else { return };
        self.show_scene(&scene);
        self.select(Some(object));
    }

    /// The scene and the object that the watched one is written as, if it is not in the
    /// scene that is open.
    pub fn watched_elsewhere(&self) -> Option<(String, u32)> {
        let moment = self.run.moment()?;
        let object = moment.objects.iter().find(|object| Some(object.id) == self.run.watched())?;
        let (scene, object) = self.written(moment, object)?;
        (scene != self.document.name()).then(|| (scene.to_owned(), object.id))
    }

    /// The object of the open scene that a running one is.
    pub fn origin(&self, moment: &Moment, object: &ObjectInfo) -> Option<u32> {
        let (scene, object) = self.written(moment, object)?;
        (scene == self.document.name()).then_some(object.id)
    }

    /// The name of a new scene in this folder of the project.
    pub fn free_scene_name(&self, typed: &str, folder: &str) -> Result<String, String> {
        let typed = checked_name(typed)?;
        let typed = typed.strip_suffix(".scene").unwrap_or(typed);
        let folder = folder.strip_prefix(SCENES).unwrap_or_default().trim_start_matches('/');
        let name = join(folder, typed);
        let is_it = |other: &str| other.to_lowercase() == name.to_lowercase();
        let mut damaged = self.damaged_files().scenes.keys();
        if self.document.scenes().any(|(other, _)| is_it(other)) || damaged.any(|name| is_it(name))
        {
            return Err(format!("There already is a scene called {name}."));
        }
        Ok(name)
    }

    /// Changes which scenes there are. Their files change at once, unless there is other
    /// work that is not saved.
    pub fn change_scenes(&mut self, step: &str, changes: Vec<Change>) {
        self.keeping_the_scene_saved(true, |workspace| workspace.document.apply(step, changes));
        self.look_at_files();
    }

    /// Lets the list of files show the scenes as they are in the editor.
    pub fn with_unsaved_scenes(&self, mut files: Vec<FileEntry>) -> Vec<FileEntry> {
        let is_there = |name: &str| {
            self.document.get(name).is_some() || self.damaged_files().scenes.contains_key(name)
        };
        files.retain(|entry| entry.is_folder || scene_name(&entry.path).is_none_or(is_there));
        for (name, _) in self.document.scenes() {
            let path = scene_path(name);
            if files.iter().any(|entry| entry.path == path) {
                continue;
            }
            // Its folders may be new as well.
            let folders = path.match_indices('/').map(|(end, _)| &path[..end]);
            let missing: Vec<FileEntry> = folders
                .filter(|folder| files.iter().all(|entry| entry.path != *folder))
                .map(|folder| FileEntry { path: folder.to_owned(), is_folder: true })
                .collect();
            for entry in
                missing.into_iter().chain([FileEntry { path: path.clone(), is_folder: false }])
            {
                let place = place_for(&files, &entry);
                files.insert(place, entry);
            }
        }
        files
    }

    /// Everything a run starts from. `chosen` is what the player chose before it, as in
    /// [`Chosen::lines`].
    pub fn scene_to_play(&self, chosen: &[String]) -> String {
        let level = self.played_level.as_deref().filter(|level| self.document.get(level).is_some());
        let all = self.document.all();
        let mut chosen = Chosen::from_lines(chosen, &all.game);
        if !self.view.language.is_empty() {
            chosen.settings.language.clone_from(&self.view.language);
        }
        all.write_as(level, &chosen)
    }

    /// Which scene the button that plays a single one is about.
    pub fn single_scene(&self) -> Option<&str> {
        Some(self.document.name()).filter(|name| *name != MAIN)
    }
}

/// What has to be looked up to find where an object of the running game is written.
/// `'a` is how long the scenes are there.
trait Places<'a> {
    /// The object of the running game with this id.
    fn running(&self, id: u64) -> Option<&ObjectInfo>;
    /// The object with this id in the scene with this name, and that name.
    fn object(&self, scene: &str, id: u32) -> Option<(&'a str, &'a SceneObject)>;
    /// The object that has all others of a scene inside of it.
    fn top(&self, scene: &str) -> Option<&'a SceneObject>;
    /// The only scene besides the main one whose top object has this name.
    fn scene_with_top(&self, name: &str) -> Option<(&'a str, &'a SceneObject)>;
    /// How many scenes there are.
    fn scenes(&self) -> usize;
}

/// Where `object` of a running game is written. `level` is the object that the open
/// level of the game is in.
fn written_in<'a>(
    places: &impl Places<'a>,
    level: Option<u64>,
    object: &ObjectInfo,
) -> Option<(&'a str, &'a SceneObject)> {
    let Some(id) = object.scene_id else {
        // A copy that rules add has the name of the object at the top of its scene.
        let is_level = level == Some(object.id);
        return if is_level { None } else { places.scene_with_top(&object.name) };
    };
    let Some(outer) = object.part_of else { return places.object(MAIN, id) };
    let around = places.running(outer)?;
    if level == Some(outer) {
        // The level has the name of its scene.
        return places.object(&around.name, id);
    }
    // Inside of a copy. It can be written in the scene of the copy, or in one
    // that this scene is a copy of.
    let (scene, copy) = written_in(places, level, around)?;
    let mut from = if around.scene_id.is_none() { Some(scene) } else { copy.from.as_deref() };
    for _ in 0..places.scenes() {
        let top = places.top(from?)?;
        let found = places.object(from?, id);
        if let Some(found) = found.filter(|(_, object)| object.id != top.id) {
            return Some(found);
        }
        from = top.from.as_deref();
    }
    None
}

/// Goes through the lists from their start, which is quickest for a single object.
struct Unsorted<'a, 'm> {
    document: &'a Document,
    moment: &'m Moment,
}

impl<'a> Places<'a> for Unsorted<'a, '_> {
    fn running(&self, id: u64) -> Option<&ObjectInfo> {
        self.moment.objects.iter().find(|object| object.id == id)
    }

    fn object(&self, scene: &str, id: u32) -> Option<(&'a str, &'a SceneObject)> {
        let (name, scene) = self.document.scenes().find(|(other, _)| *other == scene)?;
        Some((name, scene.get(id)?))
    }

    fn top(&self, scene: &str) -> Option<&'a SceneObject> {
        self.document.get(scene)?.top()
    }

    fn scene_with_top(&self, name: &str) -> Option<(&'a str, &'a SceneObject)> {
        let others = self.document.scenes().filter(|(scene, _)| *scene != MAIN);
        let tops = others.filter_map(|(scene, objects)| Some((scene, objects.top()?)));
        let mut found = tops.filter(|(_, top)| top.name == name);
        let first = found.next();
        first.filter(|_| found.next().is_none())
    }

    fn scenes(&self) -> usize {
        self.document.scenes().count()
    }
}

/// What a scene has, by id.
struct Indexed<'a> {
    name: &'a str,
    objects: HashMap<u32, &'a SceneObject>,
    top: Option<&'a SceneObject>,
}

/// Where the objects of a running game are written, for as many of them as are asked
/// about. It goes through the game and the scenes once, and not once for each.
pub struct Origins<'a> {
    open: &'a str,
    level: Option<u64>,
    running: HashMap<u64, &'a ObjectInfo>,
    scenes: HashMap<&'a str, Indexed<'a>>,
    /// The scenes by the name of their top object. Nothing if several have it.
    tops: HashMap<&'a str, Option<(&'a str, &'a SceneObject)>>,
}

impl<'a> Origins<'a> {
    pub fn new(document: &'a Document, moment: &'a Moment) -> Origins<'a> {
        let mut running = HashMap::new();
        for object in moment.objects.iter() {
            running.entry(object.id).or_insert(object);
        }
        let mut scenes = HashMap::new();
        let mut tops = HashMap::new();
        for (name, scene) in document.scenes() {
            let mut objects = HashMap::new();
            for object in &scene.objects {
                objects.entry(object.id).or_insert(object);
            }
            let top = scene.top();
            if let Some(top) = top.filter(|_| name != MAIN) {
                let shared = |found: &mut Option<_>| *found = None;
                tops.entry(top.name.as_str()).and_modify(shared).or_insert(Some((name, top)));
            }
            scenes.entry(name).or_insert(Indexed { name, objects, top });
        }
        Origins { open: document.name(), level: moment.level, running, scenes, tops }
    }

    /// Like [`Workspace::written`].
    pub fn written(&self, object: &ObjectInfo) -> Option<(&'a str, &'a SceneObject)> {
        written_in(self, self.level, object)
    }

    /// Like [`Workspace::origin`].
    pub fn origin(&self, object: &ObjectInfo) -> Option<u32> {
        let (scene, object) = self.written(object)?;
        (scene == self.open).then_some(object.id)
    }
}

impl<'a> Places<'a> for Origins<'a> {
    fn running(&self, id: u64) -> Option<&ObjectInfo> {
        self.running.get(&id).copied()
    }

    fn object(&self, scene: &str, id: u32) -> Option<(&'a str, &'a SceneObject)> {
        let scene = self.scenes.get(scene)?;
        Some((scene.name, *scene.objects.get(&id)?))
    }

    fn top(&self, scene: &str) -> Option<&'a SceneObject> {
        self.scenes.get(scene)?.top
    }

    fn scene_with_top(&self, name: &str) -> Option<(&'a str, &'a SceneObject)> {
        self.tops.get(name).copied().flatten()
    }

    fn scenes(&self) -> usize {
        self.scenes.len()
    }
}

/// Where a file or folder goes in the list, which has the folders first.
fn place_for(files: &[FileEntry], new: &FileEntry) -> usize {
    let folder = crate::project::files::parent(&new.path);
    let start = files.iter().position(|entry| entry.path == folder).map_or(0, |place| place + 1);
    let inside = files[start..].iter().take_while(|entry| is_inside(&entry.path, folder));
    let key = |entry: &FileEntry| (!entry.is_folder, name(&entry.path).to_lowercase());
    let mut place = start;
    for (offset, entry) in inside.enumerate() {
        let is_neighbour = crate::project::files::parent(&entry.path) == folder;
        if is_neighbour && key(entry) > key(new) {
            return start + offset;
        }
        place = start + offset + 1;
    }
    place
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use super::*;
    use crate::project::{Builder, Folder};

    fn open(root: &std::path::Path) -> Workspace {
        Workspace::open_with(root, Builder::idle).unwrap()
    }

    fn listed(workspace: &Workspace) -> Vec<&str> {
        let files = workspace.files.iter().map(|entry| entry.path.as_str());
        files.filter(|path| path.starts_with(SCENES)).collect()
    }

    #[test]
    fn scenes_are_made_shown_and_saved() {
        let root = std::env::temp_dir().join(format!("lindworm-tabs-{}", std::process::id()));
        Folder::create(&root, "Caves").unwrap();
        let mut workspace = open(&root);
        let first = workspace.new_scene("Night gate", "src").unwrap();
        assert_eq!((&*first, workspace.document.name()), ("Night gate", "Night gate"));
        assert!(root.join("scenes/Night gate.scene").exists(), "all was saved, so this is too");
        assert_eq!(workspace.document.scene().objects[0].name, "Night gate");
        assert!(workspace.new_scene("night GATE", SCENES).is_err());
        assert_eq!(workspace.open_scenes, ["main", "Night gate"]);

        // With unsaved work, new files wait as well.
        workspace.add_object("Post", None, [1.0, 0.0], Vec::new());
        let post = workspace.selection.clone();
        workspace.new_folder("levels", SCENES).unwrap();
        workspace.new_scene("cave", "scenes/levels").unwrap();
        assert!(workspace.selection.is_empty() && !root.join("scenes/levels/cave.scene").exists());
        let all = [
            "scenes",
            "scenes/levels",
            "scenes/levels/cave.scene",
            "scenes/main.scene",
            "scenes/Night gate.scene",
        ];
        assert_eq!(listed(&workspace), all);
        assert!(workspace.is_scene_saved("main") && !workspace.is_scene_saved("Night gate"));

        // Undo goes to where something changes.
        workspace.undo();
        assert_eq!((workspace.document.name(), workspace.open_scenes.len()), ("main", 2));
        workspace.undo();
        workspace.undo();
        assert_eq!(workspace.document.name(), "Night gate");
        assert_eq!(workspace.document.scene().get(post[0]), None);
        for _ in 0..3 {
            workspace.redo();
        }
        assert!(workspace.save());
        workspace.let_go();
        assert_eq!(open(&root).document.all(), workspace.document.all());

        workspace.show_scene("levels/cave");
        assert_eq!(workspace.single_scene(), Some("levels/cave"));
        workspace.played_level = Some("levels/cave".to_owned());
        let played = Scene::parse(&workspace.scene_to_play(&[])).unwrap();
        assert_eq!((played.level.as_deref(), played.others.len()), (Some("levels/cave"), 2));
        workspace.close_scene(2);
        assert_eq!(workspace.document.name(), "Night gate");
        for _ in 0..3 {
            workspace.close_scene(0);
        }
        assert_eq!(workspace.open_scenes, ["Night gate"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_scene_made_from_objects_leaves_a_copy_in_their_place() {
        let root = std::env::temp_dir().join(format!("lindworm-make-{}", std::process::id()));
        Folder::create(&root, "Caves").unwrap();
        let mut workspace = open(&root);
        let lamp = workspace.add_object("Lamp", None, [3.0, 2.0], vec![part("shape", &[])]);
        let glow = workspace.add_object("Glow", Some(lamp), [0.0, 1.0], Vec::new());
        let post = workspace.add_object("Post", None, [0.0, 0.0], vec![part("hinge", &[])]);
        workspace.set_fields("hinge", "to", vec![(post, format!("{glow:08x}"))], None);
        workspace.select(Some(lamp));
        let refused = workspace.make_scene_from_selection().unwrap_err();
        assert!(refused.starts_with("Post points at Glow"), "{refused}");

        // What points at the object itself stays right.
        workspace.set_fields("hinge", "to", vec![(post, format!("{lamp:08x}"))], None);
        assert!(workspace.save());
        let before = workspace.document.all().clone();
        assert_eq!(workspace.make_scene_from_selection().unwrap(), "Lamp");
        let ids: Vec<u32> = workspace.document.scene().objects.iter().map(|o| o.id).collect();
        assert_eq!((ids, &workspace.selection), (vec![lamp, post], &vec![lamp]));
        let copy = workspace.document.scene().get(lamp).unwrap();
        assert_eq!(copy.from.as_deref(), Some("Lamp"));
        assert_eq!(copy.parts, [part("place", &[("position", "3 2")])]);
        let made = &workspace.document.get("Lamp").unwrap().objects;
        assert_eq!(made[0].parts, [part("place", &[]), part("shape", &[])]);
        assert_eq!(made[1].parent, Some(lamp));
        assert!(root.join("scenes/Lamp.scene").exists(), "all was saved, so this is too");

        workspace.undo();
        assert_eq!(workspace.document.all(), &before);

        workspace.redo();
        workspace.select(Some(lamp));
        assert_eq!(workspace.make_scene_from_selection().unwrap(), "Lamp 2", "a copy of a copy");
        fs::remove_dir_all(root).unwrap();
    }

    const RUNNING: &str = "lindworm-scene 1

object 00000001 Camera

scene cave

object 00000001 Floor

object 00000002 Way out
  from portal

scene portal

object 00000001 Portal

object 00000002 Glow
  in 00000001
";

    /// The same ids are in all three scenes, so only where an object came from tells
    /// which one it is.
    #[test]
    fn running_objects_are_those_of_the_scene_that_they_are_written_in() {
        let root = std::env::temp_dir().join(format!("lindworm-running-{}", std::process::id()));
        Folder::create(&root, "Caves").unwrap();
        let mut workspace = open(&root);
        workspace.document.replace("Trial", Scene::parse(RUNNING).unwrap());
        let object = |id, scene_id, part_of, name: &str| ObjectInfo {
            id,
            scene_id,
            part_of,
            name: name.to_owned(),
            parent: part_of,
            far_away: false,
        };
        let objects = vec![
            object(1, Some(1), None, "Camera"),
            object(2, None, None, "cave"),
            object(3, Some(1), Some(2), "Floor"),
            object(4, Some(2), Some(2), "Way out"),
            object(5, Some(2), Some(4), "Glow"),
            object(6, None, None, "Spark"),
            // Added by the rules, as a copy of a scene.
            object(7, None, None, "Portal"),
            object(8, Some(2), Some(7), "Glow"),
        ];
        let objects = Arc::new(objects);
        let moment = Moment { level: Some(2), objects, ..Moment::default() };
        let scene = |object| workspace.written(&moment, object).map_or("", |(scene, _)| scene);
        // A list of them finds the same as one at a time.
        let as_one = |workspace: &Workspace| {
            let origins = Origins::new(&workspace.document, &moment);
            for object in moment.objects.iter() {
                assert_eq!(origins.written(object), workspace.written(&moment, object));
                assert_eq!(origins.origin(object), workspace.origin(&moment, object));
            }
        };
        let scenes: Vec<&str> = moment.objects.iter().map(scene).collect();
        assert_eq!(scenes, ["main", "", "cave", "cave", "portal", "", "portal", "portal"]);
        let origins = |workspace: &Workspace| {
            let origin = |object| workspace.origin(&moment, object);
            moment.objects.iter().filter_map(origin).collect::<Vec<_>>()
        };
        for (open, expected) in [("main", vec![1]), ("cave", vec![1, 2]), ("portal", vec![2, 1, 2])]
        {
            workspace.show_scene(open);
            assert_eq!(origins(&workspace), expected, "{open}");
            as_one(&workspace);
        }

        workspace.show_scene("main");
        workspace.run.pretend(moment.clone(), &[]);
        workspace.select_running(Some(8));
        assert_eq!(workspace.watched_elsewhere(), Some(("portal".to_owned(), 2)));
        workspace.show_written();
        assert_eq!((workspace.document.name(), &workspace.selection), ("portal", &vec![2]));

        // With two that could be it, there is none.
        let copy = workspace.document.get("portal").unwrap().clone();
        let copy = Change::AddScene { name: "gate".to_owned(), scene: Box::new(copy) };
        workspace.document.apply("Copy", [copy]);
        assert!(workspace.written(&moment, &moment.objects[6]).is_none());
        assert!(workspace.written(&moment, &moment.objects[7]).is_none());
        as_one(&workspace);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_crash_loses_no_scene() {
        let root = std::env::temp_dir().join(format!("lindworm-rescue-{}", std::process::id()));
        Folder::create(&root, "Caves").unwrap();
        let mut workspace = open(&root);
        workspace.add_object("Lamp", None, [0.0, 0.0], Vec::new());
        workspace.new_scene("cave", SCENES).unwrap();
        workspace.update_safety_copy();
        workspace.let_go();
        let mut again = open(&root);
        assert!(again.document.get("cave").is_none());
        let Some(crate::view::Dialog::Rescue(rescue)) = again.view.dialogs.take() else {
            panic!("it is offered");
        };
        again.bring_back(&rescue.unsaved).unwrap();
        assert_eq!(again.document.all(), workspace.document.all());
        fs::remove_dir_all(root).unwrap();
    }
}
