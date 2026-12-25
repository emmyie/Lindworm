//! Checks the tests of the engine: plants a fault, runs the test that has to notice it,
//! and goes on with the next one. A fault that nothing notices means that the tests got
//! weaker. `README.md` in this folder says more.

mod fault;
mod parts;
mod trial;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use std::{env, fs, io};

use fault::Fault;
use trial::{Outcome, Trial};

const HELP: &str = "Usage: faults [--part 2/8] [NAME...]

Without anything, it plants all faults. A part is for several computers at once: each
takes an eighth of the work. With names, it plants only those.";

fn main() -> ExitCode {
    let wanted = match Wanted::read(env::args().skip(1)) {
        Ok(wanted) => wanted,
        Err(problem) => {
            eprintln!("{problem}\n\n{HELP}");
            return ExitCode::FAILURE;
        }
    };
    match run(&wanted) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

struct Wanted {
    /// Counted from 0, and how many there are.
    part: (usize, usize),
    names: Vec<String>,
}

impl Wanted {
    fn read(mut words: impl Iterator<Item = String>) -> Result<Wanted, String> {
        let mut wanted = Wanted { part: (0, 1), names: Vec::new() };
        while let Some(word) = words.next() {
            if word == "--part" {
                wanted.part = words.next().and_then(|part| part_of(&part)).ok_or("which part?")?;
            } else if word.starts_with('-') {
                return Err(format!("`{word}` is unknown"));
            } else {
                wanted.names.push(word);
            }
        }
        Ok(wanted)
    }

    fn choose(&self, all: Vec<Fault>) -> Result<Vec<Fault>, String> {
        if let Some(name) = self.names.iter().find(|name| all.iter().all(|it| it.name != **name)) {
            return Err(format!("there is no fault with the name `{name}`"));
        }
        let is_named = |fault: &Fault| self.names.is_empty() || self.names.contains(&fault.name);
        let (part, parts) = self.part;
        let named = all.into_iter().filter(is_named).collect();
        Ok(parts::share(named, parts).swap_remove(part))
    }
}

fn part_of(text: &str) -> Option<(usize, usize)> {
    let (part, parts) = text.split_once('/')?;
    let (part, parts): (usize, usize) = (part.parse().ok()?, parts.parse().ok()?);
    (1..=parts).contains(&part).then(|| (part - 1, parts))
}

/// Whether the tests noticed all of them.
fn run(wanted: &Wanted) -> io::Result<bool> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..").canonicalize()?;
    let faults =
        wanted.choose(fault::read_all(&here.join("planted"))?).map_err(io::Error::other)?;
    let trial = Trial::new(&root, wanted.part.0)?;
    let start = Instant::now();
    println!("Without a fault:");
    if !trial.passes_without(&faults)? {
        println!("\nA test fails without any fault, or it is not there. Repair that first.");
        return Ok(false);
    }
    println!("\nWith {} faults, one at a time:", faults.len());
    let mut missed = Vec::new();
    for fault in &faults {
        let start = Instant::now();
        let outcome = trial.plant(fault)?;
        let seconds = start.elapsed().as_secs();
        println!("{:8} {seconds:3} s  {}: {}", outcome.word(), fault.name, fault.about);
        if let Outcome::Unclear(why) = &outcome {
            println!("{why}");
        }
        if outcome != Outcome::Noticed {
            missed.push(&fault.name);
        }
    }
    let noticed = faults.len() - missed.len();
    let minutes = start.elapsed().as_secs().div_ceil(60);
    let summary =
        format!("{} faults planted, {noticed} noticed, in {minutes} minutes.", faults.len());
    println!("\n{summary}");
    if !missed.is_empty() {
        println!("Not noticed: {missed:?}");
    }
    note_for_github(&summary, &missed)?;
    Ok(missed.is_empty())
}

/// Shows the result on the page of the workflow.
fn note_for_github(summary: &str, missed: &[&String]) -> io::Result<()> {
    let Some(page) = env::var_os("GITHUB_STEP_SUMMARY").map(PathBuf::from) else { return Ok(()) };
    let mut text = fs::read_to_string(&page).unwrap_or_default();
    text += summary;
    for name in missed {
        text += &format!("\n- Not noticed: `{name}`");
    }
    fs::write(page, text + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_have_every_fault_once() {
        let all = |count: usize| {
            let text: String = (0..count)
                .map(|number| format!("=== {number}\nb\nscript: c\n@ d\n<<<\ne\n---\nf\n>>>\n"))
                .collect();
            fault::parse(&text).unwrap()
        };
        let mut found = Vec::new();
        for part in ["1/3", "2/3", "3/3"] {
            let words = ["--part", part].map(str::to_owned);
            let wanted = Wanted::read(words.into_iter()).unwrap();
            found.extend(wanted.choose(all(8)).unwrap());
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(found, all(8));
        assert!(["0/3", "4/3", "a", "1/0"].iter().all(|part| part_of(part).is_none()));
    }
}
