use std::path::{Path, PathBuf};

use crate::job::Job;
use crate::programs;

/// The Rust installation that a project uses.
pub struct Toolchain {
    project: PathBuf,
    /// Such as `1.99.1`.
    pub version: String,
    /// What it makes programs for if nothing else is asked for.
    pub host: String,
    root: PathBuf,
}

impl Toolchain {
    pub fn find(project: &Path, job: &Job) -> Result<Toolchain, String> {
        let ask = |question: &[&str]| {
            job.read(programs::command("rustc").current_dir(project).args(question))
        };
        let about = ask(&["-vV"])?;
        let value = |name: &str| {
            let value = about.lines().find_map(|line| line.strip_prefix(name));
            value.map(str::to_owned).ok_or_else(|| format!("rustc does not tell its {name}"))
        };
        Ok(Toolchain {
            project: project.to_owned(),
            version: value("release: ")?,
            host: value("host: ")?,
            root: ask(&["--print", "sysroot"])?.trim().into(),
        })
    }

    fn libraries(&self, target: &str) -> PathBuf {
        self.root.join("lib/rustlib").join(target)
    }

    /// The linker that comes with Rust.
    pub fn linker(&self) -> PathBuf {
        self.libraries(&self.host).join("bin/rust-lld")
    }

    /// Downloads Rust's parts for another platform, unless they are there.
    pub fn add_target(&self, target: &str, name: &str, job: &Job) -> Result<(), String> {
        if self.libraries(target).join("lib").is_dir() {
            return Ok(());
        }
        job.say(format!("Downloading Rust for {name}"));
        let mut rustup = programs::command("rustup");
        rustup.current_dir(&self.project).args(["target", "add", target]);
        job.read(&mut rustup).map(drop).map_err(|problem| {
            format!("Rust's parts for {name} cannot be added with rustup.\n{problem}")
        })
    }
}
