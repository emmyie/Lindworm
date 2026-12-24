//! What the authors of the libraries in a program ask for: their license texts
//! have to come with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::job::Job;
use crate::assets::Asset;
use crate::programs;
use crate::project::files::is_inside;
use crate::project::folder::engine_root;
use crate::project::{FileEntry, Folder};

const RUST: &str = include_str!("../../../template/rust-license.txt");
const LINDWORM: &str = include_str!("../../../../../LICENSE");

/// Every game has them.
const GAME_FONTS: [(&str, &str); 2] = [
    (
        "Ark Pixel (the font pixel of games)",
        include_str!("../../../../lindworm-player/fonts/Pixel-OFL.txt"),
    ),
    (
        "Inter and Noto Sans Symbols (the font smooth of games)",
        include_str!("../../../../lindworm-player/fonts/Smooth-OFL.txt"),
    ),
];

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    license: Option<String>,
    repository: Option<String>,
    manifest_path: PathBuf,
}

#[derive(Deserialize)]
struct Resolve {
    root: String,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<Kind>,
}

#[derive(Deserialize)]
struct Kind {
    /// Nothing for what ends up in the program.
    kind: Option<String>,
}

/// For an exported game.
pub fn of_game(folder: &Folder, target: &str, job: &Job) -> Result<String, String> {
    let project = folder.root();
    let metadata = read(project, &["--features", "exported"], target, job)?;
    let own = of_assets(project, &folder.files());
    let own = own.iter().map(|(file, text)| (file.as_str(), text.as_str()));
    let others: Vec<(&str, &str)> = GAME_FONTS.into_iter().chain(own).collect();
    Ok(write(&metadata, project, &others))
}

/// The text files next to pictures, sounds and fonts. That is where the author of the
/// game keeps the licenses of those that somebody else made.
fn of_assets(project: &Path, files: &[FileEntry]) -> Vec<(String, String)> {
    let is_text = |file: &&FileEntry| {
        let is_with_assets = Asset::ALL.iter().any(|asset| is_inside(&file.path, asset.folder()));
        !file.is_folder && is_with_assets && file.path.to_lowercase().ends_with(".txt")
    };
    let texts = files.iter().filter(is_text);
    texts.filter_map(|file| Some((file.path.clone(), text(&project.join(&file.path))?))).collect()
}

/// For the editor itself.
pub fn of_editor(target: &str, job: &Job) -> Result<String, String> {
    let project = engine_root().join("crates/lindworm-editor");
    let metadata = read(&project, &["--locked"], target, job)?;
    let own = [
        ("Inter (font)", include_str!("../../../../lindworm-ui/fonts/Inter-OFL.txt")),
        (
            "JetBrains Mono (font)",
            include_str!("../../../../lindworm-ui/fonts/JetBrainsMono-OFL.txt"),
        ),
        ("Lucide (icons)", include_str!("../../../../lindworm-ui/lucide-LICENSE.txt")),
    ];
    Ok(write(&metadata, &project, &[own.as_slice(), &GAME_FONTS].concat()))
}

fn read(folder: &Path, options: &[&str], target: &str, job: &Job) -> Result<Metadata, String> {
    let mut cargo = programs::command("cargo");
    cargo.current_dir(folder).args(["metadata", "--format-version=1", "--color=never"]);
    cargo.args(options).args(["--filter-platform", target]);
    let metadata = job.read(&mut cargo)?;
    serde_json::from_str(&metadata).map_err(|error| format!("cargo metadata: {error}"))
}

/// `others` are parts that cargo does not know about.
fn write(metadata: &Metadata, project: &Path, others: &[(&str, &str)]) -> String {
    // Most libraries share a few texts.
    let mut texts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut add = |text: String, name: String| texts.entry(text).or_default().insert(name);
    add(RUST.trim().to_owned(), "Rust's standard library".to_owned());
    for (name, text) in others {
        add(text.trim().to_owned(), (*name).to_owned());
    }
    let used = used(&metadata.resolve);
    // Cargo can name a folder in another way than it was opened, through a link or
    // with `..` in it.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let (project, engine) = (real(project), real(&engine_root()));
    for package in metadata.packages.iter().filter(|package| used.contains(package.id.as_str())) {
        let folder = package.manifest_path.parent().unwrap_or(&project);
        // The license of the game is up to its author.
        if real(folder).starts_with(&project) {
            continue;
        }
        if real(folder).starts_with(&engine) {
            add(LINDWORM.replace("\r\n", "\n").trim().to_owned(), "Lindworm".to_owned());
            continue;
        }
        let name = format!("{} {}", package.name, package.version);
        let found = texts_in(folder, package.license.as_deref().unwrap_or_default());
        if found.is_empty() {
            let license = package.license.as_deref().unwrap_or("unknown");
            let place = package.repository.as_deref().unwrap_or("https://crates.io");
            add(format!("License: {license}\nSee {place}"), name);
            continue;
        }
        for text in found {
            add(text, name.clone());
        }
    }
    let mut all =
        "This program contains software by other people, under these licenses:\n".to_owned();
    for (text, names) in texts {
        let names: Vec<String> = names.into_iter().collect();
        let line = "-".repeat(72);
        all.push_str(&format!("\n{line}\n{}\n{line}\n\n{text}\n", names.join(", ")));
    }
    all
}

/// Everything that the game needs while it runs.
fn used(resolve: &Resolve) -> BTreeSet<&str> {
    let nodes: HashMap<&str, &Node> =
        resolve.nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let mut used = BTreeSet::new();
    let mut left = vec![resolve.root.as_str()];
    while let Some(id) = left.pop() {
        if !used.insert(id) {
            continue;
        }
        let needed = nodes.get(id).into_iter().flat_map(|node| &node.deps);
        let needed = needed.filter(|dep| dep.dep_kinds.iter().any(|kind| kind.kind.is_none()));
        left.extend(needed.map(|dep| dep.pkg.as_str()));
    }
    used
}

fn texts_in(folder: &Path, license: &str) -> Vec<String> {
    const STARTS: [&str; 6] = ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"];
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| STARTS.iter().any(|start| name.to_uppercase().starts_with(start)))
        .collect();
    names.sort();
    let is_mit = |name: &String| name.to_uppercase().contains("MIT");
    if is_mit_enough(license) && names.iter().any(is_mit) {
        names.retain(is_mit);
    }
    names.iter().filter_map(|name| text(&folder.join(name))).collect()
}

/// Whoever may choose needs only one license, and this is the shortest. That is
/// not the case for `(MIT OR Apache-2.0) AND Unicode-3.0`.
fn is_mit_enough(license: &str) -> bool {
    let has = |wanted| license.split([' ', '(', ')', '/']).any(|word| word == wanted);
    has("MIT") && !has("AND")
}

fn text(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?.replace("\r\n", "\n");
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_license_is_enough_if_there_is_a_choice() {
        for license in ["MIT", "MIT OR Apache-2.0", "MIT/Apache-2.0", "Zlib OR (MIT)"] {
            assert!(is_mit_enough(license), "{license}");
        }
        for license in ["(MIT OR Apache-2.0) AND Unicode-3.0", "Zlib", "Apache-2.0 OR MIT-0"] {
            assert!(!is_mit_enough(license), "{license}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_game_opened_through_a_link_has_no_license_of_its_own() {
        let root = std::env::temp_dir().join(format!("lindworm-licenses-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("game")).unwrap();
        std::os::unix::fs::symlink("game", root.join("link")).unwrap();
        fs::write(root.join("game/Cargo.toml"), "").unwrap();
        // Cargo names the real folder.
        let manifest = root.join("game/Cargo.toml").canonicalize().unwrap();
        let package = Package {
            id: "game".to_owned(),
            name: "moth".to_owned(),
            version: "0.1.0".to_owned(),
            license: None,
            repository: None,
            manifest_path: manifest,
        };
        let resolve = Resolve { root: "game".to_owned(), nodes: Vec::new() };
        let metadata = Metadata { packages: vec![package], resolve };
        let licenses = write(&metadata, &root.join("link"), &[]);
        assert!(!licenses.contains("moth"), "{licenses}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_licenses_of_assets_are_the_text_files_next_to_them() {
        let project = engine_root().join("games/arena");
        let files =
            ["fonts", "fonts/PressStart2P.ttf", "fonts/PressStart2P-license.txt", "src/a.txt"];
        let entry = |path: &str| FileEntry { path: path.to_owned(), is_folder: path == "fonts" };
        let found = of_assets(&project, &files.map(entry));
        let [(file, text)] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!(file, "fonts/PressStart2P-license.txt");
        assert!(text.contains("SIL OPEN FONT LICENSE"), "{text}");
    }

    #[test]
    fn only_what_is_in_the_game_needs_its_license() {
        let text = r#"{"root":"game","nodes":[
            {"id":"game","deps":[
                {"pkg":"window","dep_kinds":[{"kind":null}]},
                {"pkg":"test-tool","dep_kinds":[{"kind":"dev"}]}]},
            {"id":"window","deps":[
                {"pkg":"build-tool","dep_kinds":[{"kind":"build"}]},
                {"pkg":"both","dep_kinds":[{"kind":"build"},{"kind":null}]}]},
            {"id":"both","deps":[]},{"id":"test-tool","deps":[]},{"id":"build-tool","deps":[]}]}"#;
        let resolve: Resolve = serde_json::from_str(text).unwrap();
        assert_eq!(used(&resolve), BTreeSet::from(["both", "game", "window"]));
    }
}
