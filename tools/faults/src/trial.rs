//! Plants faults in a copy of the repository, never in the files that somebody works on.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{fs, io};

use crate::fault::{Fault, Notice};

pub struct Trial {
    root: PathBuf,
    /// The last commit, as a folder of its own.
    copy: PathBuf,
    /// Where all of it is built, so that each fault only builds what it changes.
    build: PathBuf,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Outcome {
    Noticed,
    Missed,
    /// The fault does not build, or its place is gone, so it says nothing about the tests.
    Unclear(String),
}

impl Outcome {
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Noticed => "noticed",
            Outcome::Missed => "MISSED",
            Outcome::Unclear(_) => "UNCLEAR",
        }
    }
}

impl Trial {
    pub fn new(root: &Path) -> io::Result<Trial> {
        let folder = root.join("target/faults");
        let copy = folder.join("copy");
        if copy.exists() {
            git(root, &["worktree", "remove", "--force"], &copy)?;
        }
        fs::create_dir_all(&folder)?;
        git(root, &["worktree", "add", "--quiet", "--force", "--detach"], &copy)?;
        Ok(Trial { root: root.to_owned(), copy, build: folder.join("build") })
    }

    /// Runs all that these faults need. Each has to be there and to pass.
    pub fn passes_without(&self, faults: &[Fault]) -> io::Result<bool> {
        let mut all_pass = true;
        let mut done = BTreeSet::new();
        for notice in faults.iter().map(|fault| &fault.notice) {
            let name = format!("{notice:?}");
            if !done.insert(name) {
                continue;
            }
            let outcome = self.ask(notice)?;
            if outcome != Outcome::Missed {
                all_pass = false;
                println!("fails    {notice:?}");
                if let Outcome::Unclear(why) = outcome {
                    println!("{why}");
                }
            }
        }
        println!("{} tests and scripts", done.len());
        Ok(all_pass)
    }

    pub fn plant(&self, fault: &Fault) -> io::Result<Outcome> {
        let mut before = Vec::new();
        for edit in &fault.edits {
            let file = self.copy.join(&edit.file);
            let text = fs::read_to_string(&file)?;
            match edit.plant(&text) {
                Ok(planted) => fs::write(&file, planted)?,
                Err(problem) => {
                    put_back(before)?;
                    return Ok(Outcome::Unclear(problem));
                }
            }
            before.push((file, text));
        }
        let outcome = self.ask(&fault.notice);
        put_back(before)?;
        outcome
    }

    /// Whether the test or script notices something wrong with the copy as it is.
    fn ask(&self, notice: &Notice) -> io::Result<Outcome> {
        let (place, name) = match notice {
            Notice::Script(script) => {
                let output = Command::new("bash").arg(script).current_dir(&self.copy).output()?;
                let is_fine = output.status.success();
                return Ok(if is_fine { Outcome::Missed } else { Outcome::Noticed });
            }
            Notice::Test { place, name } => (place, name),
        };
        let built = self.cargo_test(place).arg("--no-run").output()?;
        if !built.status.success() {
            return Ok(Outcome::Unclear(format!("It does not build:\n{}", text_of(&built))));
        }
        let output = self.cargo_test(place).args(["--", "--exact", name]).output()?;
        let text = text_of(&output);
        let has_failed = text.contains(&format!("test {name} ... FAILED"));
        // A test that ends the whole program, for example with a stack that is too deep.
        let has_ended = !output.status.success() && !text.contains("test result:");
        Ok(if has_failed || has_ended {
            Outcome::Noticed
        } else if text.contains("test result: ok. 1 passed") {
            Outcome::Missed
        } else {
            Outcome::Unclear(format!("The test `{name}` did not run:\n{text}"))
        })
    }

    fn cargo_test(&self, place: &[String]) -> Command {
        let mut command = Command::new("cargo");
        command.args(["test", "--locked"]).args(place);
        command.current_dir(&self.copy).env("CARGO_TARGET_DIR", &self.build);
        // Nobody debugs these builds. Without this, they take less time and space.
        command.env("CARGO_PROFILE_DEV_DEBUG", "0");
        command
    }
}

impl Drop for Trial {
    /// Git would go on listing the copy otherwise.
    fn drop(&mut self) {
        let _ = git(&self.root, &["worktree", "remove", "--force"], &self.copy);
    }
}

fn put_back(files: Vec<(PathBuf, String)>) -> io::Result<()> {
    // The last one first, as a fault can change a file twice.
    files.into_iter().rev().try_for_each(|(file, text)| fs::write(file, text))
}

fn git(folder: &Path, words: &[&str], copy: &Path) -> io::Result<()> {
    let output = Command::new("git").args(words).arg(copy).current_dir(folder).output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("git {words:?}: {}", text_of(&output))))
}

fn text_of(output: &Output) -> String {
    let text = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8_lossy(&text).into_owned()
}
