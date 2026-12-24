use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::project::{Exporter, Folder, Platform, licenses_of_editor};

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
/// that the games go to: `linux`, `macos`, `windows` and `web`.
///
/// # Errors
///
/// If this computer cannot export for one of them, or if an export fails.
pub fn export(project: &Path, names: &[String]) -> Result<(), String> {
    let folder = Folder::open(project)?;
    let mut exporter = Exporter::new(folder);
    let mut left = 0;
    for name in names {
        let platform = Platform::all().iter().find(|platform| platform.folder() == name);
        let platform = platform.ok_or_else(|| format!("Cannot export for {name} here."))?;
        exporter.start(*platform)?;
        left += 1;
    }
    let mut last = String::new();
    while left > 0 {
        if let Some((platform, step, _)) = exporter.progress() {
            let line = format!("{}: {step}", platform.name());
            if line != last {
                eprintln!("{line}");
                last = line;
            }
        }
        if let Some((platform, result)) = exporter.update() {
            result.map_err(|problem| format!("{}: {problem}", platform.name()))?;
            if let Some((game, _)) = exporter.exported(platform) {
                println!("{}", game.display());
            }
            left -= 1;
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
