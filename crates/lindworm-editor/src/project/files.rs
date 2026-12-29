//! Changes to the files of a project. Each of them can be taken back, except
//! deleting what was too large to keep.

use std::path::{Path, PathBuf};
use std::time::SystemTime;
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

/// Whether something is this folder or file, or inside of it.
pub fn is_within(path: &str, folder: &str) -> bool {
    path == folder || is_inside(path, folder)
}

/// Where something is once `from`, which it is or is inside of, has gone to `to`.
/// Nothing if it has nothing to do with `from`.
pub fn moved(path: &str, from: &str, to: &str) -> Option<String> {
    let rest = path.strip_prefix(from)?;
    // Not "moth_2" for "moth".
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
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
    /// Writes over a file that does not have to be text, which has to be `before`.
    Replace {
        path: String,
        before: Vec<u8>,
        after: Vec<u8>,
    },
    /// Moves or renames a file or folder.
    Move {
        from: String,
        to: String,
    },
    MakeFolder {
        path: String,
    },
    /// Puts a file or folder into the system's trash. It has to be what `kept` was
    /// read from. What was too large to keep cannot be taken back.
    Remove {
        path: String,
        kept: Kept,
    },
}

/// What a deleted file or folder contained.
#[derive(PartialEq, Eq, Debug)]
pub struct Kept {
    folders: Vec<String>,
    files: Vec<(String, Content)>,
}

#[derive(PartialEq, Eq, Debug)]
enum Content {
    Whole(Vec<u8>),
    /// Of what is too large to keep: enough to notice that it changed.
    Large {
        size: u64,
        changed: Option<SystemTime>,
    },
}

/// The folders and the files in something, each in the order of their names.
type Listed = (Vec<String>, Vec<(String, fs::Metadata)>);

impl Kept {
    pub fn read(folder: &Folder, path: &str) -> Result<Kept, String> {
        let (folders, files) = list(folder, path)?;
        let is_small = size(&files) <= MOST_KEPT;
        let content = |(path, data): (String, fs::Metadata)| {
            let content = if is_small {
                let content = fs::read(folder.path(&path));
                Content::Whole(content.map_err(|error| format!("{path}: {error}"))?)
            } else {
                Content::Large { size: data.len(), changed: data.modified().ok() }
            };
            Ok::<_, String>((path, content))
        };
        let files = files.into_iter().map(content).collect::<Result<_, _>>()?;
        Ok(Kept { folders, files })
    }

    /// Whether it is small enough for undo to bring it back.
    pub fn fits(folder: &Folder, path: &str) -> Result<bool, String> {
        Ok(size(&list(folder, path)?.1) <= MOST_KEPT)
    }
}

fn list(folder: &Folder, path: &str) -> Result<Listed, String> {
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    list_into(folder, path, &mut Vec::new(), &mut folders, &mut files)?;
    folders.sort();
    files.sort_by(|(a, _), (b, _)| a.cmp(b));
    Ok((folders, files))
}

fn list_into(
    folder: &Folder,
    path: &str,
    inside: &mut Vec<PathBuf>,
    folders: &mut Vec<String>,
    files: &mut Vec<(String, fs::Metadata)>,
) -> Result<(), String> {
    let place = folder.path(path);
    let problem = |error: io::Error| format!("{path}: {error}");
    let data = fs::metadata(&place).map_err(problem)?;
    if !data.is_dir() {
        files.push((path.to_owned(), data));
        return Ok(());
    }
    // A link can lead back to a folder around this one, which would never end.
    let real = place.canonicalize().map_err(problem)?;
    if inside.iter().any(|around| around.starts_with(&real)) {
        return Ok(());
    }
    inside.push(real);
    for entry in fs::read_dir(&place).map_err(problem)? {
        let name = entry.map_err(problem)?.file_name();
        let child = join(path, &name.to_string_lossy());
        list_into(folder, &child, inside, folders, files)?;
    }
    folders.push(path.to_owned());
    inside.pop();
    Ok(())
}

fn size(files: &[(String, fs::Metadata)]) -> u64 {
    files.iter().map(|(_, data)| data.len()).sum()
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

/// Goes one way through the changes. If one fails, those before it go back, as far
/// as that works, and the message says what went wrong first.
fn in_order<'a>(
    folder: &Folder,
    changes: impl Iterator<Item = &'a FileChange>,
    forward: Way,
    back: Way,
) -> Result<(), String> {
    let mut done = Vec::new();
    for change in changes {
        if let Err(mut problem) = forward(change, folder) {
            for change in done.into_iter().rev() {
                if let Err(also) = back(change, folder) {
                    problem = format!("{problem} Also, not everything could be put back: {also}");
                }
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
                write(folder, path, after.as_bytes())
            }
            FileChange::Add { path, content } => {
                is_free(folder, path)?;
                write(folder, path, content)
            }
            FileChange::Replace { path, before, after } => replace(folder, path, before, after),
            FileChange::Move { from, to } => rename(folder, from, to),
            FileChange::MakeFolder { path } => {
                is_free(folder, path)?;
                fs::create_dir_all(folder.path(path)).map_err(|error| format!("{path}: {error}"))
            }
            FileChange::Remove { path, kept } => {
                // Undo puts back what was kept, so anything newer would be lost.
                if Kept::read(folder, path)? != *kept {
                    return Err(format!("{path} was changed since then."));
                }
                move_to_trash(&folder.path(path))
            }
        }
    }

    fn take_back(&self, folder: &Folder) -> Result<(), String> {
        match self {
            FileChange::Write { path, before, after } => {
                expect(folder, path, Some(after))?;
                match before {
                    Some(before) => write(folder, path, before.as_bytes()),
                    None => fs::remove_file(folder.path(path))
                        .map_err(|error| format!("{path}: {error}")),
                }
            }
            FileChange::Add { path, content } => {
                if !fs::read(folder.path(path)).is_ok_and(|now| now == *content) {
                    return Err(format!("{path} was changed since then."));
                }
                fs::remove_file(folder.path(path)).map_err(|error| format!("{path}: {error}"))
            }
            FileChange::Replace { path, before, after } => replace(folder, path, after, before),
            FileChange::Move { from, to } => rename(folder, to, from),
            // Only works while it is empty.
            FileChange::MakeFolder { path } => {
                fs::remove_dir(folder.path(path)).map_err(|error| match error.kind() {
                    io::ErrorKind::DirectoryNotEmpty => {
                        format!("There is something in {path} now.")
                    }
                    _ => format!("{path}: {error}"),
                })
            }
            FileChange::Remove { path, kept } => {
                is_free(folder, path)?;
                let is_large = |(_, content): &(_, Content)| !matches!(content, Content::Whole(_));
                if kept.files.iter().any(is_large) {
                    return Err(format!("{path} was too large to keep. It is in your trash."));
                }
                put_back(folder, kept)
            }
        }
    }
}

/// Puts back what was deleted, all of it or nothing.
fn put_back(folder: &Folder, kept: &Kept) -> Result<(), String> {
    let make_folders = || {
        kept.folders.iter().try_for_each(|path| {
            let made = fs::create_dir_all(folder.path(path));
            made.map_err(|error| format!("{path}: {error}"))
        })
    };
    let write_files = || {
        kept.files.iter().try_for_each(|(path, content)| match content {
            Content::Whole(content) => write(folder, path, content),
            Content::Large { .. } => Ok(()),
        })
    };
    let done = make_folders().and_then(|()| write_files());
    if done.is_err() {
        // Nothing was there before, so all of this can go.
        for (path, _) in &kept.files {
            let _ = fs::remove_file(folder.path(path));
        }
        // A folder is listed before those inside of it.
        for path in kept.folders.iter().rev() {
            let _ = fs::remove_dir(folder.path(path));
        }
    }
    done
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

fn write(folder: &Folder, path: &str, content: &[u8]) -> Result<(), String> {
    folder.write(path, content).map_err(|error| format!("{path}: {error}"))
}

fn replace(folder: &Folder, path: &str, old: &[u8], new: &[u8]) -> Result<(), String> {
    if !fs::read(folder.path(path)).is_ok_and(|now| now == old) {
        return Err(format!("{path} was changed since then."));
    }
    write(folder, path, new)
}

fn rename(folder: &Folder, from: &str, to: &str) -> Result<(), String> {
    is_free(folder, to)?;
    fs::rename(folder.path(from), folder.path(to)).map_err(|error| format!("{from}: {error}"))
}

pub fn move_to_trash(path: &Path) -> Result<(), String> {
    // Tests must not fill the trash of whoever runs them.
    if cfg!(test) {
        let removed = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        return removed.map_err(|error| format!("{}: {error}", path.display()));
    }
    trash::delete(path)
        .map_err(|error| format!("Cannot put {} into the trash: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project that is deleted again by whoever made it.
    fn project(name: &str) -> (std::path::PathBuf, Folder) {
        let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
        let folder = Folder::create(&root, "Files").unwrap();
        (root, folder)
    }

    fn change(path: &str, before: &str, after: &str) -> FileChange {
        let (path, before, after) = (path.to_owned(), Some(before.to_owned()), after.to_owned());
        FileChange::Write { path, before, after }
    }

    #[test]
    fn a_failed_step_back_does_not_end_the_others() {
        let (root, folder) = project("go-back");
        folder.write("a.txt", "old").unwrap();
        folder.write("b.txt", "other").unwrap();
        let large = fs::File::create(folder.path("large.bin")).unwrap();
        large.set_len(MOST_KEPT + 1).unwrap();
        let kept = Kept::read(&folder, "large.bin").unwrap();
        let changes = [
            change("a.txt", "old", "new"),
            FileChange::Remove { path: "large.bin".to_owned(), kept },
            change("b.txt", "not this", "new"),
        ];
        let problem = make(&folder, &changes).unwrap_err();
        assert!(problem.starts_with("b.txt was changed since then."), "{problem}");
        assert!(problem.contains("could be put back: large.bin was too large"), "{problem}");
        assert_eq!(folder.read("a.txt").unwrap(), "old");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_changed_since_it_was_read_is_not_deleted() {
        let (root, folder) = project("delete-newer");
        folder.write("lights/a.txt", "old").unwrap();
        let large = fs::File::create(folder.path("large.bin")).unwrap();
        large.set_len(MOST_KEPT + 1).unwrap();
        let removal = |path: &str| {
            let kept = Kept::read(&folder, path).unwrap();
            [FileChange::Remove { path: path.to_owned(), kept }]
        };
        let (lights, one, big) = (removal("lights"), removal("lights/a.txt"), removal("large.bin"));
        folder.write("lights/a.txt", "new").unwrap();
        large.set_len(MOST_KEPT + 2).unwrap();
        for changes in [&lights, &one, &big] {
            let problem = make(&folder, changes).unwrap_err();
            assert!(problem.ends_with("was changed since then."), "{problem}");
        }
        let lights = removal("lights");
        folder.write("lights/more/b.txt", "").unwrap();
        assert!(make(&folder, &lights).is_err(), "a new file in the folder");
        assert!(folder.path("large.bin").exists() && folder.path("lights/a.txt").exists());
        make(&folder, &removal("lights")).unwrap();
        assert!(!folder.path("lights").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_deleted_folder_comes_back_whole_or_not_at_all() {
        let (root, folder) = project("half-back");
        // The second file cannot be written, because the first one is no folder.
        let kept = Kept {
            folders: vec!["lights".to_owned(), "lights/more".to_owned()],
            files: ["lights/a.txt", "lights/a.txt/b"]
                .map(|path| (path.to_owned(), Content::Whole(Vec::new())))
                .into(),
        };
        let removal = [FileChange::Remove { path: "lights".to_owned(), kept }];
        assert!(take_back(&folder, &removal).is_err());
        assert!(!folder.path("lights").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
