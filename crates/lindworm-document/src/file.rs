use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use lindworm_world::{MAIN, Scene, SceneError, Sheet};

use crate::Document;

const SHEET: &str = ".frames";
const SCENE: &str = ".scene";

/// The files that a document comes from: one for each scene, and one for each
/// picture that is cut into frames.
pub struct Files {
    scenes: PathBuf,
    animations: PathBuf,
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
}

/// What is in a file, or what is wrong with it if it is no text.
type Content = Result<String, String>;

/// What is in the files, by the names of the scenes and pictures.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
struct Texts {
    scenes: BTreeMap<String, Content>,
    sheets: BTreeMap<String, Content>,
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
    /// Opens the scenes and sheets in two folders. Only the main scene has to be there.
    /// Another scene that is damaged is missing in the document, and a picture whose
    /// file is damaged is not cut into frames.
    ///
    /// # Errors
    ///
    /// If a file cannot be read, or if the main scene is missing or damaged.
    pub fn open(scenes: &Path, animations: &Path) -> Result<(Files, Document), String> {
        let mut files = Files {
            scenes: scenes.to_owned(),
            animations: animations.to_owned(),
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

    fn read(&self) -> io::Result<Texts> {
        let mut texts = Texts::default();
        read_folder(&self.scenes, SCENE, "", &mut texts.scenes)?;
        read_folder(&self.animations, SHEET, "", &mut texts.sheets)?;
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
                Ok(sheet) => all.sheets.extend((!sheet.is_plain()).then_some(sheet)),
                Err(problem) => _ = damaged.sheets.insert(picture.clone(), problem),
            }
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
        match scene.or(sheet) {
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

    /// # Errors
    ///
    /// If a file cannot be written, or if one changed since it was last read or
    /// written.
    pub fn save(&mut self, document: &Document) -> Result<(), SaveError> {
        match self.read() {
            // Without the folder there is nothing to lose.
            Ok(texts) if texts != self.known && !texts.scenes.is_empty() => {
                return Err(SaveError::Changed);
            }
            Err(error) => return Err(SaveError::File(error)),
            Ok(_) => {}
        }
        self.overwrite(document).map_err(SaveError::File)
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
        Folder {
            path: &self.animations,
            ending: SHEET,
            known: &mut self.known.sheets,
            damaged: &mut self.damaged.sheets,
            normal: &|picture, content| Some(read_sheet(picture, content).ok()?.write()),
            // Somebody may want to fill an empty one.
            is_kept: &is_plain,
        }
        .write(sheets.collect())?;
        let scenes = document.scenes().map(|(name, scene)| (name, scene.write_objects()));
        Folder {
            path: &self.scenes,
            ending: SCENE,
            known: &mut self.known.scenes,
            damaged: &mut self.damaged.scenes,
            normal: &|_, content| Some(read_scene(content).ok()?.write_objects()),
            is_kept: &|_, _| false,
        }
        .write(scenes.collect())?;
        self.remember(document);
        Ok(())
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

impl Folder<'_> {
    /// Writes all files that say something else by now, and removes those that are
    /// not needed any more.
    fn write(self, wanted: Vec<(&str, String)>) -> io::Result<()> {
        let mut old = BTreeMap::new();
        read_folder(self.path, self.ending, "", &mut old)?;
        for (name, text) in wanted {
            let written = old.remove(name);
            // A file that says the same in another way stays as it is.
            let same = written.filter(|old| (self.normal)(name, old).as_ref() == Some(&text));
            if same.is_none() {
                write(&self.path.join(format!("{name}{}", self.ending)), &text)?;
            }
            // If a later file cannot be written, this one must not look like a change
            // by another program.
            self.known.insert(name.to_owned(), same.unwrap_or(Ok(text)));
            self.damaged.remove(name);
        }
        for (name, text) in old {
            // Somebody may want to repair a damaged one.
            let stays = (self.normal)(&name, &text).is_none() || (self.is_kept)(&name, &text);
            // Another program made it just now.
            let is_new = !self.known.contains_key(&name);
            if stays || is_new {
                continue;
            }
            let path = self.path.join(format!("{name}{}", self.ending));
            fs::remove_file(&path)?;
            self.known.remove(&name);
            // Only works for folders that are empty now.
            let folders = path.ancestors().skip(1).take_while(|at| at.starts_with(self.path));
            folders.take_while(|folder| fs::remove_dir(folder).is_ok()).for_each(drop);
        }
        Ok(())
    }
}

/// Reads all files with this ending in a folder. `before` is what their names start
/// with.
fn read_folder(
    folder: &Path,
    ending: &str,
    before: &str,
    found: &mut BTreeMap<String, Content>,
) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Some programs keep files of their own next to those they open.
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            read_folder(&path, ending, &format!("{before}{name}/"), found)?;
        } else if let Some(stem) = name.strip_suffix(ending) {
            found.insert(format!("{before}{stem}"), read_text(&path)?);
        }
    }
    Ok(())
}

/// Errors name the file.
fn read_text(path: &Path) -> io::Result<Content> {
    let bytes = fs::read(path);
    let bytes = bytes
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    Ok(String::from_utf8(bytes).map_err(|error| {
        let good = &error.as_bytes()[..error.utf8_error().valid_up_to()];
        let line = good.iter().filter(|byte| **byte == b'\n').count() + 1;
        format!("line {line}: this is no text in UTF-8")
    }))
}

/// A crash in the middle must not leave half a file.
fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut half_written = path.as_os_str().to_owned();
    half_written.push(".new");
    fs::write(&half_written, text)?;
    fs::rename(&half_written, path)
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

        let (mut file, mut document) = Files::open(&folder, &folder.join("animations")).unwrap();
        assert!(file.is_saved(&document));
        document.apply("Rename", [Change::Rename { object: 1, name: "Moon".to_owned() }]);
        assert!(!file.is_saved(&document));
        document.undo();
        assert!(file.is_saved(&document), "going back to the saved state is not a change");
        document.redo();
        file.save(&document).unwrap();
        assert!(file.is_saved(&document));
        assert_eq!(
            Files::open(&folder, &folder.join("animations")).unwrap().1.scene(),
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
        let (mut file, mut document) = Files::open(&folder, &folder.join("animations")).unwrap();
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
        assert_eq!(document.scene().objects[0].name, "Moth");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_picture_has_its_own_file() {
        let folder = std::env::temp_dir().join(format!("lindworm-sheets-{}", std::process::id()));
        let (path, animations) = (folder.join("main.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let open = || Files::open(&folder, &animations);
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

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_save_can_fail_halfway() {
        let folder = std::env::temp_dir().join(format!("lindworm-halfway-{}", std::process::id()));
        let (path, animations) = (folder.join("main.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let (mut file, mut document) = Files::open(&folder, &animations).unwrap();
        let sheet = Some(Sheet { columns: 4, ..Sheet::new("moth.png") });
        let cut = Change::SetSheet { picture: "moth.png".to_owned(), sheet };
        let moth = Scene::parse("lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();
        let add = Change::Insert(moth.objects.into_iter().enumerate().collect());
        document.apply("Cut", [cut, add]);
        // A folder is in the way of the scene, which is written last.
        let in_the_way = folder.join("main.scene.new");
        fs::create_dir(&in_the_way).unwrap();
        assert!(matches!(file.save(&document), Err(SaveError::File(_))));
        assert!(!file.is_saved(&document));
        fs::remove_dir(&in_the_way).unwrap();
        file.save(&document).unwrap();
        assert!(file.is_saved(&document));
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

        let (mut file, mut document) = Files::open(&folder, &animations).unwrap();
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
        let (mut other, all) = Files::open(&folder, &animations).unwrap();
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
        let open = || Files::open(&scenes, &animations).unwrap();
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
