//! Runs that are kept in the project, so that they can be looked at later.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::SystemTime;
use std::{fs, io};

use lindworm_link::{CrashInfo, Inputs, TableHashes};
use lindworm_run::{ENGINE_VERSION, RunFile};
use lindworm_world::{Actions, Pads, Scene, TICKS_PER_SECOND};
use serde::de::{Deserializer, Error};
use serde::{Deserialize, Serialize};

use crate::filing::checked_name;
use crate::project::{Folder, RUNS};

/// Of each player. The oldest ones are deleted first.
const MOST_RUNS: usize = 20;
/// In ticks, which is a whole day. Nobody played a file that says more.
const LONGEST: u64 = 24 * 60 * 60 * TICKS_PER_SECOND as u64;

/// The end of the names of runs for tests.
const KEPT: &str = ".run";

// Why a game is gone. The window and the AI tools say the same, so that the runs
// of both can be compared.
pub const ENDED_BY_ITSELF: &str = "The game ended by itself";
pub const NO_ANSWER: &str = "The game did not answer, perhaps because of an endless loop";

/// The message of the crash of a lost game, with what it printed last. The list of
/// runs only shows the first line, so the reason is all of that line.
pub fn lost_message(reason: &str, printed: &str) -> String {
    match printed.trim() {
        "" => reason.to_owned(),
        printed => format!("{reason}\nIt printed:\n{printed}"),
    }
}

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

    fn of(name: &str) -> Player {
        let is_ai = name.split('-').next() == Some(Player::Ai.prefix());
        if is_ai { Player::Ai } else { Player::User }
    }
}

/// Equal inputs in a row. In a file, this is a list with the number of ticks and the
/// numbers of the input: three for each pad. Older versions only wrote the first one of those.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "Vec<u128>", into = "Vec<u128>")]
struct Row {
    ticks: u32,
    input: Inputs,
}

fn read_rows<'a, D: Deserializer<'a>>(file: D) -> Result<Vec<Row>, D::Error> {
    let rows = Vec::<Row>::deserialize(file)?;
    let ticks: u64 = rows.iter().map(|row| u64::from(row.ticks)).sum();
    if ticks > LONGEST {
        return Err(D::Error::custom(format!("nobody played {ticks} ticks")));
    }
    Ok(rows)
}

impl From<Row> for Vec<u128> {
    fn from(row: Row) -> Vec<u128> {
        let pads = row.input.into_iter().flatten();
        std::iter::once(row.ticks.into()).chain(pads).collect()
    }
}

impl TryFrom<Vec<u128>> for Row {
    type Error = &'static str;

    fn try_from(numbers: Vec<u128>) -> Result<Row, &'static str> {
        let (ticks, input) = match &numbers[..] {
            [ticks, start] => (*ticks, vec![[*start, 0, 0]]),
            [ticks, pads @ ..] if pads.len().is_multiple_of(3) => {
                (*ticks, pads.as_chunks::<3>().0.to_vec())
            }
            _ => return Err("an input has 2 or 4 numbers, and 3 more for each player"),
        };
        let ticks = ticks.try_into().map_err(|_| "an input is held for too long")?;
        Ok(Row { ticks, input })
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
    #[serde(deserialize_with = "read_rows")]
    inputs: Vec<Row>,
    pub log: Vec<(u32, String)>,
    pub crash: Option<CrashInfo>,
    /// Tells whether the code is still the same. See [`code_stamp`].
    pub code: u64,
    /// The version of Lindworm that it was played with. Runs of older versions do not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engine: String,
    /// One number for the state on every tick, to find where another run differs. Only
    /// the runs of an AI have them. See [`lindworm_link::Hashes`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hashes: Vec<u32>,
    /// The same for each component.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<TableHashes>,
    /// The same for the other parts of the state, such as the random numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<TableHashes>,
    /// What an AI only tried out. The scenes of the project do not have it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<serde_json::Value>,
}

impl SavedRun {
    pub fn new(player: Player, seed: u64, scene: &str, inputs: &[Inputs]) -> SavedRun {
        let mut rows: Vec<Row> = Vec::new();
        for input in inputs {
            match rows.last_mut() {
                Some(row) if row.input == *input => row.ticks += 1,
                _ => rows.push(Row { ticks: 1, input: input.clone() }),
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
            engine: String::new(),
            hashes: Vec::new(),
            tables: Vec::new(),
            parts: Vec::new(),
            changes: Vec::new(),
        }
    }

    /// The same run for a game with these actions. The code asks for the actions that
    /// there are now, and not for those of the time when it was played.
    pub fn with_actions(mut self, actions: &Actions) -> SavedRun {
        let Ok(scene) = Scene::parse(&self.scene) else { return self };
        if scene.actions == *actions {
            return self;
        }
        let translation = actions.since(&scene.actions);
        for row in &mut self.inputs {
            row.input = Pads::from_bits(&row.input).translated(&translation).to_bits();
        }
        self.scene = Scene { actions: actions.clone(), ..scene }.write();
        self
    }

    /// One input for each tick.
    pub fn inputs(&self) -> Vec<Inputs> {
        let rows = self.inputs.iter();
        rows.flat_map(|row| std::iter::repeat_n(row.input.clone(), row.ticks as usize)).collect()
    }

    pub fn ticks(&self) -> u32 {
        self.inputs.iter().map(|row| row.ticks).sum()
    }

    /// The crash of a game that hung or ended by itself. Such a one names no system.
    pub fn lost(&self) -> Option<&CrashInfo> {
        self.crash.as_ref().filter(|crash| crash.system.is_empty())
    }

    /// The inputs to show the run with. The one that lost the game is left out,
    /// because it would do so again.
    pub fn inputs_to_show(&self) -> Vec<Inputs> {
        let mut inputs = self.inputs();
        if let Some(crash) = self.lost() {
            inputs.truncate(crash.tick.saturating_sub(1) as usize);
        }
        inputs
    }

    /// Whether the code is another one than in this run. A run that was kept for a test
    /// does not know.
    pub fn has_other_code(&self, project: &Folder) -> bool {
        self.code != 0 && self.code != code_stamp(project)
    }

    /// The version of Lindworm that it was played with, if that is known and not this one.
    pub fn other_engine(&self) -> Option<&str> {
        let engine = self.engine.as_str();
        Some(engine).filter(|engine| !engine.is_empty() && *engine != ENGINE_VERSION)
    }

    fn from_file(text: &str) -> Result<SavedRun, String> {
        let RunFile { seed, scenes, pads, engine } = RunFile::parse(text)?;
        let inputs: Vec<Inputs> = pads.iter().map(Pads::to_bits).collect();
        let run = SavedRun::new(Player::User, seed, &scenes.write(), &inputs);
        Ok(SavedRun { engine, ..run })
    }

    fn to_file(&self) -> Result<String, String> {
        let scenes = Scene::parse(&self.scene).map_err(|error| error.to_string())?;
        let pads = self.inputs().iter().map(|input| Pads::from_bits(input)).collect();
        let engine = self.engine.clone();
        Ok(RunFile { seed: self.seed, scenes, pads, engine }.write())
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
    /// If not, the note says why.
    pub is_readable: bool,
}

/// A run in the list.
#[derive(Clone, PartialEq, Debug)]
pub struct Listed {
    pub name: String,
    pub saved: SystemTime,
}

/// The runs of a project.
#[derive(Clone)]
pub struct Runs {
    folder: PathBuf,
    /// Those that tests repeat. They are a part of the project, and stay.
    kept: PathBuf,
}

impl Runs {
    pub fn of(project: &Folder) -> Runs {
        Runs { folder: project.working_folder().join("runs"), kept: project.path(RUNS) }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }

    /// All runs, from the newest to the oldest.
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
    /// is not read again. A run that cannot be read says why in its note.
    pub fn summaries(&self, known: &[Summary]) -> Vec<Summary> {
        let summary = |listed: Listed| {
            if let Some(known) = known.iter().find(|known| known.listed == listed) {
                return known.clone();
            }
            match self.load(&listed.name) {
                Ok(run) => {
                    let ticks = run.ticks();
                    let crash = run.crash.map(|crash| (crash.tick, crash.message));
                    Summary {
                        listed,
                        player: run.player,
                        note: run.note,
                        ticks,
                        crash,
                        is_readable: true,
                    }
                }
                Err(note) => {
                    let player = Player::of(&listed.name);
                    Summary { listed, player, note, ticks: 0, crash: None, is_readable: false }
                }
            }
        };
        self.list().into_iter().map(summary).collect()
    }

    /// The files with runs for tests, such as `bridge.run`.
    pub fn kept(&self) -> Vec<String> {
        let files = fs::read_dir(&self.kept).into_iter().flatten().flatten();
        let names = files.map(|file| file.file_name().to_string_lossy().into_owned());
        let mut names: Vec<String> = names.filter(|name| name.ends_with(KEPT)).collect();
        names.sort_unstable();
        names
    }

    /// The name of the file that a run gets when it is kept for a test.
    ///
    /// # Errors
    ///
    /// If it cannot have this name.
    pub fn name_to_keep(&self, typed: &str) -> Result<String, String> {
        let name = checked_name(typed.trim().trim_end_matches(KEPT))?;
        let file = format!("{name}{KEPT}");
        if self.kept.join(&file).exists() {
            return Err(format!("There is a file {RUNS}/{file} already."));
        }
        Ok(file)
    }

    /// Writes a run for a test, and returns the name of the file.
    ///
    /// # Errors
    ///
    /// If it cannot have this name, or if it cannot be written.
    pub fn keep(&self, run: &SavedRun, typed: &str) -> Result<String, String> {
        let file = self.name_to_keep(typed)?;
        let text = run.to_file()?;
        let written = fs::create_dir_all(&self.kept)
            .and_then(|()| lindworm_document::write_file(&self.kept.join(&file), text.as_bytes()));
        written.map_err(|error| format!("Cannot write {RUNS}/{file}: {error}"))?;
        Ok(file)
    }

    /// `name` can also be one of [`Runs::kept`].
    ///
    /// # Errors
    ///
    /// If there is no such run, with the names of those that exist.
    pub fn load(&self, name: &str) -> Result<SavedRun, String> {
        let mut names: Vec<String> = self.list().into_iter().map(|run| run.name).collect();
        let kept = self.kept();
        if kept.iter().any(|known| known == name) {
            let text = fs::read_to_string(self.kept.join(name)).map_err(|error| error.to_string());
            let run = text.and_then(|text| SavedRun::from_file(&text));
            return run.map_err(|problem| format!("Cannot read {RUNS}/{name}: {problem}"));
        }
        names.extend(kept);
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

    /// Saves a run under a new name, and returns that. The oldest ones above
    /// [`MOST_RUNS`] are deleted.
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
            // The new run is saved, so this is no failure of saving. An old one
            // that stays is tried again with the next.
            let _ = fs::remove_file(self.file(&format!("{prefix}-{old}")));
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

/// The number in a name such as `ai-12`.
fn number_of(name: &str) -> Option<u32> {
    let (player, number) = name.split_once('-')?;
    let is_known = [Player::User, Player::Ai].iter().any(|known| known.prefix() == player);
    number.parse().ok().filter(|_| is_known)
}

/// Changed files in `src` give another number. The manifest, the libraries and
/// the engine are not part of it, so it can only tell why a run goes differently,
/// not whether it does.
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
        Runs { kept: folder.join("for tests"), folder }
    }

    #[test]
    fn a_saved_run_has_the_same_inputs() {
        let runs = runs("same");
        // In the end, two players are there, and then nobody does anything.
        let mut inputs = [0, 0, 7, 7, 7, 0, 0].map(|number| vec![[number, u128::MAX, number]]);
        inputs[5] = vec![[0; 3], [1, 2, 3], [4, 5, 6]];
        inputs[6] = Vec::new();
        let mut run = SavedRun::new(Player::User, 3, "lindworm-scene 1\n", &inputs);
        run.hashes = vec![7, u32::MAX];
        run.tables = vec![TableHashes::new("place", &[], &[7, 7, 9])];
        run.parts = vec![TableHashes::new("log", &[], &[7, 9, 9])];
        assert_eq!((run.inputs(), run.ticks()), (inputs.to_vec(), 7));
        let name = runs.add(&run).unwrap();
        assert_eq!((name.as_str(), runs.load(&name)), ("you-1", Ok(run)));
        let problem = runs.load("ai-1").unwrap_err();
        assert!(problem.contains("you-1"), "{problem}");
        assert!(runs.load("../you-1").is_err());
        fs::remove_dir_all(runs.folder).unwrap();
    }

    #[test]
    fn a_run_for_a_test_can_be_opened_like_the_others() {
        let runs = runs("kept");
        let mut inputs = [0, 0, 7, 7].map(|number| vec![[number, 0, number]]).to_vec();
        inputs.push(vec![[7, 0, 0], [0, 0, 1], [2, 0, 0]]);
        let mut run = SavedRun::new(Player::User, 3, "lindworm-scene 1\n", &inputs);
        run.code = 5;
        run.engine = "0.0.1".to_owned();
        assert_eq!(runs.keep(&run, " Lost star "), Ok("Lost star.run".to_owned()));
        assert_eq!(runs.kept(), ["Lost star.run"]);
        assert_eq!(runs.load("Lost star.run"), Ok(SavedRun { code: 0, ..run.clone() }));
        assert!(runs.list().is_empty(), "it does not count as one of the last runs");
        assert!(runs.keep(&run, "Lost star.run").unwrap_err().contains("already"));
        assert!(runs.keep(&run, "../star").is_err() && runs.load("../you-1.run").is_err());
        fs::write(runs.kept.join("odd.run"), "nonsense").unwrap();
        let problem = runs.load("odd.run").unwrap_err();
        assert_eq!(problem, "Cannot read runs/odd.run: the run has no scenes");
        fs::remove_dir_all(runs.folder).unwrap();
    }

    /// The user keeps runs for a long time.
    #[test]
    fn runs_of_older_versions_can_be_read() {
        let run = SavedRun::new(Player::User, 3, "", &[vec![[7, 0, 0]], vec![[u128::MAX, 0, 0]]]);
        let text = serde_json::to_string(&run).unwrap();
        assert!(
            ["hashes", "tables", "parts", "engine"].iter().all(|field| !text.contains(field)),
            "older versions had none: {text}"
        );
        let old = text.replace(",0,0]", "]");
        assert!(old.contains(&format!("[[1,7],[1,{}]]", u128::MAX)), "{old}");
        assert_eq!(serde_json::from_str::<SavedRun>(&old).unwrap(), run);
        let wrong = text.replace(",0,0]", ",0]");
        assert!(serde_json::from_str::<SavedRun>(&wrong).is_err());
    }

    /// A run as this version saves it. Never change the text.
    #[test]
    fn a_run_of_today_can_be_read() {
        let text = r#"{"player":"Ai","note":"n","seed":3,"scene":"","inputs":[[2,7,0,0]],"log":[[1,"hi"]],"crash":null,"code":5,"engine":"0.1.9","hashes":[7],"tables":[{"component":"place","fields":1,"hashes":"0007"}],"parts":[{"component":"random numbers","fields":1,"hashes":"0007 =2"}]}"#;
        let run: SavedRun = serde_json::from_str(text).unwrap();
        assert_eq!((run.ticks(), run.engine.as_str(), run.parts.len()), (2, "0.1.9", 1));
        assert_eq!(serde_json::to_string(&run).unwrap(), text);
    }

    #[test]
    fn a_run_of_another_version_is_recognized() {
        let mut run = SavedRun::new(Player::User, 0, "", &[]);
        assert_eq!(run.other_engine(), None, "not known");
        run.engine = ENGINE_VERSION.to_owned();
        assert_eq!(run.other_engine(), None);
        run.engine = "0.0.1".to_owned();
        assert_eq!(run.other_engine(), Some("0.0.1"));
    }

    #[test]
    fn a_run_that_cannot_be_read_is_listed_with_the_reason() {
        let runs = runs("damaged");
        runs.add(&SavedRun::new(Player::User, 0, "", &[vec![[1, 0, 0]]])).unwrap();
        fs::write(runs.file("ai-1"), "{}").unwrap();
        let list = runs.summaries(&[]);
        let damaged = list.iter().find(|run| run.listed.name == "ai-1").expect("in the list");
        assert_eq!((list.len(), damaged.player), (2, Player::Ai));
        assert!(damaged.note.contains("`ai-1`: it is damaged"), "{}", damaged.note);

        let run =
            serde_json::to_string(&SavedRun::new(Player::Ai, 0, "", &[vec![[1, 0, 0]]])).unwrap();
        let endless = run.replace("[[1,1,0,0]]", "[[4000000000,1,0,0],[4000000000,2,0,0]]");
        assert_ne!(run, endless);
        fs::write(runs.file("ai-1"), endless).unwrap();
        let list = runs.summaries(&[]);
        let damaged = list.iter().find(|run| run.listed.name == "ai-1").expect("in the list");
        assert!(damaged.note.contains("nobody played 8000000000 ticks"), "{}", damaged.note);
        fs::remove_dir_all(runs.folder).unwrap();
    }

    #[test]
    fn a_run_is_saved_even_if_an_old_one_cannot_be_deleted() {
        let runs = runs("stuck");
        // A folder cannot be deleted like a file.
        fs::create_dir_all(runs.file("you-1")).unwrap();
        let run = SavedRun::new(Player::User, 0, "", &[vec![[1, 0, 0]]]);
        for _ in 0..MOST_RUNS {
            runs.add(&run).unwrap();
        }
        assert_eq!(runs.add(&run).unwrap(), format!("you-{}", MOST_RUNS + 2));
        fs::remove_dir_all(runs.folder).unwrap();
    }

    #[test]
    fn only_the_newest_runs_of_each_player_stay() {
        let runs = runs("newest");
        let user = SavedRun::new(Player::User, 0, "", &[vec![[1, 0, 0]]]);
        let ai = SavedRun::new(Player::Ai, 0, "", &[vec![[1, 0, 0]]]);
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
