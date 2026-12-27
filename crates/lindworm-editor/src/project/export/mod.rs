//! Makes programs that run without the editor.

mod about;
mod licenses;
mod lock;
mod resources;
mod toolchain;
mod web;
mod windows;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

use about::About;
use toolchain::Toolchain;

use super::builder::{Problem, read_output};
use super::folder::engine_root;
use super::{
    ACTIONS, ANIMATIONS, FileEntry, Folder, GAME_SETTINGS, LANGUAGES, MAIN_FILE, SCENES, TABLES,
    files, manifest,
};
use crate::assets::Asset;
use crate::job::{self, Job, Message, Remote};
use crate::programs;
use lindworm_world::Scene;

/// How `main` starts a game that also runs without the editor.
const START: &str = "lindworm::run!(World, \"../scenes/main.scene\")";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    Linux,
    Windows,
    Web,
}

impl Platform {
    /// What this computer can export for, starting with itself.
    pub fn all() -> &'static [Platform] {
        if cfg!(windows) {
            &[Platform::Windows, Platform::Web]
        } else {
            &[Platform::Linux, Platform::Windows, Platform::Web]
        }
    }

    pub fn is_here(self) -> bool {
        self == Platform::all()[0]
    }

    pub fn name(self) -> &'static str {
        match self {
            Platform::Linux => "Linux",
            Platform::Windows => "Windows",
            Platform::Web => "Web",
        }
    }

    /// Where its exports go, inside of `exports`.
    pub fn folder(self) -> &'static str {
        match self {
            Platform::Linux => "linux",
            Platform::Windows => "windows",
            Platform::Web => "web",
        }
    }
}

struct Running {
    platform: Platform,
    /// Whether it is for development, so that the two kinds are told apart.
    development: bool,
    since: Instant,
    step: String,
    remote: Remote,
}

/// Exports one platform after the other, while the user can go on working.
pub struct Exporter {
    folder: Folder,
    running: Option<Running>,
    /// With whether each of them is for development.
    waiting: Vec<(Platform, bool)>,
    /// With whether each was for development.
    failed: Vec<(Platform, bool, String)>,
    /// Makes exports for whoever works on the game, in which F3 shows how long it takes.
    /// They go to a folder of their own, so that none of them is handed to players.
    pub development: bool,
}

impl Exporter {
    pub fn new(folder: Folder) -> Exporter {
        let (waiting, failed) = (Vec::new(), Vec::new());
        Exporter { folder, running: None, waiting, failed, development: false }
    }

    /// Exports what is saved, as soon as nothing else is being exported.
    ///
    /// # Errors
    ///
    /// If the game cannot start without the editor.
    pub fn start(&mut self, platform: Platform) -> Result<(), String> {
        make_independent(&self.folder)?;
        let development = self.development;
        self.failed.retain(|(other, kind, _)| *other != platform || *kind != development);
        // Asking for the other kind while one runs queues it, instead of doing nothing.
        if self.asked(platform, development) {
            return Ok(());
        }
        self.waiting.push((platform, development));
        self.start_next();
        Ok(())
    }

    /// Whether this kind of export for the platform was already asked for, running or waiting.
    fn asked(&self, platform: Platform, development: bool) -> bool {
        let running = self.running.as_ref().is_some_and(|running| {
            running.platform == platform && running.development == development
        });
        running
            || self.waiting.iter().any(|(other, kind)| *other == platform && *kind == development)
    }

    fn start_next(&mut self) {
        if self.running.is_some() || self.waiting.is_empty() {
            return;
        }
        let (platform, development) = self.waiting.remove(0);
        let folder = self.folder.clone();
        let remote = job::start(move |job| export(&folder, (platform, development), job));
        let step = "Starting".to_owned();
        let since = Instant::now();
        self.running = Some(Running { platform, development, since, step, remote });
    }

    pub fn stop(&mut self, platform: Platform) {
        self.waiting.retain(|(other, _)| *other != platform);
        self.running.take_if(|running| running.platform == platform);
        self.start_next();
    }

    /// Call it every frame. Tells when an export ended, and what went wrong.
    pub fn update(&mut self) -> Option<(Platform, Result<(), String>)> {
        let running = self.running.as_mut()?;
        while let Some(message) = running.remote.next() {
            match message {
                Message::Step(step) => running.step = step,
                Message::Done(result) => {
                    let (platform, development) = (running.platform, running.development);
                    self.failed.extend(
                        result.clone().err().map(|problem| (platform, development, problem)),
                    );
                    self.running = None;
                    self.start_next();
                    return Some((platform, result));
                }
            }
        }
        None
    }

    pub fn is_waiting(&self, platform: Platform) -> bool {
        self.waiting.iter().any(|(other, _)| *other == platform)
    }

    /// What is being exported, what it is doing, and for how long already.
    pub fn progress(&self) -> Option<(Platform, &str, Duration)> {
        let running = self.running.as_ref()?;
        Some((running.platform, &running.step, running.since.elapsed()))
    }

    /// What went wrong with this kind of export for the platform, if it did.
    pub fn problem(&self, platform: Platform, development: bool) -> Option<&str> {
        self.failed
            .iter()
            .find(|(other, kind, _)| *other == platform && *kind == development)
            .map(|(_, _, text)| text.as_str())
    }

    /// The exported game, and when it was made, of the kind that `development` is set to.
    pub fn exported(&self, platform: Platform) -> Option<(PathBuf, SystemTime)> {
        let path = goal(&self.folder, (platform, self.development));
        let changed = fs::metadata(&path).and_then(|data| data.modified()).ok()?;
        Some((path, changed))
    }
}

/// The program or page that an export makes.
fn goal(folder: &Folder, (platform, development): (Platform, bool)) -> PathBuf {
    let name = match platform {
        Platform::Linux => folder.package(),
        Platform::Windows => format!("{}.exe", folder.package()),
        Platform::Web => "index.html".to_owned(),
    };
    let mut place = folder.path("exports");
    if development {
        place.push("dev");
    }
    place.join(platform.folder()).join(name)
}

/// The licenses of everything that the editor for this computer contains.
pub fn licenses_of_editor() -> Result<String, String> {
    let job = Job::unwatched();
    let toolchain = Toolchain::find(&engine_root(), &job)?;
    licenses::of_editor(&toolchain.host, &job)
}

/// Makes sure that the game can start without the editor, and gives its manifest
/// the feature that an export turns on.
fn make_independent(folder: &Folder) -> Result<(), String> {
    let main = folder.read(MAIN_FILE).map_err(|error| format!("{MAIN_FILE}: {error}"))?;
    if !main.contains("lindworm::run!") {
        return Err(format!("{MAIN_FILE} has to start the game with {START}."));
    }
    let cannot = |error: io::Error| format!("Cargo.toml: {error}");
    let cargo = folder.read("Cargo.toml").map_err(cannot)?;
    match manifest::with_export_feature(&cargo) {
        Some(new) => folder.write("Cargo.toml", &new).map_err(cannot),
        None => Ok(()),
    }
}

fn export(folder: &Folder, wanted: (Platform, bool), job: &Job) -> Result<(), String> {
    let (platform, _) = wanted;
    let about = About::read(folder)?;
    let toolchain = Toolchain::find(folder.root(), job)?;
    let target = match platform {
        Platform::Windows if !cfg!(windows) => windows::TARGET,
        Platform::Web => web::TARGET,
        _ => &toolchain.host,
    };
    toolchain.add_target(target, platform.name(), job)?;
    let program = compile(folder, wanted, &about, (&toolchain, target), job)?;
    job.say("Writing the files");
    write_files(folder, wanted, &about, (&program, target), job)
}

/// Makes the package in a folder use the versions of libraries that the engine was tested
/// with.
pub fn use_tested_versions(package: &Path) -> io::Result<()> {
    lock::use_tested_versions(package, &engine_root())
}

/// The same for a project that is opened, if it has other versions of them.
pub fn correct_versions(folder: &Folder) -> io::Result<()> {
    lock::correct_versions(folder.root(), &engine_root())
}

/// Builds the program that an export is made of.
fn compile(
    folder: &Folder,
    (platform, development): (Platform, bool),
    about: &About,
    (toolchain, target): (&Toolchain, &str),
    job: &Job,
) -> Result<PathBuf, String> {
    use_tested_versions(folder.root()).map_err(|error| format!("Cargo.lock: {error}"))?;
    let mut cargo = programs::command("cargo");
    // Each in a folder of its own, so that neither throws away what the other one built.
    let (built_in, features) = match development {
        true => ("export-dev", "exported,lindworm/dev"),
        false => ("export", "exported"),
    };
    cargo.current_dir(folder.root());
    cargo.env("CARGO_TARGET_DIR", folder.working_folder().join(built_in));
    cargo.args(["build", "--release", "--features", features, "--target", target]);
    cargo.args(["--message-format=json", "--color=never"]);
    let mut stamp = file_stamp(&folder.files());
    // Integer overflow in game rules is a bug, in exported games too.
    cargo.env("CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS", "true");
    cargo.env("CARGO_PROFILE_RELEASE_LTO", "thin");
    // For the web, this happens later. What it takes away is needed until then.
    let strip = if platform == Platform::Web { "none" } else { "symbols" };
    cargo.env("CARGO_PROFILE_RELEASE_STRIP", strip);
    if platform == Platform::Windows {
        let name = format!("{}.exe", folder.package());
        let resources = windows::write_resources(&folder.working_folder(), about, &name)?;
        // Cargo does not look at this file, and would not link the game again.
        stamp.push_str(&format!("-{}", hash_of(&resources)));
        windows::prepare(&mut cargo, toolchain, &folder.working_folder(), job)?;
    }
    cargo.env("LINDWORM_FILES", stamp);
    let finished = read_output(&job.run(&mut cargo)?);
    finished.program.ok_or_else(|| first_error(&finished.problems))
}

/// Why the build failed, in the words of the compiler.
pub fn first_error(problems: &[Problem]) -> String {
    let Some(error) = problems.iter().find(|problem| problem.is_error) else {
        return "cargo made no program.".to_owned();
    };
    let place = error.place.as_ref();
    let place = place.map(|(file, line, _)| format!(" ({file}, line {line})"));
    let details = error.details.join("\n");
    format!("{}{}\n{details}", error.text, place.unwrap_or_default()).trim().to_owned()
}

/// Puts the game and its licenses into its folder in `exports`.
fn write_files(
    folder: &Folder,
    wanted: (Platform, bool),
    about: &About,
    (program, target): (&Path, &str),
    job: &Job,
) -> Result<(), String> {
    let (platform, _) = wanted;
    let goal = goal(folder, wanted);
    let exports = folder.path("exports");
    let place = goal.parent().unwrap_or(&exports);
    let cannot_write = |error: io::Error| format!("Cannot write to {}: {error}", place.display());
    fs::create_dir_all(place).map_err(cannot_write)?;
    // They are large, and can be made again at any time.
    fs::write(exports.join(".gitignore"), "*\n").map_err(cannot_write)?;
    let licenses = licenses::of_game(folder, target, job)?;
    fs::write(place.join("Licenses.txt"), licenses).map_err(cannot_write)?;
    let land = land(folder)?;
    if platform == Platform::Web {
        let page = web::page(program, about, &land.unwrap_or_default())?;
        return replace(&goal, |new| fs::write(new, &page)).map_err(cannot_write);
    }
    let beside = place.join(format!("{}.land", folder.package()));
    match land {
        Some(land) => replace(&beside, |new| fs::write(new, &land)).map_err(cannot_write)?,
        // One of an earlier export must not stay.
        None if beside.is_file() => fs::remove_file(&beside).map_err(cannot_write)?,
        None => {}
    }
    replace(&goal, |new| fs::copy(program, new).map(drop)).map_err(cannot_write)
}

/// The regions of all levels in one, if the game has any level that is loaded in them.
fn land(folder: &Folder) -> Result<Option<Vec<u8>>, String> {
    let scenes = folder.path("scenes");
    let cannot_read = |error: io::Error| format!("Cannot read the regions: {error}");
    let mut is_wanted = !lindworm_link::region_files(&scenes).map_err(cannot_read)?.is_empty();
    for file in folder.files() {
        if file.path.starts_with("scenes/") && file.path.ends_with(".scene") {
            let text = folder.read(&file.path).map_err(cannot_read)?;
            is_wanted |= Scene::parse(&text).is_ok_and(|scene| scene.regions > 0);
        }
    }
    let pack = || lindworm_link::pack(&scenes).map_err(cannot_read);
    is_wanted.then(pack).transpose()
}

/// Makes cargo notice a new file. See `list` in `lindworm-derive`. The names
/// themselves would be too long for a variable in a large project.
fn file_stamp(files: &[FileEntry]) -> String {
    let is_built_in = |file: &&FileEntry| {
        [ACTIONS, GAME_SETTINGS].contains(&file.path.as_str())
            || [ANIMATIONS, SCENES, TABLES, LANGUAGES]
                .iter()
                .any(|folder| files::is_inside(&file.path, folder))
    };
    let others = files.iter().filter(is_built_in).map(|file| file.path.as_str());
    let assets = files.iter().filter_map(|file| {
        Asset::ALL.into_iter().find_map(|asset| asset.name_of(file)).map(|_| file.path.as_str())
    });
    let names: Vec<&str> = assets.chain(others).collect();
    hash_of(&names).to_string()
}

fn hash_of(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Puts a new file in the place of an old one, which may be running.
fn replace(path: &Path, write: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    write(Path::new(&new))?;
    fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_scene_builds_the_game_again() {
        let file = |path: &str| FileEntry { path: path.to_owned(), is_folder: false };
        let mut files = vec![file("scenes/main.scene"), file("src/main.rs")];
        let before = file_stamp(&files);
        files.push(file("src/wave.rs"));
        assert_eq!(file_stamp(&files), before, "cargo notices code by itself");
        let tables = ["tables/moths.table", "languages/nl.language"];
        for new in ["scenes/levels/cave.scene", ACTIONS, GAME_SETTINGS].into_iter().chain(tables) {
            let before = file_stamp(&files);
            files.push(file(new));
            assert_ne!(file_stamp(&files), before, "{new}");
        }
    }

    #[test]
    fn the_two_kinds_of_an_export_are_told_apart() {
        let root = std::env::temp_dir().join(format!("lindworm-kinds-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = Folder::create(&root, "Night garden").unwrap();
        let mut exporter = Exporter::new(folder);
        // One kind waiting must not answer for the other, where asking again did nothing.
        exporter.waiting.push((Platform::Linux, false));
        assert!(exporter.asked(Platform::Linux, false));
        assert!(!exporter.asked(Platform::Linux, true));
        // And a failure of one kind is not shown for the other.
        exporter.failed.push((Platform::Linux, true, "dev broke".to_owned()));
        exporter.failed.push((Platform::Linux, false, "normal broke".to_owned()));
        assert_eq!(exporter.problem(Platform::Linux, true), Some("dev broke"));
        assert_eq!(exporter.problem(Platform::Linux, false), Some("normal broke"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_game_with_its_own_start_is_not_exported() {
        let root = std::env::temp_dir().join(format!("lindworm-start-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = Folder::create(&root, "Night garden").unwrap();
        assert_eq!(folder.package(), "night-garden");
        let new = folder.read(MAIN_FILE).unwrap();
        make_independent(&folder).unwrap();
        assert_eq!(folder.read(MAIN_FILE).unwrap(), new);

        folder.write(MAIN_FILE, "fn main() {}").unwrap();
        assert!(make_independent(&folder).is_err());
        assert_eq!(folder.read(MAIN_FILE).unwrap(), "fn main() {}");
        fs::remove_dir_all(root).unwrap();
    }
}
