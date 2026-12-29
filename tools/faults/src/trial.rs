//! Plants faults in a copy of the repository, never in the files that somebody works on.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;
use std::{fs, io};

use crate::fault::{Edit, Fault, Notice};

/// For how many seconds a test may run. A fault can make one wait forever.
const LIMIT: &str = "900";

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
    /// Two parts can run at the same time, so each has a folder of its own.
    pub fn new(root: &Path, part: usize) -> io::Result<Trial> {
        let folder = root.join(format!("target/faults/{}", part + 1));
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
            let start = Instant::now();
            let outcome = self.ask(notice)?;
            println!("{:3} s  {}", start.elapsed().as_secs(), notice.words());
            if outcome != Outcome::Missed {
                all_pass = false;
                println!("       That failed without a fault.");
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
            match plant_one(&file, edit, &mut before) {
                Ok(Ok(())) => {}
                Ok(Err(problem)) => {
                    put_back(before)?;
                    return Ok(Outcome::Unclear(problem));
                }
                Err(error) => {
                    put_back(before)?;
                    return Err(error);
                }
            }
        }
        let outcome = self.ask(&fault.notice);
        put_back(before)?;
        outcome
    }

    /// Whether the test or script notices something wrong with the copy as it is.
    fn ask(&self, notice: &Notice) -> io::Result<Outcome> {
        let (place, name) = match notice {
            Notice::Script(script) => {
                let output = Command::new("timeout")
                    .args([LIMIT, "bash", script])
                    .current_dir(&self.copy)
                    .output()?;
                let is_fine = output.status.success();
                return Ok(if is_fine { Outcome::Missed } else { Outcome::Noticed });
            }
            Notice::Lint { place, name } => return self.ask_clippy(place, name),
            Notice::Program(place) => (place, None),
            Notice::Test { place, name } => (place, Some(name)),
        };
        let built = self.cargo("test", place).arg("--no-run").output()?;
        if !built.status.success() {
            return Ok(Outcome::Unclear(format!("It does not build:\n{}", text_of(&built))));
        }
        let Some(name) = name else {
            let is_fine = self.cargo("test", place).output()?.status.success();
            return Ok(if is_fine { Outcome::Missed } else { Outcome::Noticed });
        };
        let output = self.cargo("test", place).args(["--", "--exact", name]).output()?;
        let text = text_of(&output);
        // Only this test can run, and Cargo writes more than its name if it expects a panic.
        let has_failed = text.contains("test result: FAILED. 0 passed; 1 failed");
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

    /// Only this lint counts, and not another one that the fault breaks by the way.
    fn ask_clippy(&self, place: &[String], name: &str) -> io::Result<Outcome> {
        let output = self.cargo("clippy", place).args(["--", "--deny", "warnings"]).output()?;
        let text = text_of(&output);
        Ok(if output.status.success() {
            Outcome::Missed
        } else if text.contains(&format!("#{name}")) {
            Outcome::Noticed
        } else {
            Outcome::Unclear(format!("It is not `{name}` that complains:\n{text}"))
        })
    }

    fn cargo(&self, task: &str, place: &[String]) -> Command {
        let mut command = Command::new("timeout");
        command.args([LIMIT, "cargo", task, "--locked"]).args(place);
        command.current_dir(&self.copy).env("CARGO_TARGET_DIR", &self.build);
        // Nobody debugs these builds. Without this, they take less time and space.
        command.env("CARGO_PROFILE_DEV_DEBUG", "0");
        // A fault is noticed by compiling it anew, not by running it long, and
        // every fault compiles the crate it changes: these builds stay where
        // compiling is fastest, whatever the tests of the workspace use.
        command.env("CARGO_PROFILE_TEST_OPT_LEVEL", "0");
        command
    }
}

impl Drop for Trial {
    /// Git would go on listing the copy otherwise.
    fn drop(&mut self) {
        let _ = git(&self.root, &["worktree", "remove", "--force"], &self.copy);
    }
}

/// Plants one edit in its file. The old text goes into `before` whatever
/// happens, so that every way out of [`Trial::plant`] puts the files back.
fn plant_one(
    file: &Path,
    edit: &Edit,
    before: &mut Vec<(PathBuf, String)>,
) -> io::Result<Result<(), String>> {
    let text = fs::read_to_string(file)?;
    let planted = edit.plant(&text);
    before.push((file.to_owned(), text));
    match planted {
        Ok(planted) => fs::write(file, planted).map(Ok),
        Err(problem) => Ok(Err(problem)),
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
