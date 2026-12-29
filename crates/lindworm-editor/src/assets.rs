//! Files in a project that objects and code name: pictures, sounds and fonts. All of them
//! can be added, moved, renamed and deleted in the same way.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use lindworm_app::sound;
use lindworm_document::Change;
use lindworm_link::FieldKind;
use lindworm_player::{Fonts, Pictures};
use lindworm_world::{GameSettings, Sheet, SoundFile};

use crate::browse::Browse;
use crate::checks::{texts_with_pictures, uses_of_assets, with_new_pictures};
use crate::code::mentions::Named;
use crate::import;
use crate::languages::renaming_in_braces;
use crate::project::files::{is_within, join, moved, name, parent};
use crate::project::{FileChange, FileEntry, Folder, OnDisk};
use crate::stage;
use crate::view;
use crate::workspace::{Focus, Workspace};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Asset {
    Picture,
    Sound,
    Font,
}

impl Asset {
    pub const ALL: [Asset; 3] = [Asset::Picture, Asset::Sound, Asset::Font];

    /// What the kind of a file is, by its name.
    pub fn of(file: &str) -> Option<Asset> {
        Asset::ALL.into_iter().find(|asset| asset.is(file))
    }

    /// Where they are in a project.
    pub const fn folder(self) -> &'static str {
        match self {
            Asset::Picture => "pictures",
            Asset::Sound => "sounds",
            Asset::Font => "fonts",
        }
    }

    pub const fn word(self) -> &'static str {
        match self {
            Asset::Picture => "picture",
            Asset::Sound => "sound",
            Asset::Font => "font",
        }
    }

    pub const fn endings(self) -> &'static [&'static str] {
        match self {
            Asset::Picture => &["png"],
            Asset::Sound => &["wav", "ogg"],
            Asset::Font => &["ttf", "otf"],
        }
    }

    /// Whether a file is one, by its name.
    pub fn is(self, file: &str) -> bool {
        let ending = file.rsplit_once('.').map(|(_, ending)| ending.to_lowercase());
        ending.is_some_and(|ending| self.endings().contains(&ending.as_str()))
    }

    /// The name that objects and code use for a file. Nothing if it is no file for
    /// them.
    pub fn name_of(self, file: &FileEntry) -> Option<&str> {
        let name = file.path.strip_prefix(self.folder())?.strip_prefix('/')?;
        (!file.is_folder && self.is(name)).then_some(name)
    }

    /// The path in the project of a file with this name.
    pub fn path_of(self, name: &str) -> String {
        join(self.folder(), name)
    }

    /// The fields that name one.
    pub const fn field(self) -> FieldKind {
        match self {
            Asset::Picture => FieldKind::Picture,
            Asset::Sound => FieldKind::Sound,
            Asset::Font => FieldKind::Font,
        }
    }

    /// What it is called in code.
    pub const fn named(self) -> Named {
        match self {
            Asset::Picture => Named::Picture,
            Asset::Sound => Named::Sound,
            Asset::Font => Named::Font,
        }
    }

    /// Why the game cannot use what is in a file.
    fn check(self, file: &str, content: &[u8]) -> Result<(), String> {
        match self {
            Asset::Picture => Pictures::default().add(file, content),
            Asset::Sound => sound::read(content).map(drop),
            Asset::Font => Fonts::check(content),
        }
    }
}

/// When a file was changed, and how large it is.
type Stamp = (Option<SystemTime>, u64);

/// The files of one kind, as they are on the disk.
#[derive(Default)]
pub struct KnownFiles {
    /// With the reason why a file cannot be used.
    files: BTreeMap<String, (Stamp, Option<String>)>,
    /// Goes up when a file is loaded or gone.
    version: u64,
}

impl KnownFiles {
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.files.keys()
    }

    pub fn exists(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }

    pub fn problem(&self, name: &str) -> Option<&str> {
        self.files.get(name)?.1.as_deref()
    }

    /// Changes together with the files.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Loads what is new or has changed. `load` gets nothing for a file that is gone.
    pub fn refresh(
        &mut self,
        asset: Asset,
        folder: &Folder,
        on_disk: &OnDisk,
        mut load: impl FnMut(&str, Option<&[u8]>) -> Result<(), String>,
    ) {
        let files = &on_disk.files;
        let names: BTreeSet<&str> = files.iter().filter_map(|file| asset.name_of(file)).collect();
        self.files.retain(|name, _| {
            let is_there = names.contains(name.as_str());
            if !is_there {
                _ = load(name, None);
                self.version += 1;
            }
            is_there
        });
        for name in names {
            let path = folder.path(asset.folder()).join(name);
            let Some(&stamp) = on_disk.stamps.get(&join(asset.folder(), name)) else { continue };
            if self.files.get(name).is_some_and(|(known, _)| *known == stamp) {
                continue;
            }
            self.version += 1;
            let file = fs::read(&path).map_err(|error| error.to_string());
            let problem = file.and_then(|file| load(name, Some(&file))).err();
            self.files.insert(name.to_owned(), (stamp, problem));
        }
    }
}

impl Workspace {
    /// The files of this kind that are in the project.
    pub fn assets(&self, asset: Asset) -> Vec<String> {
        match asset {
            Asset::Picture => self.pictures.names().cloned().collect(),
            Asset::Sound => self.sounds.names().cloned().collect(),
            Asset::Font => self.fonts.names().cloned().collect(),
        }
    }

    /// Why the game cannot use a file.
    pub fn problem_of(&self, asset: Asset, name: &str) -> Option<&str> {
        match asset {
            Asset::Picture => self.pictures.problem(name),
            Asset::Sound => SoundFile::names_in(name).find_map(|name| self.sounds.problem(name)),
            Asset::Font => self.fonts.problem(name),
        }
    }

    // Files from elsewhere

    /// Lets the user choose files to add. Without a kind, they can be of any.
    pub fn browse_for_files(&mut self, asset: Option<Asset>) {
        if self.browse.is_none() {
            self.browse = Some(Browse::for_files(asset));
        }
    }

    /// Adds the files that the user chose, once the window for that is closed.
    pub fn look_at_browse(&mut self) {
        let Some(answer) = self.browse.as_ref().and_then(Browse::answer) else { return };
        self.browse = None;
        if let Some(files) = answer {
            self.add_files(&files);
        }
    }

    /// Copies pictures, sounds and fonts into the project.
    pub fn add_files(&mut self, files: &[PathBuf]) {
        // Maps of other programs become scenes.
        let (maps, files): (Vec<&PathBuf>, Vec<&PathBuf>) =
            files.iter().partition(|file| import::is_map(file));
        maps.iter().for_each(|map| self.import_map(map));
        if files.is_empty() {
            return;
        }
        let mut changes = Vec::new();
        let mut added: Vec<String> = Vec::new();
        let mut problems = Vec::new();
        for file in files {
            match self.adding_file(file, &added) {
                Ok((path, change)) => {
                    added.push(path);
                    changes.extend(change);
                }
                Err(problem) => problems.push(problem),
            }
        }
        let Some(first) = added.first().cloned() else {
            if let Some(problem) = problems.first() {
                self.complain(problem);
            }
            return;
        };
        let what = match added.as_slice() {
            [one] => name(one).to_owned(),
            many => format!("{} files", many.len()),
        };
        let is_new = !changes.is_empty();
        if is_new {
            let result = self.change_files(&format!("Add {what}"), changes, Vec::new());
            if self.check_done(result).is_none() {
                return;
            }
        }
        view::reveal(self, &first);
        self.focus = Focus::Files;
        match problems.first() {
            Some(problem) => self.complain(format!("{what} added, but not all: {problem}")),
            None if is_new => {
                let them = if added.len() == 1 { "it" } else { "them" };
                self.say_with_undo(format!("{what} added. Drag {them} into the scene"));
            }
            None => self.say(format!("Already in the project: {what}")),
        }
    }

    /// Where a file goes, and what brings it there if it is not there yet.
    fn adding_file(
        &self,
        file: &Path,
        taken: &[String],
    ) -> Result<(String, Option<FileChange>), String> {
        let file_name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let asset = Asset::of(&file_name)
            .ok_or(format!("{file_name} is no PNG, WAV, OGG, TTF or OTF file."))?;
        if let Ok(inside) = file.strip_prefix(self.folder.path(asset.folder())) {
            let inside = inside.to_string_lossy().replace('\\', "/");
            return Ok((asset.path_of(&inside), None));
        }
        let content = fs::read(file).map_err(|error| format!("{file_name}: {error}"))?;
        let usable = asset.check(&file_name, &content);
        usable.map_err(|problem| format!("{file_name}: {problem}"))?;
        let is_same = |path: &str| fs::read(self.folder.path(path)).is_ok_and(|old| old == content);
        let path = join(&self.folder_for(asset), &file_name);
        if is_same(&path) {
            return Ok((path, None));
        }
        let path = self.free_path(&path, taken);
        Ok((path.clone(), Some(FileChange::Add { path, content })))
    }

    /// The marked folder, if files of this kind can be there.
    fn folder_for(&self, asset: Asset) -> String {
        let marked = self.view.files.marked.as_deref().unwrap_or_default();
        let marked = if self.folder.path(marked).is_dir() { marked } else { parent(marked) };
        let folder = if is_within(marked, asset.folder()) { marked } else { asset.folder() };
        folder.to_owned()
    }

    /// The same path, or one with a number if there already is such a file.
    pub fn free_path(&self, path: &str, taken: &[String]) -> String {
        let is_free = |path: &String| !taken.contains(path) && !self.folder.path(path).exists();
        let file = name(path);
        let (stem, ending) =
            file.split_at(file.rfind('.').filter(|at| *at > 0).unwrap_or(file.len()));
        let numbered = (2..).map(|number| join(parent(path), &format!("{stem}_{number}{ending}")));
        let mut paths = std::iter::once(path.to_owned()).chain(numbered);
        paths.find(is_free).expect("the search only ends with a path")
    }

    // Files that move

    /// What files are called before and after they or their folder move.
    pub fn moving_assets(&self, asset: Asset, from: &str, to: &str) -> Vec<(String, String)> {
        let renamed = self.files.iter().filter_map(|entry| {
            let name = asset.name_of(entry)?;
            let to = moved(&entry.path, from, to)?;
            let new = to.strip_prefix(asset.folder())?.strip_prefix('/')?;
            Some((name.to_owned(), new.to_owned()))
        });
        renamed.collect()
    }

    /// What is in a file or folder.
    pub fn assets_in(&self, asset: Asset, path: &str) -> Vec<String> {
        self.moving_assets(asset, path, path).into_iter().map(|(name, _)| name).collect()
    }

    /// Lets objects and sheets follow files to their new names.
    pub fn renaming_assets(&self, asset: Asset, renamed: &[(String, String)]) -> Vec<Change> {
        let new_name = |old: &str| renamed.iter().find(|(name, _)| name == old).map(|(_, new)| new);
        // A sound can be one of several files.
        let new_list = |old: &str| {
            let names = SoundFile::names_in(old);
            let names = names.map(|name| new_name(name).map_or(name, String::as_str));
            names.collect::<Vec<_>>().join(", ")
        };
        let mut changes = self.in_every_scene(|scene| {
            let found = uses_of_assets(asset, scene, self.components());
            let set = found.filter(|found| !found.is_mark).filter_map(|found| {
                let new = match asset {
                    Asset::Sound => new_name(found.name).map(|_| new_list(found.value))?,
                    _ => new_name(found.name)?.clone(),
                };
                Some(stage::set(found.object.id, found.component, found.field, new))
            });
            set.collect()
        });
        if asset == Asset::Picture {
            changes.extend(self.in_every_scene(|scene| {
                let mut texts: Vec<_> = texts_with_pictures(scene, self.components()).collect();
                texts.retain(|text| renamed.iter().any(|(old, _)| text.shows(old)));
                texts.iter().map(|text| text.renamed(renamed)).collect()
            }));
            let renamed_in = |text: &str| with_new_pictures(text, renamed);
            changes.extend(renaming_in_braces(self.document.all(), self.tables(), renamed_in));
            let game = &self.document.all().game;
            if let Some(icon) = new_name(&game.icon) {
                let game = GameSettings { icon: icon.clone(), ..game.clone() };
                changes.push(Change::SetGame(game));
            }
            for (old, new) in renamed {
                if let Some(sheet) = self.document.all().sheet(old) {
                    changes.push(Change::SetSheet { picture: old.clone(), sheet: None });
                    let sheet = Some(Sheet { picture: new.clone(), ..sheet.clone() });
                    changes.push(Change::SetSheet { picture: new.clone(), sheet });
                }
            }
        }
        changes
    }

    /// The names of the objects that use what is in a file or folder.
    pub fn users_of(&self, asset: Asset, path: &str) -> Vec<String> {
        let names = self.assets_in(asset, path);
        let mut users = self.named_in_every_scene(|scene| {
            let found = uses_of_assets(asset, scene, self.components());
            let found = found.filter(|found| names.iter().any(|name| name == found.name));
            let mut objects: Vec<u32> = found.map(|found| found.object.id).collect();
            objects.dedup();
            objects
        });
        for name in &names {
            let rows = self.rows_that_use(&asset.field(), name).into_iter();
            users.extend(rows.map(|(table, row)| format!("{row} in {table}")));
        }
        users
    }
}
