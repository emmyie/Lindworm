use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use lindworm_world::{Actions, MAIN, Scene, SceneError, Sheet};

use crate::Document;

const SHEET: &str = ".frames";
const SCENE: &str = ".scene";

/// The files that a document comes from: one for each scene, one for each picture
/// that is cut into frames, and one for the actions of the player.
pub struct Files {
    scenes: PathBuf,
    animations: PathBuf,
    actions: PathBuf,
    /// What the files are known to contain.
    known: Texts,
    saved: Scene,
    saved_revision: u64,
    /// Something that another program wrote and that is not a scene.
    refused: Option<Texts>,
    /// What is wrong with some of the files. They stay as they are.
    damaged: Damaged,
}

/// Problems by the names of the scenes and pictures.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Damaged {
    pub scenes: BTreeMap<String, String>,
    pub sheets: BTreeMap<String, String>,
    /// About the file with the actions.
    pub actions: Option<String>,
}

/// What is in a file, or what is wrong with it if it is no text.
type Content = Result<String, String>;

/// What is in the files, by the names of the scenes and pictures.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
struct Texts {
    scenes: BTreeMap<String, Content>,
    sheets: BTreeMap<String, Content>,
    /// Nothing if there is no such file.
    actions: Option<Content>,
}

#[derive(Debug)]
pub enum SaveError {
    /// Another program changed the files.
    Changed,
    File(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Changed => f.write_str("another program changed the file"),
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

impl Files {
    /// Opens the scenes and sheets in two folders, and the file with the actions. Only
    /// the main scene has to be there. Another scene that is damaged is missing in the
    /// document, a picture whose file is damaged is not cut into frames, and without a
    /// good file for them there are no actions.
    ///
    /// # Errors
    ///
    /// If a file cannot be read, or if the main scene is missing or damaged.
    pub fn open(
        scenes: &Path,
        animations: &Path,
        actions: &Path,
    ) -> Result<(Files, Document), String> {
        let mut files = Files {
            scenes: scenes.to_owned(),
            animations: animations.to_owned(),
            actions: actions.to_owned(),
            known: Texts::default(),
            saved: Scene::default(),
            saved_revision: 0,
            refused: None,
            damaged: Damaged::default(),
        };
        files.known = files.read().map_err(|error| error.to_string())?;
        let (all, damaged) = files.parse(&files.known)?;
        files.damaged = damaged;
        files.saved = all.clone();
        Ok((files, Document::new(all)))
    }

    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    pub fn is_saved(&self, document: &Document) -> bool {
        document.revision() == self.saved_revision
    }

    /// Whether this one scene is the same as in its file.
    pub fn is_scene_saved(&self, document: &Document, name: &str) -> bool {
        self.is_saved(document)
            || match (document.get(name), name) {
                (Some(scene), MAIN) => scene.objects == self.saved.objects,
                (scene, name) => scene == self.saved.other(name),
            }
    }

    pub fn are_actions_saved(&self, document: &Document) -> bool {
        document.all().actions == self.saved.actions
    }

    fn read(&self) -> io::Result<Texts> {
        let mut texts = Texts::default();
        read_folder(&self.scenes, SCENE, &mut texts.scenes)?;
        read_folder(&self.animations, SHEET, &mut texts.sheets)?;
        texts.actions = self.actions.is_file().then(|| read_text(&self.actions)).transpose()?;
        Ok(texts)
    }

    fn parse(&self, texts: &Texts) -> Result<(Scene, Damaged), String> {
        let path = |name: &str| self.scenes.join(scene_file(name));
        let main = texts.scenes.get(MAIN);
        let main = main.ok_or_else(|| format!("{} is missing", path(MAIN).display()))?;
        let main = read_scene(main);
        let main = main.map_err(|error| format!("{}, {error}", path(MAIN).display()))?;
        let mut all = Scene { objects: main.objects, ..Scene::default() };
        let mut damaged = Damaged::default();
        for (name, text) in texts.scenes.iter().filter(|(name, _)| *name != MAIN) {
            match read_scene(text) {
                Ok(scene) => {
                    let scene = Scene { objects: scene.objects, ..Scene::default() };
                    all.others.push((name.clone(), scene));
                }
                Err(problem) => _ = damaged.scenes.insert(name.clone(), problem),
            }
        }
        for (picture, text) in &texts.sheets {
            match read_sheet(picture, text) {
                Ok(sheet) if sheet.is_plain() => {}
                Ok(sheet) => all.sheets.push(sheet),
                Err(problem) => _ = damaged.sheets.insert(picture.clone(), problem),
            }
        }
        match texts.actions.as_ref().map(read_actions) {
            Some(Ok(actions)) => all.actions = actions,
            Some(Err(problem)) => damaged.actions = Some(problem),
            None => {}
        }
        Ok((all, damaged))
    }

    /// Like `parse`, but does not let another program damage a file that was fine.
    fn parse_new(&self, texts: &Texts) -> Result<(Scene, Damaged), String> {
        let (all, damaged) = self.parse(texts)?;
        let scene = first_new(&damaged.scenes, &texts.scenes, &self.known.scenes);
        let scene = scene.map(|(name, problem)| (self.scenes.join(scene_file(name)), problem));
        let sheet = first_new(&damaged.sheets, &texts.sheets, &self.known.sheets);
        let sheet = sheet.map(|(name, problem)| (self.animations.join(sheet_file(name)), problem));
        let is_new = texts.actions != self.known.actions;
        let actions = damaged.actions.as_ref().filter(|_| is_new);
        let actions = actions.map(|problem| (self.actions.clone(), problem));
        match scene.or(sheet).or(actions) {
            Some((path, problem)) => Err(format!("{}, {problem}", path.display())),
            None => Ok((all, damaged)),
        }
    }

    /// Takes over what another program wrote, as a step that can be undone.
    /// Returns whether there was anything.
    ///
    /// # Errors
    ///
    /// If it is not a scene. The same text is only refused once.
    pub fn take_from_disk(&mut self, document: &mut Document) -> Result<bool, String> {
        // They may be gone, or be written right now.
        let Ok(texts) = self.read() else { return Ok(false) };
        let is_gone = !texts.scenes.contains_key(MAIN);
        if is_gone || texts == self.known || self.refused.as_ref() == Some(&texts) {
            return Ok(false);
        }
        let (all, damaged) = match self.parse_new(&texts) {
            Ok(parsed) => parsed,
            Err(problem) => {
                self.refused = Some(texts);
                return Err(problem);
            }
        };
        let has_changed = document.replace("Change by another program", all);
        self.known = texts;
        self.damaged = damaged;
        self.refused = None;
        self.remember(document);
        Ok(has_changed)
    }

    /// Like [`Files::take_from_disk`], for somebody who asks for what is there. What
    /// cannot be taken over is told, also if that was done before.
    ///
    /// # Errors
    ///
    /// If a file cannot be read, if the main scene is gone, or if a file that was
    /// fine is damaged now.
    pub fn take_theirs(&mut self, document: &mut Document) -> Result<(), String> {
        let texts = self.read().map_err(|error| error.to_string())?;
        if !texts.scenes.contains_key(MAIN) {
            return Err(format!("{} is missing", self.scenes.join(scene_file(MAIN)).display()));
        }
        self.refused = None;
        self.take_from_disk(document).map(|_| ())
    }

    /// # Errors
    ///
    /// If a file cannot be written, or if one changed since it was last read or
    /// written.
    pub fn save(&mut self, document: &Document) -> Result<(), SaveError> {
        let texts = self.read().map_err(SaveError::File)?;
        if self.would_lose(&texts) {
            return Err(SaveError::Changed);
        }
        self.overwrite(document).map_err(SaveError::File)
    }

    /// Whether writing would lose what another program did to the files.
    fn would_lose(&self, now: &Texts) -> bool {
        if !now.scenes.is_empty() {
            return *now != self.known;
        }
        // Scenes that are gone lose nothing by being written again, but the sheets and
        // the actions can still have been changed.
        now.actions.is_some() && now.actions != self.known.actions
            || now.sheets.iter().any(|(picture, text)| self.known.sheets.get(picture) != Some(text))
    }

    /// Saves even if another program changed the files. New ones that it made stay,
    /// and are taken over the next time.
    ///
    /// # Errors
    ///
    /// If a file cannot be written.
    pub fn overwrite(&mut self, document: &Document) -> io::Result<()> {
        let all = document.all();
        let sheets = all.sheets.iter().map(|sheet| (sheet.picture.as_str(), sheet.write()));
        let is_plain = |picture: &str, content: &Content| {
            read_sheet(picture, content).is_ok_and(|sheet| sheet.is_plain())
        };
        let actions = self.new_actions(&all.actions)?;
        let mut sheet_files = Folder {
            path: &self.animations,
            ending: SHEET,
            known: &mut self.known.sheets,
            damaged: &mut self.damaged.sheets,
            normal: &|picture, content| Some(read_sheet(picture, content).ok()?.write()),
            // Somebody may want to fill an empty one.
            is_kept: &is_plain,
        };
        let scenes = document.scenes().map(|(name, scene)| (name, scene.write_objects()));
        let mut scene_files = Folder {
            path: &self.scenes,
            ending: SCENE,
            known: &mut self.known.scenes,
            damaged: &mut self.damaged.scenes,
            normal: &|_, content| Some(read_scene(content).ok()?.write_objects()),
            is_kept: &|_, _| false,
        };
        // If one of them cannot be written, no file changes.
        let sheets = sheet_files.prepare(sheets.collect())?;
        let scenes = scene_files.prepare(scenes.collect())?;
        sheet_files.put(sheets.wanted)?;
        scene_files.put(scenes.wanted)?;
        let (actions, new_actions) = actions;
        if let Some(file) = new_actions {
            file.put()?;
            self.damaged.actions = None;
        }
        self.known.actions = actions;
        sheet_files.remove(sheets.unneeded)?;
        scene_files.remove(scenes.unneeded)?;
        self.remember(document);
        Ok(())
    }

    /// What the file with the actions says after saving, and the file if it has to be
    /// written for that.
    fn new_actions(&self, actions: &Actions) -> io::Result<(Option<Content>, Option<NewFile>)> {
        let written = self.actions.is_file().then(|| read_text(&self.actions)).transpose()?;
        let known = written.as_ref().map(read_actions);
        let is_done = match &known {
            // A file that says the same in another way stays as it is.
            Some(Ok(known)) => known == actions,
            // Somebody may want to repair a damaged one.
            Some(Err(_)) | None => actions.0.is_empty(),
        };
        if is_done {
            return Ok((written, None));
        }
        let text = actions.write();
        let file = NewFile::write(&self.actions, text.as_bytes());
        let file = file.map_err(|error| naming(&self.actions, &error))?;
        Ok((Some(Ok(text)), Some(file)))
    }

    fn remember(&mut self, document: &Document) {
        self.saved_revision = document.revision();
        self.saved.clone_from(document.all());
    }
}

fn read_scene(content: &Content) -> Result<Scene, String> {
    Scene::parse(content.as_ref()?).map_err(|error| problem(&error))
}

fn read_sheet(picture: &str, content: &Content) -> Result<Sheet, String> {
    Sheet::parse(picture, content.as_ref()?).map_err(|error| problem(&error))
}

fn read_actions(content: &Content) -> Result<Actions, String> {
    Actions::parse(content.as_ref()?).map_err(|error| problem(&error))
}

fn problem(error: &SceneError) -> String {
    format!("line {}: {}", error.line, error.problem)
}

/// The first damaged file that was not like this before.
fn first_new<'a>(
    damaged: &'a BTreeMap<String, String>,
    now: &BTreeMap<String, Content>,
    before: &BTreeMap<String, Content>,
) -> Option<(&'a String, &'a String)> {
    damaged.iter().find(|(name, _)| now.get(*name) != before.get(*name))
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
    fn prepare(&self, wanted: Vec<(&str, String)>) -> io::Result<Changes> {
        let mut old = BTreeMap::new();
        read_folder(self.path, self.ending, &mut old)?;
        let mut changes = Changes { wanted: Vec::new(), unneeded: Vec::new() };
        for (name, text) in wanted {
            let written = old.remove(name);
            // A file that says the same in another way stays as it is.
            let same = written.filter(|old| (self.normal)(name, old).as_ref() == Some(&text));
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
    found: &mut BTreeMap<String, Content>,
) -> io::Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    read_inside(folder, ending, "", &mut Vec::new(), found)
}

/// `before` is what the names in this folder start with, and `around` are the folders
/// that it is in.
fn read_inside(
    folder: &Path,
    ending: &str,
    before: &str,
    around: &mut Vec<PathBuf>,
    found: &mut BTreeMap<String, Content>,
) -> io::Result<()> {
    let real = folder.canonicalize()?;
    if around.contains(&real) {
        // A link that leads back would never end.
        return Ok(());
    }
    around.push(real);
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Some programs keep files of their own next to those they open.
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            read_inside(&path, ending, &format!("{before}{name}/"), around, found)?;
        } else if let Some(stem) = name.strip_suffix(ending) {
            let content = match path.exists() {
                true => read_text(&path)?,
                false => Err("it is a link to a file that is not there".to_owned()),
            };
            found.insert(format!("{before}{stem}"), content);
        }
    }
    around.pop();
    Ok(())
}

fn naming(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// Errors name the file.
fn read_text(path: &Path) -> io::Result<Content> {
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
struct NewFile {
    waits: PathBuf,
    path: PathBuf,
}

impl NewFile {
    fn write(path: &Path, content: &[u8]) -> io::Result<NewFile> {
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

    fn put(self) -> io::Result<()> {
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
    use lindworm_world::Clip;

    #[test]
    fn saving_notices_changes_by_others() {
        let folder = std::env::temp_dir().join(format!("lindworm-document-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("main.scene");
        fs::write(&path, "lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();

        let (mut file, mut document) =
            Files::open(&folder, &folder.join("animations"), &folder.join("input.actions"))
                .unwrap();
        assert!(file.is_saved(&document));
        document.apply("Rename", [Change::Rename { object: 1, name: "Moon".to_owned() }]);
        assert!(!file.is_saved(&document));
        document.undo();
        assert!(file.is_saved(&document), "going back to the saved state is not a change");
        document.redo();
        file.save(&document).unwrap();
        assert!(file.is_saved(&document));
        assert_eq!(
            Files::open(&folder, &folder.join("animations"), &folder.join("input.actions"))
                .unwrap()
                .1
                .scene(),
            document.scene()
        );

        fs::write(&path, "lindworm-scene 1\n").unwrap();
        assert!(matches!(file.save(&document), Err(SaveError::Changed)));
        file.overwrite(&document).unwrap();
        file.save(&document).unwrap();
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn changes_by_others_can_be_taken_over() {
        let folder = std::env::temp_dir().join(format!("lindworm-taking-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("main.scene");
        let written = |name: &str| format!("lindworm-scene 1\n\nobject 00000001 {name}\n");
        fs::write(&path, written("Moth")).unwrap();
        let (mut file, mut document) =
            Files::open(&folder, &folder.join("animations"), &folder.join("input.actions"))
                .unwrap();
        assert_eq!(file.take_from_disk(&mut document), Ok(false));

        fs::write(&path, written("Moon")).unwrap();
        assert_eq!(file.take_from_disk(&mut document), Ok(true));
        assert!(file.is_saved(&document) && document.scene().objects[0].name == "Moon");
        document.undo();
        assert!(!file.is_saved(&document) && document.scene().objects[0].name == "Moth");
        file.save(&document).unwrap();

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
        let open = || Files::open(&folder, &animations, &folder.join("input.actions"));
        let (mut file, mut document) = open().unwrap();
        let cut = |picture: &str, columns| {
            let clips = vec![Clip::new("walk", 0, columns - 1)];
            let sheet = Some(Sheet { columns, clips, ..Sheet::new(picture) });
            Change::SetSheet { picture: picture.to_owned(), sheet }
        };
        document.apply("Cut", [cut("moth.png", 4), cut("sky/bat.png", 2)]);
        file.save(&document).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "lindworm-scene 1\n");
        let moth = animations.join("moth.png.frames");
        let text = "lindworm-frames 1\n\ncolumns 4\n\nanimation walk\n  frames 0 3\n";
        assert_eq!(fs::read_to_string(&moth).unwrap(), text);
        assert_eq!(open().unwrap().1.all(), document.all());

        // Another program, such as Git, changes one of them.
        let other = "lindworm-frames 1\n\nrows 1\ncolumns 6\n";
        fs::write(&moth, other).unwrap();
        assert!(matches!(file.save(&document), Err(SaveError::Changed)));
        assert_eq!(file.take_from_disk(&mut document), Ok(true));
        assert_eq!(document.all().sheet("moth.png").map(|sheet| sheet.columns), Some(6));
        let gone = Change::SetSheet { picture: "sky/bat.png".to_owned(), sheet: None };
        document.apply("Join", [gone]);
        file.save(&document).unwrap();
        assert!(!animations.join("sky").exists(), "no empty folders stay");
        assert_eq!(fs::read_to_string(&moth).unwrap(), other, "it says the same");

        // Another program removes the scene, and also changes a sheet.
        fs::remove_file(&path).unwrap();
        file.save(&document).unwrap();
        fs::remove_file(&path).unwrap();
        fs::write(&moth, "lindworm-frames 1\n\ncolumns 2\n").unwrap();
        assert!(matches!(file.save(&document), Err(SaveError::Changed)));
        assert_eq!(fs::read_to_string(&moth).unwrap(), "lindworm-frames 1\n\ncolumns 2\n");

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn actions_have_a_file_of_their_own() {
        let folder = std::env::temp_dir().join(format!("lindworm-actions-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("main.scene"), "lindworm-scene 1\n").unwrap();
        let path = folder.join("input.actions");
        let open = || Files::open(&folder, &folder.join("animations"), &path).unwrap();
        let (mut files, mut document) = open();
        files.overwrite(&document).unwrap();
        assert!(!path.exists(), "a game without actions has no such file");

        let text = "lindworm-actions 1\n\nbutton jump\n  Space\n";
        let set = |text: &str| Change::SetActions(Actions::parse(text).unwrap());
        document.apply("Add jump", [set(text)]);
        assert!(!files.are_actions_saved(&document));
        files.save(&document).unwrap();
        assert!(files.are_actions_saved(&document));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(open().1.all(), document.all());

        // Another program, such as Git, changes it.
        let other = text.replace("Space", "PadA");
        fs::write(&path, &other).unwrap();
        assert!(matches!(files.save(&document), Err(SaveError::Changed)));
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert_eq!(document.all().actions.write(), other);

        // A damaged file is left alone.
        let damaged = other.replace("PadA", "PadQ");
        fs::write(&path, &damaged).unwrap();
        let (mut files, document) = open();
        let problem = files.damaged().actions.clone().unwrap();
        assert!(problem.contains("line 4") && document.all().actions.0.is_empty(), "{problem}");
        files.overwrite(&document).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_save_that_fails_changes_no_file() {
        let folder = std::env::temp_dir().join(format!("lindworm-halfway-{}", std::process::id()));
        let (path, animations) = (folder.join("main.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let (mut file, mut document) =
            Files::open(&folder, &animations, &folder.join("input.actions")).unwrap();
        let sheet = Some(Sheet { columns: 4, ..Sheet::new("moth.png") });
        let cut = Change::SetSheet { picture: "moth.png".to_owned(), sheet };
        let moth = Scene::parse("lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();
        let add = Change::Insert(moth.objects.into_iter().enumerate().collect());
        let keys = Actions::parse("lindworm-actions 1\nbutton go\n  K\n").unwrap();
        document.apply("Cut", [cut, add, Change::SetActions(keys)]);
        // A folder is in the way of the scene, but not of the other files.
        let in_the_way = folder.join(".main.scene.new");
        fs::create_dir(&in_the_way).unwrap();
        let Err(SaveError::File(error)) = file.save(&document) else { panic!("it was saved") };
        assert!(error.to_string().contains("main.scene: "), "{error}");
        assert!(!file.is_saved(&document));
        assert_eq!(fs::read_to_string(&path).unwrap(), "lindworm-scene 1\n");
        assert_eq!(names(&folder), [".main.scene.new", "animations", "main.scene"]);
        assert!(names(&animations).is_empty(), "{:?}", names(&animations));

        fs::remove_dir(&in_the_way).unwrap();
        file.save(&document).unwrap();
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
        let open = Files::open(&scenes, &root.join("animations"), &root.join("input.actions"));
        let (mut files, document) = open.unwrap();
        let names: Vec<&str> = document.scenes().map(|(name, _)| name).collect();
        assert_eq!(names, ["main", "c/gate", "rooms/cave"]);
        assert!(files.damaged().scenes["old"].contains("a link to a file that is not there"));

        files.save(&document).unwrap();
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

        let (mut file, mut document) =
            Files::open(&folder, &animations, &folder.join("input.actions")).unwrap();
        assert_eq!(file.damaged().sheets.keys().collect::<Vec<_>>(), ["moth.png"]);
        assert!(file.damaged().sheets["moth.png"].starts_with("line 5: "), "{:?}", file.damaged());
        assert_eq!(document.all().sheets.len(), 1);
        let cut = |picture: &str, columns| {
            let sheet = Some(Sheet { columns, ..Sheet::new(picture) });
            Change::SetSheet { picture: picture.to_owned(), sheet }
        };
        document.apply("Cut", [cut("bat.png", 3)]);
        file.save(&document).unwrap();
        assert_eq!(fs::read(&moth).unwrap(), marks);
        assert!(plain.exists(), "nobody asked to remove it");

        // A letter in another encoding could be read, but not be written back.
        let latin = b"lindworm-scene 1\n\nobject 00000001 Caf\xe9\n";
        fs::write(folder.join("cafe.scene"), latin).unwrap();
        let (mut other, all) =
            Files::open(&folder, &animations, &folder.join("input.actions")).unwrap();
        assert_eq!(other.damaged().scenes["cafe"], "line 3: this is no text in UTF-8");
        other.overwrite(&all).unwrap();
        assert_eq!(fs::read(folder.join("cafe.scene")).unwrap(), latin);
        fs::remove_file(folder.join("cafe.scene")).unwrap();

        // Another file breaks while the scene is open.
        fs::write(&bat, "lindworm-frames 1\ncolumns 0\n").unwrap();
        let problem = file.take_from_disk(&mut document).unwrap_err();
        assert!(problem.ends_with("bat.png.frames, line 2: expected a number from 1 to 64"));
        assert_eq!(document.all().sheet("bat.png").map(|sheet| sheet.columns), Some(3));
        file.overwrite(&document).unwrap();

        document.apply("Cut", [cut("moth.png", 4)]);
        file.save(&document).unwrap();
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
        let open = || Files::open(&scenes, &animations, &scenes.join("input.actions")).unwrap();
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
            Change::AddScene { name: "gate".to_owned(), scene: gate },
            Change::RenameScene { name: cave, new: moved },
        ];
        document.apply("Change", changes);
        files.save(&document).unwrap();
        assert!(!scenes.join("rooms").exists() && scenes.join("caves/cave.scene").exists());
        assert_eq!(fs::read_to_string(scenes.join("torn.scene")).unwrap(), marks);
        assert_eq!(open().1.all(), document.all());
        document.undo();
        let unsaved = ["main", "gate", "rooms/cave", "caves/cave"]
            .map(|name| !files.is_scene_saved(&document, name));
        assert_eq!(unsaved, [false, true, true, true]);
        files.save(&document).unwrap();
        assert_eq!(open().1.all(), document.all());

        // Another program adds one while there is unsaved work.
        document.redo();
        write("hut", &named("Hut"));
        assert!(matches!(files.save(&document), Err(SaveError::Changed)));
        files.overwrite(&document).unwrap();
        assert!(scenes.join("hut.scene").exists() && document.get("hut").is_none());
        assert_eq!(files.take_from_disk(&mut document), Ok(true));
        assert!(document.get("hut").is_some() && document.get("gate").is_some());
        fs::remove_dir_all(&root).unwrap();
    }
}
