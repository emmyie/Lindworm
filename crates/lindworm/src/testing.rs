//! For tests of your own rules: record a run, repeat it, and check that it always
//! ends the same way.

use std::path::Path;
use std::{fs, io};

pub use lindworm_run::{
    Crash, Recording, RunError, check_independent, check_rollback, compare, play,
};
use lindworm_world::{Scene, Sheet};

/// The scene that the game starts with, with the animations of its pictures.
/// `project` is the folder of the game, which is `env!("CARGO_MANIFEST_DIR")` in
/// its own tests.
///
/// # Errors
///
/// If a file is missing or damaged.
pub fn start_scene(project: impl AsRef<Path>) -> io::Result<Scene> {
    let project = project.as_ref();
    let text = fs::read_to_string(project.join("scenes/main.scene"))?;
    let mut scene = Scene::parse(&text).map_err(io::Error::other)?;
    // Like the editor, which only looks into the folder.
    scene.sheets.clear();
    let animations = project.join("animations");
    if animations.is_dir() {
        add_animations(&animations, "", &mut scene.sheets)?;
    }
    scene.sheets.sort_by(|one, other| one.picture.cmp(&other.picture));
    Ok(scene)
}

fn add_animations(folder: &Path, before: &str, sheets: &mut Vec<Sheet>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            add_animations(&path, &format!("{before}{name}/"), sheets)?;
        } else if let Some(picture) = name.strip_suffix(".frames") {
            let text = fs::read_to_string(&path)?;
            let sheet = Sheet::parse(&format!("{before}{picture}"), &text);
            sheets.push(sheet.map_err(io::Error::other)?);
        }
    }
    Ok(())
}
