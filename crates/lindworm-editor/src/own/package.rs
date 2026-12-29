//! Makes one program out of the editor and the plugins of the user.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use std::{env, fs, io};

use super::Places;
use crate::job::Job;
use crate::names::{self, ComponentNames};
use crate::programs;
use crate::project::{
    engine_crate, first_error, package_of, read_output, use_tested_versions, with_engine_crate,
    written,
};

const CARGO: &str = include_str!("../../template/plugin/Cargo.toml");
const CODE: &str = include_str!("../../template/plugin/lib.rs");
const NEEDS: &str = "lindworm-plugin";
/// The file that tells about the last program that was built.
const BUILT: &str = "built";

/// A plugin of the user, which is a package in a folder of its own.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OwnPlugin {
    pub folder: PathBuf,
    /// Its name for cargo.
    pub package: String,
}

/// All packages in the folder for plugins, sorted by their names.
pub fn list(folder: &Path) -> Vec<OwnPlugin> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let plugins = entries.filter_map(|entry| {
        let folder = entry.path();
        let package = package_of(&fs::read_to_string(folder.join("Cargo.toml")).ok()?)?;
        Some(OwnPlugin { folder, package })
    });
    let mut plugins: Vec<OwnPlugin> = plugins.collect();
    plugins.sort_by(|one, other| (&one.package, &one.folder).cmp(&(&other.package, &other.folder)));
    plugins
}

/// Makes a small plugin to start with, and returns its folder.
///
/// # Errors
///
/// If the name cannot be used, or if the files cannot be written.
pub fn create(folder: &Path, typed: &str) -> Result<PathBuf, String> {
    let package = names::package(typed)?;
    // Cargo does not tell two packages with the same name apart.
    if package.starts_with("lindworm") || package == "theme-editor" {
        return Err("A part of Lindworm has this name. Choose another one.".to_owned());
    }
    let root = folder.join(&package);
    if root.exists() {
        return Err(format!("There is a plugin {package} already."));
    }
    // With this ending, it is never one of the types that the code imports, such as `Menu`.
    let type_name = format!("{}Plugin", ComponentNames::of_existing(typed)?.type_name);
    let cargo = CARGO.replace("{name}", &package).replace("{engine}", &engine_crate(NEEDS)?);
    let title = names::title(&package);
    let code = CODE.replace("NewPlugin", &type_name).replace("{title}", &title);
    let write = || {
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("Cargo.toml"), cargo)?;
        fs::write(root.join("src/lib.rs"), code)
    };
    write().map_err(|error: io::Error| format!("{}: {error}", root.display()))?;
    Ok(root)
}

/// A number that is another one after any change of these plugins.
pub fn mark(plugins: &[OwnPlugin]) -> String {
    let mut mark = Mark::new();
    for plugin in plugins {
        mark.add(plugin.package.as_bytes());
        mark.add_folder(&plugin.folder, "");
    }
    format!("{:016x}", mark.0)
}

/// The hash FNV-1a. The one of Rust may differ between two versions of it, and the editor
/// was maybe not built with the one that builds the plugins.
struct Mark(u64);

impl Mark {
    fn new() -> Mark {
        Mark(0xCBF2_9CE4_8422_2325)
    }

    fn add(&mut self, bytes: &[u8]) {
        // With the length, two parts that share their letters in another way differ.
        for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
        }
    }

    fn add_folder(&mut self, folder: &Path, path: &str) {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let mut names: Vec<String> =
            entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for name in names {
            // What cargo makes, and what Git and other programs keep for themselves.
            if name.starts_with('.')
                || path.is_empty() && ["target", "Cargo.lock"].contains(&&*name)
            {
                continue;
            }
            let (entry, path) = (folder.join(&name), format!("{path}/{name}"));
            let is_link = entry.symlink_metadata().is_ok_and(|data| data.is_symlink());
            if entry.is_dir() && !is_link {
                self.add_folder(&entry, &path);
            } else if let Ok(content) = fs::read(&entry) {
                self.add(path.as_bytes());
                self.add(&content);
            }
        }
    }
}

/// A program that was built, and what it was built from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Built {
    pub program: PathBuf,
    /// The editor that it takes the place of, and when that was made.
    editor: String,
    pub mark: String,
}

impl Built {
    /// The last one, if it is still there.
    pub fn find(places: &Places) -> Option<Built> {
        let text = fs::read_to_string(places.build.join(BUILT)).ok()?;
        let mut lines = text.lines().map(str::to_owned);
        let (number, mark, editor) = (lines.next()?, lines.next()?, lines.next()?);
        let program = program(&places.build, number.parse().ok()?);
        program.is_file().then_some(Built { program, editor, mark })
    }

    /// Whether it comes from this editor. A newer one has other abilities, and its own
    /// engine for games.
    pub fn fits(&self, editor: &Path) -> bool {
        stamp(editor).is_some_and(|stamp| stamp == self.editor)
    }

    /// The program of the editor that it takes the place of.
    pub fn editor(&self) -> PathBuf {
        self.editor.splitn(3, ' ').nth(2).unwrap_or_default().into()
    }

    /// Forgets about the last one, so that nothing starts it any more.
    pub fn forget(places: &Places) {
        let _ = fs::remove_file(places.build.join(BUILT));
    }
}

/// Which file this is, and which version of it.
fn stamp(program: &Path) -> Option<String> {
    let data = fs::metadata(program).ok()?;
    let changed = data.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{} {} {}", data.len(), changed.as_nanos(), program.display()))
}

fn program(build: &Path, number: u32) -> PathBuf {
    let name = format!("lindworm-editor{}", env::consts::EXE_SUFFIX);
    build.join("programs").join(number.to_string()).join(name)
}

/// Builds the editor with all plugins of the user.
///
/// # Errors
///
/// If one of them has a mistake, with what the compiler says about it.
pub fn build(places: &Places, editor: &Path, job: &Job) -> Result<(), String> {
    let plugins = list(&places.plugins);
    for plugin in &plugins {
        correct_path(plugin)?;
    }
    // Before the build, so that a change in the middle of it is noticed later.
    let mark = mark(&plugins);
    let editor = stamp(editor).ok_or("The editor cannot find its own program.")?;
    let write = |path: &str, text: &str| {
        let file = places.build.join(path);
        let written = fs::create_dir_all(file.parent().unwrap_or(&file))
            .and_then(|()| fs::write(&file, text));
        written.map_err(|error| format!("{}: {error}", file.display()))
    };
    write("Cargo.toml", &manifest(&plugins, &engine_crate("lindworm-editor")?))?;
    write("src/main.rs", &main(&plugins, &mark))?;
    use_tested_versions(&places.build).map_err(|error| format!("Cargo.lock: {error}"))?;

    let mut cargo = programs::command("cargo");
    cargo.current_dir(&places.build).env("CARGO_TARGET_DIR", places.build.join("target"));
    cargo.args(["build", "--release", "--message-format=json", "--color=never"]);
    let finished = read_output(&job.run(&mut cargo)?);
    let made = finished.program.ok_or_else(|| {
        // Files are named by what is in the folder for plugins, as the page does.
        let folder = format!("{}/", written(&places.plugins));
        first_error(&finished.problems).replace(&folder, "")
    })?;

    // Windows does not replace a program that runs, so every one gets a new place.
    let is_free = |number: &u32| !program(&places.build, *number).exists();
    let number = (1..).find(is_free).expect("the search only ends with a number");
    let goal = program(&places.build, number);
    let copied = fs::create_dir_all(goal.parent().unwrap_or(&goal))
        .and_then(|()| fs::copy(&made, &goal).map(drop));
    copied.map_err(|error| format!("{}: {error}", goal.display()))?;
    write(BUILT, &format!("{number}\n{mark}\n{editor}\n"))?;
    delete_others(&places.build.join("programs"), number);
    Ok(())
}

/// Windows keeps those that still run. They go after the next build.
fn delete_others(programs: &Path, number: u32) {
    for entry in fs::read_dir(programs).into_iter().flatten().flatten() {
        if entry.file_name() != *number.to_string() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Points a plugin to the engine of this editor, which is somewhere else after an update.
fn correct_path(plugin: &OwnPlugin) -> Result<(), String> {
    let file = plugin.folder.join("Cargo.toml");
    let cannot = |error: io::Error| format!("{}: {error}", file.display());
    let old = fs::read_to_string(&file).map_err(cannot)?;
    let new = with_engine_crate(&plugin.folder, &old, NEEDS)?;
    let new = new.ok_or_else(|| format!("{} does not use {NEEDS}.", file.display()))?;
    if new == old { Ok(()) } else { fs::write(&file, new).map_err(cannot) }
}

/// The crates have names without a meaning here, as those of the plugins could be the same
/// as something else.
fn manifest(plugins: &[OwnPlugin], editor: &str) -> String {
    let mut text = format!(
        "# The editor writes this file. It makes one program out of itself and your plugins.\n\
         [package]\nname = \"editor-with-plugins\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
         publish = false\n\n[[bin]]\nname = \"editor-with-plugins\"\npath = \"src/main.rs\"\n\n\
         [dependencies]\nlindworm-editor = {{ path = {editor:?} }}\n"
    );
    for (place, plugin) in plugins.iter().enumerate() {
        let (package, path) = (&plugin.package, written(&plugin.folder));
        text.push_str(&format!("own-{place} = {{ package = {package:?}, path = {path:?} }}\n"));
    }
    text + "\n[profile.release]\noverflow-checks = true\n\n[workspace]\n"
}

fn main(plugins: &[OwnPlugin], mark: &str) -> String {
    let names = plugins.iter().enumerate();
    let names: String = names
        .map(|(place, plugin)| format!("        ({:?}, own_{place}::plugin),\n", plugin.package))
        .collect();
    format!(
        "// The editor writes this file.\n#![windows_subsystem = \"windows\"]\n\n\
         fn main() -> std::process::ExitCode {{\n    \
         lindworm_editor::run_with({mark:?}, &[\n{names}    ])\n}}\n"
    )
}

/// The code that a new plugin starts with.
#[cfg(test)]
#[path = "../../template/plugin/lib.rs"]
mod template;

/// As [`build`], but the program is a script.
#[cfg(test)]
pub fn pretend(places: &Places, editor: &Path, number: u32, script: &str) {
    let goal = program(&places.build, number);
    fs::create_dir_all(goal.parent().unwrap()).unwrap();
    write_program(&goal, &format!("#!/bin/sh\n{script}\n"));
    let (mark, editor) = (mark(&list(&places.plugins)), stamp(editor).unwrap());
    fs::write(places.build.join(BUILT), format!("{number}\n{mark}\n{editor}\n")).unwrap();
}

/// A shell writes the file, not this process. Tests run at the same time and start programs,
/// and each of those would keep a file that is open here open for a moment, which then cannot
/// be run yet.
#[cfg(all(test, unix))]
fn write_program(file: &Path, text: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let script = "cat > \"$1\" && chmod 755 \"$1\"";
    let mut shell = Command::new("sh");
    let shell = shell.args(["-c", script, "sh"]).arg(file).stdin(Stdio::piped());
    let mut shell = shell.spawn().unwrap();
    shell.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    assert!(shell.wait().unwrap().success());
}

#[cfg(all(test, not(unix)))]
fn write_program(file: &Path, text: &str) {
    fs::write(file, text).unwrap();
}

#[cfg(test)]
mod tests {
    use lindworm_plugin::{Event, Host, Values};

    use super::super::tests::Bench;
    use super::*;
    use crate::themes::ThemeFiles;

    #[test]
    fn a_new_plugin_does_what_it_says() {
        let mut plugin = template::plugin();
        let mut themes = ThemeFiles::built_in();
        let mut host = Host::new(&mut themes, Values::new(plugin.settings()));
        plugin.on(&Event::Saved, &mut host);
        assert!(host.take_message().is_none());
        host.settings.switch("Praise me for every save");
        plugin.on(&Event::Saved, &mut host);
        assert!(host.take_message().is_some());
        plugin.perform(0, &mut host);
        assert!(host.shows_panel);
    }

    #[test]
    fn a_new_plugin_is_a_package_that_finds_the_engine() {
        let bench = Bench::new("create");
        let root = create(&bench.places.plugins, "Save counter").unwrap();
        let code = fs::read_to_string(root.join("src/lib.rs")).unwrap();
        assert!(code.contains("struct SaveCounterPlugin {") && code.contains("\"Save counter\""));
        assert!(!code.contains("NewPlugin") && !code.contains("{title}"));
        let plugins = list(&bench.places.plugins);
        assert_eq!(plugins, [OwnPlugin { folder: root.clone(), package: "save-counter".into() }]);
        let cargo = fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(cargo.contains(&engine_crate(NEEDS).unwrap()));

        // After an update, the engine is somewhere else.
        let moved = cargo.replace(&engine_crate(NEEDS).unwrap(), "/old/place");
        fs::write(root.join("Cargo.toml"), moved).unwrap();
        correct_path(&plugins[0]).unwrap();
        assert_eq!(fs::read_to_string(root.join("Cargo.toml")).unwrap(), cargo);
        for typed in ["Menu", "Plugin"] {
            let root = create(&bench.places.plugins, typed).unwrap();
            let code = fs::read_to_string(root.join("src/lib.rs")).unwrap();
            assert!(code.contains(&format!("struct {typed}Plugin {{")), "{typed} is imported");
        }
        for typed in ["save counter", "Theme editor", "Lindworm plugin", "", "a/b"] {
            assert!(create(&bench.places.plugins, typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn every_change_of_a_plugin_gives_another_mark() {
        let bench = Bench::new("mark");
        let root = create(&bench.places.plugins, "One").unwrap();
        let now = || mark(&list(&bench.places.plugins));
        let first = now();
        for made_by_others in ["target/debug/a", ".git/HEAD", "Cargo.lock"] {
            let file = root.join(made_by_others);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "new").unwrap();
        }
        assert_eq!(now(), first);
        let mut seen = vec![first];
        for (file, text) in [("src/a.rs", "b"), ("src/a.rs", "c"), ("src/target", "c")] {
            fs::write(root.join(file), text).unwrap();
            assert!(!seen.contains(&now()), "{file}");
            seen.push(now());
        }
        fs::remove_file(root.join("src/target")).unwrap();
        assert_eq!(now(), seen[2]);
        create(&bench.places.plugins, "Two").unwrap();
        assert!(!seen.contains(&now()));
    }

    #[test]
    fn the_program_has_every_plugin_with_its_name() {
        let plugin = |package: &str| OwnPlugin {
            folder: Path::new("/plugins").join(package),
            package: package.to_owned(),
        };
        let plugins = [plugin("std"), plugin("two-words")];
        let manifest = manifest(&plugins, "/engine");
        assert!(manifest.contains("own-0 = { package = \"std\", path = \"/plugins/std\" }\n"));
        assert!(manifest.contains("lindworm-editor = { path = \"/engine\" }\n"));
        let main = main(&plugins, "12ab");
        assert!(main.contains("run_with(\"12ab\", &["), "{main}");
        assert!(main.contains("(\"two-words\", own_1::plugin),"), "{main}");
    }
}
