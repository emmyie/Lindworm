//! Other programs that the editor starts, such as those that come with Rust.

use std::env;
use std::path::PathBuf;
use std::process::Command;

/// Runs a program without a console window.
pub fn command(name: &str) -> Command {
    let mut command = Command::new(find(name).unwrap_or_else(|| name.into()));
    lindworm_link::hide_console(&mut command);
    command
}

pub fn has_rust() -> bool {
    find("cargo").is_some()
}

/// File managers often start the editor with a `PATH` that lacks Rust's folder.
fn find(name: &str) -> Option<PathBuf> {
    // Rust may be installed twice, but its programs have to fit together.
    let rust = find_in("cargo", folders()).and_then(|cargo| Some(cargo.parent()?.to_owned()));
    find_in(name, rust.into_iter().chain(folders()))
}

fn folders() -> impl Iterator<Item = PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let own = env::var_os("CARGO_HOME").map(PathBuf::from);
    let own = own.or_else(|| Some(env::home_dir()?.join(".cargo")));
    let own = own.map(|folder| folder.join("bin"));
    let folders: Vec<PathBuf> = env::split_paths(&path).chain(own).collect();
    folders.into_iter()
}

fn find_in(name: &str, mut folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let current = env::current_dir().ok();
    folders.find_map(|folder| {
        // A relative entry, including an empty one, starts at the current folder.
        let folder = if folder.is_absolute() {
            folder
        } else {
            current.as_ref()?.join(&folder)
        };
        let program = folder.join(&file);
        program.is_file().then_some(program)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_folder_with_the_program_counts() {
        let root = env::temp_dir().join(format!("lindworm-programs-{}", std::process::id()));
        let folders = ["empty", "first", "second"].map(|name| root.join(name));
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
        }
        let file = format!("tool{}", env::consts::EXE_SUFFIX);
        for folder in &folders[1..] {
            std::fs::write(folder.join(&file), "").unwrap();
        }
        let path = [PathBuf::new()].into_iter().chain(folders.clone());
        assert_eq!(find_in("tool", path), Some(folders[1].join(&file)));
        assert_eq!(find_in("other", folders.into_iter()), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
