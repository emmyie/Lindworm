//! Makes Windows programs on other systems, only with tools that belong to Rust.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

use super::about::About;
use super::job::Job;
use super::resources::{Details, resources};
use super::toolchain::Toolchain;
use crate::{programs, settings};

pub const TARGET: &str = "x86_64-pc-windows-gnu";

/// Does the work of a program that Rust expects from MinGW.
const DLLTOOL: &str = include_str!("../../../template/dlltool.sh");

/// The file with the icon and the details of the program, inside of the working folder.
const RESOURCES: &str = "game.res";

/// Writes what Windows shows about the program into the working folder. Returns it too, so
/// that a change can be noticed.
pub fn write_resources(folder: &Path, about: &About, file_name: &str) -> Result<Vec<u8>, String> {
    /// What Windows needs for lists, the desktop and large views.
    const SIDES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let icons: Vec<_> = SIDES.into_iter().filter_map(|side| about.icon(side)).collect();
    let (title, version) = (about.title.clone(), about.version.clone());
    let details = Details { title, version, file_name: file_name.to_owned() };
    let file = resources(&details, &icons)?;
    let path = folder.join(RESOURCES);
    let written = fs::create_dir_all(folder).and_then(|()| fs::write(&path, &file));
    written.map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(file)
}

/// Tells cargo how to link, and to leave out the console window. The resources have to be
/// [there](write_resources) already.
pub fn prepare(
    cargo: &mut Command,
    toolchain: &Toolchain,
    folder: &Path,
    job: &Job,
) -> Result<(), String> {
    let resources = format!("-Clink-arg={}", folder.join(RESOURCES).display());
    let flags = if toolchain.host.ends_with("msvc") {
        // The last one spares players from installing Microsoft's runtime.
        vec![
            "-Clink-arg=/SUBSYSTEM:WINDOWS".to_owned(),
            "-Clink-arg=/ENTRY:mainCRTStartup".to_owned(),
            "-Ctarget-feature=+crt-static".to_owned(),
            resources,
        ]
    } else if cfg!(windows) {
        // The linker of MinGW does not know files with resources.
        vec!["-Clink-arg=-Wl,--subsystem,windows".to_owned()]
    } else {
        let libraries = libraries(&toolchain.version, job)?;
        let dlltool = write_dlltool(folder).map_err(|error| format!("dlltool.sh: {error}"))?;
        cargo.env("LINDWORM_LINKER", toolchain.linker());
        vec![
            "-Clinker=rust-lld".to_owned(),
            "-Clinker-flavor=ld.lld".to_owned(),
            "-Clink-self-contained=yes".to_owned(),
            format!("-Lnative={}", libraries.display()),
            format!("-Cdlltool={}", dlltool.display()),
            "-Clink-arg=--subsystem=windows".to_owned(),
            resources,
        ]
    };
    cargo.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"));
    Ok(())
}

fn write_dlltool(folder: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join("dlltool.sh");
    fs::write(&path, DLLTOOL)?;
    #[cfg(unix)]
    fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(path)
}

/// The libraries through which programs reach Windows itself. Rust offers them
/// as a package of their own, which rustup only installs on Windows.
fn libraries(version: &str, job: &Job) -> Result<PathBuf, String> {
    let downloads = settings::downloads().ok_or("There is no folder for downloads.")?;
    let libraries = downloads.join(format!("windows-libraries-{version}"));
    if libraries.is_dir() {
        return Ok(libraries);
    }
    if version.contains('-') {
        return Err(format!("Exporting for Windows needs a stable Rust, and this is {version}."));
    }
    job.say("Downloading Windows libraries");
    let name = format!("rust-mingw-{version}-{TARGET}");
    let unfinished = downloads.join(format!("{name}.new"));
    let failed = |error: io::Error| format!("{}: {error}", unfinished.display());
    if unfinished.exists() {
        fs::remove_dir_all(&unfinished).map_err(failed)?;
    }
    fs::create_dir_all(&unfinished).map_err(failed)?;
    let archive = unfinished.join("archive");
    let mut curl = programs::command("curl");
    curl.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--output",
    ]);
    curl.arg(&archive).arg(format!("https://static.rust-lang.org/dist/{name}.tar.gz"));
    job.read(&mut curl)?;
    job.read(programs::command("tar").arg("-xzf").arg(&archive).arg("-C").arg(&unfinished))?;
    let inside = format!("{name}/rust-mingw/lib/rustlib/{TARGET}/lib/self-contained");
    fs::rename(unfinished.join(inside), &libraries).map_err(failed)?;
    fs::remove_dir_all(&unfinished).map_err(failed)?;
    Ok(libraries)
}
