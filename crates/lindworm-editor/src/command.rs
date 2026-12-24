use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::project::{Exporter, Folder, Platform, licenses_of_editor};
use crate::upgrade;

/// Prints the licenses of everything that this editor contains.
///
/// # Errors
///
/// If cargo cannot tell what that is.
pub fn print_licenses() -> Result<(), String> {
    print!("{}", licenses_of_editor()?);
    Ok(())
}

/// Exports a project without opening a window. `names` are those of the folders
/// that the games go to: `linux`, `windows` and `web`. Naming one twice exports
/// it once.
///
/// # Errors
///
/// If this computer cannot export for one of them, or if an export fails.
pub fn export(project: &Path, names: &[String]) -> Result<(), String> {
    let folder = Folder::open(project)?;
    if let Some(note) = upgrade::note(&folder) {
        eprintln!("{note}");
    }
    let mut exporter = Exporter::new(folder);
    for name in names {
        exporter.start(platform(name)?)?;
    }
    let mut last = String::new();
    // Something is running for as long as there is anything left to do.
    while let Some((platform, step, _)) = exporter.progress() {
        let line = format!("{}: {step}", platform.name());
        if line != last {
            eprintln!("{line}");
            last = line;
        }
        if let Some((platform, result)) = exporter.update() {
            result.map_err(|problem| format!("{}: {problem}", platform.name()))?;
            if let Some((game, _)) = exporter.exported(platform) {
                println!("{}", game.display());
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The platform whose games go to the folder of this name.
fn platform(name: &str) -> Result<Platform, String> {
    let platform = Platform::all().iter().find(|platform| platform.folder() == name);
    platform.copied().ok_or_else(|| {
        let here: Vec<&str> = Platform::all().iter().map(|platform| platform.folder()).collect();
        format!("Cannot export for {name} here. The platforms are {}.", here.join(", "))
    })
}
