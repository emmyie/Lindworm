//! Makes Windows programs on other systems, only with tools that belong to Rust.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

use super::job::Job;
use super::toolchain::Toolchain;
use crate::{programs, settings};

pub const TARGET: &str = "x86_64-pc-windows-gnu";

/// Does the work of a program that Rust expects from MinGW.
const DLLTOOL: &str = include_str!("../../../template/dlltool.sh");

/// Tells cargo how to link, and to leave out the console window.
pub fn prepare(
    cargo: &mut Command,
    toolchain: &Toolchain,
    folder: &Path,
    job: &Job,
) -> Result<(), String> {
    let flags = if toolchain.host.ends_with("msvc") {
        // The last one spares players from installing Microsoft's runtime.
        ["-Clink-arg=/SUBSYSTEM:WINDOWS", "-Clink-arg=/ENTRY:mainCRTStartup"]
            .into_iter()
            .chain(["-Ctarget-feature=+crt-static"])
            .map(str::to_owned)
            .collect()
    } else if cfg!(windows) {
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
