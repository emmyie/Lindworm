//! A copy of everything that is not saved yet. It is written every few seconds,
//! and offered the next time if the editor did not close properly.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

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
        let scene = fs::read_to_string(self.folder.join(SCENE)).ok();
        let scene = scene.filter(|text| is_new("scenes/main.scene", text));
        let mut code = Vec::new();
        read_code(&self.folder.join(CODE), "", &mut code);
        code.retain(|(name, text)| is_new(&format!("src/{name}"), text));
        code.sort();
        let unsaved = Unsaved { scene, code };
        let since = fs::metadata(&self.folder).and_then(|data| data.modified()).ok();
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
        // Nobody asked for this copy, so nobody is told if it fails.
        let _ = self.write_all(&unsaved);
        self.written = unsaved;
    }

    fn write_all(&self, unsaved: &Unsaved) -> io::Result<()> {
        // First the new copy, so that there is one at any time.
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
        remove(&self.folder)?;
        if unsaved.is_empty() { Ok(()) } else { fs::rename(new, &self.folder) }
    }

    /// Forgets everything, because it was saved or thrown away on purpose.
    pub fn clear(&mut self) {
        let _ = remove(&self.folder);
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
}
