//! Makes an export use the versions of libraries that the engine was tested with.
//!
//! The `Cargo.lock` of a game names a version of each library. Cargo keeps these,
//! and looks for another only where none fits what is asked for. So it is enough
//! to write the tested versions into that file, and cargo drops those that the
//! game does not need. This is plain work with the text of the two files.

use std::path::Path;
use std::{fs, io};

use super::replace;

/// Writes the tested versions into the lock file of the game. Without that of the
/// engine, cargo finds versions itself.
pub fn use_tested_versions(project: &Path, engine: &Path) -> io::Result<()> {
    let Ok(tested) = fs::read_to_string(engine.join("Cargo.lock")) else { return Ok(()) };
    let path = project.join("Cargo.lock");
    let old = match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        old => old?,
    };
    let new = merge(&old, &tested);
    if new == old {
        return Ok(());
    }
    replace(&path, |temporary| fs::write(temporary, &new))
}

/// Does the same if the game is locked to other versions of these libraries, which
/// the engine may not accept. If not, the file stays as cargo wrote it, without the
/// libraries that only the editor needs.
pub fn correct_versions(project: &Path, engine: &Path) -> io::Result<()> {
    let read = |folder: &Path| fs::read_to_string(folder.join("Cargo.lock"));
    let (Ok(game), Ok(tested)) = (read(project), read(engine)) else { return Ok(()) };
    if has_other_versions(&game, &tested) {
        use_tested_versions(project, engine)?;
    }
    Ok(())
}

/// What a `[[package]]` of a lock file says.
struct Package {
    name: String,
    version: String,
    /// Nothing for a crate in a folder, such as those of the engine.
    source: Option<String>,
    /// Lines such as the checksum, which stay as they are.
    rest: Vec<String>,
    /// What it depends on, written as `name`, `name version` or
    /// `name version (source)`.
    uses: Vec<String>,
}

struct Lock {
    /// Everything before the first package.
    header: String,
    packages: Vec<Package>,
}

impl Lock {
    fn read(text: &str) -> Lock {
        let mut header = String::new();
        let mut parts = text.split("[[package]]");
        header.extend(parts.next());
        Lock { header, packages: parts.map(Package::read).collect() }
    }

    /// The only package that a dependency can mean.
    fn find(&self, used: &str) -> Option<&Package> {
        let mut words = used.splitn(3, ' ');
        let name = words.next()?;
        let version = words.next();
        let source = words.next().map(|word| word.trim_matches(['(', ')']));
        let mut fitting = self.packages.iter().filter(|package| {
            package.name == name
                && version.is_none_or(|version| package.version == version)
                && source.is_none_or(|source| package.source.as_deref() == Some(source))
        });
        fitting.next().filter(|_| fitting.next().is_none())
    }
}

impl Package {
    /// Reads the lines after `[[package]]`, up to any other table.
    fn read(text: &str) -> Package {
        let mut package = Package {
            name: String::new(),
            version: String::new(),
            source: None,
            rest: Vec::new(),
            uses: Vec::new(),
        };
        let mut lines = text.lines().skip(1).take_while(|line| !line.starts_with('['));
        while let Some(line) = lines.next() {
            let quoted = |value: &str| value.trim().trim_matches([',', '"']).to_owned();
            match line.split_once(" = ") {
                Some(("name", value)) => package.name = quoted(value),
                Some(("version", value)) => package.version = quoted(value),
                Some(("source", value)) => package.source = Some(quoted(value)),
                Some(("dependencies", _)) => {
                    let inside = lines.by_ref().take_while(|line| *line != "]");
                    package.uses = inside.map(quoted).collect();
                }
                _ if line.is_empty() => {}
                _ => package.rest.push(line.to_owned()),
            }
        }
        package
    }

    /// Whether this one can take the place of `other`.
    fn replaces(&self, other: &Package) -> bool {
        self.name == other.name
            && self.source == other.source
            && compatible_part(&self.version) == compatible_part(&other.version)
    }
}

/// The part of a version that two have to share for cargo to take one for the
/// other: up to the first number that is not 0. A preview only stands for itself.
fn compatible_part(version: &str) -> &str {
    let numbers = version.split('+').next().unwrap_or(version);
    if numbers.contains('-') {
        return version;
    }
    let zeros = numbers.split('.').take_while(|number| *number == "0").count();
    let end = numbers.match_indices('.').nth(zeros).map_or(numbers.len(), |(at, _)| at);
    &numbers[..end]
}

/// The lock file of a game with the tested versions in it. A tested library takes
/// the place of the game's one of the same name, if their versions are compatible.
/// All other libraries of the game stay, and so do those that the game itself asks
/// for: whoever wrote that chose the version, and it may have to be a newer one.
fn merge(game: &str, engine: &str) -> String {
    let (game, engine) = (Lock::read(game), Lock::read(engine));
    let chosen = chosen_by(&game, &engine);
    let is_chosen = |package: &Package| chosen.iter().any(|chosen| chosen.replaces(package));
    // The crates of the engine are folders, and where they are is up to the game.
    let from_registry = engine.packages.iter().filter(|package| package.source.is_some());
    let tested: Vec<&Package> = from_registry.filter(|package| !is_chosen(package)).collect();
    let now = |old: &Package| chosen.iter().chain(&tested).copied().find(|new| new.replaces(old));
    let kept = game.packages.iter().filter(|old| now(old).is_none());
    let mut all: Vec<(&Package, &Lock)> = kept.map(|package| (package, &game)).collect();
    all.extend(chosen.iter().map(|package| (*package, &game)));
    all.extend(tested.iter().map(|package| (*package, &engine)));
    all.sort_by_key(|(package, _)| (&package.name, &package.version));

    let header = if game.packages.is_empty() { &engine.header } else { &game.header };
    let mut text = header.clone();
    for (package, from) in &all {
        // A dependency means a package of the file that it was read from. Where
        // that one is replaced, it now means the tested one.
        let uses = package.uses.iter().map(|used| match from.find(used) {
            Some(target) => written(now(target).unwrap_or(target), &all),
            None => used.clone(),
        });
        write(&mut text, package, uses);
    }
    text.truncate(text.trim_end().len());
    text + "\n"
}

/// Whether [`merge`] would change the version of a library that the game has.
fn has_other_versions(game: &str, engine: &str) -> bool {
    let (game, engine) = (Lock::read(game), Lock::read(engine));
    let chosen = chosen_by(&game, &engine);
    let is_chosen = |package: &Package| chosen.iter().any(|chosen| chosen.replaces(package));
    let from_registry = game.packages.iter().filter(|package| package.source.is_some());
    from_registry.filter(|package| !is_chosen(package)).any(|old| {
        engine.packages.iter().any(|new| new.replaces(old) && new.version != old.version)
    })
}

/// The libraries that the crates of the game ask for themselves.
fn chosen_by<'a>(game: &'a Lock, engine: &Lock) -> Vec<&'a Package> {
    let is_of_engine =
        |name: &str| engine.packages.iter().any(|own| own.source.is_none() && own.name == name);
    let own = game.packages.iter().filter(|own| own.source.is_none() && !is_of_engine(&own.name));
    let asked: Vec<&Package> =
        own.flat_map(|own| &own.uses).filter_map(|used| game.find(used)).collect();
    let is_asked = |package: &&Package| asked.iter().any(|asked| std::ptr::eq(*asked, *package));
    game.packages.iter().filter(|package| package.source.is_some()).filter(is_asked).collect()
}

/// How to name a dependency, as short as it stays clear.
fn written(target: &Package, all: &[(&Package, &Lock)]) -> String {
    let Package { name, version, source, .. } = target;
    let names = all.iter().filter(|(package, _)| package.name == *name);
    let versions = names.clone().filter(|(package, _)| package.version == *version);
    match (names.count(), versions.count(), source) {
        (0 | 1, ..) => name.clone(),
        (_, 0 | 1, _) | (.., None) => format!("{name} {version}"),
        (.., Some(source)) => format!("{name} {version} ({source})"),
    }
}

fn write(text: &mut String, package: &Package, uses: impl Iterator<Item = String>) {
    let Package { name, version, source, rest, .. } = package;
    text.push_str(&format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n"));
    if let Some(source) = source {
        text.push_str(&format!("source = \"{source}\"\n"));
    }
    for line in rest {
        text.push_str(line);
        text.push('\n');
    }
    let uses: String = uses.map(|used| format!(" \"{used}\",\n")).collect();
    if !uses.is_empty() {
        text.push_str(&format!("dependencies = [\n{uses}]\n"));
    }
    text.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lock file with these packages: name, version, whether it comes from the
    /// registry, and what it depends on.
    fn lock(packages: &[(&str, &str, bool, &[&str])]) -> String {
        let mut text = "# Written by cargo.\nversion = 4\n\n".to_owned();
        for (name, version, is_from_registry, uses) in packages {
            let package = Package {
                name: (*name).to_owned(),
                version: (*version).to_owned(),
                source: is_from_registry.then(|| "registry+there".to_owned()),
                rest: Vec::new(),
                uses: Vec::new(),
            };
            write(&mut text, &package, uses.iter().map(|used| (*used).to_owned()));
        }
        text.truncate(text.trim_end().len());
        text + "\n"
    }

    #[test]
    fn tested_versions_take_the_place_of_compatible_ones() {
        let game = lock(&[
            ("game", "0.1.0", false, &["lindworm", "own", "png 0.17.0"]),
            ("lindworm", "0.1.0", false, &["png 0.17.0"]),
            ("old", "0.3.0", true, &[]),
            ("own", "2.0.0", true, &["old 0.3.0"]),
            ("png", "0.17.0", true, &[]),
        ]);
        let engine = lock(&[
            ("editor", "0.1.0", false, &["old"]),
            ("lindworm", "0.1.0", false, &[]),
            ("old", "0.3.9", true, &["new"]),
            ("new", "1.4.0", true, &[]),
            ("png", "0.18.1", true, &[]),
        ]);
        let expected = lock(&[
            ("game", "0.1.0", false, &["lindworm", "own", "png 0.17.0"]),
            ("lindworm", "0.1.0", false, &["png 0.17.0"]),
            ("new", "1.4.0", true, &[]),
            ("old", "0.3.9", true, &["new"]),
            ("own", "2.0.0", true, &["old"]),
            ("png", "0.17.0", true, &[]),
            ("png", "0.18.1", true, &[]),
        ]);
        assert_eq!(merge(&game, &engine), expected);
        assert_eq!(merge(&expected, &engine), expected, "a second time changes nothing");
    }

    #[test]
    fn what_the_game_asks_for_keeps_its_version() {
        let game = lock(&[
            ("game", "0.1.0", false, &["lindworm", "log"]),
            ("lindworm", "0.1.0", false, &["log", "png"]),
            ("log", "0.4.30", true, &[]),
            ("png", "0.18.0", true, &["log"]),
        ]);
        let engine = lock(&[
            ("lindworm", "0.1.0", false, &["log", "png"]),
            ("log", "0.4.20", true, &[]),
            ("png", "0.18.1", true, &["log"]),
        ]);
        let expected = lock(&[
            ("game", "0.1.0", false, &["lindworm", "log"]),
            ("lindworm", "0.1.0", false, &["log", "png"]),
            ("log", "0.4.30", true, &[]),
            ("png", "0.18.1", true, &["log"]),
        ]);
        assert_eq!(merge(&game, &engine), expected);
    }

    #[test]
    fn only_another_version_of_a_tested_library_needs_a_correction() {
        let engine = lock(&[
            ("editor", "0.1.6", false, &["png", "rope"]),
            ("lindworm", "0.1.6", false, &["log", "png"]),
            ("log", "0.4.20", true, &[]),
            ("png", "0.18.1", true, &[]),
            ("rope", "1.0.0", true, &[]),
        ]);
        let game = |log: &str, png: &str| {
            lock(&[
                ("game", "0.1.0", false, &["lindworm", "log"]),
                ("lindworm", "0.1.5", false, &["log", "png"]),
                ("log", log, true, &[]),
                ("own", "2.0.0", true, &[]),
                ("png", png, true, &[]),
            ])
        };
        assert!(!has_other_versions(&game("0.4.20", "0.18.1"), &engine));
        assert!(has_other_versions(&game("0.4.20", "0.18.0"), &engine));
        assert!(has_other_versions(&game("0.4.20", "0.18.2"), &engine));
        assert!(!has_other_versions(&game("0.4.30", "0.18.1"), &engine), "the game asks for it");
        assert!(!has_other_versions(&game("0.4.20", "0.17.0"), &engine), "both can be there");
        let corrected = merge(&game("0.4.20", "0.18.0"), &engine);
        assert!(!has_other_versions(&corrected, &engine), "once is enough");
    }

    #[test]
    fn a_game_without_a_lock_file_gets_the_tested_versions() {
        let engine = lock(&[("editor", "0.1.0", false, &[]), ("png", "0.18.1", true, &[])]);
        assert_eq!(merge("", &engine), lock(&[("png", "0.18.1", true, &[])]));
    }

    #[test]
    fn what_cargo_writes_is_read_and_written_the_same() {
        let text = include_str!("../../../../../Cargo.lock").replace("\r\n", "\n");
        let read = Lock::read(&text);
        let all: Vec<(&Package, &Lock)> = read.packages.iter().map(|one| (one, &read)).collect();
        let mut again = read.header.clone();
        for package in &read.packages {
            let uses = package.uses.iter();
            let uses =
                uses.map(|used| read.find(used).map_or(used.clone(), |to| written(to, &all)));
            write(&mut again, package, uses);
        }
        assert_eq!(again.trim_end(), text.trim_end());
    }

    /// Otherwise an export of the arena changes its lock file, which the checks of
    /// a pull request do not allow.
    #[test]
    fn the_arena_is_locked_to_the_tested_versions() {
        let arena = Lock::read(include_str!("../../../../../games/arena/Cargo.lock"));
        let engine = Lock::read(include_str!("../../../../../Cargo.lock"));
        for package in arena.packages.iter().filter(|package| package.source.is_some()) {
            let Package { name, version, .. } = package;
            let is_tested = engine.find(&format!("{name} {version}")).is_some();
            assert!(is_tested, "export games/arena again: {name} {version} is not tested");
        }
    }

    #[test]
    fn versions_are_compatible_as_cargo_sees_it() {
        for (one, other) in [("1.2.3", "1.9.0"), ("0.5.1", "0.5.7"), ("0.11.0+a-b", "0.11.2")] {
            assert_eq!(compatible_part(one), compatible_part(other), "{one} {other}");
        }
        let apart = [("1.0.0", "2.0.0"), ("0.5.1", "0.6.0"), ("0.0.1", "0.0.2")];
        for (one, other) in apart.into_iter().chain([("1.0.0-beta.1", "1.0.0")]) {
            assert_ne!(compatible_part(one), compatible_part(other), "{one} {other}");
        }
    }
}
