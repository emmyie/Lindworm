//! A copy of everything that is not saved yet. It is written every few seconds,
//! and offered the next time if the editor did not close properly.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

use crate::project::SCENE_FILE;

const WRITE_EVERY: Duration = Duration::from_secs(8);
const SCENE: &str = "main.scene";
const CODE: &str = "src";

pub struct SafetyCopy {
    folder: PathBuf,
    looked: Instant,
    /// What was written the last time.
    written: Unsaved,
}

/// Text that is only in the editor so far.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Unsaved {
    pub scene: Option<String>,
    /// The names of files relative to `src`, and what is in them.
    pub code: Vec<(String, String)>,
}

/// What an earlier session left behind.
pub struct Rescue {
    pub unsaved: Unsaved,
    pub since: Option<SystemTime>,
}

impl Unsaved {
    pub fn is_empty(&self) -> bool {
        self.scene.is_none() && self.code.is_empty()
    }
}

impl SafetyCopy {
    pub fn new(folder: PathBuf) -> SafetyCopy {
        SafetyCopy { folder, looked: Instant::now(), written: Unsaved::default() }
    }

    /// What was not saved the last time. Whatever is in the saved files by now
    /// does not count.
    pub fn left_behind(&self, saved: impl Fn(&str) -> Option<String>) -> Option<Rescue> {
        let is_new = |path: &str, text: &String| saved(path).as_ref() != Some(text);
        // The editor may have stopped just while it replaced the copy.
        let old = self.old();
        let folder = if self.folder.exists() { &self.folder } else { &old };
        let scene = fs::read_to_string(folder.join(SCENE)).ok();
        let scene = scene.filter(|text| is_new(SCENE_FILE, text));
        let mut code = Vec::new();
        read_code(&folder.join(CODE), "", &mut code);
        code.retain(|(name, text)| is_new(&format!("src/{name}"), text));
        code.sort();
        let unsaved = Unsaved { scene, code };
        let since = fs::metadata(folder).and_then(|data| data.modified()).ok();
        (!unsaved.is_empty()).then_some(Rescue { unsaved, since })
    }

    /// Whether it is time to call [`SafetyCopy::write`] again.
    pub fn is_due(&mut self) -> bool {
        let is_due = self.looked.elapsed() > WRITE_EVERY;
        if is_due {
            self.looked = Instant::now();
        }
        is_due
    }

    pub fn write(&mut self, unsaved: Unsaved) {
        if unsaved == self.written {
            return;
        }
        // Nobody asked for this copy, so nobody is told if it fails. It is tried
        // again the next time.
        if self.write_all(&unsaved).is_ok() {
            self.written = unsaved;
        }
    }

    /// The copy before the last one. It only exists for a moment.
    fn old(&self) -> PathBuf {
        self.folder.with_extension("old")
    }

    fn write_all(&self, unsaved: &Unsaved) -> io::Result<()> {
        // First the new copy, so that there is a complete one at any time.
        let new = self.folder.with_extension("new");
        remove(&new)?;
        if !unsaved.is_empty() {
            fs::create_dir_all(new.join(CODE))?;
            if let Some(scene) = &unsaved.scene {
                fs::write(new.join(SCENE), scene)?;
            }
            for (name, text) in &unsaved.code {
                let path = new.join(CODE).join(name);
                fs::create_dir_all(path.parent().unwrap_or(&new))?;
                fs::write(path, text)?;
            }
        }
        if self.folder.exists() {
            remove(&self.old())?;
            fs::rename(&self.folder, self.old())?;
        }
        if !unsaved.is_empty() {
            fs::rename(new, &self.folder)?;
        }
        remove(&self.old())
    }

    /// Forgets everything, because it was saved or thrown away on purpose.
    pub fn clear(&mut self) {
        let _ = remove(&self.folder);
        let _ = remove(&self.old());
        self.written = Unsaved::default();
    }
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn read_code(folder: &Path, inside: &str, found: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = format!("{inside}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            read_code(&entry.path(), &format!("{name}/"), found);
        } else if let Ok(text) = fs::read_to_string(entry.path()) {
            found.push((name, text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_not_in_the_files_is_offered() {
        let folder = std::env::temp_dir().join(format!("lindworm-safety-{}", std::process::id()));
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        assert!(copy.left_behind(|_| None).is_none());
        let code = [("things/moth.rs", "fly"), ("sway.rs", "swing")];
        let code = code.map(|(name, text)| (name.to_owned(), text.to_owned()));
        copy.write(Unsaved { scene: Some("objects".to_owned()), code: code.to_vec() });

        let saved = |path: &str| (path == "src/sway.rs").then(|| "swing".to_owned());
        let left = copy.left_behind(saved).unwrap().unsaved;
        assert_eq!(left.scene.as_deref(), Some("objects"));
        assert_eq!(left.code, code[..1]);

        copy.write(Unsaved::default());
        assert!(copy.left_behind(|_| None).is_none());
        fs::remove_dir_all(folder).unwrap();
    }

    fn scene(text: &str) -> Unsaved {
        Unsaved { scene: Some(text.to_owned()), code: Vec::new() }
    }

    #[test]
    fn a_copy_that_failed_is_tried_again() {
        let folder = std::env::temp_dir().join(format!("lindworm-retry-{}", std::process::id()));
        // A file is in the way of the folder.
        fs::write(&folder, "").unwrap();
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        copy.write(scene("objects"));
        assert!(copy.left_behind(|_| None).is_none());
        fs::remove_file(&folder).unwrap();
        copy.write(scene("objects"));
        assert_eq!(copy.left_behind(|_| None).unwrap().unsaved, scene("objects"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn there_is_a_copy_at_any_time() {
        let folder = std::env::temp_dir().join(format!("lindworm-crash-{}", std::process::id()));
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        copy.write(scene("first"));
        // As if the editor had stopped while it replaced the copy.
        fs::rename(&copy.folder, copy.old()).unwrap();
        fs::create_dir_all(copy.folder.with_extension("new")).unwrap();
        assert_eq!(copy.left_behind(|_| None).unwrap().unsaved, scene("first"));
        copy.write(scene("second"));
        assert_eq!(copy.left_behind(|_| None).unwrap().unsaved, scene("second"));
        assert!(!copy.old().exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
