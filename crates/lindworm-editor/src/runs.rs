//! Runs that are kept in the project, so that they can be looked at later.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::SystemTime;
use std::{fs, io};

use lindworm_link::CrashInfo;
use serde::{Deserialize, Serialize};

use crate::project::Folder;

/// Of each player. The oldest ones are deleted first.
const MOST_RUNS: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Player {
    User,
    Ai,
}

impl Player {
    /// The start of the name of each run.
    fn prefix(self) -> &'static str {
        match self {
            Player::User => "you",
            Player::Ai => "ai",
        }
    }
}

/// Everything that is needed to repeat a run, and what came out of it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SavedRun {
    pub player: Player,
    /// What it was for.
    pub note: String,
    pub seed: u64,
    pub scene: String,
    /// Equal inputs in a row, each with the number of ticks.
    inputs: Vec<(u32, u64)>,
    pub log: Vec<(u32, String)>,
    pub crash: Option<CrashInfo>,
    /// Tells whether the code is still the same. See [`code_stamp`].
    pub code: u64,
}

impl SavedRun {
    pub fn new(player: Player, seed: u64, scene: &str, inputs: &[u64]) -> SavedRun {
        let mut rows: Vec<(u32, u64)> = Vec::new();
        for input in inputs {
            match rows.last_mut() {
                Some((count, last)) if last == input => *count += 1,
                _ => rows.push((1, *input)),
            }
        }
        SavedRun {
            player,
            note: String::new(),
            seed,
            scene: scene.to_owned(),
            inputs: rows,
            log: Vec::new(),
            crash: None,
            code: 0,
        }
    }

    /// One input for each tick.
    pub fn inputs(&self) -> Vec<u64> {
        let rows = self.inputs.iter();
        rows.flat_map(|(count, input)| std::iter::repeat_n(*input, *count as usize)).collect()
    }

    pub fn ticks(&self) -> u32 {
        self.inputs.iter().map(|(count, _)| count).sum()
    }
}

/// What the list of runs shows.
#[derive(Clone, PartialEq, Debug)]
pub struct Summary {
    pub listed: Listed,
    pub player: Player,
    pub note: String,
    pub ticks: u32,
    /// The tick and what happened.
    pub crash: Option<(u32, String)>,
}

/// A run in the list, from the newest to the oldest.
#[derive(Clone, PartialEq, Debug)]
pub struct Listed {
    pub name: String,
    pub saved: SystemTime,
}

/// The runs of a project.
#[derive(Clone)]
pub struct Runs {
    folder: PathBuf,
}

impl Runs {
    pub fn of(project: &Folder) -> Runs {
        Runs { folder: project.working_folder().join("runs") }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }

    pub fn list(&self) -> Vec<Listed> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut runs: Vec<Listed> = files
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().strip_suffix(".json")?.to_owned();
                number_of(&name)?;
                Some(Listed { name, saved: entry.metadata().ok()?.modified().ok()? })
            })
            .collect();
        runs.sort_by_key(|run| std::cmp::Reverse((run.saved, number_of(&run.name))));
        runs
    }

    /// The same list with more about each run. What did not change since `known`
    /// is not read again.
    pub fn summaries(&self, known: &[Summary]) -> Vec<Summary> {
        let summary = |listed: Listed| {
            if let Some(known) = known.iter().find(|known| known.listed == listed) {
                return Some(known.clone());
            }
            let run = self.load(&listed.name).ok()?;
            let ticks = run.ticks();
            let crash = run.crash.map(|crash| (crash.tick, crash.message));
            Some(Summary { listed, player: run.player, note: run.note, ticks, crash })
        };
        self.list().into_iter().filter_map(summary).collect()
    }

    /// # Errors
    ///
    /// If there is no such run, with the names of those that exist.
    pub fn load(&self, name: &str) -> Result<SavedRun, String> {
        let names: Vec<String> = self.list().into_iter().map(|run| run.name).collect();
        if !names.iter().any(|known| known == name) {
            let known = if names.is_empty() { "none yet".to_owned() } else { names.join(", ") };
            return Err(format!("There is no run called `{name}`. Saved runs: {known}."));
        }
        let text = fs::read_to_string(self.file(name)).map_err(|error| error.to_string());
        let run = text.and_then(|text| {
            serde_json::from_str(&text).map_err(|error| format!("it is damaged: {error}"))
        });
        run.map_err(|problem| format!("Cannot read the run `{name}`: {problem}"))
    }

    /// Saves a run under a new name, and returns that. Runs that are too old are
    /// deleted.
    pub fn add(&self, run: &SavedRun) -> io::Result<String> {
        let prefix = run.player.prefix();
        let is_own = |name: &str| name.split('-').next() == Some(prefix);
        let mut numbers: Vec<u32> = self
            .list()
            .iter()
            .filter(|listed| is_own(&listed.name))
            .filter_map(|listed| number_of(&listed.name))
            .collect();
        numbers.sort_unstable();
        let name = format!("{prefix}-{}", numbers.last().map_or(1, |last| last + 1));
        self.write(&name, run)?;
        let too_many = (numbers.len() + 1).saturating_sub(MOST_RUNS);
        for old in &numbers[..too_many] {
            fs::remove_file(self.file(&format!("{prefix}-{old}")))?;
        }
        Ok(name)
    }

    /// Replaces a run that went on.
    pub fn write(&self, name: &str, run: &SavedRun) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        // Another program may read it at the same time.
        let unfinished = self.folder.join(format!("{name}.new"));
        fs::write(&unfinished, serde_json::to_string(run)?)?;
        fs::rename(unfinished, self.file(name))
    }
}

/// `3 minutes ago`, or `1 day ago`.
pub fn ago(time: SystemTime) -> String {
    let seconds = time.elapsed().unwrap_or_default().as_secs();
    let (number, unit) = match seconds {
        0..60 => return "just now".to_owned(),
        60..3600 => (seconds / 60, "minute"),
        3600..86_400 => (seconds / 3600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {unit}{plural} ago")
}

/// The number in a name such as `ai-12`.
fn number_of(name: &str) -> Option<u32> {
    let (player, number) = name.split_once('-')?;
    let is_known = [Player::User, Player::Ai].iter().any(|known| known.prefix() == player);
    number.parse().ok().filter(|_| is_known)
}

/// Different code has a different number.
pub fn code_stamp(project: &Folder) -> u64 {
    let mut hasher = DefaultHasher::new();
    for file in project.code_files() {
        (&file, project.read(&format!("src/{file}")).ok()).hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(name: &str) -> Runs {
        let folder =
            std::env::temp_dir().join(format!("lindworm-runs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        Runs { folder }
    }

    #[test]
    fn a_saved_run_has_the_same_inputs() {
        let runs = runs("same");
        let inputs = [0, 0, 7, 7, 7, 0];
        let run = SavedRun::new(Player::User, 3, "lindworm-scene 1\n", &inputs);
        assert_eq!((run.inputs(), run.ticks()), (inputs.to_vec(), 6));
        let name = runs.add(&run).unwrap();
        assert_eq!((name.as_str(), runs.load(&name)), ("you-1", Ok(run)));
        let problem = runs.load("ai-1").unwrap_err();
        assert!(problem.contains("you-1"), "{problem}");
        assert!(runs.load("../you-1").is_err());
        fs::remove_dir_all(runs.folder).unwrap();
    }

    #[test]
    fn only_the_newest_runs_of_each_player_stay() {
        let runs = runs("newest");
        let user = SavedRun::new(Player::User, 0, "", &[1]);
        let ai = SavedRun::new(Player::Ai, 0, "", &[1]);
        runs.add(&user).unwrap();
        for _ in 0..MOST_RUNS + 2 {
            runs.add(&ai).unwrap();
        }
        assert_eq!(runs.list().len(), MOST_RUNS + 1);
        assert!(
            runs.load("you-1").is_ok() && runs.load("ai-2").is_err() && runs.load("ai-3").is_ok()
        );
        assert_eq!(runs.add(&ai).unwrap(), format!("ai-{}", MOST_RUNS + 3));
        fs::remove_dir_all(runs.folder).unwrap();
    }
}
