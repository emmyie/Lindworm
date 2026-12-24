//! Managing the files of the project: making, renaming, moving and deleting.
//!
//! Every one of these is a step in the same history as the edits of the scene,
//! so that undo takes back the last thing, whatever it was.

use std::collections::HashMap;
use std::fs;

use lindworm_document::Change;
use lindworm_world::Part;

use crate::checks::uses_of_pictures;
use crate::code::mentions::Named;
use crate::code::uses;
use crate::names::{self, ComponentNames};
use crate::pictures::{self, is_picture};
use crate::project::files::{self, Kept};
use crate::project::{ANIMATIONS, FileChange, Listing, MAIN_FILE, OwnCode, SCENE_FILE};
use crate::workspace::Workspace;

const COMPONENT: &str = include_str!("../template/component.rs");

/// The changes to files that undo and redo can go through, by the tag that their
/// step has in the document.
#[derive(Default)]
pub struct FileSteps {
    steps: HashMap<u64, FileStep>,
    last_tag: u64,
}

struct FileStep {
    changes: Vec<FileChange>,
    is_made: bool,
}

/// What deleting a file or folder does.
#[derive(Default, Debug)]
pub struct Deletion {
    pub path: String,
    /// How many files are inside, if it is a folder.
    pub files: Option<usize>,
    pub components: Vec<String>,
    /// The objects that have one of these components.
    pub objects: Vec<String>,
    /// Other code files that use it, and in how many lines.
    pub uses: Vec<(String, usize)>,
    /// The objects that show one of the deleted pictures.
    pub without_picture: Vec<String>,
    /// Whether it is small enough to come back with undo.
    pub can_undo: bool,
}

/// Whether a game does not work without this file or folder.
pub fn is_needed(path: &str) -> bool {
    [MAIN_FILE, "src", "scenes", SCENE_FILE, "Cargo.toml"].contains(&path)
}

/// Whether the editor writes this file or folder together with the scene.
pub fn is_of_editor(path: &str) -> bool {
    path == ANIMATIONS || files::is_inside(path, ANIMATIONS)
}

/// Whether a file or folder is only found under its name.
pub fn has_fixed_name(path: &str) -> bool {
    is_needed(path) || is_of_editor(path) || path == pictures::FOLDER
}

/// Why a file or folder cannot be renamed, moved or deleted here.
pub fn keep_as_it_is(path: &str) -> String {
    let name = files::name(path);
    match path.strip_prefix(ANIMATIONS).and_then(|path| path.strip_prefix('/')) {
        Some(sheet) => {
            let picture = sheet.trim_end_matches(".frames");
            format!("{name} belongs to {picture}. Change or rename that picture instead.")
        }
        None => format!("The game needs {name} to be as it is."),
    }
}

/// The path relative to `src`, if it is in there.
fn in_source(path: &str) -> Option<&str> {
    path.strip_prefix("src/")
}

impl Workspace {
    // Undo and redo

    /// Returns what to tell the user.
    pub fn undo(&mut self) -> Option<String> {
        let tag = self.document.next_undo()?.tag;
        let problem = tag.and_then(|tag| self.cross_file_step(tag, false).err());
        self.keeping_the_scene_saved(tag.is_some(), |workspace| {
            let name = workspace.document.undo()?;
            Some(match problem {
                Some(problem) => format!("Undone: {name}. The files stay as they are. {problem}"),
                None => format!("Undone: {name}"),
            })
        })
    }

    pub fn redo(&mut self) -> Option<String> {
        let tag = self.document.next_redo()?.tag;
        let problem = tag.and_then(|tag| self.cross_file_step(tag, true).err());
        self.keeping_the_scene_saved(tag.is_some(), |workspace| {
            let name = workspace.document.redo()?;
            Some(match problem {
                Some(problem) => {
                    format!("Done again: {name}. The files stay as they are. {problem}")
                }
                None => format!("Done again: {name}"),
            })
        })
    }

    fn cross_file_step(&mut self, tag: u64, forward: bool) -> Result<(), String> {
        let Some(step) = self.file_steps.steps.get_mut(&tag) else { return Ok(()) };
        // It stayed as it was the last time.
        if step.is_made == forward {
            return Ok(());
        }
        self.code.save_all()?;
        let way = if forward { files::make } else { files::take_back };
        way(&self.folder, &step.changes)?;
        step.is_made = forward;
        for change in &step.changes {
            if let FileChange::Move { from, to } = change
                && let (Some(from), Some(to)) = (in_source(from), in_source(to))
            {
                let (from, to) = if forward { (from, to) } else { (to, from) };
                self.code.follow(&self.folder, from, to);
            }
        }
        self.look_at_files();
        Ok(())
    }

    /// Files change on disk at once. If the scene was saved as well, it stays
    /// saved, so that both always fit together.
    fn keeping_the_scene_saved<T>(
        &mut self,
        with_files: bool,
        change: impl FnOnce(&mut Workspace) -> T,
    ) -> T {
        let was_saved = self.is_scene_saved();
        let result = change(self);
        if with_files && was_saved && !self.is_scene_saved() {
            self.save();
        }
        result
    }

    /// Changes files and the scene in one step.
    pub fn change_files(
        &mut self,
        name: &str,
        changes: Vec<FileChange>,
        scene: Vec<Change>,
    ) -> Result<(), String> {
        self.file_steps.last_tag += 1;
        let tag = self.file_steps.last_tag;
        self.file_steps.steps.insert(tag, FileStep { changes, is_made: false });
        if let Err(problem) = self.cross_file_step(tag, true) {
            self.file_steps.steps.remove(&tag);
            return Err(problem);
        }
        self.keeping_the_scene_saved(true, |workspace| {
            workspace.document.apply_tagged(tag, name, scene);
        });
        Ok(())
    }

    /// Looks at what is on the disk now.
    pub fn look_at_files(&mut self) {
        self.files = self.folder.files();
        self.pictures.refresh(&self.folder, &self.files);
        self.code_files = self.folder.code_files();
        self.own_code = self.folder.own_code();
        self.code.refresh();
        self.code.close_deleted();
        self.look_at_code();
    }

    /// Finds out which pictures and animations the code names.
    pub fn look_at_code(&mut self) {
        let texts: Vec<(String, String)> =
            self.code_files.iter().map(|file| (file.clone(), self.code_text(file))).collect();
        self.code_mentions.refresh(texts.into_iter());
    }

    // Making

    /// Writes the code of a new component, and gives it to the selected objects.
    pub fn new_component(&mut self, typed: &str, folder: &str) -> Result<(), String> {
        let names = ComponentNames::new(typed)?;
        let code = COMPONENT.replace("{Type}", &names.type_name).replace("{table}", &names.table);
        let file = self.new_module(&names, folder, code, true)?;
        self.show_code(&file, None);
        Ok(())
    }

    /// Makes a file for code that is not a component.
    pub fn new_code_file(&mut self, typed: &str, folder: &str) -> Result<(), String> {
        let names = ComponentNames::new(typed)?;
        let code = format!("//! Say here what `{}` is for.\n", names.table);
        let file = self.new_module(&names, folder, code, false)?;
        self.show_code(&file, None);
        Ok(())
    }

    /// Returns the new file, relative to `src`.
    fn new_module(
        &mut self,
        names: &ComponentNames,
        folder: &str,
        code: String,
        is_component: bool,
    ) -> Result<String, String> {
        self.code.save_all()?;
        let table = &names.table;
        if self.own_code.iter().any(|own| own.module == *table) {
            return Err(format!("There already is code called {table}."));
        }
        // Code outside of `src` is never built.
        let folder =
            if folder == "src" || files::is_inside(folder, "src") { folder } else { "src" };
        let path = files::join(folder, &format!("{table}.rs"));
        let file = in_source(&path).unwrap_or(&path).to_owned();
        let before = self.read_main()?;
        let mut listing = Listing::new(&before);
        listing.add_module(table, &file);
        if is_component {
            listing.add_component(names).ok_or(
                "src/main.rs has no `lindworm::project!` list to add it to. Add it by hand.",
            )?;
        }
        let changes = vec![
            FileChange::Write { path, before: None, after: code },
            FileChange::Write {
                path: MAIN_FILE.to_owned(),
                before: Some(before),
                after: listing.text(),
            },
        ];
        let scene = if is_component { self.adding(table) } else { Vec::new() };
        self.change_files(&format!("Make {table}.rs"), changes, scene)?;
        Ok(file)
    }

    fn read_main(&self) -> Result<String, String> {
        self.folder.read(MAIN_FILE).map_err(|error| format!("{MAIN_FILE}: {error}"))
    }

    pub fn new_folder(&mut self, typed: &str, folder: &str) -> Result<String, String> {
        let path = files::join(folder, checked_name(typed)?);
        let change = FileChange::MakeFolder { path: path.clone() };
        self.change_files(
            &format!("Make the folder {}", files::name(&path)),
            vec![change],
            Vec::new(),
        )?;
        Ok(path)
    }

    /// Copies a file next to itself. The copy of a component is a component of
    /// its own. Returns the path of the copy.
    pub fn duplicate_file(&mut self, path: &str) -> Result<String, String> {
        if is_needed(path) || is_of_editor(path) {
            return Err(format!("{} can only exist once.", files::name(path)));
        }
        self.code.save_all()?;
        let folder = files::parent(path);
        if let Some(own) = self.module_of(path).cloned() {
            let content = self.folder.read(path).map_err(|error| format!("{path}: {error}"))?;
            let old = ComponentNames::of_existing(&own.module)?;
            let new = self.free_module(&own.module)?;
            let code = uses::rename(&content, &old, &new).unwrap_or(content);
            let is_component = own.components.contains(&own.module);
            let selection = std::mem::take(&mut self.selection);
            let made = self.new_module(&new, folder, code, is_component);
            self.selection = selection;
            return made.map(|file| format!("src/{file}"));
        }
        let content = fs::read(self.folder.path(path));
        let content = content.map_err(|error| format!("{path}: {error}"))?;
        let copy = self.free_path(path, &[]);
        let copied = self.moving_pictures(path, &copy);
        let scene = copied.iter().filter_map(|(picture, copy)| {
            let sheet = self.document.scene().sheet(picture).cloned();
            Some(Change::SetSheet { picture: copy.clone(), sheet: Some(sheet?) })
        });
        let scene = scene.collect();
        let change = FileChange::Add { path: copy.clone(), content };
        self.change_files(&format!("Duplicate {}", files::name(path)), vec![change], scene)?;
        Ok(copy)
    }

    fn free_module(&self, module: &str) -> Result<ComponentNames, String> {
        let stem = module.trim_end_matches(|letter: char| letter.is_ascii_digit() || letter == '_');
        let is_free = |name: &String| self.own_code.iter().all(|own| own.module != *name);
        let name = (2..).map(|number| format!("{stem}_{number}")).find(is_free);
        ComponentNames::new(&name.unwrap_or_default())
    }

    /// The module whose code is in this file.
    pub fn module_of(&self, path: &str) -> Option<&OwnCode> {
        let file = in_source(path)?;
        self.own_code.iter().find(|own| own.file == file)
    }

    // Renaming and moving

    /// Renames a file or folder. A component is renamed everywhere: in the code,
    /// and in the objects that have it. Returns the new path.
    pub fn rename_file(&mut self, path: &str, typed: &str) -> Result<String, String> {
        if has_fixed_name(path) {
            return Err(keep_as_it_is(path));
        }
        let folder = files::parent(path).to_owned();
        let Some(own) = self.module_of(path).filter(|own| !own.file.ends_with("mod.rs")).cloned()
        else {
            let name = checked_name(typed)?;
            let is_file = !self.folder.path(path).is_dir();
            let is_code = path.ends_with(".rs") && !name.ends_with(".rs");
            let name = if is_code {
                format!("{name}.rs")
            } else if is_file && is_picture(path) && !is_picture(name) {
                format!("{name}.png")
            } else {
                name.to_owned()
            };
            return self.move_to(path, files::join(&folder, &name), "Rename");
        };
        self.code.save_all()?;
        let old = ComponentNames::of_existing(&own.module)?;
        let new = ComponentNames::new(typed.trim().trim_end_matches(".rs"))?;
        if new == old {
            return Ok(path.to_owned());
        }
        if self.own_code.iter().any(|other| other.module == new.table) {
            return Err(format!("There already is code called {}.", new.table));
        }
        let to = files::join(&folder, &format!("{}.rs", new.table));
        let mut changes = Vec::new();
        for file in &self.code_files {
            let path = format!("src/{file}");
            let before = self.folder.read(&path).map_err(|error| format!("{path}: {error}"))?;
            let mut after = uses::rename(&before, &old, &new);
            if path == MAIN_FILE && folder != "src" {
                let mut listing = Listing::new(after.as_deref().unwrap_or(&before));
                listing.set_file(&new.table, in_source(&to).unwrap_or(&to));
                after = Some(listing.text());
            }
            if let Some(after) = after {
                changes.push(FileChange::Write { path, before: Some(before), after });
            }
        }
        changes.push(FileChange::Move { from: path.to_owned(), to: to.clone() });
        let scene = if own.components.contains(&old.table) {
            self.renaming_component(&old.table, &new.table)
        } else {
            Vec::new()
        };
        let name = format!("Rename {} to {}", old.table, new.table);
        self.change_files(&name, changes, scene)?;
        Ok(to)
    }

    /// Gives every object that has the component one with the new name and the
    /// same values.
    fn renaming_component(&self, old: &str, new: &str) -> Vec<Change> {
        let mut changes = Vec::new();
        for object in &self.document.scene().objects {
            let Some(place) = object.parts.iter().position(|part| part.component == old) else {
                continue;
            };
            let fields = object.parts[place].fields.clone();
            let part = Part { component: new.to_owned(), fields };
            changes.push(Change::RemovePart { object: object.id, component: old.to_owned() });
            changes.push(Change::AddPart { object: object.id, place, part });
        }
        changes
    }

    /// Puts a file or folder into another folder. Returns the new path.
    pub fn move_file(&mut self, path: &str, folder: &str) -> Result<String, String> {
        let name = files::name(path);
        if files::parent(path) == folder || path == folder || files::is_inside(folder, path) {
            return Ok(path.to_owned());
        }
        if has_fixed_name(path) {
            return Err(keep_as_it_is(path));
        }
        if is_of_editor(folder) {
            return Err(format!("The editor keeps {ANIMATIONS} for itself."));
        }
        let goes_to_source = folder == "src" || files::is_inside(folder, "src");
        if in_source(path).is_some() && !goes_to_source {
            return Err("Code has to stay in src, or it is not built.".to_owned());
        }
        let has_pictures = !self.moving_pictures(path, path).is_empty();
        if has_pictures && folder != pictures::FOLDER && !files::is_inside(folder, pictures::FOLDER)
        {
            return Err(
                "Pictures have to stay in pictures, or the game does not find them.".to_owned()
            );
        }
        self.move_to(path, files::join(folder, name), "Move")
    }

    fn move_to(&mut self, path: &str, to: String, verb: &str) -> Result<String, String> {
        if path == to {
            return Ok(to);
        }
        self.code.save_all()?;
        let mut changes = vec![FileChange::Move { from: path.to_owned(), to: to.clone() }];
        // The code keeps its name, and only the list says where it is.
        let before = self.read_main()?;
        let mut listing = Listing::new(&before);
        for own in &self.own_code {
            let file = format!("src/{}", own.file);
            if file == path || files::is_inside(&file, path) {
                let new = format!("{to}{}", &file[path.len()..]);
                listing.set_file(&own.module, in_source(&new).unwrap_or(&new));
            }
        }
        let after = listing.text();
        if after != before {
            let path = MAIN_FILE.to_owned();
            changes.push(FileChange::Write { path, before: Some(before), after });
        }
        let renamed = self.moving_pictures(path, &to);
        self.view.picture.follow(&renamed);
        let scene = self.renaming_pictures(&renamed);
        changes.extend(self.renaming_in_code(Named::Picture, &renamed)?);
        self.change_files(&format!("{verb} {}", files::name(path)), changes, scene)?;
        Ok(to)
    }

    // Deleting

    /// Finds out what deleting would do. Returns nothing if the game needs it.
    pub fn deletion(&self, path: &str) -> Option<Deletion> {
        if is_needed(path) || is_of_editor(path) {
            return None;
        }
        let own_code = self.code_in(path);
        let pictures = self.moving_pictures(path, path);
        let is_gone = |name: &str| pictures.iter().any(|(picture, _)| picture == name);
        let components: Vec<String> =
            own_code.iter().flat_map(|own| own.components.clone()).collect();
        let has_one =
            |parts: &[Part]| parts.iter().any(|part| components.contains(&part.component));
        let objects = self.document.scene().objects.iter().filter(|object| has_one(&object.parts));
        let objects = objects.map(|object| object.name.clone()).collect();
        let mut uses_of_it = Vec::new();
        for file in self.code_files.iter().filter(|file| *file != "main.rs") {
            if own_code.iter().any(|own| own.file == *file) {
                continue;
            }
            let code = self.code_text(file);
            let lines: usize = own_code.iter().map(|own| uses::count(&code, &own.module)).sum();
            let named = self.code_mentions.iter().filter(|(place, mention)| {
                place == file && mention.what == Named::Picture && is_gone(&mention.name)
            });
            let lines = lines + named.count();
            if lines > 0 {
                uses_of_it.push((file.clone(), lines));
            }
        }
        let mut without_picture: Vec<String> = Vec::new();
        for found in uses_of_pictures(self.document.scene(), self.components()) {
            let name = &found.object.name;
            if is_gone(found.picture) && without_picture.last() != Some(name) {
                without_picture.push(name.clone());
            }
        }
        let is_folder = self.folder.path(path).is_dir();
        let inside =
            |entry: &&files::FileEntry| !entry.is_folder && files::is_inside(&entry.path, path);
        Some(Deletion {
            path: path.to_owned(),
            files: is_folder.then(|| self.files.iter().filter(inside).count()),
            components,
            objects,
            uses: uses_of_it,
            without_picture,
            can_undo: matches!(Kept::read(&self.folder, path), Ok(Some(_))),
        })
    }

    /// The modules in a file or folder.
    fn code_in(&self, path: &str) -> Vec<OwnCode> {
        let is_in = |own: &&OwnCode| {
            let file = format!("src/{}", own.file);
            file == path || files::is_inside(&file, path)
        };
        self.own_code.iter().filter(is_in).cloned().collect()
    }

    /// Puts a file or folder into the trash. Its components are taken out of the
    /// list and off all objects.
    pub fn delete_file(&mut self, path: &str) -> Result<(), String> {
        if is_needed(path) || is_of_editor(path) {
            return Err(keep_as_it_is(path));
        }
        self.code.save_all()?;
        let kept = Kept::read(&self.folder, path)?;
        let own_code = self.code_in(path);
        let removal = FileChange::Remove { path: path.to_owned(), kept };
        self.forget_code(&format!("Delete {}", files::name(path)), &own_code, Some(removal))
    }

    /// Takes a module out of the game whose file is gone already.
    pub fn forget_missing(&mut self, module: &str) -> Result<(), String> {
        let own_code: Vec<OwnCode> =
            self.own_code.iter().filter(|own| own.module == module).cloned().collect();
        self.code.save_all()?;
        self.forget_code(&format!("Take out {}", names::title(module)), &own_code, None)
    }

    fn forget_code(
        &mut self,
        name: &str,
        own_code: &[OwnCode],
        removal: Option<FileChange>,
    ) -> Result<(), String> {
        let mut changes: Vec<FileChange> = removal.into_iter().collect();
        if !own_code.is_empty() {
            let before = self.read_main()?;
            let mut listing = Listing::new(&before);
            own_code.iter().for_each(|own| listing.remove_module(&own.module));
            let (path, after) = (MAIN_FILE.to_owned(), listing.text());
            changes.push(FileChange::Write { path, before: Some(before), after });
        }
        let components: Vec<&String> = own_code.iter().flat_map(|own| &own.components).collect();
        let mut scene = self.removing_everywhere(&components);
        if let Some(FileChange::Remove { path, .. }) = changes.first() {
            let pictures = self.moving_pictures(path, path).into_iter();
            scene.extend(pictures.map(|(picture, _)| Change::SetSheet { picture, sheet: None }));
        }
        self.change_files(name, changes, scene)
    }

    /// Takes components off all objects of the scene.
    pub fn removing_everywhere(&self, components: &[&String]) -> Vec<Change> {
        let mut changes = Vec::new();
        for object in &self.document.scene().objects {
            for part in object.parts.iter().filter(|part| components.contains(&&part.component)) {
                let component = part.component.clone();
                changes.push(Change::RemovePart { object: object.id, component });
            }
        }
        changes
    }
}

/// A name for a file or folder that is not code.
fn checked_name(typed: &str) -> Result<&str, String> {
    let name = typed.trim();
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':', '"', '<', '>']) {
        return Err("Use a name without dots at the start and without / \\ : \" < >.".to_owned());
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::{env, process};

    use super::*;
    use crate::actions::Request;
    use crate::project::{Builder, Folder};
    use crate::view::Dialog;
    use crate::workspace::{Conflict, Keep};

    /// A project in a folder of its own, which is deleted at the end.
    struct Bench {
        root: PathBuf,
        workspace: Workspace,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    impl Bench {
        /// A box with a component `weight`, which another one uses.
        fn new(name: &str) -> Bench {
            let root = env::temp_dir().join(format!("lindworm-{name}-{}", process::id()));
            Folder::create(&root, "Trial").unwrap();
            let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
            workspace.add_object("Box", None, [0.0, 0.0], Vec::new());
            workspace.new_component("Weight", "src").unwrap();
            let values = vec![(workspace.selection[0], "7".to_owned())];
            workspace.set_fields("weight", "speed", values, None);
            workspace.selection.clear();
            workspace.new_component("Sway", "src").unwrap();
            let sway = workspace.code.current().unwrap();
            sway.edit.move_to(usize::MAX, false);
            sway.edit.insert(
                "\nfn heavy(world: &World) -> usize {\n    world.weight.iter().count()\n}\n",
            );
            assert!(workspace.save());
            Bench { root, workspace }
        }

        /// The scene and all files, with their content.
        fn state(&self) -> Vec<(String, String)> {
            let folder = &self.workspace.folder;
            let mut state = vec![("scene".to_owned(), self.workspace.document.scene().write())];
            for entry in folder.files() {
                state.push((entry.path.clone(), folder.read(&entry.path).unwrap_or_default()));
            }
            assert!(self.workspace.is_saved(), "files and scene fit together on the disk");
            state
        }

        /// Undoes and repeats the last step, and compares everything.
        fn check_undo(&mut self, before: &[(String, String)]) {
            let after = self.state();
            assert_ne!(after, before);
            self.workspace.undo().unwrap();
            assert_eq!(self.state(), before);
            self.workspace.redo().unwrap();
            assert_eq!(self.state(), after);
            self.workspace.undo().unwrap();
            assert_eq!(self.state(), before);
        }

        fn main(&self) -> String {
            self.workspace.folder.read(MAIN_FILE).unwrap()
        }

        fn exists(&self, path: &str) -> bool {
            Path::new(&self.root).join(path).exists()
        }

        fn has(&self, component: &str) -> bool {
            let objects = &self.workspace.document.scene().objects;
            objects.iter().any(|object| object.part(component).is_some())
        }
    }

    #[test]
    fn deleting_a_component_leaves_nothing_behind() {
        let mut bench = Bench::new("deleting");
        let before = bench.state();
        let deletion = bench.workspace.deletion("src/weight.rs").unwrap();
        assert_eq!(deletion.components, ["weight"]);
        assert_eq!(deletion.objects, ["Box"]);
        assert_eq!(deletion.uses, [("sway.rs".to_owned(), 1)]);
        assert!(deletion.can_undo);
        assert!(bench.workspace.deletion("src/main.rs").is_none());

        bench.workspace.delete_file("src/weight.rs").unwrap();
        assert!(!bench.exists("src/weight.rs") && !bench.main().contains("weight"));
        assert!(!bench.has("weight"));
        assert!(bench.workspace.code.open.iter().all(|file| file.name != "weight.rs"));
        bench.check_undo(&before);
    }

    #[test]
    fn renaming_a_component_reaches_everything() {
        let mut bench = Bench::new("renaming");
        let before = bench.state();
        let new = bench.workspace.rename_file("src/weight.rs", "Heavy thing").unwrap();
        assert_eq!(new, "src/heavy_thing.rs");
        assert!(bench.main().contains("        heavy_thing: heavy_thing::HeavyThing,\n"));
        let folder = &bench.workspace.folder;
        assert!(folder.read(&new).unwrap().contains("pub struct HeavyThing {"));
        assert!(folder.read("src/sway.rs").unwrap().contains("world.heavy_thing.iter()"));
        let object = &bench.workspace.document.scene().objects[0];
        assert_eq!(object.part("heavy_thing").unwrap().field("speed"), Some("7"));
        assert!(bench.workspace.code.open.iter().any(|file| file.name == "heavy_thing.rs"));
        bench.check_undo(&before);

        for (path, name) in [("src/weight.rs", "sway"), ("src/weight.rs", "body"), (MAIN_FILE, "x")]
        {
            assert!(bench.workspace.rename_file(path, name).is_err(), "{path} to {name}");
        }
        assert_eq!(bench.state(), before);
    }

    /// The engine did not always have sprites.
    #[test]
    fn a_component_that_the_engine_has_as_well_can_be_renamed() {
        let mut bench = Bench::new("old-names");
        // As an older editor would have made it.
        for (path, old, new) in [
            (MAIN_FILE, "mod weight;", "mod sprite;"),
            (MAIN_FILE, "weight: weight::Weight,", "sprite: sprite::Sprite,"),
            ("scenes/main.scene", "  weight\n", "  sprite\n"),
            ("src/weight.rs", "struct Weight", "struct Sprite"),
            ("src/sway.rs", "world.weight", "world.sprite"),
        ] {
            let text = bench.workspace.folder.read(path).unwrap();
            assert!(text.contains(old), "{path}: {text}");
            bench.workspace.folder.write(path, &text.replace(old, new)).unwrap();
        }
        fs::rename(bench.root.join("src/weight.rs"), bench.root.join("src/sprite.rs")).unwrap();
        bench.workspace = Workspace::open_with(&bench.root, Builder::idle).unwrap();
        let findings = bench.workspace.findings();
        assert_eq!(findings[0].text, "The engine has a component called Sprite as well");
        bench.workspace.repair(&findings[0].repair.as_ref().unwrap().1);
        assert_eq!(bench.workspace.view.files.renaming.as_deref(), Some("src/sprite.rs"));

        bench.workspace.rename_file("src/sprite.rs", "Portrait").unwrap();
        assert!(bench.workspace.findings().is_empty());
        let object = &bench.workspace.document.scene().objects[0];
        assert_eq!(object.part("portrait").unwrap().field("speed"), Some("7"));
        assert!(bench.workspace.folder.read("src/sway.rs").unwrap().contains("world.portrait"));
    }

    #[test]
    fn files_can_be_put_into_folders() {
        let mut bench = Bench::new("folders");
        bench.workspace.new_folder("things", "src").unwrap();
        let before = bench.state();
        let new = bench.workspace.move_file("src/weight.rs", "src/things").unwrap();
        assert_eq!(new, "src/things/weight.rs");
        assert!(bench.main().contains("#[path = \"things/weight.rs\"]\nmod weight;\n"));
        assert_eq!(bench.workspace.code_of("weight").as_deref(), Some("things/weight.rs"));
        bench.check_undo(&before);

        bench.workspace.redo();
        let before = bench.state();
        bench.workspace.rename_file("src/things", "stuff").unwrap();
        assert!(bench.main().contains("#[path = \"stuff/weight.rs\"]\nmod weight;\n"));
        bench.check_undo(&before);
        bench.workspace.rename_file("src/things/weight.rs", "mass").unwrap();
        assert!(bench.main().contains("#[path = \"things/mass.rs\"]\nmod mass;\n"));
        bench.check_undo(&before);
        bench.workspace.delete_file("src/things").unwrap();
        assert!(!bench.exists("src/things") && !bench.has("weight"));
        bench.check_undo(&before);
        assert!(bench.workspace.move_file("src/sway.rs", "scenes").is_err());
        assert!(bench.workspace.move_file("src/things", "src/things").is_ok());
        assert_eq!(bench.state(), before);
    }

    #[test]
    fn copies_of_a_component_are_components() {
        let mut bench = Bench::new("copies");
        let before = bench.state();
        let copy = bench.workspace.duplicate_file("src/weight.rs").unwrap();
        assert_eq!(copy, "src/weight_2.rs");
        assert!(bench.main().contains("weight_2: weight_2::Weight2,"));
        let code = bench.workspace.folder.read(&copy).unwrap();
        assert!(code.contains("pub struct Weight2 {") && code.contains("in world.weight_2.iter()"));
        bench.check_undo(&before);
    }

    #[test]
    fn undo_never_throws_away_new_work() {
        let mut bench = Bench::new("new-work");
        bench.workspace.new_component("Lantern", "src").unwrap();
        let lantern = bench.workspace.code.current().unwrap();
        lantern.edit.insert("// hours of work\n");
        let said = bench.workspace.undo().unwrap();
        assert!(said.contains("src/lantern.rs was changed since then"), "{said}");
        let kept = bench.workspace.folder.read("src/lantern.rs").unwrap();
        assert!(kept.starts_with("// hours of work\n") && bench.main().contains("mod lantern;"));
        bench.workspace.redo().unwrap();
        assert!(bench.exists("src/lantern.rs"));
    }

    #[test]
    fn code_whose_file_is_gone_can_be_taken_out() {
        let mut bench = Bench::new("gone");
        fs::remove_file(bench.root.join("src/weight.rs")).unwrap();
        bench.workspace.look_at_files();
        let gone: Vec<&OwnCode> =
            bench.workspace.own_code.iter().filter(|own| !own.exists).collect();
        assert_eq!(gone.len(), 1);
        bench.workspace.forget_missing("weight").unwrap();
        assert!(!bench.main().contains("weight") && !bench.has("weight"));
        assert!(bench.workspace.own_code.iter().all(|own| own.exists));
    }

    #[test]
    fn code_that_changed_elsewhere_can_still_be_saved() {
        let mut bench = Bench::new("conflict");
        let workspace = &mut bench.workspace;
        let path = workspace.folder.code_path("sway.rs");
        for keep in [Keep::Mine, Keep::Theirs] {
            workspace.show_code("sway.rs", None);
            workspace.code.current().unwrap().edit.insert("// mine\n");
            let mine = workspace.code_text("sway.rs");
            fs::write(&path, "// theirs\n").unwrap();
            workspace.add_object("Other", None, [0.0, 0.0], Vec::new());

            assert!(!workspace.save());
            assert!(workspace.is_scene_saved(), "one file does not hold up the others");
            let Some(Dialog::Conflict(conflict)) = workspace.view.dialogs.take() else {
                panic!("nobody was asked");
            };
            assert_eq!(conflict, Conflict::Code("sway.rs".to_owned()));
            assert_eq!(fs::read_to_string(&path).unwrap(), "// theirs\n");

            workspace.resolve(conflict, keep);
            assert!(workspace.is_saved());
            let kept = if keep == Keep::Mine { &mine } else { "// theirs\n" };
            assert_eq!(fs::read_to_string(&path).unwrap(), kept);
            assert_eq!(workspace.code_text("sway.rs"), kept);
            if keep == Keep::Theirs {
                workspace.code.current().unwrap().edit.undo();
                assert_eq!(workspace.code_text("sway.rs"), mine);
            }
        }

        fs::remove_file(&path).unwrap();
        assert!(workspace.save(), "a deleted file is written again");
        assert!(path.exists());
    }

    #[test]
    fn text_that_is_not_wanted_any_more_does_not_come_back() {
        let mut bench = Bench::new("unwanted");
        let workspace = &mut bench.workspace;
        let is_left = |workspace: &Workspace| workspace.safety.left_behind(|_| None).is_some();
        workspace.show_code("sway.rs", None);
        workspace.code.current().unwrap().edit.insert("// a try\n");
        workspace.update_safety_copy();
        assert!(is_left(workspace));
        workspace.code.current().unwrap().edit.undo();
        assert!(workspace.leave(Request::CloseProject).is_some());
        assert!(!is_left(workspace));
    }
}
