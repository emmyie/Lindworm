//! Managing the files of the project: making, renaming, moving and deleting.
//!
//! Every one of these is a step in the same history as the edits of the scene,
//! so that undo takes back the last thing, whatever it was.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use lindworm_document::{Change, Document};
use lindworm_link::{ComponentInfo, FieldKind};
use lindworm_world::{DataRow, DataTable, MAIN, Part, Scene};

use crate::assets::Asset;
use crate::checks::uses_of_scenes;
use crate::code::mentions::Named;
use crate::code::uses;
use crate::languages::language_code;
use crate::names::{self, ComponentNames};
use crate::project::files::{self, Kept};
use crate::project::{
    ACTIONS, ANIMATIONS, FileChange, GAME_SETTINGS, LANGUAGES, Listing, MAIN_FILE, OnDisk, OwnCode,
    SCENE_FILE, SCENES, Stamp, TABLES,
};
use crate::scenes::{scene_name, scene_path};
use crate::stage;
use crate::tables::{renaming_values, table_name};
use crate::workspace::Workspace;

const COMPONENT: &str = include_str!("../template/component.rs");
const TABLE: &str = include_str!("../template/table.rs");

/// What a new file of code is for.
enum Makes {
    Component,
    /// A table with these rows.
    Table(Vec<DataRow>),
    /// Something that the list in `main.rs` does not name.
    Nothing,
}

/// Why a scene file does not read, if it does not.
fn why_unreadable(path: &Path) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(text) => {
            Scene::parse(&text).err().map(|error| format!("line {}: {}", error.line, error.problem))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => Some(error.to_string()),
    }
}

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
    /// The tables that go away, and how many rows they have.
    pub tables: Vec<(String, usize)>,
    /// The objects that have one of these components.
    pub objects: Vec<String>,
    /// Other code files that use it, and in how many lines.
    pub uses: Vec<(String, usize)>,
    /// The objects that show one of the deleted pictures.
    pub without_picture: Vec<String>,
    /// Whether the icon of the game is in it.
    pub has_icon: bool,
    /// The objects that play one of the deleted sounds.
    pub without_sound: Vec<String>,
    /// The objects that write with one of the deleted fonts.
    pub without_font: Vec<String>,
    /// Whether it is about scenes, which do not go to the trash.
    pub is_of_scenes: bool,
    /// The scenes that stay and have copies of a deleted one.
    pub with_copies: Vec<String>,
    /// The scenes that stay and have fields that lead to a deleted one.
    pub leading_there: Vec<String>,
    /// Whether it is small enough to come back with undo.
    pub can_undo: bool,
}

/// Whether a game does not work without this file or folder.
pub fn is_needed(path: &str) -> bool {
    [MAIN_FILE, "src", "scenes", SCENE_FILE, "Cargo.toml"].contains(&path)
}

/// Whether the editor writes this file or folder together with the scene.
pub fn is_of_editor(path: &str) -> bool {
    files::is_within(path, ANIMATIONS)
        || files::is_within(path, TABLES)
        || files::is_within(path, LANGUAGES)
        || [ACTIONS, GAME_SETTINGS].contains(&path)
}

/// Whether a file or folder is only found under its name.
pub fn has_fixed_name(path: &str) -> bool {
    is_needed(path) || is_of_editor(path) || Asset::ALL.iter().any(|asset| path == asset.folder())
}

/// Why a file or folder cannot be renamed, moved or deleted here.
pub fn keep_as_it_is(path: &str) -> String {
    let name = files::name(path);
    match path.strip_prefix(ANIMATIONS).and_then(|path| path.strip_prefix('/')) {
        Some(sheet) => {
            let picture = sheet.trim_end_matches(".frames");
            format!("{name} belongs to {picture}. Change or rename that picture instead.")
        }
        None if table_name(path).is_some() => {
            let code = "Rename or delete its code in src, and the rows follow.";
            format!("{name} is what you fill on the page Data. {code}")
        }
        None if language_code(path).is_some() => {
            format!("{name} is what you fill on the page Data, under Translations.")
        }
        None if path == ACTIONS => format!("{name} is what you make on the page Input."),
        None if path == GAME_SETTINGS => {
            format!("{name} is what you choose in the settings, on the page Project.")
        }
        None => format!("The game needs {name} to be as it is."),
    }
}

/// The path relative to `src`, if it is in there.
fn in_source(path: &str) -> Option<&str> {
    path.strip_prefix("src/")
}

/// Whether the game has to be built again. It gets pictures, sounds and fonts
/// without that.
fn changes_code(change: &FileChange) -> bool {
    let is_code = |path: &String| path == "src" || in_source(path).is_some();
    match change {
        FileChange::Move { from, to } => is_code(from) || is_code(to),
        FileChange::Write { path, .. }
        | FileChange::Add { path, .. }
        | FileChange::Replace { path, .. }
        | FileChange::Remove { path, .. } => is_code(path),
        FileChange::MakeFolder { .. } => false,
    }
}

impl Workspace {
    // Undo and redo

    /// Returns what to tell the user.
    pub fn undo(&mut self) -> Option<String> {
        let tag = self.document.next_undo()?.tag;
        let problem = tag.and_then(|tag| self.cross_file_step(tag, false).err());
        self.keeping_the_scene_saved(tag.is_some(), |workspace| {
            let name = workspace.document.undo()?;
            workspace.follow_document();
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
            workspace.follow_document();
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
        // Going the other way failed the last time, so the files are there already.
        if step.is_made == forward {
            return Ok(());
        }
        self.code.save_all()?;
        let way = if forward { files::make } else { files::take_back };
        way(&self.folder, &step.changes)?;
        step.is_made = forward;
        if step.changes.iter().any(changes_code) {
            self.builder.code_changed_with_scenes();
        }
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
    pub fn keeping_the_scene_saved<T>(
        &mut self,
        with_files: bool,
        change: impl FnOnce(&mut Workspace) -> T,
    ) -> T {
        let was_saved = self.are_scenes_saved();
        let result = change(self);
        if with_files && was_saved && !self.are_scenes_saved() {
            self.save();
            // Whoever called says next that the change worked.
            self.hold_complaint();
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
        // What is gathered meanwhile is older.
        self.looking = None;
        let on_disk = self.folder.look();
        self.take_files(on_disk);
    }

    /// Like [`Workspace::look_at_files`], with what was gathered already.
    pub fn take_files(&mut self, mut on_disk: OnDisk) {
        let found = std::mem::take(&mut on_disk.files);
        let files = self.with_unsaved_scenes(found);
        let is_new = files != self.files;
        self.files = files.clone();
        on_disk.files = files;
        let unreadable = self.find_unreadable_scenes(&on_disk.stamps);
        if is_new || unreadable != self.unreadable_scenes {
            self.files_version += 1;
        }
        self.unreadable_scenes = unreadable;
        self.pictures.refresh(&self.folder, &on_disk);
        self.sounds.refresh(&self.folder, &on_disk);
        self.fonts.refresh(&self.folder, &on_disk);
        let OnDisk { code_files, own_code, .. } = on_disk;
        if code_files != self.code_files || own_code != self.own_code {
            self.files_version += 1;
        }
        (self.code_files, self.own_code) = (code_files, own_code);
        self.code.refresh();
        self.code.close_deleted();
        self.look_at_code();
        self.measure_texts();
    }

    /// Only a scene file that changed is read again.
    fn find_unreadable_scenes(&mut self, stamps: &HashMap<String, Stamp>) -> Vec<(String, String)> {
        let mut checked = std::mem::take(&mut self.checked_scenes);
        let scenes = self.files.iter().filter(|entry| scene_name(&entry.path).is_some());
        let mut problems = Vec::new();
        for entry in scenes {
            // A scene that was never saved has no file yet.
            let Some(&stamp) = stamps.get(&entry.path) else { continue };
            let path = self.folder.path(&entry.path);
            let known = checked.remove(&entry.path).filter(|(known, _)| *known == stamp);
            let problem = match known {
                Some((_, problem)) => problem,
                None => why_unreadable(&path),
            };
            if let Some(problem) = &problem {
                problems.push((entry.path.clone(), problem.clone()));
            }
            self.checked_scenes.insert(entry.path.clone(), (stamp, problem));
        }
        problems
    }

    /// Finds out which files, animations, scenes and actions the code names.
    pub fn look_at_code(&mut self) {
        let texts: Vec<(String, String)> = self
            .code_files
            .iter()
            .filter_map(|file| Some((file.clone(), self.code_text(file)?)))
            .collect();
        self.code_mentions.refresh(texts.into_iter());
        let said = self.code_mentions.said().map(|(_, said)| said.words.clone());
        self.document.know_words_of_code(said.collect());
    }

    // Making

    /// Writes the code of a new component, and gives it to the selected objects.
    pub fn new_component(&mut self, typed: &str, folder: &str) -> Result<(), String> {
        let names = ComponentNames::new(typed)?;
        let code = COMPONENT.replace("{Type}", &names.type_name).replace("{table}", &names.table);
        let file = self.new_module(&names, folder, code, Makes::Component)?;
        self.show_code(&file, None);
        Ok(())
    }

    /// Makes a file for code that is not a component.
    pub fn new_code_file(&mut self, typed: &str, folder: &str) -> Result<(), String> {
        let names = ComponentNames::new(typed)?;
        let code = format!("//! Say here what `{}` is for.\n", names.table);
        let file = self.new_module(&names, folder, code, Makes::Nothing)?;
        self.show_code(&file, None);
        Ok(())
    }

    /// Makes a table of data without any rows, and the code that says what a row has. Returns
    /// its name.
    pub fn new_table(&mut self, typed: &str, folder: &str) -> Result<String, String> {
        let names = ComponentNames::of_table(typed)?;
        let code = TABLE.replace("{Type}", &names.type_name);
        self.new_module(&names, folder, code, Makes::Table(Vec::new()))?;
        Ok(names.table)
    }

    /// Returns the new file, relative to `src`.
    fn new_module(
        &mut self,
        names: &ComponentNames,
        folder: &str,
        code: String,
        makes: Makes,
    ) -> Result<String, String> {
        self.code.save_all()?;
        let table = &names.table;
        if self.own_code.iter().any(|own| own.module == *table) {
            return Err(format!("There already is code called {table}."));
        }
        // Code outside of `src` is never built.
        let folder = if files::is_within(folder, "src") { folder } else { "src" };
        let path = files::join(folder, &format!("{table}.rs"));
        let file = in_source(&path).unwrap_or(&path).to_owned();
        let before = self.read_main()?;
        let mut listing = Listing::new(&before);
        listing.add_module(table, &file);
        let is_added = match makes {
            Makes::Component => listing.add_component(names),
            Makes::Table(_) => listing.add_table(names),
            Makes::Nothing => Some(()),
        };
        is_added
            .ok_or("src/main.rs has no `lindworm::project!` list to add it to. Add it by hand.")?;
        let changes = vec![
            FileChange::Write { path, before: None, after: code },
            FileChange::Write {
                path: MAIN_FILE.to_owned(),
                before: Some(before),
                after: listing.text(),
            },
        ];
        let scene = match makes {
            Makes::Component => self.adding(table),
            // Rows that were there before the code are taken over.
            Makes::Table(rows) if self.table(table).is_none() => {
                let (name, new) = (table.clone(), DataTable { rows, ..DataTable::new(table) });
                vec![Change::SetTable { name, table: Some(new) }]
            }
            Makes::Table(_) | Makes::Nothing => Vec::new(),
        };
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
        if scene_name(path).is_some() {
            return self.duplicate_scene(path);
        }
        self.code.save_all()?;
        let folder = files::parent(path);
        if let Some(own) = self.module_of(path).cloned() {
            let content = self.folder.read(path).map_err(|error| format!("{path}: {error}"))?;
            let mut old = ComponentNames::of_existing(&own.module)?;
            let mut new = self.free_module(&own.module)?;
            let is_table = own.tables.contains(&own.module);
            if is_table {
                (old, new) = (old.for_rows(), new.for_rows());
            }
            let makes = if own.components.contains(&own.module) {
                Makes::Component
            } else if is_table {
                Makes::Table(self.table(&own.module).map_or(Vec::new(), |table| table.rows.clone()))
            } else {
                Makes::Nothing
            };
            let code = match uses::rename(&content, &old, &new) {
                Some(renamed) => renamed,
                // A plain code file has only a doc comment, so no name is in it.
                None if matches!(makes, Makes::Nothing) => content,
                None => {
                    return Err(format!("Cannot rename in {path}: the old name was not found"));
                }
            };
            let selection = std::mem::take(&mut self.selection);
            let made = self.new_module(&new, folder, code, makes);
            self.selection = selection;
            return made.map(|file| format!("src/{file}"));
        }
        let content = fs::read(self.folder.path(path));
        let content = content.map_err(|error| format!("{path}: {error}"))?;
        let copy = self.free_path(path, &[]);
        let copied = self.moving_assets(Asset::Picture, path, &copy);
        let scene = copied.iter().filter_map(|(picture, copy)| {
            let sheet = self.document.all().sheet(picture).cloned();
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
        if self.is_of_scenes(path) {
            return self.rename_scenes(path, typed);
        }
        let folder = files::parent(path).to_owned();
        let Some(own) = self.module_of(path).filter(|own| !own.file.ends_with("mod.rs")).cloned()
        else {
            let name = checked_name(typed)?;
            let is_file = !self.folder.path(path).is_dir();
            // Without their ending, code is not built and a kept run is none.
            let lost = [".rs", ".run"]
                .into_iter()
                .find(|kind| path.ends_with(kind) && !name.ends_with(kind));
            let asset = Asset::of(path).filter(|asset| is_file && !asset.is(name));
            let ending = path.rsplit_once('.').map_or("", |(_, ending)| ending);
            let name = if let Some(kind) = lost {
                format!("{name}{kind}")
            } else if asset.is_some() {
                format!("{name}.{ending}")
            } else {
                name.to_owned()
            };
            return self.move_to(path, files::join(&folder, &name), "Rename");
        };
        self.code.save_all()?;
        let mut old = ComponentNames::of_existing(&own.module)?;
        let mut new = ComponentNames::new(typed.trim().trim_end_matches(".rs"))?;
        let is_table = own.tables.contains(&old.table);
        if is_table {
            (old, new) = (old.for_rows(), new.for_rows());
        }
        if new == old {
            return Ok(path.to_owned());
        }
        if self.own_code.iter().any(|other| other.module == new.table) {
            return Err(format!("There already is code called {}.", new.table));
        }
        let to = files::join(&folder, &format!("{}.rs", new.table));
        let mut changes = Vec::new();
        let mut any_renamed = false;
        for file in &self.code_files {
            let path = format!("src/{file}");
            let before = self.folder.read(&path).map_err(|error| format!("{path}: {error}"))?;
            let mut after = uses::rename(&before, &old, &new);
            if after.is_some() {
                any_renamed = true;
            }
            if path == MAIN_FILE && folder != "src" {
                let base = after.as_deref().unwrap_or(&before);
                let mut listing = Listing::new(base);
                listing.set_file(&new.table, in_source(&to).unwrap_or(&to));
                after = Some(listing.text());
            }
            if let Some(after) = after {
                changes.push(FileChange::Write { path, before: Some(before), after });
            }
        }
        if !any_renamed {
            return Err(format!("{} was not found in any code file", old.table));
        }
        changes.push(FileChange::Move { from: path.to_owned(), to: to.clone() });
        let scene = if own.components.contains(&old.table) {
            self.renaming_component(&old.table, &new.table)
        } else if is_table {
            renaming_table(self.document.all(), &old.table, &new.table)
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
        self.in_every_scene(|scene| {
            let mut changes = Vec::new();
            for object in &scene.objects {
                let Some(place) = object.parts.iter().position(|part| part.component == old) else {
                    continue;
                };
                let fields = object.parts[place].fields.clone();
                let part = Part { component: new.to_owned(), fields };
                changes.push(Change::RemovePart { object: object.id, component: old.to_owned() });
                changes.push(Change::AddPart { object: object.id, place, part });
            }
            changes
        })
    }

    /// Puts a file or folder into another folder. Returns the new path.
    pub fn move_file(&mut self, path: &str, folder: &str) -> Result<String, String> {
        let name = files::name(path);
        if files::parent(path) == folder || path == folder {
            return Ok(path.to_owned());
        }
        if files::is_within(folder, path) {
            return Err(format!("{name} cannot be moved into itself."));
        }
        if has_fixed_name(path) {
            return Err(keep_as_it_is(path));
        }
        if is_of_editor(folder) {
            return Err(format!("The editor keeps {folder} for itself."));
        }
        if self.is_of_scenes(path) {
            return self.move_scenes(path, files::join(folder, name), "Move");
        }
        if in_source(path).is_some() && !files::is_within(folder, "src") {
            return Err("Code has to stay in src, or it is not built.".to_owned());
        }
        let leaves_its_folder = |asset: &Asset| {
            !files::is_within(folder, asset.folder()) && !self.assets_in(*asset, path).is_empty()
        };
        if let Some(asset) = Asset::ALL.into_iter().find(leaves_its_folder) {
            let (what, home) = (names::title(asset.folder()), asset.folder());
            return Err(format!("{what} have to stay in {home}, or the game does not find them."));
        }
        self.move_to(path, files::join(folder, name), "Move")
    }

    fn move_to(&mut self, path: &str, to: String, verb: &str) -> Result<String, String> {
        if path == to {
            return Ok(to);
        }
        if scene_name(&to).is_some() {
            return Err("A scene is made with New scene, not from another file.".to_owned());
        }
        self.code.save_all()?;
        let mut changes = vec![FileChange::Move { from: path.to_owned(), to: to.clone() }];
        // The code keeps its name, and only the list says where it is.
        let before = self.read_main()?;
        let mut listing = Listing::new(&before);
        // Compared with this, so that other line endings are no reason to write it.
        let unmoved = listing.text();
        for own in &self.own_code {
            if let Some(new) = files::moved(&format!("src/{}", own.file), path, &to) {
                listing.set_file(&own.module, in_source(&new).unwrap_or(&new));
            }
        }
        let after = listing.text();
        if after != unmoved {
            let path = MAIN_FILE.to_owned();
            changes.push(FileChange::Write { path, before: Some(before), after });
        }
        let renamed = Asset::ALL.map(|asset| (asset, self.moving_assets(asset, path, &to)));
        let mut scene = Vec::new();
        // A path is in one folder only, so no code file changes for both kinds.
        for (asset, renamed) in &renamed {
            scene.extend(self.renaming_assets(*asset, renamed));
            // The same names in lists and in tables.
            let all = self.document.all();
            let (components, tables) = (self.components(), self.tables());
            scene.extend(renaming_values(all, components, tables, &asset.field(), renamed));
            changes.extend(self.renaming_in_code(asset.named(), renamed)?);
        }
        self.change_files(&format!("{verb} {}", files::name(path)), changes, scene)?;
        for (asset, renamed) in &renamed {
            self.view.shown_file.follow(*asset, renamed);
        }
        Ok(to)
    }

    // Scenes
    //
    // Their files belong to the document, and follow when it is saved. Nothing here
    // may move them on the disk, or it would look like the work of another program.

    /// Whether a file is a scene, or a folder has some.
    fn is_of_scenes(&self, path: &str) -> bool {
        let is_scene_inside = |entry: &files::FileEntry| {
            files::is_inside(&entry.path, path) && scene_name(&entry.path).is_some()
        };
        scene_name(path).is_some()
            || !self.scenes_at(path).is_empty()
            || self.folder.files().iter().any(is_scene_inside)
    }

    /// The names of the scenes that a file is, or that a folder has.
    fn scenes_at(&self, path: &str) -> Vec<String> {
        let is_there = |name: &&str| files::is_within(&scene_path(name), path);
        let names = self.document.scenes().map(|(name, _)| name);
        names.filter(is_there).map(str::to_owned).collect()
    }

    /// Makes sure that the editor knows everything that is in a file or folder
    /// with scenes, so that all of it can go along.
    fn check_only_scenes(&self, path: &str) -> Result<(), String> {
        let is_there =
            |entry: &files::FileEntry| !entry.is_folder && files::is_within(&entry.path, path);
        for entry in self.folder.files().into_iter().filter(is_there) {
            let Some(scene) = scene_name(&entry.path) else {
                return Err(format!("{} is no scene. Move it elsewhere first.", entry.path));
            };
            if self.damaged_files().scenes.contains_key(scene) {
                return Err(format!("{} is damaged. Repair it first.", entry.path));
            }
            if self.document.get(scene).is_none() {
                return Err("Save your work first.".to_owned());
            }
        }
        Ok(())
    }

    fn rename_scenes(&mut self, path: &str, typed: &str) -> Result<String, String> {
        let mut name = checked_name(typed)?.to_owned();
        if scene_name(path).is_some() && !name.ends_with(".scene") {
            name.push_str(".scene");
        }
        self.move_scenes(path, files::join(files::parent(path), &name), "Rename")
    }

    /// Gives the scenes in a file or folder the names that they have at `to`. Copies
    /// of them, the fields that lead to them and the code follow. Returns `to`.
    fn move_scenes(&mut self, path: &str, to: String, verb: &str) -> Result<String, String> {
        if path == to {
            return Ok(to);
        }
        self.check_only_scenes(path)?;
        if !files::is_inside(&to, SCENES) {
            return Err(format!("A scene can only be in the folder {SCENES}."));
        }
        // Some systems take names that differ in upper and lower case for the same.
        let lower = to.to_lowercase();
        if self.files.iter().any(|entry| entry.path.to_lowercase() == lower) {
            return Err(format!("There already is something called {}.", files::name(&to)));
        }
        let renamed: Vec<(String, String)> = self
            .scenes_at(path)
            .into_iter()
            .map(|old| {
                let new = format!("{to}{}", &scene_path(&old)[path.len()..]);
                (old, scene_name(&new).unwrap_or_default().to_owned())
            })
            .collect();
        let known = (self.components(), self.tables());
        let changes = renaming_scenes(&self.document, known, &renamed);
        let code = self.renaming_in_code(Named::Scene, &renamed)?;
        self.change_files(&format!("{verb} {}", files::name(path)), code, changes)?;
        for (old, new) in &renamed {
            self.marks.rename_scene(old, new);
        }
        // Their tabs stay where they are.
        for open in self.open_scenes.iter_mut().chain(&mut self.played_level) {
            if let Some(new) = new_name(&renamed, open) {
                *open = new;
            }
        }
        self.update_stage();
        self.look_at_files();
        Ok(to)
    }

    fn duplicate_scene(&mut self, path: &str) -> Result<String, String> {
        let name = scene_name(path).and_then(|name| Some((name, self.document.get(name)?)));
        let Some((name, scene)) = name else {
            return Err(format!("{path} is damaged. Repair it first."));
        };
        let scene = Scene { objects: scene.objects.clone(), ..Scene::default() };
        let folder = files::parent(path);
        let stem = checked_name(files::name(name))?;
        let mut free = (2..)
            .filter_map(|number| self.free_scene_name(&format!("{stem}_{number}"), folder).ok());
        let copy = free.next().unwrap_or_default();
        let change = Change::AddScene { name: copy.clone(), scene: Box::new(scene) };
        let step = format!("Duplicate {}", files::name(path));
        self.change_files(&step, Vec::new(), vec![change])?;
        self.look_at_files();
        Ok(scene_path(&copy))
    }

    fn delete_scenes(&mut self, path: &str) -> Result<(), String> {
        self.check_only_scenes(path)?;
        let remove = |name| Change::RemoveScene { name };
        let changes = self.scenes_at(path).into_iter().map(remove).collect();
        self.change_files(&format!("Delete {}", files::name(path)), Vec::new(), changes)?;
        self.update_stage();
        self.look_at_files();
        Ok(())
    }

    /// Finds out what deleting scenes would do.
    fn deleting_scenes(&self, path: &str) -> Deletion {
        let gone = self.scenes_at(path);
        let is_gone = |name: &str| gone.iter().any(|gone| gone == name);
        let staying_with = |found: &dyn Fn(&Scene) -> bool| -> Vec<String> {
            let staying = self.document.scenes().filter(|(name, _)| !is_gone(name));
            let with = staying.filter(|(_, scene)| found(scene));
            with.map(|(name, _)| name.to_owned()).collect()
        };
        let with_copies = staying_with(&|scene| {
            scene.objects.iter().any(|object| object.from.as_deref().is_some_and(is_gone))
        });
        let leading_there = staying_with(&|scene| {
            uses_of_scenes(scene, self.components()).any(|found| is_gone(found.name))
        });
        let mut uses = Vec::new();
        for file in &self.code_files {
            let named = self.code_mentions.iter().filter(|(place, mention)| {
                place == file && mention.what == Named::Scene && is_gone(&mention.name)
            });
            let lines = named.count();
            if lines > 0 {
                uses.push((file.clone(), lines));
            }
        }
        let inside =
            |entry: &&files::FileEntry| !entry.is_folder && files::is_inside(&entry.path, path);
        let is_folder = scene_name(path).is_none();
        Deletion {
            path: path.to_owned(),
            files: is_folder.then(|| self.files.iter().filter(inside).count()),
            uses,
            is_of_scenes: true,
            with_copies,
            leading_there,
            can_undo: true,
            ..Deletion::default()
        }
    }

    // Deleting

    /// Finds out what deleting would do.
    ///
    /// # Errors
    ///
    /// If it cannot be deleted.
    pub fn deletion(&self, path: &str) -> Result<Deletion, String> {
        if is_needed(path) || is_of_editor(path) {
            return Err(keep_as_it_is(path));
        }
        if self.is_of_scenes(path) {
            self.check_only_scenes(path)?;
            return Ok(self.deleting_scenes(path));
        }
        let own_code = self.code_in(path);
        let gone = Asset::ALL.map(|asset| (asset.named(), self.assets_in(asset, path)));
        let is_gone = |what: Named, name: &String| {
            gone.iter().any(|(named, gone)| *named == what && gone.contains(name))
        };
        let components: Vec<String> =
            own_code.iter().flat_map(|own| own.components.clone()).collect();
        let has_one =
            |parts: &[Part]| parts.iter().any(|part| components.contains(&part.component));
        let objects = self.named_in_every_scene(|scene| {
            let with_one = scene.objects.iter().filter(|object| has_one(&object.parts));
            with_one.map(|object| object.id).collect()
        });
        let mut uses_of_it = Vec::new();
        for file in self.code_files.iter().filter(|file| *file != "main.rs") {
            if own_code.iter().any(|own| own.file == *file) {
                continue;
            }
            let Some(code) = self.code_text(file) else { continue };
            let lines: usize = own_code.iter().map(|own| uses::count(&code, &own.module)).sum();
            let named = self
                .code_mentions
                .iter()
                .filter(|(place, mention)| place == file && is_gone(mention.what, &mention.name));
            let lines = lines + named.count();
            if lines > 0 {
                uses_of_it.push((file.clone(), lines));
            }
        }
        let is_folder = self.folder.path(path).is_dir();
        let inside =
            |entry: &&files::FileEntry| !entry.is_folder && files::is_inside(&entry.path, path);
        let tables = own_code.iter().flat_map(|own| &own.tables);
        let count = |name: &String| self.table(name).map_or(0, |table| table.rows.len());
        Ok(Deletion {
            path: path.to_owned(),
            files: is_folder.then(|| self.files.iter().filter(inside).count()),
            tables: tables.map(|name| (name.clone(), count(name))).collect(),
            components,
            objects,
            uses: uses_of_it,
            without_picture: self.users_of(Asset::Picture, path),
            has_icon: self.assets_in(Asset::Picture, path).contains(&self.document.all().game.icon),
            without_sound: self.users_of(Asset::Sound, path),
            without_font: self.users_of(Asset::Font, path),
            can_undo: Kept::fits(&self.folder, path)?,
            ..Deletion::default()
        })
    }

    /// The names of some objects of each scene, with the scene if it is not the
    /// main one.
    pub fn named_in_every_scene(&self, found: impl Fn(&Scene) -> Vec<u32>) -> Vec<String> {
        let mut names = Vec::new();
        for (scene_name, scene) in self.document.scenes() {
            let objects = found(scene).into_iter().filter_map(|id| scene.get(id));
            names.extend(objects.map(|object| match scene_name {
                MAIN => object.name.clone(),
                other => format!("{} in {other}", object.name),
            }));
        }
        names
    }

    /// The modules in a file or folder.
    fn code_in(&self, path: &str) -> Vec<OwnCode> {
        let is_in = |own: &&OwnCode| files::is_within(&format!("src/{}", own.file), path);
        self.own_code.iter().filter(is_in).cloned().collect()
    }

    /// Puts a file or folder into the trash. Its components are taken out of the
    /// list and off all objects.
    pub fn delete_file(&mut self, path: &str) -> Result<(), String> {
        if is_needed(path) || is_of_editor(path) {
            return Err(keep_as_it_is(path));
        }
        if self.is_of_scenes(path) {
            return self.delete_scenes(path);
        }
        self.code.save_all()?;
        let kept = Kept::read(&self.folder, path)?;
        let own_code = self.code_in(path);
        let removal = FileChange::Remove { path: path.to_owned(), kept };
        let no_sheet = |picture| Change::SetSheet { picture, sheet: None };
        let sheets = self.assets_in(Asset::Picture, path).into_iter().map(no_sheet).collect();
        let name = format!("Delete {}", files::name(path));
        self.forget_code(&name, &own_code, Some(removal), sheets)
    }

    /// Takes a module out of the game whose file is gone already.
    pub fn forget_missing(&mut self, module: &str) -> Result<(), String> {
        let own_code: Vec<OwnCode> =
            self.own_code.iter().filter(|own| own.module == module).cloned().collect();
        self.code.save_all()?;
        let name = format!("Take out {}", names::title(module));
        self.forget_code(&name, &own_code, None, Vec::new())
    }

    /// Takes modules out of the game, together with their file or folder if that
    /// still is there. `more` is what changes in the scene besides them.
    fn forget_code(
        &mut self,
        name: &str,
        own_code: &[OwnCode],
        removal: Option<FileChange>,
        more: Vec<Change>,
    ) -> Result<(), String> {
        let mut changes = Vec::new();
        if !own_code.is_empty() {
            let before = self.read_main()?;
            let mut listing = Listing::new(&before);
            own_code.iter().for_each(|own| listing.remove_module(&own.module));
            let (path, after) = (MAIN_FILE.to_owned(), listing.text());
            changes.push(FileChange::Write { path, before: Some(before), after });
        }
        // Last, because what was too large to keep cannot come back if a later
        // step fails.
        changes.extend(removal);
        let components: Vec<&String> = own_code.iter().flat_map(|own| &own.components).collect();
        let mut scene = self.removing_everywhere(&components);
        let tables = own_code.iter().flat_map(|own| &own.tables);
        scene.extend(tables.map(|name| Change::SetTable { name: name.clone(), table: None }));
        scene.extend(more);
        self.change_files(name, changes, scene)
    }

    /// Takes components off all objects of all scenes.
    fn removing_everywhere(&self, components: &[&String]) -> Vec<Change> {
        self.in_every_scene(|scene| removing(scene, components))
    }

    /// The changes of each scene that needs some, so that they are one step.
    pub fn in_every_scene(&self, changes: impl Fn(&Scene) -> Vec<Change>) -> Vec<Change> {
        let of_scene = |(name, scene): (&str, &Scene)| {
            let changes = changes(scene);
            (!changes.is_empty()).then(|| Change::In { scene: name.to_owned(), changes })
        };
        self.document.scenes().filter_map(of_scene).collect()
    }
}

/// Gives scenes new names. Copies of them and the fields that lead to them follow.
/// `renamed` has the old and the new names.
pub fn renaming_scenes(
    document: &Document,
    (components, tables): (&[ComponentInfo], &[ComponentInfo]),
    renamed: &[(String, String)],
) -> Vec<Change> {
    let rename = |(name, new): &(String, String)| Change::RenameScene {
        name: name.clone(),
        new: new.clone(),
    };
    let mut all: Vec<Change> = renamed.iter().map(rename).collect();
    for (name, scene) in document.scenes() {
        let mut changes = Vec::new();
        for object in &scene.objects {
            if let Some(new) = object.from.as_deref().and_then(|from| new_name(renamed, from)) {
                changes.push(Change::SetSource { object: object.id, from: Some(new) });
            }
        }
        for found in uses_of_scenes(scene, components) {
            if let Some(new) = new_name(renamed, found.name) {
                changes.push(stage::set(found.object.id, found.component, found.field, new));
            }
        }
        if !changes.is_empty() {
            // It has its new name by then.
            let scene = new_name(renamed, name).unwrap_or_else(|| name.to_owned());
            all.push(Change::In { scene, changes });
        }
    }
    // The same names in lists and in tables.
    let more = renaming_values(document.all(), components, tables, &FieldKind::Scene, renamed);
    all.extend(more.into_iter().map(|change| match change {
        Change::In { scene, changes } => {
            Change::In { scene: new_name(renamed, &scene).unwrap_or(scene), changes }
        }
        change => change,
    }));
    all
}

/// Lets the rows of a table be those of another name.
fn renaming_table(all: &Scene, old: &str, new: &str) -> Vec<Change> {
    let Some(table) = all.table(old) else { return Vec::new() };
    vec![
        Change::SetTable { name: old.to_owned(), table: None },
        Change::SetTable { name: new.to_owned(), table: Some(table.clone()) },
    ]
}

fn new_name(renamed: &[(String, String)], old: &str) -> Option<String> {
    renamed.iter().find(|(name, _)| name == old).map(|(_, new)| new.clone())
}

/// Takes components off all objects of a scene.
pub fn removing(scene: &Scene, components: &[&String]) -> Vec<Change> {
    let mut changes = Vec::new();
    for object in &scene.objects {
        for part in object.parts.iter().filter(|part| components.contains(&&part.component)) {
            let component = part.component.clone();
            changes.push(Change::RemovePart { object: object.id, component });
        }
    }
    changes
}

/// In bytes.
const LONGEST_NAME: usize = 200;

/// A name for a file or folder that is not code.
pub fn checked_name(typed: &str) -> Result<&str, String> {
    let name = typed.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':', '"', '<', '>', '*', '?'])
    {
        return Err(
            "Use a name without dots at the start and without / \\ : \" < > * ?.".to_owned()
        );
    }
    if name.contains(char::is_control) {
        return Err("Use a name without line breaks and other invisible characters.".to_owned());
    }
    if name.ends_with(['.', ' ']) {
        return Err("Use a name that does not end with a dot or a space.".to_owned());
    }
    // Windows keeps these names for devices, with any ending and in any case.
    let upper = name.to_uppercase();
    let stem = upper.split('.').next().unwrap_or(upper.as_str());
    let reserved = [
        "CON", "PRN", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if reserved.contains(&stem) {
        return Err(format!("{name} is a name that Windows keeps for itself."));
    }
    // Systems take 255, and the ending has to fit as well.
    if name.len() > LONGEST_NAME {
        return Err(format!("Use a name of at most {LONGEST_NAME} letters."));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use lindworm_link::{ComponentInfo, FieldInfo, FieldKind, IssueInfo};
    use lindworm_world::SceneObject;

    use super::*;
    use crate::actions::{Request, part};
    use crate::findings::Goal;
    use crate::project::Builder;
    use crate::safety::Unsaved;
    use crate::trial::Bench;
    use crate::used::{Place, Used};
    use crate::view::Dialog;
    use crate::workspace::{Conflict, Keep};

    #[test]
    fn names_have_to_fit_every_system() {
        assert_eq!(checked_name(" the cave "), Ok("the cave"));
        assert!(checked_name(&"a".repeat(LONGEST_NAME)).is_ok());
        for wrong in [".moth", "a/b", "a\0b", "two\nlines", &"\u{f6}".repeat(LONGEST_NAME / 2 + 1)]
        {
            assert!(checked_name(wrong).is_err(), "{wrong:?}");
        }
    }

    /// Otherwise a running game would wait for a build that never comes while the code
    /// has errors.
    #[test]
    fn a_new_picture_does_not_need_a_new_program() {
        let mut bench = Bench::empty("needs-program", "Trial");
        let workspace = &mut bench.workspace;
        let add = |path: &str| {
            vec![FileChange::Write {
                path: path.to_owned(),
                before: None,
                after: "//\n".to_owned(),
            }]
        };
        workspace.change_files("Add", add("pictures/moth.txt"), Vec::new()).unwrap();
        assert!(!workspace.builder.is_behind());
        workspace.change_files("Add", add("src/moth.rs"), Vec::new()).unwrap();
        assert!(workspace.builder.is_behind());
    }

    /// A box with a component `weight`, which another one uses.
    fn boxed(name: &str) -> Bench {
        let mut bench = Bench::empty(name, "Trial");
        let workspace = &mut bench.workspace;
        workspace.add_object("Box", None, [0.0, 0.0], Vec::new());
        workspace.new_component("Weight", "src").unwrap();
        let values = vec![(workspace.selection[0], "7".to_owned())];
        workspace.set_fields("weight", "speed", values, None);
        workspace.selection.clear();
        workspace.new_component("Sway", "src").unwrap();
        let sway = workspace.code.current().unwrap();
        sway.edit.move_to(usize::MAX, false);
        sway.edit
            .insert("\nfn heavy(world: &World) -> usize {\n    world.weight.iter().count()\n}\n");
        assert!(workspace.save());
        bench
    }

    impl Bench {
        fn has_scene(&self, name: &str) -> bool {
            self.workspace.document.get(name).is_some()
        }

        fn main(&self) -> String {
            self.workspace.folder.read(MAIN_FILE).unwrap()
        }

        fn has(&self, component: &str) -> bool {
            let mut objects =
                self.workspace.document.scenes().flat_map(|(_, scene)| &scene.objects);
            objects.any(|object| object.part(component).is_some())
        }

        /// Also a `portal`, and `levels/cave` with a weight and a copy of the portal.
        /// A door in the main scene leads to the portal, and the code adds and
        /// opens both.
        pub(crate) fn with_scenes(name: &str) -> Bench {
            let mut bench = boxed(name);
            let workspace = &mut bench.workspace;
            let mut known = lindworm_link::describe::<crate::stage::World>();
            let leads_to = FieldInfo {
                name: "leads_to".to_owned(),
                doc: String::new(),
                kind: FieldKind::Scene,
                range: None,
                default: String::new(),
            };
            let door = ComponentInfo {
                name: "door".to_owned(),
                doc: String::new(),
                fields: vec![leads_to],
            };
            known.push(door);
            workspace.run.know_components(known);

            let door = part("door", &[("leads_to", "portal")]);
            workspace.add_object("Exit", None, [0.0; 2], vec![door]);
            workspace.new_folder("levels", "scenes").unwrap();
            workspace.new_scene("portal", "scenes").unwrap();
            workspace.new_scene("cave", "scenes/levels").unwrap();
            workspace.selection = vec![workspace.document.scene().objects[0].id];
            workspace.add_component("weight");
            let way_out = SceneObject {
                id: workspace.document.new_id(),
                name: "Way out".to_owned(),
                from: Some("portal".to_owned()),
                parent: None,
                parts: vec![part("place", &[])],
            };
            workspace.document.apply("Place", [Change::Insert(vec![(1, way_out)])]);
            workspace.show_scene("main");
            workspace.show_code("sway.rs", None);
            let code = "\nfn go(world: &mut World) {\n    world.add_scene(\"portal\", AT);\n    \
                        world.open_level(\"levels/cave\");\n}\n";
            let sway = workspace.code.current().unwrap();
            sway.edit.move_to(usize::MAX, false);
            sway.edit.insert(code);
            assert!(workspace.save());
            workspace.look_at_files();
            assert_eq!(bench.problems(), Vec::<String>::new());
            bench
        }

        fn problems(&self) -> Vec<String> {
            self.workspace.findings().into_iter().map(|finding| finding.text).collect()
        }

        fn code(&self) -> String {
            self.workspace.folder.read("src/sway.rs").unwrap()
        }

        /// What the copy in the cave is of, and where the door leads.
        fn references(&self, cave: &str) -> (String, String) {
            let document = &self.workspace.document;
            let copy = &document.get(cave).unwrap().objects[1];
            let door = document.all().objects.iter().find_map(|object| object.part("door"));
            let leads_to = door.and_then(|door| door.field("leads_to"));
            (copy.from.clone().unwrap(), leads_to.unwrap().to_owned())
        }
    }

    #[test]
    fn everything_that_uses_a_file_is_found() {
        let bench = Bench::with_scenes("users");
        let users = |used: Used| {
            let places = bench.workspace.places_that_use(used).into_iter();
            let shown = places.map(|place| match place {
                Place::Object(scene, id) => {
                    let scene_of_it = bench.workspace.document.get(&scene).unwrap();
                    format!("{scene}: {}", scene_of_it.get(id).unwrap().name)
                }
                Place::Row(table, row) => format!("{row} in {table}"),
                Place::Code(file, line, _) => {
                    let code = bench.workspace.code_text(&file).unwrap_or_default();
                    format!("{file}: {}", code.lines().nth(line as usize - 1).unwrap().trim())
                }
            });
            shown.collect::<Vec<_>>()
        };
        let portal =
            ["main: Exit", "levels/cave: Way out", "sway.rs: world.add_scene(\"portal\", AT);"];
        assert_eq!(users(Used::Scene("portal")), portal);
        assert_eq!(
            users(Used::Scene("levels/cave")),
            ["sway.rs: world.open_level(\"levels/cave\");"]
        );
        assert_eq!(users(Used::Code("weight.rs")).len(), 2, "one in each of two scenes");
        assert!(users(Used::Asset(Asset::Sound, "portal")).is_empty());
    }

    #[test]
    fn a_component_changes_in_all_scenes() {
        let mut bench = Bench::with_scenes("all-scenes");
        let before = bench.state();
        let objects = bench.workspace.deletion("src/weight.rs").unwrap().objects;
        assert_eq!(objects, ["Box", "Cave in levels/cave"]);
        bench.workspace.rename_file("src/weight.rs", "mass").unwrap();
        assert!(!bench.has("weight") && bench.has("mass"));
        bench.check_undo(&before);
        bench.workspace.delete_file("src/weight.rs").unwrap();
        assert!(!bench.has("weight"));
        bench.check_undo(&before);
    }

    #[test]
    fn a_renamed_scene_is_followed_everywhere() {
        let mut bench = Bench::with_scenes("rename-scene");
        let before = bench.state();
        let new = bench.workspace.rename_file("scenes/portal.scene", "gate").unwrap();
        assert_eq!(new, "scenes/gate.scene");
        assert!(bench.exists(&new) && !bench.exists("scenes/portal.scene"));
        assert_eq!(bench.references("levels/cave"), ("gate".into(), "gate".into()));
        assert!(bench.code().contains("add_scene(\"gate\", AT)"));
        assert_eq!(bench.problems(), Vec::<String>::new());
        assert_eq!(bench.workspace.open_scenes, ["main", "gate", "levels/cave"]);
        bench.check_undo(&before);

        for (path, name) in [
            ("scenes/main.scene", "start"),
            ("scenes/portal.scene", "main"),
            ("scenes/portal.scene", "Portal"),
            ("scenes/portal.scene", "a/b"),
            ("src/sway.rs", "sway.scene"),
        ] {
            assert!(bench.workspace.rename_file(path, name).is_err(), "{path} to {name}");
        }
        assert!(bench.workspace.move_file("scenes/portal.scene", "src").is_err());
        assert!(bench.workspace.deletion("scenes/main.scene").is_err());
        assert_eq!(bench.state(), before);
    }

    #[test]
    fn folders_take_their_scenes_along() {
        let mut bench = Bench::with_scenes("scene-folders");
        let before = bench.state();
        bench.workspace.rename_file("scenes/levels", "worlds").unwrap();
        assert!(bench.exists("scenes/worlds/cave.scene") && !bench.exists("scenes/levels"));
        assert!(bench.code().contains("open_level(\"worlds/cave\")"));
        assert_eq!(bench.problems(), Vec::<String>::new());
        bench.check_undo(&before);

        let new = bench.workspace.move_file("scenes/portal.scene", "scenes/levels").unwrap();
        assert_eq!(new, "scenes/levels/portal.scene");
        assert_eq!(bench.references("levels/cave").0, "levels/portal");
        bench.check_undo(&before);

        bench.workspace.delete_file("scenes/levels").unwrap();
        assert!(!bench.exists("scenes/levels") && !bench.has_scene("levels/cave"));
        bench.check_undo(&before);

        // What is no scene would be left behind.
        bench.workspace.folder.write("scenes/levels/notes.txt", "dark").unwrap();
        bench.workspace.look_at_files();
        let problem = bench.workspace.rename_file("scenes/levels", "worlds").unwrap_err();
        assert!(problem.starts_with("scenes/levels/notes.txt is no scene."), "{problem}");
        assert!(bench.workspace.delete_file("scenes/levels").is_err());
        assert!(bench.exists("scenes/levels/cave.scene"));
    }

    #[test]
    fn a_deleted_scene_leaves_problems_behind() {
        let mut bench = Bench::with_scenes("delete-scene");
        let before = bench.state();
        let deletion = bench.workspace.deletion("scenes/portal.scene").unwrap();
        assert_eq!(deletion.with_copies, ["levels/cave"]);
        assert_eq!(deletion.leading_there, ["main"]);
        assert_eq!(deletion.uses, [("sway.rs".to_owned(), 1)]);

        bench.workspace.delete_file("scenes/portal.scene").unwrap();
        assert!(!bench.exists("scenes/portal.scene"));
        let found = [
            "There is no scene called portal (in levels/cave)",
            "Exit, Door, leads to: there is no scene called portal (in main)",
            "There is no scene called portal",
        ];
        assert_eq!(bench.problems(), found);
        bench.check_undo(&before);

        let copy = bench.workspace.duplicate_file("scenes/portal.scene").unwrap();
        assert_eq!(copy, "scenes/portal_2.scene");
        let document = &bench.workspace.document;
        assert_eq!(document.get("portal_2"), document.get("portal"));
        bench.check_undo(&before);
    }

    #[test]
    fn renames_before_saving_stay_in_the_editor() {
        let mut bench = Bench::with_scenes("unsaved-rename");
        bench.workspace.add_object("Post", None, [0.0; 2], Vec::new());
        bench.workspace.rename_file("scenes/portal.scene", "gate").unwrap();
        assert!(bench.exists("scenes/portal.scene") && !bench.exists("scenes/gate.scene"));
        // The files of the folder and the editor do not agree yet.
        bench.workspace.rename_file("scenes/gate.scene", "levels door").unwrap();
        bench.workspace.move_file("scenes/levels door.scene", "scenes/levels").unwrap();
        assert!(bench.workspace.save(), "nothing looks like the work of another program");
        assert!(bench.exists("scenes/levels/levels door.scene"));
        assert!(!bench.exists("scenes/portal.scene"));
    }

    #[test]
    fn problems_of_other_scenes_are_repaired_there() {
        let mut bench = Bench::with_scenes("other-problems");
        let workspace = &mut bench.workspace;
        workspace.show_scene("portal");
        let top = workspace.document.scene().objects[0].id;
        let hinge = part("hinge", &[("to", &format!("{top:08x}"))]);
        let change = Change::AddPart { object: top, place: 1, part: hinge };
        workspace.document.apply("Hang", [change]);
        workspace.show_scene("main");
        // The game reports it once for the portal, and once for the scene with a copy.
        let issue = IssueInfo {
            row: None,
            scene: "portal".to_owned(),
            object: top,
            component: "hinge".to_owned(),
            field: "to".to_owned(),
            problem: "it does not fit".to_owned(),
        };
        let door = workspace.document.all().objects.last().unwrap().id;
        let of_a_scene = IssueInfo {
            row: None,
            scene: String::new(),
            object: door,
            component: "door".to_owned(),
            field: "leads_to".to_owned(),
            problem: "there is no scene".to_owned(),
        };
        workspace.run.issues = vec![issue.clone(), of_a_scene, issue];
        let findings = workspace.findings();
        let texts: Vec<&str> = findings.iter().map(|finding| finding.text.as_str()).collect();
        let expected = [
            "Portal, Hinge, to: it does not fit (in portal)",
            "The hinge of Portal hangs on itself (in portal)",
        ];
        assert_eq!(texts, expected);
        assert!(findings[1].goal == Goal::Objects("portal".to_owned(), vec![top]));
        workspace.run.issues.clear();
        workspace.repair(&findings[1].repair.as_ref().unwrap().1);
        assert_eq!(workspace.document.name(), "main");
        assert_eq!(bench.problems(), Vec::<String>::new());
        bench.workspace.undo();
        assert_eq!(bench.workspace.document.name(), "portal");
        assert_eq!(bench.problems().len(), 1);
    }

    #[test]
    fn deleting_a_component_leaves_nothing_behind() {
        let mut bench = boxed("deleting");
        let before = bench.state();
        let deletion = bench.workspace.deletion("src/weight.rs").unwrap();
        assert_eq!(deletion.components, ["weight"]);
        assert_eq!(deletion.objects, ["Box"]);
        assert_eq!(deletion.uses, [("sway.rs".to_owned(), 1)]);
        assert!(deletion.can_undo);
        assert!(bench.workspace.deletion("src/main.rs").is_err());

        bench.workspace.delete_file("src/weight.rs").unwrap();
        assert!(!bench.exists("src/weight.rs") && !bench.main().contains("weight"));
        assert!(!bench.has("weight"));
        assert!(bench.workspace.code.open.iter().all(|file| file.name != "weight.rs"));
        bench.check_undo(&before);
    }

    #[test]
    fn renaming_a_component_reaches_everything() {
        let mut bench = boxed("renaming");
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
        let mut bench = boxed("old-names");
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
            bench.workspace.folder.write(path, text.replace(old, new)).unwrap();
        }
        fs::rename(bench.root.join("src/weight.rs"), bench.root.join("src/sprite.rs")).unwrap();
        bench.workspace.let_go();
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
        let mut bench = boxed("folders");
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
        let mut bench = boxed("copies");
        let before = bench.state();
        let copy = bench.workspace.duplicate_file("src/weight.rs").unwrap();
        assert_eq!(copy, "src/weight_2.rs");
        assert!(bench.main().contains("weight_2: weight_2::Weight2,"));
        let code = bench.workspace.folder.read(&copy).unwrap();
        assert!(code.contains("pub struct Weight2 {") && code.contains("in world.weight_2.iter()"));
        bench.check_undo(&before);
    }

    #[test]
    fn a_renamed_run_stays_a_run() {
        let mut bench = boxed("rename-run");
        let workspace = &mut bench.workspace;
        workspace.folder.write("runs/fall.run", "").unwrap();
        let new = workspace.rename_file("runs/fall.run", "long fall").unwrap();
        assert_eq!(new, "runs/long fall.run");
    }

    #[test]
    fn a_rename_that_cannot_write_a_file_changes_nothing() {
        let mut bench = boxed("half-rename");
        let before = bench.state();
        // In the way of the second of the files that are written.
        let in_the_way = bench.workspace.folder.path("src/.sway.rs.new");
        fs::create_dir(&in_the_way).unwrap();
        assert!(bench.workspace.rename_file("src/weight.rs", "load").is_err());
        fs::remove_dir(&in_the_way).unwrap();
        assert_eq!(bench.state(), before);
        assert!(bench.has("weight"));
    }

    #[test]
    fn a_deletion_that_cannot_change_main_removes_nothing() {
        let mut bench = boxed("half-delete");
        bench.workspace.new_folder("things", "src").unwrap();
        bench.workspace.move_file("src/weight.rs", "src/things").unwrap();
        // Too large to be kept, so that it could not come back.
        let large = bench.workspace.folder.path("src/things/large.bin");
        fs::File::create(&large).unwrap().set_len(65 << 20).unwrap();
        bench.workspace.look_at_files();
        let in_the_way = bench.workspace.folder.path("src/.main.rs.new");
        fs::create_dir(&in_the_way).unwrap();
        assert!(bench.workspace.delete_file("src/things").is_err());
        assert!(bench.exists("src/things/weight.rs") && large.exists() && bench.has("weight"));
        fs::remove_dir(&in_the_way).unwrap();
    }

    #[test]
    fn redoing_a_deletion_never_throws_away_new_work() {
        let mut bench = boxed("redo-delete");
        bench.workspace.delete_file("src/weight.rs").unwrap();
        bench.workspace.undo().unwrap();
        bench.workspace.folder.write("src/weight.rs", "// Worked on since then.\n").unwrap();
        let text = bench.workspace.redo().unwrap();
        assert!(text.contains("src/weight.rs was changed since then"), "{text}");
        let code = bench.workspace.folder.read("src/weight.rs").unwrap();
        assert_eq!(code, "// Worked on since then.\n");
        assert!(bench.main().contains("mod weight"), "nothing else was changed either");
    }

    #[test]
    fn undo_never_throws_away_new_work() {
        let mut bench = boxed("new-work");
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
        let mut bench = boxed("gone");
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
        let mut bench = boxed("conflict");
        let workspace = &mut bench.workspace;
        let path = workspace.folder.code_path("sway.rs");
        for keep in [Keep::Mine, Keep::Theirs] {
            workspace.show_code("sway.rs", None);
            workspace.code.current().unwrap().edit.insert("// mine\n");
            let mine = workspace.code_text("sway.rs").unwrap();
            fs::write(&path, "// theirs\n").unwrap();
            workspace.add_object("Other", None, [0.0, 0.0], Vec::new());

            assert!(!workspace.save());
            assert!(workspace.are_scenes_saved(), "one file does not hold up the others");
            let Some(Dialog::Conflict(conflict)) = workspace.view.dialogs.take() else {
                panic!("nobody was asked");
            };
            assert_eq!(conflict, Conflict::Code("sway.rs".to_owned()));
            assert_eq!(fs::read_to_string(&path).unwrap(), "// theirs\n");

            workspace.resolve(conflict, keep);
            assert!(workspace.is_saved());
            let kept = if keep == Keep::Mine { &mine } else { "// theirs\n" };
            assert_eq!(fs::read_to_string(&path).unwrap(), kept);
            assert_eq!(workspace.code_text("sway.rs").as_deref(), Some(kept));
            if keep == Keep::Theirs {
                workspace.code.current().unwrap().edit.undo();
                assert_eq!(workspace.code_text("sway.rs").as_deref(), Some(mine.as_str()));
            }
        }

        fs::remove_file(&path).unwrap();
        assert!(workspace.save(), "a deleted file is written again");
        assert!(path.exists());
    }

    #[test]
    fn files_that_are_no_text_are_never_lost() {
        let mut bench = boxed("no-text");
        let workspace = &mut bench.workspace;
        let latin = b"// caf\xe9\n";
        let lamp = workspace.folder.code_path("lamp.rs");
        fs::write(&lamp, latin).unwrap();
        assert!(workspace.new_component("Lamp", "src").is_err());
        assert_eq!(fs::read(&lamp).unwrap(), latin);

        let sway = workspace.folder.code_path("sway.rs");
        workspace.show_code("sway.rs", None);
        workspace.code.current().unwrap().edit.insert("// mine\n");
        let mine = workspace.code_text("sway.rs").unwrap();
        fs::write(&sway, latin).unwrap();
        assert!(!workspace.save(), "it asks what to keep");
        workspace.resolve(Conflict::Code("sway.rs".to_owned()), Keep::Theirs);
        assert_eq!(
            (fs::read(&sway).unwrap(), workspace.code_text("sway.rs").unwrap()),
            (latin.to_vec(), mine.clone())
        );

        // The same after a crash of the editor.
        let unsaved = Unsaved { scene: None, code: vec![("sway.rs".to_owned(), mine.clone())] };
        workspace.code.close(workspace.code.current);
        workspace.bring_back(&unsaved).unwrap();
        assert_eq!(workspace.code_text("sway.rs").as_deref(), Some(mine.as_str()));
        assert!(!workspace.save());
        assert_eq!(fs::read(&sway).unwrap(), latin);
        workspace.resolve(Conflict::Code("sway.rs".to_owned()), Keep::Mine);
        assert_eq!(fs::read_to_string(&sway).unwrap(), mine);
    }

    #[test]
    fn text_that_is_not_wanted_any_more_does_not_come_back() {
        let mut bench = boxed("unwanted");
        let workspace = &mut bench.workspace;
        let is_left =
            |workspace: &Workspace| workspace.safety.left_behind(|_| None).unwrap().is_some();
        workspace.show_code("sway.rs", None);
        workspace.code.current().unwrap().edit.insert("// a try\n");
        workspace.update_safety_copy();
        assert!(is_left(workspace));
        workspace.code.current().unwrap().edit.undo();
        assert!(workspace.leave(Request::CloseProject).is_some());
        assert!(!is_left(workspace));
    }
}
