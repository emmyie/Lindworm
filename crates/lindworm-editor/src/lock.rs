//! Only one editor may have a project at a time. Two would write over each other's
//! files, delete each other's programs and share one copy of unsaved work.
//!
//! The AI tools and the export from the command line work beside an editor on
//! purpose, and take no lock.

use std::fs::{self, File, TryLockError};
use std::path::Path;

use crate::names::title;
use crate::project::{Folder, SCENE_FILE};

/// Keeps other editors out until it is dropped. The system lets go of it when the
/// program ends or crashes, so that nothing is left to clean up.
#[derive(Default)]
pub struct Lock {
    file: Option<File>,
}

impl Lock {
    /// Takes the project in `root`. Nothing is made in a folder that is no project.
    ///
    /// # Errors
    ///
    /// If another editor has the project.
    pub fn take(root: &Path) -> Result<Lock, String> {
        let folder = Folder::working_folder_in(root);
        // Nothing is made in a folder that is no project yet.
        if !root.join(SCENE_FILE).exists() {
            return Ok(Lock::default());
        }
        if let Err(error) = fs::create_dir_all(&folder) {
            return Err(format!("Cannot make {}: {error}", folder.display()));
        }
        let file =
            File::options().write(true).create(true).truncate(false).open(folder.join("lock"));
        let file =
            file.map_err(|error| format!("Cannot open the lock in {}: {error}", folder.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock { file: Some(file) }),
            Err(TryLockError::WouldBlock) => {
                // A whole path is often too long to be read.
                let name = title(&root.file_name().unwrap_or_default().to_string_lossy());
                Err(format!(
                    "{name} is already open in another Lindworm editor. Two at once would write \
                     over each other's work. Close it there first, or go on working there."
                ))
            }
            // Some file systems, such as network folders, cannot lock. Not opening a
            // project there at all would be worse than the chance of two editors.
            Err(TryLockError::Error(error)) => {
                eprintln!("Cannot lock the project in {}: {error}", root.display());
                Ok(Lock::default())
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing the file is not enough while a program that is just being started
        // still has it.
        if let Some(file) = &self.file {
            let _ = file.unlock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Builder;
    use crate::workspace::Workspace;

    fn refusal(root: &Path) -> String {
        // The first build would delete the programs of the editor that has it.
        let second = Workspace::open_with(root, |_| unreachable!("nothing is to be made"));
        second.err().expect("another editor has it")
    }

    #[test]
    fn a_project_is_open_in_one_editor_only() {
        let root = std::env::temp_dir().join(format!("lindworm-lock-{}", std::process::id()));
        let other = root.with_extension("other");
        Folder::create(&root, "Locked").unwrap();
        Folder::create(&other, "Free").unwrap();
        let first = Workspace::open_with(&root, Builder::idle).unwrap();
        assert!(first.is_in(&root.join("src/..")) && !first.is_in(&other));

        // What a second editor would correct or clear stays as it is.
        let cargo = fs::read_to_string(root.join("Cargo.toml")).unwrap().replace("path", "path ");
        fs::write(root.join("Cargo.toml"), &cargo).unwrap();
        let copy = Folder::working_folder_in(&root).join("unsaved/src/moth.rs");
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::write(&copy, "unsaved work").unwrap();
        assert!(refusal(&root).contains("already open in another Lindworm editor"));
        assert_eq!(fs::read_to_string(root.join("Cargo.toml")).unwrap(), cargo);
        assert_eq!(fs::read_to_string(&copy).unwrap(), "unsaved work");

        let free = Workspace::open_with(&other, Builder::idle).unwrap();
        drop(first);
        drop(Workspace::open_with(&root, Builder::idle).unwrap());
        drop(free);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn nothing_is_made_in_a_folder_that_is_no_project() {
        let root = std::env::temp_dir().join(format!("lindworm-none-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(Lock::take(&root).is_ok() && fs::read_dir(&root).unwrap().next().is_none());
        fs::remove_dir(root).unwrap();
    }
}
