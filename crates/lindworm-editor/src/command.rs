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
    exporter.development = names.iter().any(|name| name == "--dev");
    for name in names.iter().filter(|name| *name != "--dev") {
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

/// Lets cargo find the engine of this editor, which can be somewhere else on every
/// computer. Opening the project in the editor does the same.
///
/// # Errors
///
/// If this is no project, or its `Cargo.toml` cannot be written.
pub fn set_up(project: &Path) -> Result<(), String> {
    let folder = Folder::open(project)?;
    if let Some(note) = upgrade::note(&folder) {
        eprintln!("{note}");
    }
    println!("{} is ready for cargo.", folder.name());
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

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;

    #[test]
    fn a_project_from_another_computer_finds_the_engine() {
        let root = env::temp_dir().join(format!("lindworm-set-up-{}", process::id()));
        Folder::create(&root, "Shared").unwrap();
        let cargo = root.join("Cargo.toml");
        let here = fs::read_to_string(&cargo).unwrap();
        let (before, rest) = here.split_once("path = \"").unwrap();
        let (_, after) = rest.split_once('"').unwrap();
        fs::write(&cargo, format!("{before}path = \"/home/someone/engine\"{after}")).unwrap();
        set_up(&root).unwrap();
        assert_eq!(fs::read_to_string(&cargo).unwrap(), here);
        assert!(set_up(&env::temp_dir()).is_err(), "it does not make a project");
        fs::remove_dir_all(root).unwrap();
    }
}
