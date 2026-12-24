use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use lindworm_world::Scene;

use crate::Document;

/// The file that a document comes from.
pub struct SceneFile {
    path: PathBuf,
    /// What the file is known to contain.
    text: String,
    saved_revision: u64,
}

#[derive(Debug)]
pub enum SaveError {
    /// Another program changed the file.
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

impl SceneFile {
    /// # Errors
    ///
    /// If the file cannot be read, or if it is not a scene.
    pub fn open(path: &Path) -> Result<(SceneFile, Document), String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let scene = Scene::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok((SceneFile { path: path.to_owned(), text, saved_revision: 0 }, Document::new(scene)))
    }

    pub fn is_saved(&self, document: &Document) -> bool {
        document.revision() == self.saved_revision
    }

    /// # Errors
    ///
    /// If the file cannot be written, or if it changed since it was last read or
    /// written.
    pub fn save(&mut self, document: &Document) -> Result<(), SaveError> {
        match fs::read_to_string(&self.path) {
            Ok(text) if text != self.text => return Err(SaveError::Changed),
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(SaveError::File(error));
            }
            _ => {}
        }
        self.overwrite(document).map_err(SaveError::File)
    }

    /// Saves even if another program changed the file.
    ///
    /// # Errors
    ///
    /// If the file cannot be written.
    pub fn overwrite(&mut self, document: &Document) -> io::Result<()> {
        let text = document.scene().write();
        // A crash in the middle must not leave half a scene.
        let half_written = self.path.with_extension("scene.new");
        fs::write(&half_written, &text)?;
        fs::rename(&half_written, &self.path)?;
        self.text = text;
        self.saved_revision = document.revision();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Change;

    #[test]
    fn saving_notices_changes_by_others() {
        let folder = std::env::temp_dir().join(format!("lindworm-document-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("test.scene");
        fs::write(&path, "lindworm-scene 1\n\nobject 00000001 Moth\n").unwrap();

        let (mut file, mut document) = SceneFile::open(&path).unwrap();
        assert!(file.is_saved(&document));
        document.apply("Rename", [Change::Rename { object: 1, name: "Moon".to_owned() }]);
        assert!(!file.is_saved(&document));
        document.undo();
        assert!(file.is_saved(&document), "going back to the saved state is not a change");
        document.redo();
        file.save(&document).unwrap();
        assert!(file.is_saved(&document));
        assert_eq!(SceneFile::open(&path).unwrap().1.scene(), document.scene());

        fs::write(&path, "lindworm-scene 1\n").unwrap();
        assert!(matches!(file.save(&document), Err(SaveError::Changed)));
        file.overwrite(&document).unwrap();
        file.save(&document).unwrap();
        fs::remove_dir_all(&folder).unwrap();
    }
}
