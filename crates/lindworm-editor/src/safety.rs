//! A copy of everything that is not saved yet. It is written every few seconds,
//! and offered the next time if the editor did not close properly.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use lindworm_document::write_file;

use crate::project::SCENE_FILE;

const WRITE_EVERY: Duration = Duration::from_secs(8);
const SCENE: &str = "main.scene";
const CODE: &str = "src";

pub struct SafetyCopy {
    folder: PathBuf,
    looked: Instant,
    /// What was written the last time, if this session knows what is in the copy.
    written: Option<Unsaved>,
    /// Whether the last try failed, which was told.
    is_failing: bool,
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
        SafetyCopy { folder, looked: Instant::now(), written: None, is_failing: false }
    }

    /// What was not saved the last time. Whatever is in the saved files by now
    /// does not count.
    ///
    /// # Errors
    ///
    /// If there is a copy that cannot be read. It must not be cleared or replaced
    /// then, see [`SafetyCopy::set_aside`].
    pub fn left_behind(
        &self,
        saved: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Rescue>, String> {
        let is_new = |path: &str, text: &String| saved(path).as_ref() != Some(text);
        let folder = self.last();
        if !folder.exists() {
            return Ok(None);
        }
        let scene = read(&folder.join(SCENE))?.filter(|text| is_new(SCENE_FILE, text));
        let mut code = Vec::new();
        read_code(&folder.join(CODE), "", &mut code)?;
        code.retain(|(name, text)| is_new(&format!("src/{name}"), text));
        code.sort();
        let unsaved = Unsaved { scene, code };
        let since = fs::metadata(folder).and_then(|data| data.modified()).ok();
        Ok((!unsaved.is_empty()).then_some(Rescue { unsaved, since }))
    }

    /// Where the newest copy is. The editor may have stopped just while it
    /// replaced it.
    fn last(&self) -> PathBuf {
        let new = self.folder.with_extension("new");
        let has_files = fs::read_dir(&new).is_ok_and(|mut entries| entries.next().is_some());
        if has_files {
            new
        } else if self.folder.exists() {
            self.folder.clone()
        } else {
            self.old()
        }
    }

    /// Moves a copy that cannot be read out of the way, so that no later one takes
    /// its place. Returns where it is now.
    pub fn set_aside(&self) -> PathBuf {
        let last = self.last();
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let aside = self.folder.with_extension(format!("unreadable-{seconds}"));
        if fs::rename(&last, &aside).is_ok() { aside } else { last }
    }

    /// Whether it is time to call [`SafetyCopy::write`] again.
    pub fn is_due(&mut self) -> bool {
        let is_due = self.looked.elapsed() > WRITE_EVERY;
        if is_due {
            self.looked = Instant::now();
        }
        is_due
    }

    /// Writes the copy, and tries again the next time if that fails.
    ///
    /// # Errors
    ///
    /// The first time in a row that it fails, so that it is not told every few seconds.
    pub fn write(&mut self, unsaved: Unsaved) -> io::Result<()> {
        if self.written.as_ref() == Some(&unsaved) {
            return Ok(());
        }
        let done = self.write_all(&unsaved);
        let was_failing = std::mem::replace(&mut self.is_failing, done.is_err());
        match done {
            Ok(()) => self.written = Some(unsaved),
            Err(error) if !was_failing => return Err(error),
            Err(_) => {}
        }
        Ok(())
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
            // These are on the disk before the old copy goes.
            if let Some(scene) = &unsaved.scene {
                write_file(&new.join(SCENE), scene.as_bytes())?;
            }
            for (name, text) in &unsaved.code {
                write_file(&new.join(CODE).join(name), text.as_bytes())?;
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
        let _ = remove(&self.folder.with_extension("new"));
        self.written = Some(Unsaved::default());
    }
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Nothing if there is no such file.
fn read(file: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

fn read_code(folder: &Path, inside: &str, found: &mut Vec<(String, String)>) -> Result<(), String> {
    let problem = |error: io::Error| format!("{}: {error}", folder.display());
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries.map_err(problem)?,
    };
    for entry in entries {
        let path = entry.map_err(problem)?.path();
        let name = format!("{inside}{}", path.file_name().unwrap_or_default().to_string_lossy());
        if path.is_dir() {
            read_code(&path, &format!("{name}/"), found)?;
        } else if let Some(text) = read(&path)? {
            found.push((name, text));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(copy: &SafetyCopy) -> Option<Unsaved> {
        copy.left_behind(|_| None).unwrap().map(|rescue| rescue.unsaved)
    }

    #[test]
    fn only_what_is_not_in_the_files_is_offered() {
        let folder = std::env::temp_dir().join(format!("lindworm-safety-{}", std::process::id()));
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        assert_eq!(offered(&copy), None);
        let code = [("things/moth.rs", "fly"), ("sway.rs", "swing")];
        let code = code.map(|(name, text)| (name.to_owned(), text.to_owned()));
        copy.write(Unsaved { scene: Some("objects".to_owned()), code: code.to_vec() }).unwrap();

        let saved = |path: &str| (path == "src/sway.rs").then(|| "swing".to_owned());
        let left = copy.left_behind(saved).unwrap().unwrap().unsaved;
        assert_eq!(left.scene.as_deref(), Some("objects"));
        assert_eq!(left.code, code[..1]);

        copy.write(Unsaved::default()).unwrap();
        assert_eq!(offered(&copy), None);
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
        assert!(copy.write(scene("objects")).is_err(), "the first time it is told");
        assert!(copy.write(scene("objects")).is_ok(), "and not again and again");
        assert_eq!(offered(&copy), None);
        fs::remove_file(&folder).unwrap();
        copy.write(scene("objects")).unwrap();
        assert_eq!(offered(&copy), Some(scene("objects")));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn there_is_a_copy_at_any_time() {
        let folder = std::env::temp_dir().join(format!("lindworm-crash-{}", std::process::id()));
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        copy.write(scene("first")).unwrap();
        // As if the editor had stopped while it replaced the copy.
        fs::rename(&copy.folder, copy.old()).unwrap();
        fs::create_dir_all(copy.folder.with_extension("new")).unwrap();
        assert_eq!(offered(&copy), Some(scene("first")));
        copy.write(scene("second")).unwrap();
        assert_eq!(offered(&copy), Some(scene("second")));
        assert!(!copy.old().exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_an_earlier_session_left_goes_once_it_is_saved() {
        let folder = std::env::temp_dir().join(format!("lindworm-again-{}", std::process::id()));
        SafetyCopy::new(folder.join("unsaved")).write(scene("objects")).unwrap();
        // The next session brings it back, and saves it before a new copy is due.
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        copy.write(Unsaved::default()).unwrap();
        assert_eq!(offered(&copy), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_copy_that_cannot_be_read_is_kept() {
        let folder = std::env::temp_dir().join(format!("lindworm-torn-{}", std::process::id()));
        let mut copy = SafetyCopy::new(folder.join("unsaved"));
        copy.write(scene("objects")).unwrap();
        fs::write(folder.join("unsaved/main.scene"), b"\xff").unwrap();
        assert!(copy.left_behind(|_| None).is_err());
        let aside = copy.set_aside();
        copy.clear();
        copy.write(scene("later")).unwrap();
        assert_eq!(fs::read(aside.join(SCENE)).unwrap(), b"\xff");
        fs::remove_dir_all(folder).unwrap();
    }
}
