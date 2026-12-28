//! A project in a folder of its own, for tests that change what is in it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, process};

use crate::project::{Builder, Folder};
use crate::workspace::Workspace;

/// The folder is deleted at the end, also if the test fails.
pub struct Bench {
    pub root: PathBuf,
    pub workspace: Workspace,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    /// An empty project that is open. `name` is of the folder, and has to differ
    /// from that of every other test.
    pub fn empty(name: &str, title: &str) -> Bench {
        // Two tests can ask for the same name, and they run at the same time.
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!("lindworm-{name}-{}-{number}", process::id()));
        Folder::create(&root, title).unwrap();
        let workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        Bench { root, workspace }
    }

    pub fn exists(&self, path: &str) -> bool {
        self.root.join(path).exists()
    }

    /// All scenes, and all files with their content.
    pub fn state(&self) -> Vec<(String, Vec<u8>)> {
        assert!(self.workspace.is_saved(), "files and scene fit together on the disk");
        let scenes = self.workspace.document.all().write().into_bytes();
        let files = self.workspace.folder.files().into_iter().map(|entry| {
            // A folder has none.
            let content = fs::read(self.root.join(&entry.path)).unwrap_or_default();
            (entry.path, content)
        });
        std::iter::once(("scenes".to_owned(), scenes)).chain(files).collect()
    }

    /// Undoes and repeats the last step, and compares everything.
    pub fn check_undo(&mut self, before: &[(String, Vec<u8>)]) {
        let after = self.state();
        assert_ne!(after, before);
        self.workspace.undo().unwrap();
        assert_eq!(self.state(), before);
        self.workspace.redo().unwrap();
        assert_eq!(self.state(), after);
        self.workspace.undo().unwrap();
        assert_eq!(self.state(), before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_of_the_same_name_do_not_get_in_each_others_way() {
        let first = Bench::empty("twin", "Twin");
        let second = Bench::empty("twin", "Twin");
        assert_ne!(first.root, second.root);
    }
}
