//! Brings a project that an older editor made up to date. The editor asks first,
//! and keeps the old version of every file that this changes.

use std::cmp::Ordering;
use std::{fs, io};

use crate::code::rename_word;
use crate::project::{Folder, manifest, use_tested_versions};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A name in the engine that has another one now: the version that changed it, the
/// old name and the new one.
type Rename = ([u32; 3], &'static str, &'static str);

/// Every plain rename of something that games use. Nothing had one so far.
const RENAMES: &[Rename] = &[];

/// Something that is gone from the engine.
struct Gone {
    /// All of these are in what the compiler says about it. It writes `Vec2` or
    /// `lindworm::Vec2`, depending on what the file imports.
    complaint: [&'static str; 2],
    /// What to write instead.
    advice: &'static str,
}

/// Names that the engine did not use itself at first.
const NEW_NAMES: [&str; 24] = [
    "sound",
    "sounds",
    "lifetime",
    "debug",
    "settings",
    "saved",
    "tiles",
    "overlay",
    "pin",
    "stack",
    "pages",
    "button",
    "slider",
    "picker",
    "entry",
    "bar",
    "particles",
    "tween",
    "transition",
    "drawing",
    "backdrop",
    "trail",
    "line",
    "far",
];
const NAME_IS_TAKEN: &str = "In newer versions of Lindworm, every world has something with this name. Give \
                             your component another one, in main.rs and in the scenes.";
/// Methods that every world did not have at first. A game may have its own.
const NEW_METHODS: [&str; 18] = [
    "is_resting",
    "passed",
    "think_together",
    "cell_at",
    "cell_center",
    "tile",
    "tile_kind",
    "cells_of",
    "set_tile",
    "pressed_button",
    "click",
    "open_level_with",
    "rumble",
    "mouse_of",
    "pressed_button_of",
    "pictures_in",
    "cells_beside",
    "cell_distance",
];
const METHOD_IS_TAKEN: &str = "In newer versions of Lindworm, every world has a method with this name. Give \
                               yours another one, also where it is called.";

const GONE: &[Gone] = &[
    Gone {
        complaint: ["no method named `clamp_length` found", "Vec2`"],
        advice: "Lindworm 0.1.3 removed it. Write this instead: if way.is_within(limit, \
                 Vec2::ZERO) { way } else { way.normalized_or(Vec2::ZERO) * limit }",
    },
    Gone {
        complaint: ["unresolved import", "`lindworm::Input`"],
        advice: "Lindworm 0.1.3 removed it. Take it out of this line. A Pad has to_bits and \
                 from_bits without it.",
    },
];

/// How old a project is, compared with this editor.
pub enum Age {
    Same,
    Older(Upgrade),
    /// The version of the editor that it was last opened with.
    Newer(String),
}

/// What an upgrade would do. Nothing is changed before [`Upgrade::apply`].
#[derive(Debug)]
pub struct Upgrade {
    /// The version that the project comes from, for people.
    pub from: String,
    /// What it changes, in sentences for people. Without any, only the version in
    /// `Cargo.toml` is new, and nobody has to be asked.
    pub steps: Vec<String>,
    files: Vec<Changed>,
    /// Whether `Cargo.lock` gets the versions that the engine was tested with.
    changes_lock: bool,
}

#[derive(Debug)]
struct Changed {
    path: String,
    old: String,
    new: String,
}

pub fn age_of(folder: &Folder) -> Age {
    let cargo = folder.read(MANIFEST).unwrap_or_default();
    let version = manifest::version(&cargo);
    match numbers(version.as_deref().unwrap_or_default()).cmp(&numbers(VERSION)) {
        Ordering::Less => Age::Older(Upgrade::of(folder, cargo, version, RENAMES)),
        Ordering::Equal => Age::Same,
        Ordering::Greater => Age::Newer(version.unwrap_or_default()),
    }
}

/// What to tell someone whom no dialog can ask.
pub fn note(folder: &Folder) -> Option<String> {
    match age_of(folder) {
        Age::Older(upgrade) if !upgrade.steps.is_empty() => Some(format!(
            "This project is from {}. The editor offers to upgrade it when it opens it.",
            upgrade.from
        )),
        Age::Newer(version) => {
            Some(format!("This project is from Lindworm {version}, and this is only {VERSION}."))
        }
        Age::Older(_) | Age::Same => None,
    }
}

/// What to write instead of something that the engine no longer has.
pub fn explanation(problem: &str) -> Option<&'static str> {
    let is_taken = |name: &str| problem == format!("field `{name}` is already declared");
    if NEW_NAMES.iter().any(|name| is_taken(name)) {
        return Some(NAME_IS_TAKEN);
    }
    let is_defined_twice =
        |name: &str| problem == format!("duplicate definitions with name `{name}`");
    if NEW_METHODS.iter().any(|name| is_defined_twice(name)) {
        return Some(METHOD_IS_TAKEN);
    }
    let is_about = |gone: &&Gone| gone.complaint.iter().all(|part| problem.contains(part));
    GONE.iter().find(is_about).map(|gone| gone.advice)
}

/// The numbers of a version such as `0.2.0-beta.1`. What is no version is older
/// than all of them.
fn numbers(version: &str) -> [u32; 3] {
    let version = version.split(['-', '+']).next().unwrap_or_default();
    let mut parts = version.split('.').map(|part| part.parse().unwrap_or(0));
    [0; 3].map(|none| parts.next().unwrap_or(none))
}

impl Upgrade {
    fn of(folder: &Folder, cargo: String, version: Option<String>, renames: &[Rename]) -> Upgrade {
        let from = numbers(version.as_deref().unwrap_or_default());
        let mut steps = Vec::new();
        let mut files = Vec::new();
        for file in folder.code_files() {
            let path = format!("src/{file}");
            let Ok(old) = folder.read(&path) else { continue };
            let mut new = old.clone();
            for (_, before, after) in renames.iter().filter(|(since, ..)| from < *since) {
                if let Some(renamed) = rename_word(&new, before, after) {
                    steps.push(format!("{path}: {before} is called {after} now."));
                    new = renamed;
                }
            }
            if new != old {
                files.push(Changed { path, old, new });
            }
        }
        let mut new = cargo.clone();
        let mut changes_lock = false;
        if let Some(with_feature) = manifest::with_export_feature(&new) {
            changes_lock = true;
            steps.push(
                "Cargo.toml and Cargo.lock: exports use the versions of libraries that the \
                 engine was tested with."
                    .to_owned(),
            );
            new = with_feature;
        }
        if let Some(with_checks) = manifest::with_overflow_checks(&new) {
            let step = "Cargo.toml: tests of a release build find numbers that get too large.";
            steps.push(step.to_owned());
            new = with_checks;
        }
        let new = manifest::with_version(&new, VERSION);
        if new != cargo {
            // The last one, so that a project that is only half done is still an old one.
            files.push(Changed { path: MANIFEST.to_owned(), old: cargo, new });
        }
        let from = version
            .map_or("Lindworm 0.1.3 or before".to_owned(), |version| format!("Lindworm {version}"));
        Upgrade { from, steps, files, changes_lock }
    }

    /// Changes the files, and keeps their old versions for [`undo`].
    ///
    /// # Errors
    ///
    /// If a file cannot be written, or changed since this was planned. Nothing is
    /// changed then.
    pub fn apply(&self, folder: &Folder) -> Result<(), String> {
        for file in &self.files {
            if folder.read(&file.path).ok().as_ref() != Some(&file.old) {
                return Err(format!("{} changed meanwhile. Open the project again.", file.path));
            }
        }
        if self.steps.is_empty() {
            return self.write(folder);
        }
        let cannot_keep = |error: io::Error| format!("Cannot keep the old files: {error}");
        put_aside(folder).map_err(cannot_keep)?;
        let applied = self.keep(folder).map_err(cannot_keep).and_then(|()| {
            if self.changes_lock {
                use_tested_versions(folder.root())
                    .map_err(|error| format!("Cargo.lock: {error}"))?;
            }
            self.write(folder)
        });
        if applied.is_err() {
            take_back(folder);
        }
        let _ = fs::remove_dir_all(folder.path(EARLIER));
        applied
    }

    /// Writes all files, or none if one of them cannot be written.
    fn write(&self, folder: &Folder) -> Result<(), String> {
        for (place, file) in self.files.iter().enumerate() {
            if let Err(error) = folder.write(&file.path, &file.new) {
                for done in &self.files[..place] {
                    let _ = folder.write(&done.path, &done.old);
                }
                return Err(format!("Cannot write {}: {error}", file.path));
            }
        }
        Ok(())
    }

    /// Writes both versions of every file into the working folder. The new one tells
    /// later whether someone changed the file since.
    fn keep(&self, folder: &Folder) -> io::Result<()> {
        for file in &self.files {
            folder.write(&format!("{KEPT}/old/{}", file.path), &file.old)?;
            folder.write(&format!("{KEPT}/new/{}", file.path), &file.new)?;
        }
        if self.changes_lock
            && let Ok(lock) = folder.read(LOCK)
        {
            folder.write(&format!("{KEPT}/old/{LOCK}"), lock)?;
        }
        let paths: Vec<&str> = self.files.iter().map(|file| file.path.as_str()).collect();
        // Without this list, the copy is not complete and does not count.
        folder.write(&format!("{KEPT}/{LIST}"), paths.join("\n"))
    }
}

const MANIFEST: &str = "Cargo.toml";
/// Where the last upgrade keeps the old files.
pub const KEPT: &str = ".lindworm/before-upgrade";
/// Where those of the upgrade before it are, until the new one is done.
const EARLIER: &str = ".lindworm/before-earlier-upgrade";
const LIST: &str = "files";
/// Cargo writes this one again with every build, so that it always differs from what
/// the upgrade made of it. It belongs to the manifest, and goes back with it.
const LOCK: &str = "Cargo.lock";

/// Makes room for the files that the next upgrade keeps.
fn put_aside(folder: &Folder) -> io::Result<()> {
    let (kept, earlier) = (folder.path(KEPT), folder.path(EARLIER));
    if !kept.exists() {
        return Ok(());
    }
    if earlier.exists() {
        fs::remove_dir_all(&earlier)?;
    }
    fs::rename(kept, earlier)
}

/// Leaves everything as it was before an upgrade that did not work out.
fn take_back(folder: &Folder) {
    if let Ok(lock) = folder.read(&format!("{KEPT}/old/{LOCK}")) {
        let _ = folder.write(LOCK, lock);
    }
    let _ = fs::remove_dir_all(folder.path(KEPT));
    let _ = fs::rename(folder.path(EARLIER), folder.path(KEPT));
}

pub fn can_undo(folder: &Folder) -> bool {
    folder.path(KEPT).join(LIST).exists()
}

/// Brings back the files as they were before the last upgrade. Returns those that
/// someone changed since. They stay, and so does the copy of their old version.
///
/// # Errors
///
/// If a file cannot be read or written.
pub fn undo(folder: &Folder) -> Result<Vec<String>, String> {
    let problem = |path: &str, error: io::Error| format!("{path}: {error}");
    let list = format!("{KEPT}/{LIST}");
    let list = folder.read(&list).map_err(|error| problem(&list, error))?;
    let mut changed = Vec::new();
    let mut lock_goes_back = true;
    for path in list.lines() {
        let kept = |version: &str| {
            let kept = format!("{KEPT}/{version}/{path}");
            folder.read(&kept).map_err(|error| problem(&kept, error))
        };
        let (old, new) = (kept("old")?, kept("new")?);
        let now = folder.read(path).map(|now| settled(folder, path, now)).ok();
        if now == Some(settled(folder, path, new)) {
            let old = if path == MANIFEST { with_this_engine(folder, old) } else { old };
            folder.write(path, old).map_err(|error| problem(path, error))?;
            continue;
        }
        lock_goes_back &= path != MANIFEST;
        if now != Some(settled(folder, path, old)) {
            changed.push(path.to_owned());
        }
    }
    let lock = folder.read(&format!("{KEPT}/old/{LOCK}"));
    if let Some(lock) = lock.ok().filter(|_| lock_goes_back) {
        folder.write(LOCK, lock).map_err(|error| problem(LOCK, error))?;
    }
    if changed.is_empty() {
        fs::remove_dir_all(folder.path(KEPT)).map_err(|error| problem(KEPT, error))?;
    }
    Ok(changed)
}

/// The content of a file, to compare it. Every editor writes its version and the path
/// to its engine into the manifest, which must not look like a change by the user.
fn settled(folder: &Folder, path: &str, content: String) -> String {
    if path == MANIFEST {
        manifest::with_version(&with_this_engine(folder, content), VERSION)
    } else {
        content
    }
}

fn with_this_engine(folder: &Folder, cargo: String) -> String {
    folder.with_this_engine(&cargo).unwrap_or(cargo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Builder;
    use crate::trial::Bench;
    use crate::view::Dialog;
    use crate::workspace::Workspace;

    const OLD: &str = "\
[package]
name = \"moth\"
version = \"0.1.0\"

[dependencies]
lindworm = { path = \"where/it/was\" }
";
    const RULES: &str = "// turn the moth\nfn update() {\n    turn(\"turn\");\n    my_turn();\n}\n";
    const LOCKED: &str = "version = 4\n";
    const RENAMED: &[Rename] = &[([0, 1, 2], "turn", "rotate"), ([0, 1, 0], "update", "nonsense")];

    fn old_project(name: &str) -> Bench {
        let bench = Bench::empty(name, "Moth");
        fs::write(bench.root.join("Cargo.toml"), OLD).unwrap();
        fs::write(bench.root.join("src/moth.rs"), RULES).unwrap();
        fs::write(bench.root.join("Cargo.lock"), LOCKED).unwrap();
        bench
    }

    /// The manifest as undoing leaves it. A path to an engine that is not there would
    /// not help.
    fn old_manifest(folder: &Folder) -> String {
        folder.with_this_engine(OLD).unwrap()
    }

    fn upgrade(folder: &Folder, version: &str) -> Upgrade {
        let cargo = folder.read("Cargo.toml").unwrap();
        Upgrade::of(folder, cargo, Some(version.to_owned()), RENAMED)
    }

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(numbers("0.1.10") > numbers("0.1.9"));
        assert_eq!(numbers("0.2.0-beta.1"), [0, 2, 0]);
        assert_eq!(numbers(""), [0; 3]);
        let own = "4294967296.x";
        assert_eq!(numbers(own), [0; 3], "nonsense stops nothing");
    }

    #[test]
    fn a_new_project_needs_no_upgrade() {
        let bench = Bench::empty("upgrade-new", "Moth");
        assert!(matches!(age_of(&bench.workspace.folder), Age::Same));
        assert_eq!(note(&bench.workspace.folder), None);
        assert!(!can_undo(&bench.workspace.folder));
    }

    #[test]
    fn an_upgrade_changes_what_it_says_and_can_be_undone() {
        let bench = old_project("upgrade-undo");
        let folder = &bench.workspace.folder;
        assert!(note(folder).unwrap().contains("0.1.3 or before"));
        let upgrade = upgrade(folder, "0.1.1");
        assert_eq!(upgrade.steps.len(), 3, "{:?}", upgrade.steps);
        assert_eq!(folder.read("src/moth.rs").unwrap(), RULES, "nothing changed yet");

        upgrade.apply(folder).unwrap();
        let rules = folder.read("src/moth.rs").unwrap();
        assert_eq!(rules, RULES.replace("    turn(", "    rotate("), "only the name itself");
        let cargo = folder.read("Cargo.toml").unwrap();
        assert!(cargo.contains("exported = ") && cargo.contains("overflow-checks = true"));
        assert!(matches!(age_of(folder), Age::Same));

        assert_ne!(folder.read(LOCK).unwrap(), LOCKED);
        folder.write(LOCK, "what cargo made of it").unwrap();

        assert!(can_undo(folder));
        assert_eq!(undo(folder).unwrap(), Vec::<String>::new());
        assert_eq!(folder.read("Cargo.toml").unwrap(), old_manifest(folder));
        assert_eq!(folder.read("src/moth.rs").unwrap(), RULES);
        assert_eq!(folder.read(LOCK).unwrap(), LOCKED);
        assert!(!can_undo(folder));
    }

    #[test]
    fn undoing_keeps_what_was_written_since() {
        let bench = old_project("upgrade-since");
        let folder = &bench.workspace.folder;
        upgrade(folder, "0.1.1").apply(folder).unwrap();
        folder.write("src/moth.rs", "// all new\n").unwrap();
        assert_eq!(undo(folder).unwrap(), ["src/moth.rs"]);
        assert_eq!(folder.read("src/moth.rs").unwrap(), "// all new\n");
        assert_eq!(folder.read("Cargo.toml").unwrap(), old_manifest(folder));
        assert_eq!(folder.read(&format!("{KEPT}/old/src/moth.rs")).unwrap(), RULES);
        folder.write(LOCK, "of the old manifest").unwrap();
        assert_eq!(undo(folder).unwrap(), ["src/moth.rs"]);
        assert_eq!(folder.read(LOCK).unwrap(), "of the old manifest", "it went back already");
    }

    #[test]
    fn the_lock_file_stays_with_a_changed_manifest() {
        let bench = old_project("upgrade-lock");
        let folder = &bench.workspace.folder;
        upgrade(folder, "0.1.1").apply(folder).unwrap();
        let own = folder.read("Cargo.toml").unwrap() + "\n[dependencies.rope]\nversion = \"1\"\n";
        folder.write("Cargo.toml", &own).unwrap();
        folder.write(LOCK, "with rope").unwrap();
        assert_eq!(undo(folder).unwrap(), ["Cargo.toml"]);
        assert_eq!(folder.read("Cargo.toml").unwrap(), own);
        assert_eq!(folder.read(LOCK).unwrap(), "with rope");
        assert_eq!(folder.read("src/moth.rs").unwrap(), RULES);
    }

    #[test]
    fn the_lock_file_only_changes_if_the_user_was_told() {
        let bench = old_project("upgrade-told");
        let folder = &bench.workspace.folder;
        // As an export with 0.1.3 leaves it.
        let exported = manifest::with_export_feature(OLD).unwrap();
        folder.write("Cargo.toml", exported).unwrap();
        let upgrade = upgrade(folder, "0.1.3");
        assert!(!upgrade.steps.is_empty());
        assert!(!upgrade.steps.concat().contains(LOCK));
        upgrade.apply(folder).unwrap();
        assert_eq!(folder.read(LOCK).unwrap(), LOCKED);
        folder.write(LOCK, "of a build since then").unwrap();
        assert_eq!(undo(folder).unwrap(), Vec::<String>::new());
        assert_eq!(folder.read(LOCK).unwrap(), "of a build since then");
    }

    #[test]
    fn a_newer_editor_in_another_place_can_undo_it_too() {
        let bench = old_project("upgrade-moved");
        let folder = &bench.workspace.folder;
        upgrade(folder, "0.1.1").apply(folder).unwrap();
        let cargo = folder.read("Cargo.toml").unwrap();
        let moved = manifest::with_version(&cargo, "999.0.0").replace("where/it/was", "elsewhere");
        assert_ne!(moved, cargo);
        folder.write("Cargo.toml", moved).unwrap();
        assert_eq!(undo(folder).unwrap(), Vec::<String>::new());
        assert_eq!(folder.read("Cargo.toml").unwrap(), old_manifest(folder));
    }

    #[test]
    fn an_upgrade_that_fails_changes_nothing() {
        let bench = old_project("upgrade-fails");
        let folder = &bench.workspace.folder;
        folder.write(&format!("{KEPT}/{LIST}"), "of an earlier upgrade").unwrap();
        let manifest = bench.root.join("Cargo.toml");
        let writable = fs::metadata(&manifest).unwrap().permissions();
        let mut locked = writable.clone();
        locked.set_readonly(true);
        fs::set_permissions(&manifest, locked).unwrap();
        let failed = upgrade(folder, "0.1.1").apply(folder);
        // Windows does not delete it otherwise.
        fs::set_permissions(&manifest, writable).unwrap();
        assert!(failed.unwrap_err().contains("Cargo.toml"));
        assert_eq!(folder.read("Cargo.toml").unwrap(), OLD);
        assert_eq!(folder.read("src/moth.rs").unwrap(), RULES);
        assert_eq!(folder.read(LOCK).unwrap(), LOCKED);
        let kept = folder.read(&format!("{KEPT}/{LIST}")).unwrap();
        assert_eq!(kept, "of an earlier upgrade");
        assert!(!folder.path(EARLIER).exists());
    }

    #[test]
    fn a_file_that_changed_meanwhile_stops_the_upgrade() {
        let bench = old_project("upgrade-meanwhile");
        let folder = &bench.workspace.folder;
        let upgrade = upgrade(folder, "0.1.1");
        folder.write("src/moth.rs", "// all new\n").unwrap();
        assert!(upgrade.apply(folder).unwrap_err().contains("src/moth.rs"));
        assert_eq!(folder.read("Cargo.toml").unwrap(), OLD);
        assert!(!can_undo(folder));
    }

    #[test]
    fn a_newer_project_is_noticed() {
        let bench = Bench::empty("upgrade-newer", "Moth");
        let folder = &bench.workspace.folder;
        let cargo = folder.read("Cargo.toml").unwrap();
        folder.write("Cargo.toml", manifest::with_version(&cargo, "999.0.0")).unwrap();
        assert!(matches!(age_of(folder), Age::Newer(version) if version == "999.0.0"));
        assert!(note(folder).unwrap().contains("999.0.0"));
    }

    /// Opens the project again, and returns what is asked.
    fn open_again(mut bench: Bench) -> (Bench, Option<Dialog>) {
        let (elsewhere, root) = (bench.root.with_extension("other"), bench.root.clone());
        Folder::create(&elsewhere, "Other").unwrap();
        // The lock of a project goes with its workspace.
        bench.workspace = Workspace::open_with(&elsewhere, Builder::idle).unwrap();
        bench.workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        fs::remove_dir_all(elsewhere).unwrap();
        let asked = bench.workspace.view.dialogs.take();
        (bench, asked)
    }

    #[test]
    fn opening_an_old_project_asks_before_it_changes_something() {
        let (mut bench, asked) = open_again(old_project("upgrade-asks"));
        let Some(Dialog::Upgrade(upgrade)) = asked else { panic!("nothing was asked") };
        let before = bench.workspace.folder.read("Cargo.toml").unwrap();
        assert_eq!(before.lines().count(), OLD.lines().count(), "only the path is corrected");
        bench.workspace.upgrade(&upgrade);
        let (mut bench, asked) = open_again(bench);
        assert!(asked.is_none(), "it is upgraded");
        bench.workspace.undo_upgrade();
        assert_eq!(bench.workspace.folder.read("Cargo.toml").unwrap(), before);
        let (_bench, asked) = open_again(bench);
        assert!(matches!(asked, Some(Dialog::Upgrade(_))), "it is an old one again");
    }

    #[test]
    fn a_version_that_changes_nothing_is_not_asked_about() {
        let bench = Bench::empty("upgrade-quiet", "Moth");
        let cargo = bench.workspace.folder.read("Cargo.toml").unwrap();
        let old = manifest::with_version(&cargo, "0.0.1");
        bench.workspace.folder.write("Cargo.toml", old).unwrap();
        let (bench, asked) = open_again(bench);
        assert!(asked.is_none());
        assert_eq!(bench.workspace.folder.read("Cargo.toml").unwrap(), cargo);
        assert!(!can_undo(&bench.workspace.folder));
    }

    #[test]
    fn what_is_gone_is_explained() {
        for vector in ["`Vec2`", "`lindworm::Vec2`"] {
            let problem = format!("no method named `clamp_length` found for struct {vector}");
            assert!(explanation(&problem).unwrap().contains("normalized_or"));
        }
        assert!(explanation("unresolved import `lindworm::Input`").unwrap().contains("to_bits"));
        assert_eq!(explanation("no method named `clamp_length` found for struct `Rope`"), None);
        let taken = explanation("field `lifetime` is already declared");
        assert!(taken.unwrap().contains("another one"));
        assert_eq!(explanation("field `moth` is already declared"), None);
        assert!(explanation("field `tiles` is already declared").is_some());
        let taken = explanation("duplicate definitions with name `set_tile`");
        assert!(taken.unwrap().contains("another one"));
        assert_eq!(explanation("duplicate definitions with name `fly`"), None);
    }
}
