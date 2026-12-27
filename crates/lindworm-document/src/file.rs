use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use lindworm_world::{Actions, DataTable, GameSettings, Language, MAIN, Scene, SceneError, Sheet};

use crate::Document;
use crate::cache::Cache;
use crate::piece::Piece;
use crate::regions::{self, RegionTexts};

const SHEET: &str = ".frames";
const SCENE: &str = ".scene";
const TABLE: &str = ".table";
const LANGUAGE: &str = ".language";

/// Where the files of a document are.
#[derive(Clone, Debug)]
pub struct Paths {
    /// Four folders.
    pub scenes: PathBuf,
    pub animations: PathBuf,
    pub tables: PathBuf,
    pub languages: PathBuf,
    /// Two files.
    pub actions: PathBuf,
    pub game: PathBuf,
}

/// The files that a document comes from: one for each scene, one for each picture
/// that is cut into frames, one for each table of data and each language, one for the actions of
/// the player, and one for the settings of the game.
pub struct Files {
    paths: Paths,
    /// What the files are known to contain.
    known: Texts,
    saved: Scene,
    /// The revision of the document that is like `saved`, if one of them is.
    saved_revision: Option<u64>,
    /// Something that another program wrote and that is not a scene.
    refused: Option<Texts>,
    /// What is wrong with some of the files. They stay as they are.
    damaged: Damaged,
    /// The files as they were read last, so that only changed ones are read again.
    cache: Cache,
}

/// Problems by the names of the scenes, pictures and tables, and the codes of the languages.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Damaged {
    pub scenes: BTreeMap<String, String>,
    pub sheets: BTreeMap<String, String>,
    pub tables: BTreeMap<String, String>,
    pub languages: BTreeMap<String, String>,
    /// About the file with the actions.
    pub actions: Option<String>,
    /// About the file with the settings of the game.
    pub game: Option<String>,
}

/// What is in a file, or what is wrong with it if it is no text.
pub(crate) type Content = Result<String, String>;

/// What is in the files, by the same names.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub(crate) struct Texts {
    scenes: BTreeMap<String, Content>,
    /// The region files of levels, by names such as `island.regions/3_-2`.
    regions: RegionTexts,
    sheets: BTreeMap<String, Content>,
    tables: BTreeMap<String, Content>,
    languages: BTreeMap<String, Content>,
    /// Nothing if there is no such file.
    actions: Option<Content>,
    game: Option<Content>,
}

#[derive(Debug)]
pub enum SaveError {
    /// Another program changed these files, which also have unsaved changes.
    Changed(Vec<String>),
    File(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Changed(files) => write!(f, "another program changed {}", files.join(", ")),
            SaveError::File(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SaveError {}

/// The file for a picture in the folder `animations`.
pub fn sheet_file(picture: &str) -> String {
    format!("{picture}{SHEET}")
}

/// The file for a scene in the folder `scenes`.
pub fn scene_file(name: &str) -> String {
    format!("{name}{SCENE}")
}

/// The file for a table in the folder `tables`.
pub fn table_file(name: &str) -> String {
    format!("{name}{TABLE}")
}

/// The file for a language in the folder `languages`.
pub fn language_file(code: &str) -> String {
    format!("{code}{LANGUAGE}")
}

impl Files {
    /// Opens the scenes, sheets, tables and languages in their folders, and the single files. Only
    /// the main scene has to be there. Another scene or a table that is damaged is missing in
    /// the document, a picture whose file is damaged is not cut into frames, and without a
    /// good file for them there are no actions.
    ///
    /// # Errors
    ///
    /// If a file cannot be read, or if the main scene is missing or damaged.
    pub fn open(paths: Paths) -> Result<(Files, Document), String> {
        let mut files = Files {
            paths,
            known: Texts::default(),
            saved: Scene::default(),
            saved_revision: Some(0),
            refused: None,
            damaged: Damaged::default(),
            cache: Cache::default(),
        };
        files.known = files.read().map_err(|error| error.to_string())?;
        let (all, damaged) = files.parse(&files.known);
        let main = Piece::Scene(MAIN.to_owned());
        if !files.known.scenes.contains_key(MAIN) {
            return Err(format!("{} is missing", files.path(&main).display()));
        }
        if let Some(problem) = damaged.of(&main) {
            return Err(format!("{}, {problem}", files.path(&main).display()));
        }
        files.damaged = damaged;
        files.saved = all.clone();
        Ok((files, Document::new(all)))
    }

    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    pub fn is_saved(&self, document: &Document) -> bool {
        self.saved_revision == Some(document.revision())
    }

    /// Whether this one scene is the same as in its file.
    pub fn is_scene_saved(&self, document: &Document, name: &str) -> bool {
        self.is_saved(document)
            || match (document.get(name), name) {
                (Some(scene), MAIN) => scene.objects == self.saved.objects,
                (scene, name) => scene == self.saved.other(name),
            }
    }

    pub fn is_table_saved(&self, document: &Document, name: &str) -> bool {
        document.all().table(name) == self.saved.table(name)
    }

    pub fn is_language_saved(&self, document: &Document, code: &str) -> bool {
        document.all().language(code) == self.saved.language(code)
    }

    pub fn are_actions_saved(&self, document: &Document) -> bool {
        document.all().actions == self.saved.actions
    }

    pub fn is_game_saved(&self, document: &Document) -> bool {
        document.all().game == self.saved.game
    }

    fn read(&mut self) -> io::Result<Texts> {
        let mut texts = Texts::default();
        let cache = &mut self.cache;
        read_folder(&self.paths.scenes, SCENE, cache, &mut texts.scenes)?;
        texts.regions = regions::read(&self.paths.scenes, cache)?;
        read_folder(&self.paths.animations, SHEET, cache, &mut texts.sheets)?;
        read_folder(&self.paths.tables, TABLE, cache, &mut texts.tables)?;
        read_folder(&self.paths.languages, LANGUAGE, cache, &mut texts.languages)?;
        texts.actions = read_single(&self.paths.actions)?;
        texts.game = read_single(&self.paths.game)?;
        Ok(texts)
    }

    /// The scenes that these texts stand for, without the damaged ones.
    fn parse(&self, texts: &Texts) -> (Scene, Damaged) {
        let mut all = Scene::default();
        let mut damaged = Damaged::default();
        for (name, text) in &texts.scenes {
            match read_scene(text) {
                Ok(scene) if name == MAIN => all.objects = scene.objects,
                Ok(scene) => {
                    let (objects, regions) = (scene.objects, scene.regions);
                    let scene = Scene { objects, regions, ..Scene::default() };
                    all.others.push((name.clone(), scene));
                }
                Err(problem) => _ = damaged.scenes.insert(name.clone(), problem),
            }
        }
        // A level with a region file that cannot be read is missing, as a damaged scene is.
        for (name, problem) in regions::join_into(&mut all, &texts.regions) {
            all.others.retain(|(other, _)| *other != name);
            damaged.scenes.insert(name, problem);
        }
        for (picture, text) in &texts.sheets {
            match read_sheet(picture, text) {
                Ok(sheet) if sheet.is_plain() => {}
                Ok(sheet) => all.sheets.push(sheet),
                Err(problem) => _ = damaged.sheets.insert(picture.clone(), problem),
            }
        }
        for (name, text) in &texts.tables {
            match read_table(name, text) {
                Ok(table) => all.tables.push(table),
                Err(problem) => _ = damaged.tables.insert(name.clone(), problem),
            }
        }
        for (code, text) in &texts.languages {
            match read_language(code, text) {
                Ok(language) => all.languages.push(language),
                Err(problem) => _ = damaged.languages.insert(code.clone(), problem),
            }
        }
        match texts.actions.as_ref().map(read_actions) {
            Some(Ok(actions)) => all.actions = actions,
            Some(Err(problem)) => damaged.actions = Some(problem),
            None => {}
        }
        match texts.game.as_ref().map(read_game) {
            Some(Ok(game)) => all.set_game(game),
            Some(Err(problem)) => damaged.game = Some(problem),
            None => {}
        }
        (all, damaged)
    }

    fn path(&self, piece: &Piece) -> PathBuf {
        match piece {
            Piece::Scene(name) => self.paths.scenes.join(scene_file(name)),
            Piece::Sheet(picture) => self.paths.animations.join(sheet_file(picture)),
            Piece::Table(name) => self.paths.tables.join(table_file(name)),
            Piece::Language(code) => self.paths.languages.join(language_file(code)),
            Piece::Actions => self.paths.actions.clone(),
            Piece::Game => self.paths.game.clone(),
        }
    }

    /// The name of the file of a piece, as the user knows it.
    fn file_name(&self, piece: &Piece) -> String {
        match piece {
            Piece::Scene(name) => scene_file(name),
            Piece::Sheet(picture) => sheet_file(picture),
            Piece::Table(name) => table_file(name),
            Piece::Language(code) => language_file(code),
            Piece::Actions | Piece::Game => {
                self.path(piece).file_name().unwrap_or_default().to_string_lossy().into_owned()
            }
        }
    }

    /// What is on the disk now, and which pieces of it another program changed.
    fn news(&self, texts: Texts) -> News {
        let changed = texts.changed_since(&self.known);
        // Only what changed is parsed, so that one change in a large project is quick.
        let (all, damaged) = self.parse(&texts.only(&changed));
        News { texts, all, damaged, changed }
    }

    /// Whether a piece of the news can be taken over without losing anything.
    fn is_free(&self, document: &Document, news: &News, piece: &Piece) -> bool {
        let mine = document.all();
        news.damaged.of(piece).is_none()
            && (piece.is_same(mine, &self.saved) || piece.is_same(mine, &news.all))
    }

    /// Puts these pieces of the news into the document, as one step.
    fn take(&mut self, document: &mut Document, news: &News, pieces: &[&Piece]) -> bool {
        if pieces.is_empty() {
            return false;
        }
        let mut all = document.all().clone();
        let mut has_other_content = false;
        for piece in pieces {
            piece.copy(&news.all, &mut all);
            has_other_content |= !piece.is_same(&self.saved, &news.all);
            piece.copy(&news.all, &mut self.saved);
            self.known.copy(piece, &news.texts);
            self.damaged.copy(piece, &news.damaged);
        }
        let has_changed = document.replace("Change by another program", all);
        if *document.all() == self.saved {
            self.saved_revision = Some(document.revision());
        } else if has_other_content {
            self.saved_revision = None;
        }
        has_changed
    }

    /// The first of these pieces that is damaged, as a message that names its file.
    fn first_damaged(&self, news: &News) -> Result<(), String> {
        let found = news.changed.iter().find_map(|piece| Some((piece, news.damaged.of(piece)?)));
        match found {
            Some((piece, problem)) => Err(format!("{}, {problem}", self.path(piece).display())),
            None => Ok(()),
        }
    }

    /// Takes over what another program wrote, as a step that can be undone. What
    /// has unsaved changes stays, and [`Files::save`] asks about it. Returns whether
    /// the document changed.
    ///
    /// # Errors
    ///
    /// If one of the files is damaged now. The others are taken over all the same,
    /// and the same texts are only refused once.
    pub fn take_from_disk(&mut self, document: &mut Document) -> Result<bool, String> {
        // They may be gone, or be written right now.
        let Ok(texts) = self.read() else { return Ok(false) };
        let is_gone = !texts.scenes.contains_key(MAIN);
        if is_gone || texts == self.known || self.refused.as_ref() == Some(&texts) {
            return Ok(false);
        }
        let news = self.news(texts);
        let free = news.changed.iter().filter(|piece| self.is_free(document, &news, piece));
        let free: Vec<&Piece> = free.collect();
        let has_changed = self.take(document, &news, &free);
        let problem = self.first_damaged(&news);
        self.refused = problem.is_err().then_some(news.texts);
        problem.map(|()| has_changed)
    }

    /// Takes over all that another program changed, also where there are unsaved
    /// changes, which undo brings back.
    ///
    /// # Errors
    ///
    /// If a file cannot be read, if the main scene is gone, or if a file that was
    /// fine is damaged now.
    pub fn take_theirs(&mut self, document: &mut Document) -> Result<(), String> {
        let texts = self.read().map_err(|error| error.to_string())?;
        if !texts.scenes.contains_key(MAIN) {
            return Err(format!(
                "{} is missing",
                self.paths.scenes.join(scene_file(MAIN)).display()
            ));
        }
        self.refused = None;
        let news = self.news(texts);
        let good = news.changed.iter().filter(|piece| news.damaged.of(piece).is_none());
        let good: Vec<&Piece> = good.collect();
        self.take(document, &news, &good);
        self.first_damaged(&news)
    }

    /// Writes the files, after taking over what another program changed where
    /// there is nothing unsaved.
    ///
    /// # Errors
    ///
    /// If a file cannot be written, or if both sides changed one. Then no file is
    /// written.
    pub fn save(&mut self, document: &mut Document) -> Result<(), SaveError> {
        self.save_over(document, &[])
    }

    /// Like [`Files::save`], but keeps the editor's version of these files, which
    /// [`SaveError::Changed`] named.
    ///
    /// # Errors
    ///
    /// Like [`Files::save`], for all other files.
    pub fn save_over(
        &mut self,
        document: &mut Document,
        names: &[String],
    ) -> Result<(), SaveError> {
        let texts = self.read().map_err(SaveError::File)?;
        let news = self.news(texts);
        let (free, both): (Vec<&Piece>, Vec<&Piece>) =
            news.changed.iter().partition(|piece| self.is_free(document, &news, piece));
        self.take(document, &news, &free);
        let asked: Vec<String> = both.iter().map(|piece| self.file_name(piece)).collect();
        if asked.iter().any(|name| !names.contains(name)) {
            return Err(SaveError::Changed(asked));
        }
        // A damaged file that the document lacks stays, and is not asked about again.
        for piece in both.into_iter().filter(|piece| news.damaged.of(piece).is_some()) {
            self.known.copy(piece, &news.texts);
            self.damaged.copy(piece, &news.damaged);
        }
        self.write(document).map_err(SaveError::File)
    }

    fn write(&mut self, document: &Document) -> io::Result<()> {
        let all = document.all();
        let (scenes, region_files) = regions::divide(document);
        // Before the scene files change, which say which levels there were.
        let mut region_files =
            regions::prepare(&self.paths.scenes, region_files, &self.known, &self.damaged)?;

        let sheets = all.sheets.iter().map(|sheet| (sheet.picture.as_str(), sheet.write()));
        let is_plain = |picture: &str, content: &Content| {
            read_sheet(picture, content).is_ok_and(|sheet| sheet.is_plain())
        };
        let actions =
            Single { path: &self.paths.actions, read: read_actions, write: Actions::write };
        let actions = actions.prepare(&all.actions)?;
        let game = Single { path: &self.paths.game, read: read_game, write: GameSettings::write };
        let game = game.prepare(&all.game)?;
        let mut sheet_files = Folder {
            path: &self.paths.animations,
            ending: SHEET,
            known: &mut self.known.sheets,
            damaged: &mut self.damaged.sheets,
            normal: &|picture, content| Some(read_sheet(picture, content).ok()?.write()),
            // Somebody may want to fill an empty one.
            is_kept: &is_plain,
        };
        let tables = all.tables.iter().map(|table| (table.name.as_str(), table.write()));
        let mut table_files = Folder {
            path: &self.paths.tables,
            ending: TABLE,
            known: &mut self.known.tables,
            damaged: &mut self.damaged.tables,
            normal: &|name, content| Some(read_table(name, content).ok()?.write()),
            is_kept: &|_, _| false,
        };
        let languages = all.languages.iter().map(|it| (it.code.as_str(), it.write()));
        let mut language_files = Folder {
            path: &self.paths.languages,
            ending: LANGUAGE,
            known: &mut self.known.languages,
            damaged: &mut self.damaged.languages,
            normal: &|code, content| Some(read_language(code, content).ok()?.write()),
            is_kept: &|_, _| false,
        };
        // A level can be damaged because of one of its region files, and its own file is fine.
        let broken: BTreeSet<String> = self.damaged.scenes.keys().cloned().collect();
        let mut scene_files = Folder {
            path: &self.paths.scenes,
            ending: SCENE,
            known: &mut self.known.scenes,
            damaged: &mut self.damaged.scenes,
            normal: &|_, content| Some(read_scene(content).ok()?.write_objects()),
            is_kept: &|name, _| broken.contains(name),
        };
        // If one of them cannot be written, no file changes.
        let cache = &mut self.cache;
        let sheets = sheet_files.prepare(sheets.collect(), cache)?;
        let tables = table_files.prepare(tables.collect(), cache)?;
        let languages = language_files.prepare(languages.collect(), cache)?;
        let scenes = scenes.iter().map(|(name, text)| (name.as_str(), text.clone()));
        let scenes = scene_files.prepare(scenes.collect(), cache)?;
        sheet_files.put(sheets.wanted)?;
        table_files.put(tables.wanted)?;
        language_files.put(languages.wanted)?;
        scene_files.put(scenes.wanted)?;
        region_files.put(&mut self.known.regions)?;
        let (actions, new_actions) = actions;
        if let Some(file) = new_actions {
            file.put()?;
            self.damaged.actions = None;
        }
        self.known.actions = actions;
        let (game, new_game) = game;
        if let Some(file) = new_game {
            file.put()?;
            self.damaged.game = None;
        }
        self.known.game = game;
        sheet_files.remove(sheets.unneeded)?;
        table_files.remove(tables.unneeded)?;
        language_files.remove(languages.unneeded)?;
        scene_files.remove(scenes.unneeded)?;
        region_files.remove(&self.paths.scenes, &mut self.known.regions)?;
        self.remember(document);
        Ok(())
    }

    fn remember(&mut self, document: &Document) {
        self.saved_revision = Some(document.revision());
        self.saved.clone_from(document.all());
    }
}

/// The files as they are now, and what another program changed in them.
struct News {
    texts: Texts,
    /// The scenes that they stand for.
    all: Scene,
    damaged: Damaged,
    changed: Vec<Piece>,
}

impl Texts {
    pub(crate) fn scene_names(&self) -> impl Iterator<Item = &String> {
        self.scenes.keys()
    }

    pub(crate) fn regions(&self) -> &RegionTexts {
        &self.regions
    }

    fn content(&self, piece: &Piece) -> Option<&Content> {
        match piece {
            Piece::Scene(name) => self.scenes.get(name),
            Piece::Sheet(picture) => self.sheets.get(picture),
            Piece::Table(name) => self.tables.get(name),
            Piece::Language(code) => self.languages.get(code),
            Piece::Actions => self.actions.as_ref(),
            Piece::Game => self.game.as_ref(),
        }
    }

    fn is_same(&self, piece: &Piece, other: &Texts) -> bool {
        let regions = match piece {
            Piece::Scene(name) => {
                regions::of(&self.regions, name).eq(regions::of(&other.regions, name))
            }
            _ => true,
        };
        regions && self.content(piece) == other.content(piece)
    }

    /// The pieces whose files are not as they were.
    fn changed_since(&self, before: &Texts) -> Vec<Piece> {
        let mut pieces: BTreeSet<Piece> = BTreeSet::from([Piece::Actions, Piece::Game]);
        for texts in [self, before] {
            pieces.extend(texts.scenes.keys().cloned().map(Piece::Scene));
            let levels = texts.regions.keys().filter_map(|name| regions::level_of(name));
            pieces.extend(levels.map(|level| Piece::Scene(level.to_owned())));
            pieces.extend(texts.sheets.keys().cloned().map(Piece::Sheet));
            pieces.extend(texts.tables.keys().cloned().map(Piece::Table));
            pieces.extend(texts.languages.keys().cloned().map(Piece::Language));
        }
        // Without the main scene, something like a whole folder was removed. That is
        // not taken over, and writing it all again loses nothing.
        let is_gone = !self.scenes.contains_key(MAIN);
        pieces.retain(|piece| {
            !self.is_same(piece, before) && (self.content(piece).is_some() || !is_gone)
        });
        pieces.into_iter().collect()
    }

    /// The texts of these pieces alone.
    fn only(&self, pieces: &[Piece]) -> Texts {
        let mut only = Texts::default();
        for piece in pieces {
            only.copy(piece, self);
        }
        only
    }

    fn copy(&mut self, piece: &Piece, from: &Texts) {
        let content = from.content(piece).cloned();
        match piece {
            Piece::Scene(name) => {
                put(&mut self.scenes, name, content);
                self.regions.retain(|file, _| regions::level_of(file) != Some(name));
                let theirs = regions::of(&from.regions, name);
                self.regions.extend(theirs.map(|(file, text)| (file.clone(), text.clone())));
            }
            Piece::Sheet(picture) => put(&mut self.sheets, picture, content),
            Piece::Table(name) => put(&mut self.tables, name, content),
            Piece::Language(code) => put(&mut self.languages, code, content),
            Piece::Actions => self.actions = content,
            Piece::Game => self.game = content,
        }
    }
}

impl Damaged {
    fn of(&self, piece: &Piece) -> Option<&String> {
        match piece {
            Piece::Scene(name) => self.scenes.get(name),
            Piece::Sheet(picture) => self.sheets.get(picture),
            Piece::Table(name) => self.tables.get(name),
            Piece::Language(code) => self.languages.get(code),
            Piece::Actions => self.actions.as_ref(),
            Piece::Game => self.game.as_ref(),
        }
    }

    fn copy(&mut self, piece: &Piece, from: &Damaged) {
        let problem = from.of(piece).cloned();
        match piece {
            Piece::Scene(name) => put(&mut self.scenes, name, problem),
            Piece::Sheet(picture) => put(&mut self.sheets, picture, problem),
            Piece::Table(name) => put(&mut self.tables, name, problem),
            Piece::Language(code) => put(&mut self.languages, code, problem),
            Piece::Actions => self.actions = problem,
            Piece::Game => self.game = problem,
        }
    }
}

fn put<T>(map: &mut BTreeMap<String, T>, name: &str, value: Option<T>) {
    match value {
        Some(value) => _ = map.insert(name.to_owned(), value),
        None => _ = map.remove(name),
    }
}

fn read_scene(content: &Content) -> Result<Scene, String> {
    Scene::parse(content.as_ref()?).map_err(|error| problem(&error))
}

fn read_sheet(picture: &str, content: &Content) -> Result<Sheet, String> {
    Sheet::parse(picture, content.as_ref()?).map_err(|error| problem(&error))
}

fn read_table(name: &str, content: &Content) -> Result<DataTable, String> {
    DataTable::parse(name, content.as_ref()?).map_err(|error| problem(&error))
}

fn read_language(code: &str, content: &Content) -> Result<Language, String> {
    Language::parse(code, content.as_ref()?).map_err(|error| problem(&error))
}

fn read_actions(content: &Content) -> Result<Actions, String> {
    Actions::parse(content.as_ref()?).map_err(|error| problem(&error))
}

fn read_game(content: &Content) -> Result<GameSettings, String> {
    GameSettings::parse(content.as_ref()?).map_err(|error| problem(&error))
}

fn problem(error: &SceneError) -> String {
    format!("line {}: {}", error.line, error.problem)
}

/// Nothing if there is no such file.
fn read_single(path: &Path) -> io::Result<Option<Content>> {
    path.is_file().then(|| read_text(path)).transpose()
}

/// A file that a project has once, or not at all.
struct Single<'a, T> {
    path: &'a Path,
    read: fn(&Content) -> Result<T, String>,
    write: fn(&T) -> String,
}

impl<T: PartialEq + Default> Single<'_, T> {
    /// What the file says after saving, and the file if it has to be written for that.
    fn prepare(&self, value: &T) -> io::Result<(Option<Content>, Option<NewFile>)> {
        let written = read_single(self.path)?;
        let is_done = match written.as_ref().map(self.read) {
            // A file that says the same in another way stays as it is.
            Some(Ok(known)) => known == *value,
            // Somebody may want to repair a damaged one.
            Some(Err(_)) | None => *value == T::default(),
        };
        if is_done {
            return Ok((written, None));
        }
        let text = (self.write)(value);
        let file = NewFile::write(self.path, text.as_bytes());
        let file = file.map_err(|error| naming(self.path, &error))?;
        Ok((Some(Ok(text)), Some(file)))
    }
}

/// A folder with one file for each scene or picture.
struct Folder<'a> {
    path: &'a Path,
    ending: &'static str,
    known: &'a mut BTreeMap<String, Content>,
    damaged: &'a mut BTreeMap<String, String>,
    /// How the editor would write a file, or nothing if it is damaged.
    normal: &'a dyn Fn(&str, &Content) -> Option<String>,
    /// Whether a file stays although it is not needed.
    is_kept: &'a dyn Fn(&str, &Content) -> bool,
}

/// What saving does to a [`Folder`].
struct Changes {
    /// The name and the text of every file that is needed, and the file if it has to be
    /// written.
    wanted: Vec<(String, Content, Option<NewFile>)>,
    /// The names of files to remove.
    unneeded: Vec<String>,
}

impl Folder<'_> {
    /// Finds what is to do, and writes the new files without putting them in place.
    fn prepare(&self, wanted: Vec<(&str, String)>, cache: &mut Cache) -> io::Result<Changes> {
        let mut old = BTreeMap::new();
        read_folder(self.path, self.ending, cache, &mut old)?;
        let mut changes = Changes { wanted: Vec::new(), unneeded: Vec::new() };
        for (name, text) in wanted {
            let written = old.remove(name);
            // A file that says the same in another way stays as it is.
            let same = written.filter(|old| {
                old.as_ref() == Ok(&text) || (self.normal)(name, old).as_ref() == Some(&text)
            });
            let file = match same {
                Some(_) => None,
                None => {
                    let path = self.file(name);
                    let file = NewFile::write(&path, text.as_bytes());
                    Some(file.map_err(|error| naming(&path, &error))?)
                }
            };
            changes.wanted.push((name.to_owned(), same.unwrap_or(Ok(text)), file));
        }
        for (name, text) in old {
            // Somebody may want to repair a damaged one.
            let stays = (self.normal)(&name, &text).is_none() || (self.is_kept)(&name, &text);
            // Another program made it just now.
            let is_new = !self.known.contains_key(&name);
            if !stays && !is_new {
                changes.unneeded.push(name);
            }
        }
        Ok(changes)
    }

    fn put(&mut self, wanted: Vec<(String, Content, Option<NewFile>)>) -> io::Result<()> {
        for (name, text, file) in wanted {
            file.map_or(Ok(()), NewFile::put)?;
            // If a later file cannot be put in place, this one must not look like a
            // change by another program.
            self.damaged.remove(&name);
            self.known.insert(name, text);
        }
        Ok(())
    }

    fn remove(&mut self, unneeded: Vec<String>) -> io::Result<()> {
        for name in unneeded {
            let path = self.file(&name);
            fs::remove_file(&path)?;
            self.known.remove(&name);
            let folders = path.ancestors().skip(1).take_while(|at| at.starts_with(self.path));
            for folder in folders {
                // Only works for folders that are empty now.
                if fs::remove_dir(folder).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(format!("{name}{}", self.ending))
    }
}

/// Reads all files with this ending in a folder. The macros that put these files into
/// a game pick the same ones.
fn read_folder(
    folder: &Path,
    ending: &str,
    cache: &mut Cache,
    found: &mut BTreeMap<String, Content>,
) -> io::Result<()> {
    for (name, path) in find_files(folder, ending)? {
        let content = match cache.read(&path) {
            Ok(content) => (*content).clone(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err("it is a link to a file that is not there".to_owned())
            }
            Err(error) => return Err(error),
        };
        found.insert(name, content);
    }
    Ok(())
}

/// The names without their ending, and the paths, of all files with this ending in a folder.
pub(crate) fn find_files(folder: &Path, ending: &str) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    if folder.exists() {
        find_inside(folder, ending, "", &mut Vec::new(), &mut found)?;
    }
    Ok(found)
}

/// `before` is what the names in this folder start with, and `around` are the folders
/// that it is in.
fn find_inside(
    folder: &Path,
    ending: &str,
    before: &str,
    around: &mut Vec<PathBuf>,
    found: &mut Vec<(String, PathBuf)>,
) -> io::Result<()> {
    let real = folder.canonicalize()?;
    if around.contains(&real) {
        // A link that leads back would never end.
        return Ok(());
    }
    around.push(real);
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Some programs keep files of their own next to those they open.
        if name.starts_with('.') {
            continue;
        }
        // Only for a link is it worth asking the disk again.
        let kind = entry.file_type()?;
        if kind.is_dir() || kind.is_symlink() && path.is_dir() {
            find_inside(&path, ending, &format!("{before}{name}/"), around, found)?;
        } else if let Some(stem) = name.strip_suffix(ending) {
            found.push((format!("{before}{stem}"), path.clone()));
        }
    }
    around.pop();
    Ok(())
}

pub(crate) fn naming(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// Errors name the file.
pub(crate) fn read_text(path: &Path) -> io::Result<Content> {
    let bytes = fs::read(path).map_err(|error| naming(path, &error))?;
    Ok(String::from_utf8(bytes).map_err(|error| {
        let good = &error.as_bytes()[..error.utf8_error().valid_up_to()];
        let line = good.iter().filter(|byte| **byte == b'\n').count() + 1;
        format!("line {line}: this is no text in UTF-8")
    }))
}

/// Writes a file of the user in one step, and makes its folder if that is not
/// there. A full disk or a crash in the middle leaves the old content, never half
/// of the new one. A link stays a link, and the file keeps its permissions.
///
/// # Errors
///
/// If it cannot be written, for example because it is only there to be read.
pub fn write_file(path: &Path, content: &[u8]) -> io::Result<()> {
    NewFile::write(path, content)?.put()
}

/// A new content that waits beside the file that it is for. Without
/// [`NewFile::put`], it goes away again.
pub(crate) struct NewFile {
    waits: PathBuf,
    path: PathBuf,
}

impl NewFile {
    pub(crate) fn write(path: &Path, content: &[u8]) -> io::Result<NewFile> {
        // Renaming over a link would replace the link itself.
        let path = followed(path);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let permissions = match fs::metadata(&path) {
            // Renaming would replace it all the same.
            Ok(data) if data.permissions().readonly() => {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(data) => Some(data.permissions()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        // Hidden, so that nothing lists it if a crash leaves it behind.
        let mut name = OsString::from(".");
        name.push(path.file_name().unwrap_or_default());
        name.push(".new");
        let new = NewFile { waits: path.with_file_name(name), path };
        write_new(&new.waits, content, permissions)?;
        Ok(new)
    }

    pub(crate) fn put(self) -> io::Result<()> {
        fs::rename(&self.waits, &self.path)
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.waits);
    }
}

/// The file that a link leads to, through other links. Any other path is kept.
fn followed(path: &Path) -> PathBuf {
    let mut path = path.to_owned();
    // Systems give up after about as many, because links can form a circle.
    for _ in 0..40 {
        let Ok(to) = fs::read_link(&path) else { break };
        path = path.parent().map_or_else(|| to.clone(), |folder| folder.join(&to));
    }
    path
}

fn write_new(path: &Path, content: &[u8], permissions: Option<fs::Permissions>) -> io::Result<()> {
    // One that a crash left behind may not be writable.
    let _ = fs::remove_file(path);
    let mut file = fs::File::create_new(path)?;
    file.write_all(content)?;
    if let Some(permissions) = permissions {
        // Some file systems have no permissions that could be set.
        let _ = file.set_permissions(permissions);
    }
    // Some file systems only tell now that the disk is full.
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Change;
    use lindworm_world::{Clip, DataRow, Translated};

    /// Where everything is if the scenes are right in this folder.
    fn paths(folder: &Path) -> Paths {
        Paths {
            scenes: folder.to_owned(),
            animations: folder.join("animations"),
            tables: folder.join("tables"),
            languages: folder.join("languages"),
            actions: folder.join("input.actions"),
            game: folder.join("game.settings"),
        }
    }

    #[test]
    fn every_table_and_language_has_its_own_file() {
        let folder = std::env::temp_dir().join(format!("lindworm-tables-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("main.scene"), "lindworm-scene 1\n").unwrap();
        let (mut files, mut document) = Files::open(paths(&folder)).unwrap();
        let moths = |rows: &[&str]| {
            let row = |name: &&str| DataRow { name: (*name).to_owned(), ..DataRow::default() };
            let table = DataTable { rows: rows.iter().map(row).collect(), ..DataTable::new("") };
            Change::SetTable { name: "moths".to_owned(), table: Some(table) }
        };
        document.apply("Add a table", [moths(&["luna"])]);
        let mut dutch = Language::new("");
        dutch.texts.insert("moth".to_owned(), Translated::default());
        let dutch = Change::SetLanguage { code: "nl".to_owned(), language: Some(dutch) };
        document.apply("Add a language", [dutch]);
        files.save(&mut document).unwrap();
        let dutch = fs::read_to_string(folder.join("languages/nl.language")).unwrap();
        assert_eq!(dutch, "lindworm-language 1\n\ntext moth\n  as \n");
        let path = folder.join("tables/moths.table");
        assert_eq!(fs::read_to_string(&path).unwrap(), "lindworm-table 1\n\nrow luna\n");
        assert_eq!(Files::open(paths(&folder)).unwrap().1.all(), document.all());

        // Another program changes it, first alone and then at the same time.
        fs::write(&path, "lindworm-table 1\n\nrow atlas\n").unwrap();
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert!(document.all().table("moths").unwrap().row("atlas").is_some());
        document.apply("Add a row", [moths(&["atlas", "luna"])]);
        fs::write(&path, "lindworm-table 1\n").unwrap();
        let Err(SaveError::Changed(names)) = files.save(&mut document) else { panic!("saved") };
        assert_eq!(names, ["moths.table"]);

        // One that is damaged is missing, and stays on the disk.
        fs::write(&path, "half a table").unwrap();
        let (mut files, mut document) = Files::open(paths(&folder)).unwrap();
        assert!(document.all().tables.is_empty() && files.damaged().tables.contains_key("moths"));
        files.save(&mut document).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "half a table");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn saving_notices_changes_by_others() {
        let folder = std::env::temp_dir().join(format!("lindworm-document-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("main.scene");
        fs::write(&path, "lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();

        let (mut file, mut document) = Files::open(paths(&folder)).unwrap();
        assert!(file.is_saved(&document));
        document.apply("Rename", [Change::Rename { object: 1, name: "Moon".to_owned() }]);
        assert!(!file.is_saved(&document));
        document.undo();
        assert!(file.is_saved(&document), "going back to the saved state is not a change");
        document.redo();
        file.save(&mut document).unwrap();
        assert!(file.is_saved(&document));
        assert_eq!(Files::open(paths(&folder)).unwrap().1.scene(), document.scene());

        document.apply("Rename", [Change::Rename { object: 1, name: "Sun".to_owned() }]);
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let Err(SaveError::Changed(files)) = file.save(&mut document) else { panic!("saved") };
        assert_eq!(files, ["main.scene"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), "lindworm-scene 1\n");
        file.save_over(&mut document, &files).unwrap();
        file.save(&mut document).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("object 00000001 Sun"));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn changes_by_others_can_be_taken_over() {
        let folder = std::env::temp_dir().join(format!("lindworm-taking-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("main.scene");
        let written = |name: &str| format!("lindworm-scene 1\n\nobject 00000001 {name}\n");
        fs::write(&path, written("Moth")).unwrap();
        let (mut file, mut document) = Files::open(paths(&folder)).unwrap();
        assert_eq!(file.take_from_disk(&mut document), Ok(false));

        fs::write(&path, written("Moon")).unwrap();
        assert_eq!(file.take_from_disk(&mut document), Ok(true));
        assert!(file.is_saved(&document) && document.scene().objects[0].name == "Moon");
        document.undo();
        assert!(!file.is_saved(&document) && document.scene().objects[0].name == "Moth");
        file.save(&mut document).unwrap();

        fs::write(&path, "half a scene").unwrap();
        assert!(file.take_from_disk(&mut document).is_err());
        assert_eq!(file.take_from_disk(&mut document), Ok(false), "one complaint is enough");
        let problem = file.take_theirs(&mut document).unwrap_err();
        assert!(problem.contains("main.scene, line 1"), "asked for, it is told: {problem}");
        assert_eq!(document.scene().objects[0].name, "Moth");
        fs::remove_file(&path).unwrap();
        assert!(file.take_theirs(&mut document).unwrap_err().ends_with("main.scene is missing"));
        fs::write(&path, written("Sun")).unwrap();
        assert_eq!(file.take_theirs(&mut document), Ok(()));
        assert_eq!(document.scene().objects[0].name, "Sun");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_picture_has_its_own_file() {
        let folder = std::env::temp_dir().join(format!("lindworm-sheets-{}", std::process::id()));
        let (path, animations) = (folder.join("main.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let open = || Files::open(paths(&folder));
        let (mut file, mut document) = open().unwrap();
        let cut = |picture: &str, columns| {
            let clips = vec![Clip::new("walk", 0, columns - 1)];
            let sheet = Some(Sheet { columns, clips, ..Sheet::new(picture) });
            Change::SetSheet { picture: picture.to_owned(), sheet }
        };
        document.apply("Cut", [cut("moth.png", 4), cut("sky/bat.png", 2)]);
        file.save(&mut document).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "lindworm-scene 1\n");
        let moth = animations.join("moth.png.frames");
        let text = "lindworm-frames 1\n\ncolumns 4\n\nanimation walk\n  frames 0 3\n";
        assert_eq!(fs::read_to_string(&moth).unwrap(), text);
        assert_eq!(open().unwrap().1.all(), document.all());

        // Another program, such as Git, changes one that is also changed here.
        let other = "lindworm-frames 1\n\nrows 1\ncolumns 6\n";
        fs::write(&moth, other).unwrap();
        document.apply("Cut", [cut("moth.png", 5)]);
        let Err(SaveError::Changed(files)) = file.save(&mut document) else { panic!("saved") };
        assert_eq!(files, ["moth.png.frames"]);
        assert_eq!(file.take_from_disk(&mut document), Ok(false), "it stays as it is here");
        assert_eq!(file.take_theirs(&mut document), Ok(()));
        assert_eq!(document.all().sheet("moth.png").map(|sheet| sheet.columns), Some(6));
        let gone = Change::SetSheet { picture: "sky/bat.png".to_owned(), sheet: None };
        document.apply("Join", [gone]);
        file.save(&mut document).unwrap();
        assert!(!animations.join("sky").exists(), "no empty folders stay");
        assert_eq!(fs::read_to_string(&moth).unwrap(), other, "it says the same");

        // Another program removes the scene, and also changes a sheet. Something else
        // is unsaved, so that saving writes at all.
        fs::remove_file(&path).unwrap();
        document.apply("Cut", [cut("sky/bat.png", 2)]);
        fs::write(&moth, "lindworm-frames 1\n\ncolumns 2\n").unwrap();
        file.save(&mut document).unwrap();
        assert!(path.exists(), "writing a scene again loses nothing");
        assert_eq!(fs::read_to_string(&moth).unwrap(), "lindworm-frames 1\n\ncolumns 2\n");
        assert_eq!(document.all().sheet("moth.png").map(|sheet| sheet.columns), Some(2));

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_settings_of_the_game_have_a_file_of_their_own() {
        let folder = std::env::temp_dir().join(format!("lindworm-game-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("main.scene"), "lindworm-scene 1\n").unwrap();
        let path = folder.join("game.settings");
        let open = || Files::open(paths(&folder)).unwrap();
        let (mut files, mut document) = open();
        files.save(&mut document).unwrap();
        assert!(!path.exists(), "a game with the usual settings has no such file");

        let text = "lindworm-game 1\n\ntitle Moth\n";
        let set = |text: &str| Change::SetGame(GameSettings::parse(text).unwrap());
        document.apply("Change the title", [set(text)]);
        assert!(!files.is_game_saved(&document) && !files.is_saved(&document));
        files.save(&mut document).unwrap();
        assert!(files.is_game_saved(&document) && files.is_saved(&document));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(open().1.all(), document.all());

        // Another program changes it, first alone and then at the same time.
        let other = text.replace("Moth", "Owl");
        fs::write(&path, &other).unwrap();
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert_eq!(document.all().game.title, "Owl");
        fs::write(&path, text).unwrap();
        document.apply("Change the title", [set(&text.replace("Moth", "Bat"))]);
        let Err(SaveError::Changed(names)) = files.save(&mut document) else { panic!("saved") };
        assert_eq!(names, ["game.settings"]);
        files.save_over(&mut document, &names).unwrap();
        assert_eq!(open().1.all().game.title, "Bat");

        // A damaged file is left alone until there is something to write.
        fs::write(&path, "lindworm-game 1\n\ntitel Moth\n").unwrap();
        let (mut files, mut document) = open();
        assert_eq!(files.damaged().game.as_deref(), Some("line 3: there is no such setting"));
        files.save(&mut document).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("titel"));
        document.apply("Change the title", [set(text)]);
        files.save(&mut document).unwrap();
        assert_eq!(files.damaged().game, None);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn actions_have_a_file_of_their_own() {
        let folder = std::env::temp_dir().join(format!("lindworm-actions-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("main.scene"), "lindworm-scene 1\n").unwrap();
        let path = folder.join("input.actions");
        let open = || Files::open(paths(&folder)).unwrap();
        let (mut files, mut document) = open();
        files.save(&mut document).unwrap();
        assert!(!path.exists(), "a game without actions has no such file");

        let text = "lindworm-actions 1\n\nbutton jump\n  Space\n";
        let set = |text: &str| Change::SetActions(Actions::parse(text).unwrap());
        document.apply("Add jump", [set(text)]);
        assert!(!files.are_actions_saved(&document));
        files.save(&mut document).unwrap();
        assert!(files.are_actions_saved(&document));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(open().1.all(), document.all());

        // Another program, such as Git, changes it while it is changed here.
        let other = text.replace("Space", "PadA");
        fs::write(&path, &other).unwrap();
        document.apply("Change jump", [set(&text.replace("Space", "Enter"))]);
        let Err(SaveError::Changed(names)) = files.save(&mut document) else { panic!("saved") };
        assert_eq!(names, ["input.actions"]);
        document.undo();
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert_eq!(document.all().actions.write(), other);

        // A damaged file is left alone.
        let damaged = other.replace("PadA", "PadQ");
        fs::write(&path, &damaged).unwrap();
        let (mut files, mut document) = open();
        let problem = files.damaged().actions.clone().unwrap();
        assert!(problem.contains("line 4") && document.all().actions.0.is_empty(), "{problem}");
        files.save(&mut document).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_save_that_fails_changes_no_file() {
        let folder = std::env::temp_dir().join(format!("lindworm-halfway-{}", std::process::id()));
        let (path, animations) = (folder.join("main.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let (mut file, mut document) = Files::open(paths(&folder)).unwrap();
        let sheet = Some(Sheet { columns: 4, ..Sheet::new("moth.png") });
        let cut = Change::SetSheet { picture: "moth.png".to_owned(), sheet };
        let moth = Scene::parse("lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();
        let add = Change::Insert(moth.objects.into_iter().enumerate().collect());
        let keys = Actions::parse("lindworm-actions 1\nbutton go\n  K\n").unwrap();
        document.apply("Cut", [cut, add, Change::SetActions(keys)]);
        // A folder is in the way of the scene, but not of the other files.
        let in_the_way = folder.join(".main.scene.new");
        fs::create_dir(&in_the_way).unwrap();
        let Err(SaveError::File(error)) = file.save(&mut document) else { panic!("it was saved") };
        assert!(error.to_string().contains("main.scene: "), "{error}");
        assert!(!file.is_saved(&document));
        assert_eq!(fs::read_to_string(&path).unwrap(), "lindworm-scene 1\n");
        assert_eq!(names(&folder), [".main.scene.new", "animations", "main.scene"]);
        assert!(names(&animations).is_empty(), "{:?}", names(&animations));

        fs::remove_dir(&in_the_way).unwrap();
        file.save(&mut document).unwrap();
        assert!(file.is_saved(&document));
        assert_eq!(names(&folder), ["animations", "input.actions", "main.scene"]);
        assert_eq!(names(&animations), ["moth.png.frames"]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_that_lead_nowhere_do_not_keep_a_project_from_opening() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("lindworm-links-{}", std::process::id()));
        let (scenes, other) = (root.join("scenes"), root.join("other"));
        fs::create_dir_all(scenes.join("rooms")).unwrap();
        fs::create_dir_all(&other).unwrap();
        for file in ["scenes/main.scene", "scenes/rooms/cave.scene", "other/gate.scene"] {
            fs::write(root.join(file), "lindworm-scene 1\n").unwrap();
        }
        let gone = root.join("gone.scene");
        for (to, link) in [(&gone, "old.scene"), (&scenes, "a"), (&scenes, "b"), (&other, "c")] {
            symlink(to, scenes.join(link)).unwrap();
        }
        symlink(&scenes, other.join("back")).unwrap();
        let open = Files::open(paths(&scenes));
        let (mut files, mut document) = open.unwrap();
        let names: Vec<&str> = document.scenes().map(|(name, _)| name).collect();
        assert_eq!(names, ["main", "c/gate", "rooms/cave"]);
        assert!(files.damaged().scenes["old"].contains("a link to a file that is not there"));

        files.save(&mut document).unwrap();
        assert!(scenes.join("old.scene").is_symlink(), "it stays for the user to repair");
        fs::remove_dir_all(&root).unwrap();
    }

    /// What is in a folder, by name.
    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).unwrap();
        let name = |entry: io::Result<fs::DirEntry>| entry.unwrap().file_name();
        let mut names: Vec<String> = entries.map(|e| name(e).to_string_lossy().into()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_file_is_written_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("lindworm-whole-{}", std::process::id()));
        let path = folder.join("src/moth.rs");
        write_file(&path, b"first").unwrap();
        // What a crash left behind is no obstacle.
        fs::write(folder.join("src/.moth.rs.new"), "half").unwrap();
        write_file(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(names(&folder.join("src")), ["moth.rs"]);

        // A folder is in the way of what would be written first.
        fs::create_dir(folder.join("src/.moth.rs.new")).unwrap();
        assert!(write_file(&path, b"third").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"second");
        fs::remove_dir(folder.join("src/.moth.rs.new")).unwrap();

        // The last step fails, and nothing stays behind.
        assert!(write_file(&folder.join("src"), b"no folder").is_err());
        assert_eq!(names(&folder), ["src"]);

        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).unwrap();
        assert!(write_file(&path, b"third").is_err(), "it is only there to be read");
        assert_eq!(fs::read(&path).unwrap(), b"second");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_permissions_stay() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let folder = std::env::temp_dir().join(format!("lindworm-link-{}", std::process::id()));
        fs::create_dir_all(folder.join("shared")).unwrap();
        fs::create_dir_all(folder.join("src")).unwrap();
        let (real, link) = (folder.join("shared/moth.rs"), folder.join("src/moth.rs"));
        fs::write(&real, "first").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o740)).unwrap();
        symlink("../shared/moth.rs", &link).unwrap();
        write_file(&link, b"second").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"second");
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o740);
        assert_eq!(names(&folder.join("shared")), ["moth.rs"]);

        // Also one whose file is not there yet.
        fs::remove_file(&real).unwrap();
        write_file(&link, b"third").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"third");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_left_alone() {
        let folder = std::env::temp_dir().join(format!("lindworm-damaged-{}", std::process::id()));
        let (path, animations) = (folder.join("main.scene"), folder.join("animations"));
        let (moth, bat) = (animations.join("moth.png.frames"), animations.join("bat.png.frames"));
        fs::create_dir_all(&animations).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        // Git leaves such marks when two people changed the same lines.
        let marks = b"lindworm-frames 1\n\n<<<<<<< HEAD\ncolumns 4\n\xff\n";
        fs::write(&moth, marks).unwrap();
        fs::write(&bat, "lindworm-frames 1\n\ncolumns 2\n").unwrap();
        fs::write(animations.join(".#moth.png.frames"), "of another program").unwrap();
        let plain = animations.join("plain.png.frames");
        fs::write(&plain, "lindworm-frames 1\ncolumns 1\n").unwrap();

        let (mut file, mut document) = Files::open(paths(&folder)).unwrap();
        assert_eq!(file.damaged().sheets.keys().collect::<Vec<_>>(), ["moth.png"]);
        assert!(file.damaged().sheets["moth.png"].starts_with("line 5: "), "{:?}", file.damaged());
        assert_eq!(document.all().sheets.len(), 1);
        let cut = |picture: &str, columns| {
            let sheet = Some(Sheet { columns, ..Sheet::new(picture) });
            Change::SetSheet { picture: picture.to_owned(), sheet }
        };
        document.apply("Cut", [cut("bat.png", 3)]);
        file.save(&mut document).unwrap();
        assert_eq!(fs::read(&moth).unwrap(), marks);
        assert!(plain.exists(), "nobody asked to remove it");

        // A letter in another encoding could be read, but not be written back.
        let latin = b"lindworm-scene 1\n\nobject 00000001 Caf\xe9\n";
        fs::write(folder.join("cafe.scene"), latin).unwrap();
        let (mut other, all) = Files::open(paths(&folder)).unwrap();
        assert_eq!(other.damaged().scenes["cafe"], "line 3: this is no text in UTF-8");
        let mut all = all;
        other.save(&mut all).unwrap();
        assert_eq!(fs::read(folder.join("cafe.scene")).unwrap(), latin);
        fs::remove_file(folder.join("cafe.scene")).unwrap();

        // Another file breaks while the scene is open.
        fs::write(&bat, "lindworm-frames 1\ncolumns 0\n").unwrap();
        let problem = file.take_from_disk(&mut document).unwrap_err();
        assert!(problem.ends_with("bat.png.frames, line 2: expected a number from 1 to 16383"));
        assert_eq!(document.all().sheet("bat.png").map(|sheet| sheet.columns), Some(3));
        file.save_over(&mut document, &["bat.png.frames".to_owned()]).unwrap();

        document.apply("Cut", [cut("moth.png", 4)]);
        file.save(&mut document).unwrap();
        assert!(file.damaged().sheets.is_empty());
        assert_eq!(fs::read_to_string(&moth).unwrap(), "lindworm-frames 1\n\ncolumns 4\n");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_scene_has_its_own_file() {
        let root = std::env::temp_dir().join(format!("lindworm-scenes-{}", std::process::id()));
        let (scenes, animations) = (root.join("scenes"), root.join("animations"));
        fs::create_dir_all(scenes.join("rooms")).unwrap();
        let write =
            |name: &str, text: &str| fs::write(scenes.join(scene_file(name)), text).unwrap();
        let named = |name: &str| format!("lindworm-scene 1\n\nobject 00000001 {name}\n");
        write("main", "lindworm-scene 1\n");
        write("rooms/cave", &named("Cave"));
        let marks = "lindworm-scene 1\n<<<<<<< HEAD\n";
        write("torn", marks);
        let open =
            || Files::open(Paths { animations: animations.clone(), ..paths(&scenes) }).unwrap();
        let (mut files, mut document) = open();
        assert_eq!(
            document.scenes().map(|(name, _)| name).collect::<Vec<_>>(),
            ["main", "rooms/cave"]
        );
        assert!(files.damaged().scenes["torn"].starts_with("line 2: "));

        // New, moved and changed ones are written, and nothing else is touched.
        let gate = Scene::parse(&named("Gate")).unwrap();
        let (cave, moved) = ("rooms/cave".to_owned(), "caves/cave".to_owned());
        let changes = [
            Change::AddScene { name: "gate".to_owned(), scene: Box::new(gate) },
            Change::RenameScene { name: cave, new: moved },
        ];
        document.apply("Change", changes);
        files.save(&mut document).unwrap();
        assert!(!scenes.join("rooms").exists() && scenes.join("caves/cave.scene").exists());
        assert_eq!(fs::read_to_string(scenes.join("torn.scene")).unwrap(), marks);
        assert_eq!(open().1.all(), document.all());
        document.undo();
        let unsaved = ["main", "gate", "rooms/cave", "caves/cave"]
            .map(|name| !files.is_scene_saved(&document, name));
        assert_eq!(unsaved, [false, true, true, true]);
        files.save(&mut document).unwrap();
        assert_eq!(open().1.all(), document.all());

        // Another program adds one while there is unsaved work.
        document.redo();
        write("hut", &named("Hut"));
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert!(document.get("hut").is_some() && !files.is_saved(&document));
        files.save(&mut document).unwrap();
        assert!(scenes.join("hut.scene").exists() && document.get("gate").is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    /// A project with a level of two regions, in a folder of its own.
    fn in_regions(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("island.regions")).unwrap();
        fs::write(folder.join("main.scene"), "lindworm-scene 1\n").unwrap();
        let level = "lindworm-scene 1\n\nregions 32\n\nobject 00000001 Ground\n  place\n  tiles\n";
        fs::write(folder.join("island.scene"), level).unwrap();
        fs::write(folder.join("island.regions/0_0.region"), LEFT).unwrap();
        fs::write(folder.join("island.regions/1_0.region"), RIGHT).unwrap();
        folder
    }

    const LEFT: &str = "lindworm-region 1\n\nmap 00000001\n  0 0 1\n\nobject 00000002 Near\n  \
                        place\n    position 2 0\n";
    const RIGHT: &str = "lindworm-region 1\n\nobject 00000003 Far\n  place\n    position 40 0\n";

    fn names_in(document: &Document) -> Vec<String> {
        let level = document.all().other("island").map(|level| level.objects.as_slice());
        level.unwrap_or_default().iter().map(|object| object.name.clone()).collect()
    }

    fn move_to(id: u32, position: &str) -> Change {
        let (component, field) = ("place".to_owned(), "position".to_owned());
        let value = Some(position.to_owned());
        let change = Change::SetField { object: id, component, field, value };
        Change::In { scene: "island".to_owned(), changes: vec![change] }
    }

    #[test]
    fn a_level_in_regions_is_one_piece_in_the_document_and_saves_what_changed() {
        let folder = in_regions("regions");
        let read = |file: &str| fs::read_to_string(folder.join(file)).ok();
        let (mut files, mut document) = Files::open(paths(&folder)).unwrap();
        assert_eq!(names_in(&document), ["Ground", "Near", "Far"]);
        let level = document.all().other("island").unwrap();
        assert_eq!((level.regions, level.objects[0].part("tiles").unwrap().fields.len()), (32, 1));

        // Nothing changed, so no file is written again.
        let stamp = |file: &str| fs::metadata(folder.join(file)).unwrap().modified().unwrap();
        let before = [stamp("island.scene"), stamp("island.regions/0_0.region")];
        std::thread::sleep(std::time::Duration::from_millis(20));
        document.apply("Move", [move_to(3, "41 0")]);
        files.save(&mut document).unwrap();
        assert_eq!([stamp("island.scene"), stamp("island.regions/0_0.region")], before);
        assert!(read("island.regions/1_0.region").unwrap().contains("position 41 0"));

        // What moves to another region changes its file, and an empty one goes away.
        document.apply("Move", [move_to(3, "70 0")]);
        files.save(&mut document).unwrap();
        assert_eq!(read("island.regions/1_0.region"), None);
        assert!(read("island.regions/2_0.region").unwrap().contains("Far"));
        assert_eq!(read("island.regions/0_0.region").as_deref(), Some(LEFT));
        assert!(!read("island.scene").unwrap().contains("cells"));
        assert_eq!(Files::open(paths(&folder)).unwrap().1.all(), document.all());

        // Turned off, all of it is in the file of the level again.
        let off = vec![Change::SetRegions(0)];
        document.apply("Whole", [Change::In { scene: "island".to_owned(), changes: off }]);
        files.save(&mut document).unwrap();
        let level = read("island.scene").unwrap();
        assert!(
            level.contains("Near") && level.contains("Far") && level.contains("cells"),
            "{level}"
        );
        assert!(!folder.join("island.regions").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn another_program_can_change_a_region() {
        let folder = in_regions("region-news");
        let (mut files, mut document) = Files::open(paths(&folder)).unwrap();
        assert_eq!(files.take_from_disk(&mut document), Ok(false));
        let file = folder.join("island.regions/1_0.region");
        fs::write(&file, RIGHT.replace("Far", "Farther")).unwrap();
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert_eq!(names_in(&document), ["Ground", "Near", "Farther"]);
        assert!(files.is_saved(&document));

        // Changed by both, so saving asks.
        document.apply("Move", [move_to(3, "42 0")]);
        fs::write(&file, RIGHT.replace("Far", "Farthest")).unwrap();
        let Err(SaveError::Changed(names)) = files.save(&mut document) else { panic!("saved") };
        assert_eq!(names, ["island.scene"]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn regions_that_cannot_be_read_stay_as_they_are() {
        for (name, file, text, problem) in [
            ("broken", "island.regions/1_0.region", "half a region", "1_0.region, line 1"),
            ("lost", "island.scene", "lindworm-scene 1\n\nregions 32\n", "tiles of a map"),
            ("unmarked", "island.scene", "lindworm-scene 1\n", "no line `regions`"),
        ] {
            let folder = in_regions(name);
            fs::write(folder.join(file), text).unwrap();
            let (mut files, mut document) = Files::open(paths(&folder)).unwrap();
            let found = files.damaged().scenes.get("island").cloned().unwrap_or_default();
            assert!(found.contains(problem), "{name}: {found}");
            assert!(document.all().other("island").is_none());
            files.save(&mut document).unwrap();
            for kept in ["island.scene", "island.regions/0_0.region", "island.regions/1_0.region"] {
                assert!(folder.join(kept).exists(), "{name}: {kept}");
            }
            fs::remove_dir_all(&folder).unwrap();
        }
    }

    #[test]
    fn regions_go_along_with_a_level_that_is_renamed_or_removed() {
        let folder = in_regions("region-names");
        fs::create_dir_all(folder.join("stray.regions")).unwrap();
        fs::write(folder.join("stray.regions/0_0.region"), LEFT).unwrap();
        let (mut files, mut document) = Files::open(paths(&folder)).unwrap();
        let rename = Change::RenameScene { name: "island".to_owned(), new: "isle".to_owned() };
        document.apply("Rename", [rename]);
        files.save(&mut document).unwrap();
        assert!(!folder.join("island.regions").exists());
        assert!(folder.join("isle.regions/1_0.region").exists());
        document.apply("Remove", [Change::RemoveScene { name: "isle".to_owned() }]);
        files.save(&mut document).unwrap();
        assert!(!folder.join("isle.regions").exists());
        // Without a level of its name, a folder is nobody's to remove.
        assert!(folder.join("stray.regions/0_0.region").exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
