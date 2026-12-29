use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use lindworm_document::{Document, Files, Paths};

use super::FileEntry;
use super::export::correct_versions;
use super::files;
use super::listing::{Listed, Listing};
use crate::names;

const CARGO: &str = include_str!("../../template/Cargo.toml");
const LINTS: &str = include_str!("../../template/clippy.toml");
const MAIN: &str = include_str!("../../template/main.rs");
const EMPTY_SCENE: &str = include_str!("../../template/main.scene");
/// Far things rest in a new game. Older games have no such line, and go on as before.
const NEW_SETTINGS: &str = "lindworm-game 1\n\nfar Rests\n";
const IGNORED: &str = include_str!("../../template/gitignore");

/// The scene that every game starts with.
pub const SCENE_FILE: &str = "scenes/main.scene";
/// The folder with runs that tests repeat.
pub const RUNS: &str = "runs";
/// The folder with a file for each scene.
pub const SCENES: &str = "scenes";
/// The folder with a file for each picture that has frames.
pub const ANIMATIONS: &str = "animations";
/// The folder with a file for each table of data.
pub const TABLES: &str = "tables";
pub const LANGUAGES: &str = "languages";
/// The file with the actions of the player, and the keys for them.
pub const ACTIONS: &str = "input.actions";
/// The file with what the maker of the game chose for all of it.
pub const GAME_SETTINGS: &str = "game.settings";
/// The list of everything that a game is made of.
pub const MAIN_FILE: &str = "src/main.rs";

/// A module that `main.rs` names.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OwnCode {
    pub module: String,
    /// Relative to `src`.
    pub file: String,
    pub exists: bool,
    pub components: Vec<String>,
    /// The tables of data whose rows it describes.
    pub tables: Vec<String>,
}

/// When a file was changed last, and how large it is.
pub type Stamp = (Option<SystemTime>, u64);

/// What is on the disk, gathered in one go, which can be done on a thread of its own.
pub struct OnDisk {
    pub files: Vec<FileEntry>,
    /// Those of all files, by their paths.
    pub stamps: HashMap<String, Stamp>,
    pub code_files: Vec<String>,
    pub own_code: Vec<OwnCode>,
}

/// The folder of a game.
#[derive(Clone, Debug)]
pub struct Folder {
    root: PathBuf,
}

/// Whether this folder, in the folder `folder`, has the region files of a level.
fn is_regions(folder: &str, name: &str) -> bool {
    let is_in_scenes = folder == "scenes" || folder.starts_with("scenes/");
    is_in_scenes && name.ends_with(".regions")
}

impl Folder {
    /// Makes a new project without any objects or components.
    pub fn create(root: &Path, name: &str) -> Result<Folder, String> {
        let package = names::package(name)?;
        let is_empty = fs::read_dir(root).map_or(true, |mut entries| entries.next().is_none());
        if !is_empty {
            return Err(format!("{} already exists and is not empty.", root.display()));
        }
        let engine = engine_crate("lindworm")?;
        let folder = Folder { root: root.to_owned() };
        let cargo = CARGO
            .replace("{name}", &package)
            .replace("{engine}", &engine)
            .replace("{version}", env!("CARGO_PKG_VERSION"));
        let files = [
            ("Cargo.toml", cargo.as_str()),
            ("clippy.toml", LINTS),
            (MAIN_FILE, MAIN),
            (SCENE_FILE, EMPTY_SCENE),
            (GAME_SETTINGS, NEW_SETTINGS),
            (".gitignore", IGNORED),
        ];
        for (path, content) in files {
            folder.write(path, content).map_err(|error| format!("Cannot write {path}: {error}"))?;
        }
        folder.share_versions();
        Ok(folder)
    }

    pub fn open(root: &Path) -> Result<Folder, String> {
        let root =
            std::path::absolute(root).map_err(|error| format!("{}: {error}", root.display()))?;
        let folder = Folder { root };
        let cargo = folder.read("Cargo.toml").map_err(|error| match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => not_a_project(&folder.root),
            _ => cargo_problem("read", &folder.root, &error),
        })?;
        let correct = folder.with_this_engine(&cargo)?;
        if !folder.path(SCENE_FILE).exists() {
            return Err(not_a_project(&folder.root));
        }
        if correct != cargo {
            let written = folder.write("Cargo.toml", &correct);
            written.map_err(|error| cargo_problem("write", &folder.root, &error))?;
        }
        folder.share_versions();
        Ok(folder)
    }

    /// A manifest with the path to the engine of this editor.
    ///
    /// # Errors
    ///
    /// If it does not use the engine, or the source of the engine is missing.
    pub fn with_this_engine(&self, cargo: &str) -> Result<String, String> {
        with_engine_crate(&self.root, cargo, "lindworm")?.ok_or_else(|| not_a_project(&self.root))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The name for people.
    pub fn name(&self) -> String {
        names::title(&self.root.file_name().unwrap_or_default().to_string_lossy())
    }

    /// The name for cargo, which is also that of the program.
    pub fn package(&self) -> String {
        let cargo = self.read("Cargo.toml").unwrap_or_default();
        package_of(&cargo).unwrap_or_else(|| "game".to_owned())
    }

    /// Everything in the project that is edited without code.
    ///
    /// # Errors
    ///
    /// Like [`Files::open`].
    pub fn open_files(&self) -> Result<(Files, Document), String> {
        Files::open(Paths {
            scenes: self.path(SCENES),
            animations: self.path(ANIMATIONS),
            tables: self.path(TABLES),
            languages: self.path(LANGUAGES),
            actions: self.path(ACTIONS),
            game: self.path(GAME_SETTINGS),
        })
    }

    /// What the editor makes and keeps for itself: built programs, saved runs, marks,
    /// work that is not saved yet, and the lock. Deleting it loses the runs, the
    /// marks and the unsaved work, and must not happen while the editor is open.
    pub fn working_folder(&self) -> PathBuf {
        Folder::working_folder_in(&self.root)
    }

    /// Like [`Folder::working_folder`], for a project that is not open yet.
    pub fn working_folder_in(root: &Path) -> PathBuf {
        root.join(".lindworm")
    }

    /// Where something in the project is.
    pub fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    pub fn code_path(&self, file: &str) -> PathBuf {
        self.root.join("src").join(file)
    }

    /// Everything in the project that is worth showing. What is in a folder
    /// follows right after it.
    pub fn files(&self) -> Vec<FileEntry> {
        let mut entries = Vec::new();
        self.add_files("", &mut Vec::new(), &mut entries, &mut HashMap::new());
        entries
    }

    /// Looks at everything on the disk that the editor shows.
    pub fn look(&self) -> OnDisk {
        let (mut files, mut stamps) = (Vec::new(), HashMap::new());
        self.add_files("", &mut Vec::new(), &mut files, &mut stamps);
        OnDisk { files, stamps, code_files: self.code_files(), own_code: self.own_code() }
    }

    /// `inside` has the folders that are being listed, without any links.
    fn add_files(
        &self,
        folder: &str,
        inside: &mut Vec<PathBuf>,
        entries: &mut Vec<FileEntry>,
        stamps: &mut HashMap<String, Stamp>,
    ) {
        const HIDDEN: [&str; 3] = ["target", "Cargo.lock", "exports"];
        let Ok(real) = self.path(folder).canonicalize() else { return };
        // A link can lead back to a folder around this one, which would never end.
        if inside.iter().any(|around| around.starts_with(&real)) {
            return;
        }
        inside.push(real);
        let found = fs::read_dir(self.path(folder)).into_iter().flatten().flatten();
        let mut found: Vec<(bool, String, Option<Stamp>)> = found
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let is_hidden =
                    name.starts_with('.') || folder.is_empty() && HIDDEN.contains(&name.as_str());
                if is_hidden {
                    return None;
                }
                // A link is what it leads to.
                let mut data = entry.metadata();
                if data.as_ref().is_ok_and(|data| data.is_symlink()) {
                    data = fs::metadata(entry.path());
                }
                let is_folder = data.as_ref().is_ok_and(fs::Metadata::is_dir);
                let stamp = data.ok().map(|data| (data.modified().ok(), data.len()));
                Some((is_folder, name, stamp))
            })
            // The regions of a level are a part of it, and can be thousands of files.
            .filter(|(is_folder, name, _)| !(*is_folder && is_regions(folder, name)))
            .collect();
        // Folders come first.
        found.sort_by_cached_key(|(is_folder, name, _)| {
            (!is_folder, name.to_lowercase(), name.clone())
        });
        for (is_folder, name, stamp) in found {
            let path = files::join(folder, &name);
            entries.push(FileEntry { path: path.clone(), is_folder });
            if is_folder {
                self.add_files(&path, inside, entries, stamps);
            } else if let Some(stamp) = stamp {
                stamps.insert(path, stamp);
            }
        }
        inside.pop();
    }

    /// Every file in `src`, relative to it, in alphabetical order. The code can
    /// include any of them.
    pub fn source_files(&self) -> Vec<String> {
        let mut entries = Vec::new();
        self.add_files("src", &mut Vec::new(), &mut entries, &mut HashMap::new());
        let files = entries.iter().filter(|entry| !entry.is_folder);
        let mut found: Vec<String> =
            files.filter_map(|entry| entry.path.strip_prefix("src/")).map(str::to_owned).collect();
        found.sort();
        found
    }

    /// The code files relative to `src`, in alphabetical order.
    pub fn code_files(&self) -> Vec<String> {
        let mut code = self.source_files();
        code.retain(|path| path.ends_with(".rs"));
        code
    }

    /// The code that `main.rs` uses.
    pub fn own_code(&self) -> Vec<OwnCode> {
        let listing = Listing::new(&self.read(MAIN_FILE).unwrap_or_default());
        let (components, tables) = (listing.components(), listing.tables());
        let own_code = listing.modules().into_iter().map(|module| {
            let file = module.file.unwrap_or_else(|| {
                let in_folder = format!("{}/mod.rs", module.name);
                let is_there = self.code_path(&in_folder).exists();
                if is_there { in_folder } else { format!("{}.rs", module.name) }
            });
            let from_it = |all: &[Listed]| {
                let listed = all.iter().filter(|listed| listed.module == module.name);
                listed.map(|listed| listed.name.clone()).collect()
            };
            OwnCode {
                components: from_it(&components),
                tables: from_it(&tables),
                exists: self.code_path(&file).exists(),
                file,
                module: module.name,
            }
        });
        own_code.collect()
    }

    pub fn read(&self, path: &str) -> io::Result<String> {
        fs::read_to_string(self.root.join(path))
    }

    /// Writes a file in one step, and makes its folder if that is not there.
    pub fn write(&self, path: &str, content: impl AsRef<[u8]>) -> io::Result<()> {
        lindworm_document::write_file(&self.root.join(path), content.as_ref())
    }

    /// Uses the versions of other packages that the engine was tested with. They
    /// are on this computer already, so that a new project builds offline. The engine
    /// asks for an exact version of some, so that a project with others does not build.
    fn share_versions(&self) {
        let target = self.root.join("Cargo.lock");
        if target.exists() {
            // If the file cannot be used, cargo says why.
            let _ = correct_versions(self);
            return;
        }
        // A copy that stops halfway must not be taken for the file. Without it, cargo
        // looks for the newest versions itself.
        let unfinished = self.root.join("Cargo.lock.new");
        if fs::copy(engine_root().join("Cargo.lock"), &unfinished).is_ok() {
            let _ = fs::rename(unfinished, target);
        }
    }
}

/// Says which file could not be read or written.
fn cargo_problem(what: &str, root: &Path, error: &io::Error) -> String {
    format!("Cannot {what} {}: {error}", root.join("Cargo.toml").display())
}

fn not_a_project(root: &Path) -> String {
    format!("{} is not a Lindworm project.", root.display())
}

/// Where the source of the engine is. A downloaded editor has it next to itself.
pub(super) fn engine_root() -> PathBuf {
    let program = std::env::current_exe().and_then(fs::canonicalize).unwrap_or_default();
    let next_to_it = program.with_file_name("engine");
    if next_to_it.join("crates/lindworm/Cargo.toml").exists() {
        return next_to_it;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Where the pages about making games are, with `/` on every system.
pub fn manual() -> String {
    let folder = engine_root().join("docs/manual");
    written(&folder.canonicalize().unwrap_or(folder))
}

/// The name of the package that a `Cargo.toml` is about.
pub fn package_of(cargo: &str) -> Option<String> {
    let mut in_package = false;
    for line in cargo.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        // Only what is in quotes, as a comment may follow.
        let Some(value) = value.split(['"', '\'']).nth(1) else { continue };
        if key.trim() == "name" {
            return Some(value.to_owned());
        }
    }
    None
}

/// The `Cargo.toml` of the package in `root`, with the path to this crate of the engine.
/// Returns nothing if it does not use the crate.
///
/// # Errors
///
/// If the source of the engine is missing.
pub fn with_engine_crate(root: &Path, cargo: &str, name: &str) -> Result<Option<String>, String> {
    let engine = engine_crate(name)?;
    // Someone may have written it in another way, such as `../../crates/lindworm`.
    let is_engine = |path: &str| {
        let path = root.join(path).canonicalize();
        path.is_ok_and(|path| written(&path) == engine)
    };
    Ok(with_path(cargo, name, &engine, is_engine))
}

/// Where a crate is in the source of the engine, the way `Cargo.toml` needs it.
pub fn engine_crate(name: &str) -> Result<String, String> {
    let path = engine_root().join("crates").join(name);
    let path = path.canonicalize().map_err(|_| {
        format!("The source of the engine is missing. It was at {}.", path.display())
    })?;
    Ok(written(&path))
}

/// A path the way `Cargo.toml` needs it.
pub fn written(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    // What Windows puts in front of long paths, which cargo does not accept.
    path.trim_start_matches("//?/").to_owned()
}

/// Points a `Cargo.toml` to a crate of the engine. Returns nothing if it does not use it.
/// `is_engine` tells whether a path already leads there.
fn with_path(
    cargo: &str,
    name: &str,
    engine: &str,
    is_engine: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut found = false;
    let mut correct = String::new();
    // Before the first header, a line may be a dependency, as in the tests.
    let mut in_dependencies = true;
    for line in cargo.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            let section =
                trimmed.trim_start_matches('[').split(']').next().unwrap_or("").trim();
            in_dependencies = section.ends_with("dependencies");
            correct.push_str(line);
            continue;
        }
        if !in_dependencies {
            correct.push_str(line);
            continue;
        }
        let names_engine = line.split_once('=').is_some_and(|(key, _)| key.trim() == name);
        found |= names_engine;
        let path = line.split_once("path = \"").and_then(|(_, path)| path.split_once('"'));
        match path {
            _ if !names_engine => correct.push_str(line),
            Some((path, _)) if is_engine(path) => correct.push_str(line),
            // Only the path changes, so that what else was written there stays.
            Some((path, _)) => {
                let (old, new) = (format!("path = \"{path}\""), format!("path = \"{engine}\""));
                correct.push_str(&line.replacen(&old, &new, 1));
            }
            None => {
                let end = &line[line.trim_end().len()..];
                correct.push_str(&format!("{name} = {{ path = \"{engine}\" }}{end}"));
            }
        }
    }
    found.then_some(correct)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_path_is_corrected() {
        let cargo = CARGO.replace("{engine}", "/old/place");
        let correct = with_path(&cargo, "lindworm", "/new/place", |_| false).unwrap();
        assert!(correct.contains("lindworm = { path = \"/new/place\" }\n"));
        assert!(!correct.contains("/old/place"));
        assert_eq!(correct.lines().count(), cargo.lines().count());
        let is_engine = |path: &str| path == "/old/place";
        assert_eq!(with_path(&cargo, "lindworm", "/new/place", is_engine), Some(cargo));
        let other = "[package]\nname = \"other\"\n";
        assert_eq!(with_path(other, "lindworm", "/new/place", is_engine), None);

        let own = "lindworm = { path = \"/old\", features = [\"window\"] } # mine\r\n";
        let moved = with_path(own, "lindworm", "/new", |_| false).unwrap();
        assert_eq!(moved, own.replace("/old", "/new"));
        let registry = with_path("lindworm = \"0.1\"\r\n", "lindworm", "/new", |_| false);
        assert_eq!(registry.as_deref(), Some("lindworm = { path = \"/new\" }\r\n"));
    }

    fn project(name: &str) -> (PathBuf, Folder) {
        let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = Folder::create(&root, "Moth").unwrap();
        (root, folder)
    }

    /// 0.1.5 had an older `wasm-bindgen`, and its projects did not build with 0.1.6.
    #[test]
    fn a_project_with_older_libraries_gets_the_tested_ones() {
        const LOCKED: &str = "\
version = 4

[[package]]
name = \"own\"
version = \"2.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
";
        const OLDER: &str = "
[[package]]
name = \"wasm-bindgen\"
version = \"0.2.1\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
";
        let (root, folder) = project("versions");
        folder.write("Cargo.lock", LOCKED).unwrap();
        Folder::open(&root).unwrap();
        assert_eq!(folder.read("Cargo.lock").unwrap(), LOCKED, "nothing is older");

        folder.write("Cargo.lock", format!("{LOCKED}{OLDER}")).unwrap();
        Folder::open(&root).unwrap();
        let locked = folder.read("Cargo.lock").unwrap();
        assert!(locked.contains("name = \"own\"\nversion = \"2.0.0\"\n"), "{locked}");
        assert!(locked.contains("name = \"wasm-bindgen\"\n"), "{locked}");
        let older = "name = \"wasm-bindgen\"\nversion = \"0.2.1\"\n";
        assert!(!locked.contains(older), "{locked}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_package_name_ends_at_its_quote() {
        let (root, folder) = project("package");
        folder.write("Cargo.toml", "[package]\nname = \"moth\" # mine\n").unwrap();
        assert_eq!(folder.package(), "moth");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn a_link_to_a_folder_around_it_is_not_followed() {
        let (root, folder) = project("links");
        folder.write("art/a.png", "").unwrap();
        std::os::unix::fs::symlink("..", folder.path("art/back")).unwrap();
        std::os::unix::fs::symlink("art", folder.path("same")).unwrap();
        let listed: Vec<String> = folder.files().into_iter().map(|entry| entry.path).collect();
        assert!(
            listed.contains(&"art/back".to_owned()) && listed.contains(&"same/a.png".to_owned())
        );
        assert!(!listed.iter().any(|path| path.contains("back/")), "{listed:?}");
        fs::remove_dir_all(root).unwrap();
    }
}
