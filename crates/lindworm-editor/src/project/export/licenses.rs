//! What the authors of the libraries in a program ask for: their license texts
//! have to come with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::job::Job;
use crate::programs;
use crate::project::folder::engine_root;

const RUST: &str = include_str!("../../../template/rust-license.txt");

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
pub fn of_game(project: &Path, target: &str, job: &Job) -> Result<String, String> {
    let metadata = read(project, &["--features", "lindworm/window"], target, job)?;
    Ok(write(&metadata, project, &[]))
}

/// For the editor itself.
pub fn of_editor(target: &str, job: &Job) -> Result<String, String> {
    let project = engine_root().join("crates/lindworm-editor");
    let metadata = read(&project, &["--locked"], target, job)?;
    let others = [
        ("Inter (font)", include_str!("../../../../lindworm-ui/fonts/Inter-OFL.txt")),
        (
            "JetBrains Mono (font)",
            include_str!("../../../../lindworm-ui/fonts/JetBrainsMono-OFL.txt"),
        ),
        ("Lucide (icons)", include_str!("../../../../lindworm-ui/lucide-LICENSE.txt")),
    ];
    Ok(write(&metadata, &project, &others))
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
    let engine = engine_root();
    let engine = engine.canonicalize().unwrap_or(engine);
    for package in metadata.packages.iter().filter(|package| used.contains(package.id.as_str())) {
        let folder = package.manifest_path.parent().unwrap_or(project);
        // The license of the game is up to its author.
        if folder.starts_with(project) {
            continue;
        }
        if folder.canonicalize().is_ok_and(|folder| folder.starts_with(&engine)) {
            add(text(&engine.join("LICENSE")).unwrap_or_default(), "Lindworm".to_owned());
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
