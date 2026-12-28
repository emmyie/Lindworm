use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use lindworm_link::{
    ComponentInfo, FromGame, GameProcess, Hashes, Inputs, IssueInfo, Moment, Named, ObjectInfo,
    Received, Rows, ToGame, ValueName, Watched,
};
use lindworm_world::{EntityId, TICKS_PER_SECOND};

use crate::findings::why_it_strays;
use crate::project::{Folder, Problem, build_now};
use crate::runs::{ENDED_BY_ITSELF, NO_ANSWER, lost_message};
use crate::speed::Speed;
use crate::upgrade;

/// A tick, or the start of the game, that takes longer counts as an endless loop.
/// What is said when the AI gave up what the game was doing. Nobody hears it.
const GIVEN_UP: &str = "given up";
const LONGEST_TICK: Duration = Duration::from_secs(5);
/// An answer, or the next sign that the game still works on one. Going through a long run
/// once more can take minutes, but says so with each tick.
const LONGEST_ANSWER: Duration = Duration::from_secs(60);
const MOST_PRINTED: usize = 4000;

/// A game that runs without a window. Every call waits for the answer.
pub struct Game {
    process: GameProcess,
    /// Declared after the process, so that it is dropped when that has ended.
    copy: ProgramCopy,
    /// The program of cargo that was copied.
    built: PathBuf,
    /// It did not answer once, so its answers may no longer fit the questions.
    has_failed: bool,
    pub components: Vec<ComponentInfo>,
    pub tables: Vec<ComponentInfo>,
    /// Their paths in the code, such as `bots::careful`.
    pub bots: Vec<String>,
    /// The same for what is checked after every tick.
    pub checks: Vec<String>,
    /// What the compiler complains about, even though it builds.
    pub warnings: Vec<String>,
    /// What the game printed since it started the last run.
    pub printed: String,
    /// How long the rules of the last run took.
    pub speed: Speed,
    /// See [`FromGame::DoesNotRepeat`].
    strays_from: Option<u32>,
}

/// The game, just built.
pub struct Build {
    program: PathBuf,
    /// What the compiler complains about.
    warnings: Vec<String>,
}

impl Build {
    /// Lets cargo build what changed.
    ///
    /// # Errors
    ///
    /// With everything the compiler complains about.
    pub fn now(project: &Folder) -> Result<Build, String> {
        let finished = build_now(project);
        let Some(program) = finished.program else {
            return Err(format!("The code does not build:\n{}", describe(&finished.problems)));
        };
        let warnings = finished.problems.iter().map(|problem| match &problem.place {
            Some((file, line, _)) => format!("{} (src/{file}:{line})", problem.text),
            None => problem.text.clone(),
        });
        Ok(Build { program, warnings: warnings.collect() })
    }
}

/// The copy of the program that a game runs from. It is deleted right after the start,
/// or with the game on Windows, which refuses that while the program runs.
struct ProgramCopy {
    path: PathBuf,
    /// Still tells what is in the copy when that is deleted.
    file: File,
}

impl ProgramCopy {
    fn bytes(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.file.rewind()?;
        self.file.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

impl Drop for ProgramCopy {
    fn drop(&mut self) {
        // The folder is only for these, so one that stays does no harm.
        let _ = fs::remove_file(&self.path);
    }
}

/// What the game said when a run was repeated.
pub struct Repeated {
    pub issues: Vec<IssueInfo>,
    pub log: Vec<(u32, String)>,
    pub moment: Moment,
}

/// What a bot did.
#[derive(Default)]
pub struct BotRun {
    /// Also the one of a tick that could not be finished.
    pub inputs: Vec<Inputs>,
    /// What the rules wrote in each finished tick.
    pub logs: Vec<Vec<String>>,
    /// What is wrong with the code of the bot. The rules are not to blame.
    pub problem: Option<String>,
}

/// The game hangs or ended by itself.
pub struct Lost {
    /// The tick that could not be finished.
    pub tick: u32,
    pub problem: String,
}

impl From<Lost> for String {
    fn from(lost: Lost) -> String {
        format!("Tick {}: {}", lost.tick, lost.problem)
    }
}

impl Game {
    /// Builds the project and starts it.
    ///
    /// # Errors
    ///
    /// With everything the compiler complains about.
    pub fn build(project: &Folder) -> Result<Game, String> {
        Game::start(project, Build::now(project)?)
    }

    /// Starts a game that was just built.
    ///
    /// # Errors
    ///
    /// If it cannot be started.
    pub fn start(project: &Folder, build: Build) -> Result<Game, String> {
        // The next build must be able to replace the program, and a game that is kept
        // runs from its own copy while the next one is made.
        static COPIES: AtomicU32 = AtomicU32::new(0);
        let number = COPIES.fetch_add(1, Ordering::Relaxed);
        let (server, suffix) = (std::process::id(), std::env::consts::EXE_SUFFIX);
        // The editor clears the folder of its own programs when it starts.
        let folder = project.working_folder().join("ai");
        let path = folder.join(format!("ai-{server}-{number}{suffix}"));
        let file = fs::create_dir_all(&folder)
            .and_then(|()| fs::copy(&build.program, &path))
            .and_then(|_| File::open(&path))
            .map_err(|error| format!("Cannot copy the game: {error}"))?;
        let copy = ProgramCopy { path: path.clone(), file };
        let process = GameProcess::start(&path, project.root())
            .map_err(|error| format!("Cannot start the game: {error}"))?;
        let mut game = Game {
            process,
            copy,
            built: build.program,
            has_failed: false,
            components: Vec::new(),
            tables: Vec::new(),
            bots: Vec::new(),
            checks: Vec::new(),
            warnings: build.warnings,
            printed: String::new(),
            speed: Speed::default(),
            strays_from: None,
        };
        match game.next(LONGEST_TICK)? {
            FromGame::Ready { components, tables, bots, checks, rules, .. } => {
                game.tables = tables;
                game.speed = Speed::new(rules);
                game.components = components;
                game.bots = bots;
                game.checks = checks;
            }
            _ => return Err(unexpected()),
        }
        // Where a running program can be deleted, it goes now, so that none stays behind
        // if this server is killed while it keeps the game.
        let _ = fs::remove_file(&path);
        Ok(game)
    }

    /// Whether it runs the program of this build. The bytes tell, and not the time of
    /// the file: cargo copies a program that did not change on every build if it keeps
    /// what it builds on another drive.
    pub fn is_of(&mut self, build: &Build) -> bool {
        let is_same = |own| fs::read(&build.program).is_ok_and(|built| built == own);
        self.built == build.program && self.copy.bytes().is_ok_and(is_same)
    }

    /// Whether the game is still there, and does the last second of its run of `end`
    /// ticks once more as it did before. One that did not answer in time, or that was
    /// found to stray, is not trusted again.
    pub fn still_repeats(&mut self, end: u32) -> bool {
        if self.has_failed || self.strays_from.is_some() {
            return false;
        }
        // Near the end, the state at the start of every second is kept, to compare with.
        let first = (end / TICKS_PER_SECOND).saturating_sub(1) * TICKS_PER_SECOND;
        let last = first + TICKS_PER_SECOND;
        self.process.send(ToGame::History { values: Vec::new(), first, last });
        let answer = self.answer(LONGEST_TICK);
        matches!(answer, Ok(FromGame::History { .. })) && self.strays_from.is_none()
    }

    fn next(&mut self, longest: Duration) -> Result<FromGame, String> {
        let mut answer = self.wait_for_message(longest);
        while matches!(answer, Ok(FromGame::Working)) {
            answer = self.wait_for_message(longest);
        }
        self.has_failed |= answer.is_err();
        answer
    }

    /// Like [`next`](Self::next), but goes on waiting while the game repeats ticks for it.
    fn answer(&mut self, longest: Duration) -> Result<FromGame, String> {
        loop {
            match self.next(longest)? {
                FromGame::Repeating { .. } => {}
                answer => return Ok(answer),
            }
        }
    }

    fn wait_for_message(&mut self, longest: Duration) -> Result<FromGame, String> {
        let start = Instant::now();
        while let Some(rest) = longest.checked_sub(start.elapsed()) {
            match self.process.wait(rest) {
                Some(Received::Message(FromGame::DoesNotRepeat { tick })) => {
                    self.strays_from = Some(tick);
                }
                Some(Received::Message(message)) => return Ok(message),
                Some(Received::Output(text)) => self.print(&text),
                Some(Received::OtherVersion) => return Err(unexpected()),
                Some(Received::Ended) => {
                    return Err(lost_message(&format!("{ENDED_BY_ITSELF}."), &self.printed));
                }
                None => {}
            }
        }
        Err(format!("{NO_ANSWER}."))
    }

    /// Says so if ticks were done again since the start of the run, and came out
    /// differently.
    pub fn strays(&self) -> Option<String> {
        Some(format!("This run does not repeat. {}", why_it_strays(self.strays_from?)))
    }

    fn print(&mut self, text: &str) {
        self.printed.push_str(text);
        let too_much = self.printed.len().saturating_sub(MOST_PRINTED);
        let cut = (too_much..).find(|place| self.printed.is_char_boundary(*place));
        self.printed.drain(..cut.unwrap_or(0));
    }

    /// Starts anew, and repeats these inputs up to the end or to a crash. `go_on` is told
    /// how many ticks are done, and says whether to go on. If it says no, the game is in
    /// the middle of the run, and can only be ended.
    pub fn run(
        &mut self,
        seed: u64,
        scene: &str,
        inputs: Vec<Inputs>,
        go_on: &mut dyn FnMut(u32) -> bool,
    ) -> Result<Repeated, Lost> {
        self.printed.clear();
        self.strays_from = None;
        self.speed.replace(Vec::new());
        self.process.send(ToGame::Run { seed, scene: scene.to_owned(), inputs, show: u32::MAX });
        let mut found = Vec::new();
        let mut lines = Vec::new();
        let mut done = 0;
        loop {
            let message = self.next(LONGEST_TICK);
            match message.map_err(|problem| Lost { tick: done + 1, problem })? {
                FromGame::Started { issues } => found = issues,
                FromGame::Repeating { tick } => {
                    done = tick;
                    if !go_on(done) {
                        self.has_failed = true;
                        return Err(Lost { tick: done + 1, problem: GIVEN_UP.to_owned() });
                    }
                }
                FromGame::Repeated { log, times } => {
                    lines = log;
                    self.speed.replace(times);
                }
                FromGame::Moment(moment) => {
                    return Ok(Repeated { issues: found, log: lines, moment: *moment });
                }
                _ => return Err(Lost { tick: done + 1, problem: unexpected() }),
            }
        }
    }

    /// Goes one tick further.
    pub fn step(&mut self, input: Inputs) -> Result<Moment, String> {
        self.process.send(ToGame::Step { input });
        let mut moment = self.moment(LONGEST_TICK)?;
        if let Some(work) = moment.work.take() {
            self.speed.add(moment.tick, work.rules);
        }
        Ok(moment)
    }

    /// Lets a bot go on for at most this many ticks. There is no moment if the
    /// game was lost. `go_on` is like that of [`run`](Self::run).
    pub fn play(
        &mut self,
        bot: &str,
        ticks: u32,
        go_on: &mut dyn FnMut(usize) -> bool,
    ) -> (BotRun, Result<Moment, String>) {
        self.process.send(ToGame::Play { bot: bot.to_owned(), ticks });
        let mut run = BotRun::default();
        loop {
            match self.next(LONGEST_TICK) {
                Ok(FromGame::Pressed { input }) => {
                    run.inputs.push(input);
                    if !go_on(run.inputs.len()) {
                        self.has_failed = true;
                        return (run, Err(GIVEN_UP.to_owned()));
                    }
                }
                Ok(FromGame::Played { log, times }) => {
                    run.logs.push(log);
                    self.speed.push(times);
                }
                Ok(FromGame::BotDone { problem }) => {
                    run.problem = problem;
                    let moment = self.moment(LONGEST_ANSWER);
                    return (run, moment);
                }
                Ok(_) => return (run, Err(unexpected())),
                Err(problem) => {
                    if run.inputs.len() == run.logs.len() {
                        run.problem = Some(problem.clone());
                    }
                    return (run, Err(problem));
                }
            }
        }
    }

    pub fn show(&mut self, tick: u32) -> Result<Moment, String> {
        self.process.send(ToGame::Show { tick });
        self.moment(LONGEST_ANSWER)
    }

    fn moment(&mut self, longest: Duration) -> Result<Moment, String> {
        match self.answer(longest)? {
            FromGame::Moment(moment) => Ok(*moment),
            _ => Err(unexpected()),
        }
    }

    /// The values of all objects after a tick.
    pub fn values(&mut self, tick: u32) -> Result<Vec<Watched>, String> {
        self.process.send(ToGame::Values { tick });
        match self.answer(LONGEST_ANSWER)? {
            FromGame::Values(values) => Ok(values),
            _ => Err(unexpected()),
        }
    }

    /// Numbers for the state on every tick of the run.
    pub fn hashes(&mut self) -> Result<Hashes, String> {
        self.process.send(ToGame::Hashes);
        match self.answer(LONGEST_ANSWER)? {
            FromGame::Hashes(hashes) => Ok(hashes),
            _ => Err(unexpected()),
        }
    }

    /// The inputs of the run, made as short as they can be while the same goes wrong.
    /// Nothing if nothing does.
    pub fn shorten(&mut self) -> Result<Option<Vec<Inputs>>, String> {
        self.process.send(ToGame::Shorten);
        match self.answer(LONGEST_ANSWER)? {
            FromGame::Shortened { inputs } => Ok(inputs),
            _ => Err(unexpected()),
        }
    }

    pub fn history(
        &mut self,
        values: Vec<ValueName>,
        first: u32,
        last: u32,
    ) -> Result<(Rows, Vec<Named>), String> {
        self.process.send(ToGame::History { values, first, last });
        match self.answer(LONGEST_ANSWER)? {
            FromGame::History { rows, named } => Ok((rows, named)),
            _ => Err(unexpected()),
        }
    }
}

/// A lasting name for an object: its id in the scene, or `#` and a number if the
/// rules added it, or if it is inside of a copy or a level. Those can share their
/// ids in the scenes.
pub fn id_of(object: &ObjectInfo) -> String {
    match object.scene_id.filter(|_| object.part_of.is_none()) {
        Some(id) => format!("{id:08x}"),
        None => format!("{:?}", EntityId::from_bits(object.id)),
    }
}

/// The name of an object, after those of the level and the copies that it came
/// with, such as `cave/Way out/Sign`. `all` are the objects to find those in.
pub fn path_of(object: &ObjectInfo, all: &[ObjectInfo]) -> String {
    let outer = |inner: &&ObjectInfo| all.iter().find(|other| Some(other.id) == inner.part_of);
    // Rules could make a circle, which must not go on forever.
    let chain = std::iter::successors(Some(object), outer).take(16);
    let mut names: Vec<&str> = chain.map(|object| object.name.as_str()).collect();
    names.reverse();
    names.join("/")
}

/// The path of an object with its id.
pub fn label(object: &ObjectInfo, all: &[ObjectInfo]) -> String {
    format!("{} ({})", path_of(object, all), id_of(object))
}

/// The objects that have this id, or else this name or the end of this path.
pub fn find<'a>(objects: &'a [ObjectInfo], wanted: &str) -> Vec<&'a ObjectInfo> {
    let wanted = wanted.trim();
    if let Some(object) = objects.iter().find(|object| id_of(object) == wanted) {
        return vec![object];
    }
    let in_scene = u32::from_str_radix(wanted, 16).ok().filter(|_| wanted.len() == 8);
    if in_scene.is_some() && objects.iter().any(|object| object.scene_id == in_scene) {
        return objects.iter().filter(|object| object.scene_id == in_scene).collect();
    }
    let wanted = wanted.to_ascii_lowercase();
    let is_wanted = |object: &&ObjectInfo| {
        let path = path_of(object, objects).to_ascii_lowercase();
        path.strip_suffix(&wanted).is_some_and(|before| before.is_empty() || before.ends_with('/'))
    };
    objects.iter().filter(is_wanted).collect()
}

/// What to say if `wanted` can mean several objects of scenes. Those that rules
/// add often share a name, and are not asked about.
pub fn several(found: &[&ObjectInfo], wanted: &str, all: &[ObjectInfo]) -> Option<String> {
    if found.len() < 2 || found.iter().all(|object| object.scene_id.is_none()) {
        return None;
    }
    let labels: Vec<String> = found.iter().map(|object| label(object, all)).collect();
    Some(format!("Several objects are `{wanted}`: {}.", labels.join(", ")))
}

/// The paths of objects, with a count for those that share one.
pub fn names_of(objects: &[ObjectInfo], all: &[ObjectInfo]) -> String {
    let mut names: Vec<(String, u32)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for object in objects {
        let path = path_of(object, all);
        match places.get(&path) {
            Some(place) => names[*place].1 += 1,
            None => {
                places.insert(path.clone(), names.len());
                names.push((path, 1));
            }
        }
    }
    let names = names.into_iter().map(|(name, count)| match count {
        1 => name,
        _ => format!("{count} x {name}"),
    });
    names.collect::<Vec<_>>().join(", ")
}

fn unexpected() -> String {
    "The game gave an answer that does not fit. Was it built with another version of the engine?"
        .to_owned()
}

/// Errors first, in the words of the compiler.
fn describe(problems: &[Problem]) -> String {
    const MOST: usize = 10;
    let errors: Vec<&Problem> = problems.iter().filter(|problem| problem.is_error).collect();
    let mut text = String::new();
    for problem in errors.iter().take(MOST) {
        let full = problem.full.trim();
        text.push_str(if full.is_empty() { &problem.text } else { full });
        for detail in problem.details.iter().filter(|_| full.is_empty()) {
            text.push_str(&format!("\n  {detail}"));
        }
        if let Some(advice) = upgrade::explanation(&problem.text).filter(|_| !full.is_empty()) {
            text.push_str(&format!("\n{advice}"));
        }
        text.push_str("\n\n");
    }
    if errors.len() > MOST {
        text.push_str(&format!("... and {} more errors.", errors.len() - MOST));
    }
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(id: u64, name: &str, scene_id: Option<u32>, part_of: Option<u64>) -> ObjectInfo {
        let (name, parent) = (name.to_owned(), part_of);
        ObjectInfo { id, name, scene_id, part_of, parent, far_away: false }
    }

    #[test]
    fn objects_of_copies_are_told_apart_by_their_paths() {
        let all = [
            object(1, "Sign", Some(3), None),
            object(2, "levels/cave", None, None),
            object(3, "Way out", Some(2), Some(2)),
            object(4, "Sign", Some(3), Some(3)),
            object(5, "Spark", None, None),
            object(6, "Spark", None, None),
        ];
        let ids = |wanted: &str| -> Vec<u64> {
            find(&all, wanted).iter().map(|object| object.id).collect()
        };
        assert_eq!(ids("sign"), [1, 4]);
        assert_eq!(ids("cave/way out/Sign"), [4]);
        assert_eq!(ids("Way out/Sign"), [4]);
        assert!(ids("out/Sign").is_empty(), "only whole names");
        assert_eq!(ids("00000003"), [1], "the one of the main scene");
        assert_eq!(ids("00000002"), [3], "the only one with this id");
        assert_eq!(ids("#4.0"), [4]);
        let problem = several(&find(&all, "Sign"), "Sign", &all).unwrap();
        assert!(problem.contains("Sign (00000003), levels/cave/Way out/Sign (#4.0)"), "{problem}");
        assert_eq!(several(&find(&all, "Spark"), "Spark", &all), None);
        assert_eq!(names_of(&all[3..], &all), "levels/cave/Way out/Sign, 2 x Spark");
    }
}
