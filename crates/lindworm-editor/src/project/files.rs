//! Changes to the files of a project. Each of them can be taken back.

use std::path::Path;
use std::{fs, io};

use super::Folder;

/// Deleted files that are larger than this in total are only in the trash.
const MOST_KEPT: u64 = 64 << 20;

/// A file or folder of the project.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileEntry {
    /// Relative to the project, with `/` between the names.
    pub path: String,
    pub is_folder: bool,
}

impl FileEntry {
    pub fn name(&self) -> &str {
        name(&self.path)
    }

    pub fn depth(&self) -> usize {
        self.path.matches('/').count()
    }
}

/// The last part of a path.
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder that something is in. Empty for the project itself.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

pub fn is_inside(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// One change. All paths are relative to the project.
#[derive(Debug)]
pub enum FileChange {
    /// `before` is nothing for a new file.
    Write {
        path: String,
        before: Option<String>,
        after: String,
    },
    /// Makes a file that does not have to be text.
    Add {
        path: String,
        content: Vec<u8>,
    },
    /// Moves or renames a file or folder.
    Move {
        from: String,
        to: String,
    },
    MakeFolder {
        path: String,
    },
    /// Puts a file or folder into the system's trash. Without `kept`, it cannot
    /// be taken back.
    Remove {
        path: String,
        kept: Option<Kept>,
    },
}

/// What a deleted file or folder contained.
#[derive(Debug)]
pub struct Kept {
    folders: Vec<String>,
    files: Vec<(String, Vec<u8>)>,
}

impl Kept {
    /// Returns nothing if it is too large.
    pub fn read(folder: &Folder, path: &str) -> Result<Option<Kept>, String> {
        let mut kept = Kept { folders: Vec::new(), files: Vec::new() };
        let mut size = 0;
        let mut waiting = vec![path.to_owned()];
        while let Some(path) = waiting.pop() {
            let place = folder.path(&path);
            let problem = |error: io::Error| format!("{path}: {error}");
            if !place.is_dir() {
                size += place.metadata().map_err(problem)?.len();
                if size > MOST_KEPT {
                    return Ok(None);
                }
                kept.files.push((path.clone(), fs::read(&place).map_err(problem)?));
                continue;
            }
            for entry in fs::read_dir(&place).map_err(problem)? {
                let name = entry.map_err(problem)?.file_name();
                waiting.push(join(&path, &name.to_string_lossy()));
            }
            kept.folders.push(path);
        }
        Ok(Some(kept))
    }
}

/// Makes all changes, or none if one of them is not possible.
pub fn make(folder: &Folder, changes: &[FileChange]) -> Result<(), String> {
    in_order(folder, changes.iter(), FileChange::make, FileChange::take_back)
}

/// Takes back all changes, or none. It is not possible if a file was changed
/// since then, because that work would be lost.
pub fn take_back(folder: &Folder, changes: &[FileChange]) -> Result<(), String> {
    in_order(folder, changes.iter().rev(), FileChange::take_back, FileChange::make)
}

type Way = fn(&FileChange, &Folder) -> Result<(), String>;

fn in_order<'a>(
    folder: &Folder,
    changes: impl Iterator<Item = &'a FileChange>,
    forward: Way,
    back: Way,
) -> Result<(), String> {
    let mut done = Vec::new();
    for change in changes {
        if let Err(problem) = forward(change, folder) {
            for change in done.into_iter().rev() {
                back(change, folder)?;
            }
            return Err(problem);
        }
        done.push(change);
    }
    Ok(())
}

impl FileChange {
    fn make(&self, folder: &Folder) -> Result<(), String> {
        match self {
            FileChange::Write { path, before, after } => {
                expect(folder, path, before.as_deref())?;
                write(&folder.path(path), after.as_bytes())
            }
            FileChange::Add { path, content } => {
                is_free(folder, path)?;
                write(&folder.path(path), content)
            }
            FileChange::Move { from, to } => rename(folder, from, to),
            FileChange::MakeFolder { path } => {
                is_free(folder, path)?;
                fs::create_dir_all(folder.path(path)).map_err(|error| format!("{path}: {error}"))
            }
            FileChange::Remove { path, .. } => move_to_trash(&folder.path(path)),
        }
    }

    fn take_back(&self, folder: &Folder) -> Result<(), String> {
        match self {
            FileChange::Write { path, before, after } => {
                expect(folder, path, Some(after))?;
                match before {
                    Some(before) => write(&folder.path(path), before.as_bytes()),
                    None => fs::remove_file(folder.path(path))
                        .map_err(|error| format!("{path}: {error}")),
                }
            }
            FileChange::Add { path, content } => {
                if fs::read(folder.path(path)).is_ok_and(|now| now != *content) {
                    return Err(format!("{path} was changed since then."));
                }
                fs::remove_file(folder.path(path)).map_err(|error| format!("{path}: {error}"))
            }
            FileChange::Move { from, to } => rename(folder, to, from),
            // Only works while it is empty.
            FileChange::MakeFolder { path } => fs::remove_dir(folder.path(path))
                .map_err(|_| format!("There is something in {path} now.")),
            FileChange::Remove { path, kept } => {
                is_free(folder, path)?;
                let too_large = || format!("{path} was too large to keep. It is in your trash.");
                let kept = kept.as_ref().ok_or_else(too_large)?;
                for path in &kept.folders {
                    let made = fs::create_dir_all(folder.path(path));
                    made.map_err(|error| format!("{path}: {error}"))?;
                }
                let mut files = kept.files.iter();
                files.try_for_each(|(path, content)| write(&folder.path(path), content))
            }
        }
    }
}

/// Makes sure that a file still is what the change was made for.
fn expect(folder: &Folder, path: &str, content: Option<&str>) -> Result<(), String> {
    // A file that is no text cannot be read, but is there all the same.
    let Some(content) = content else { return is_free(folder, path) };
    if folder.read(path).is_ok_and(|now| now == content) {
        Ok(())
    } else {
        Err(format!("{path} was changed since then."))
    }
}

fn is_free(folder: &Folder, path: &str) -> Result<(), String> {
    if folder.path(path).exists() {
        return Err(format!("There already is something called {}.", name(path)));
    }
    Ok(())
}

fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    let make_folder = path.parent().map_or(Ok(()), fs::create_dir_all);
    let written = make_folder.and_then(|()| fs::write(path, content));
    written.map_err(|error| format!("{}: {error}", path.display()))
}

fn rename(folder: &Folder, from: &str, to: &str) -> Result<(), String> {
    is_free(folder, to)?;
    fs::rename(folder.path(from), folder.path(to)).map_err(|error| format!("{from}: {error}"))
}

fn move_to_trash(path: &Path) -> Result<(), String> {
    // Tests must not fill the trash of whoever runs them.
    if cfg!(test) {
        let removed = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        return removed.map_err(|error| format!("{}: {error}", path.display()));
    }
    trash::delete(path)
        .map_err(|error| format!("Cannot put {} into the trash: {error}", path.display()))
}
