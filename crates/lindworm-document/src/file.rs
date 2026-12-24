use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use lindworm_world::{Scene, Sheet};

use crate::Document;

/// What the files in the folder `animations` end with, after the name of their
/// picture.
const ENDING: &str = ".frames";

/// The files that a document comes from: the scene, and one for each picture that
/// is cut into frames.
pub struct SceneFile {
    path: PathBuf,
    /// The folder with the files for the pictures. All scenes share them.
    animations: PathBuf,
    /// What the files are known to contain.
    known: Texts,
    saved_revision: u64,
    /// Something that another program wrote and that is not a scene.
    refused: Option<Texts>,
    /// What is wrong with the files of these pictures. They stay as they are.
    damaged: Damaged,
}

/// Problems by the names of the pictures.
pub type Damaged = BTreeMap<String, String>;

/// What is in the files.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Texts {
    scene: String,
    /// By the names of the pictures.
    sheets: BTreeMap<String, String>,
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
    format!("{picture}{ENDING}")
}

impl SceneFile {
    /// Opens a scene. `animations` is the folder with the files for the pictures,
    /// which may be missing. If one of them is damaged, only that picture is not cut
    /// into frames.
    ///
    /// # Errors
    ///
    /// If a file cannot be read, or if the scene is something else.
    pub fn open(path: &Path, animations: &Path) -> Result<(SceneFile, Document), String> {
        let mut file = SceneFile {
            path: path.to_owned(),
            animations: animations.to_owned(),
            known: Texts { scene: String::new(), sheets: BTreeMap::new() },
            saved_revision: 0,
            refused: None,
            damaged: Damaged::new(),
        };
        file.known = file.read().map_err(|error| error.to_string())?;
        let (scene, damaged) = file.parse(&file.known)?;
        file.damaged = damaged;
        Ok((file, Document::new(scene)))
    }

    pub fn damaged(&self) -> &Damaged {
        &self.damaged
    }

    pub fn is_saved(&self, document: &Document) -> bool {
        document.revision() == self.saved_revision
    }

    fn read(&self) -> io::Result<Texts> {
        let mut sheets = BTreeMap::new();
        read_sheets(&self.animations, "", &mut sheets)?;
        Ok(Texts { scene: read_text(&self.path)?, sheets })
    }

    fn parse(&self, texts: &Texts) -> Result<(Scene, Damaged), String> {
        let scene = Scene::parse(&texts.scene);
        let mut scene = scene.map_err(|error| format!("{}: {error}", self.path.display()))?;
        scene.sheets.clear();
        let mut damaged = Damaged::new();
        for (picture, text) in &texts.sheets {
            match Sheet::parse(picture, text) {
                Ok(sheet) => scene.sheets.extend((!sheet.is_plain()).then_some(sheet)),
                Err(error) => {
                    let problem = format!("line {}: {}", error.line, error.problem);
                    damaged.insert(picture.clone(), problem);
                }
            }
        }
        Ok((scene, damaged))
    }

    /// Like `parse`, but does not let another program damage a file that was fine.
    fn parse_new(&self, texts: &Texts) -> Result<(Scene, Damaged), String> {
        let (scene, damaged) = self.parse(texts)?;
        let is_new = |picture: &String| texts.sheets.get(picture) != self.known.sheets.get(picture);
        match damaged.iter().find(|(picture, _)| is_new(picture)) {
            Some((picture, problem)) => {
                let path = self.animations.join(sheet_file(picture));
                Err(format!("{}, {problem}", path.display()))
            }
            None => Ok((scene, damaged)),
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
        if texts == self.known || self.refused.as_ref() == Some(&texts) {
            return Ok(false);
        }
        let (scene, damaged) = match self.parse_new(&texts) {
            Ok(parsed) => parsed,
            Err(problem) => {
                self.refused = Some(texts);
                return Err(problem);
            }
        };
        let has_changed = document.replace("Change by another program", scene);
        self.known = texts;
        self.damaged = damaged;
        self.refused = None;
        self.saved_revision = document.revision();
        Ok(has_changed)
    }

    /// # Errors
    ///
    /// If a file cannot be written, or if one changed since it was last read or
    /// written.
    pub fn save(&mut self, document: &Document) -> Result<(), SaveError> {
        match self.read() {
            Ok(texts) if texts != self.known => return Err(SaveError::Changed),
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(SaveError::File(error));
            }
            _ => {}
        }
        self.overwrite(document).map_err(SaveError::File)
    }

    /// Saves even if another program changed the files.
    ///
    /// # Errors
    ///
    /// If a file cannot be written.
    pub fn overwrite(&mut self, document: &Document) -> io::Result<()> {
        let mut old = BTreeMap::new();
        read_sheets(&self.animations, "", &mut old)?;
        // If a file cannot be written, the others must not look like changes by
        // another program.
        self.known.sheets = old.clone();
        for sheet in &document.scene().sheets {
            let picture = &sheet.picture;
            let written = old.remove(picture);
            // A file that says the same in another way stays as it is.
            let same = written.filter(|text| Sheet::parse(picture, text).as_ref() == Ok(sheet));
            if same.is_none() {
                let text = sheet.write();
                write(&self.animations.join(sheet_file(picture)), &text)?;
                self.known.sheets.insert(picture.clone(), text);
            }
        }
        self.damaged.retain(|picture, _| old.contains_key(picture));
        for (picture, text) in old {
            // Somebody may want to repair a damaged one, or to fill an empty one.
            if Sheet::parse(&picture, &text).map_or(true, |sheet| sheet.is_plain()) {
                continue;
            }
            let path = self.animations.join(sheet_file(&picture));
            fs::remove_file(&path)?;
            self.known.sheets.remove(&picture);
            // Only works for folders that are empty now.
            let folders =
                path.ancestors().skip(1).take_while(|at| at.starts_with(&self.animations));
            folders.take_while(|folder| fs::remove_dir(folder).is_ok()).for_each(drop);
        }
        let scene = document.scene().write_objects();
        write(&self.path, &scene)?;
        self.known.scene = scene;
        self.saved_revision = document.revision();
        Ok(())
    }
}

/// Reads the files for all pictures in a folder. `before` is what the names of its
/// pictures start with.
fn read_sheets(
    folder: &Path,
    before: &str,
    found: &mut BTreeMap<String, String>,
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
            read_sheets(&path, &format!("{before}{name}/"), found)?;
        } else if let Some(picture) = name.strip_suffix(ENDING) {
            found.insert(format!("{before}{picture}"), read_text(&path)?);
        }
    }
    Ok(())
}

/// Anything that is no text is replaced, and noticed when the text is parsed.
/// Errors name the file.
fn read_text(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path);
    let bytes = bytes
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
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
        let path = folder.join("test.scene");
        fs::write(&path, "lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();

        let (mut file, mut document) = SceneFile::open(&path, &folder.join("animations")).unwrap();
        assert!(file.is_saved(&document));
        document.apply("Rename", [Change::Rename { object: 1, name: "Moon".to_owned() }]);
        assert!(!file.is_saved(&document));
        document.undo();
        assert!(file.is_saved(&document), "going back to the saved state is not a change");
        document.redo();
        file.save(&document).unwrap();
        assert!(file.is_saved(&document));
        assert_eq!(
            SceneFile::open(&path, &folder.join("animations")).unwrap().1.scene(),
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
        let path = folder.join("test.scene");
        let written = |name: &str| format!("lindworm-scene 1\n\nobject 00000001 {name}\n");
        fs::write(&path, written("Moth")).unwrap();
        let (mut file, mut document) = SceneFile::open(&path, &folder.join("animations")).unwrap();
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
        let (path, animations) = (folder.join("test.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let open = || SceneFile::open(&path, &animations);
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
        assert_eq!(open().unwrap().1.scene(), document.scene());

        // Another program, such as Git, changes one of them.
        let other = "lindworm-frames 1\n\nrows 1\ncolumns 6\n";
        fs::write(&moth, other).unwrap();
        assert!(matches!(file.save(&document), Err(SaveError::Changed)));
        assert_eq!(file.take_from_disk(&mut document), Ok(true));
        assert_eq!(document.scene().sheet("moth.png").map(|sheet| sheet.columns), Some(6));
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
        let (path, animations) = (folder.join("test.scene"), folder.join("animations"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, "lindworm-scene 1\n").unwrap();
        let (mut file, mut document) = SceneFile::open(&path, &animations).unwrap();
        let sheet = Some(Sheet { columns: 4, ..Sheet::new("moth.png") });
        document.apply("Cut", [Change::SetSheet { picture: "moth.png".to_owned(), sheet }]);
        // A folder is in the way of the scene, which is written last.
        let in_the_way = folder.join("test.scene.new");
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
        let (path, animations) = (folder.join("test.scene"), folder.join("animations"));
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

        let (mut file, mut document) = SceneFile::open(&path, &animations).unwrap();
        assert_eq!(file.damaged().keys().collect::<Vec<_>>(), ["moth.png"]);
        assert!(file.damaged()["moth.png"].starts_with("line 3: "), "{:?}", file.damaged());
        assert_eq!(document.scene().sheets.len(), 1);
        let cut = |picture: &str, columns| {
            let sheet = Some(Sheet { columns, ..Sheet::new(picture) });
            Change::SetSheet { picture: picture.to_owned(), sheet }
        };
        document.apply("Cut", [cut("bat.png", 3)]);
        file.save(&document).unwrap();
        assert_eq!(fs::read(&moth).unwrap(), marks);
        assert!(plain.exists(), "nobody asked to remove it");

        // Another file breaks while the scene is open.
        fs::write(&bat, "lindworm-frames 1\ncolumns 0\n").unwrap();
        let problem = file.take_from_disk(&mut document).unwrap_err();
        assert!(problem.ends_with("bat.png.frames, line 2: expected a number from 1 to 64"));
        assert_eq!(document.scene().sheet("bat.png").map(|sheet| sheet.columns), Some(3));
        file.overwrite(&document).unwrap();

        document.apply("Cut", [cut("moth.png", 4)]);
        file.save(&document).unwrap();
        assert!(file.damaged().is_empty());
        assert_eq!(fs::read_to_string(&moth).unwrap(), "lindworm-frames 1\n\ncolumns 4\n");
        fs::remove_dir_all(&folder).unwrap();
    }
}
