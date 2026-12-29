//! A run of the game: started, frozen, rewound, and repeated with new code or a
//! new scene.

#[cfg(test)]
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lindworm_link::{
    BrokenCheck, ComponentInfo, CrashInfo, FieldKind, FromGame, GameProcess, Inputs, IssueInfo,
    Moment, Received, Scenery, SettingsInfo, Soundscape, ToGame, Traces, WishInfo, Work,
};
use lindworm_player::{LONGEST_CATCH_UP, between};
use lindworm_world::{Actions, Pads, Scene, TICKS_PER_SECOND};

use crate::runs::{ENDED_BY_ITSELF, NO_ANSWER, Player, SavedRun, lost_message};
use crate::speed::Speed;
use crate::stats::Trouble;

/// Ticks that were asked for but did not come yet. With more, the game is too
/// slow, and waits instead of falling behind.
const MOST_OPEN_QUESTIONS: u32 = 6;
/// The same while ticks come late. Every tick that waits in line shows later what the player
/// does, so there is only the one that is worked on and the next.
const MOST_WHILE_LATE: u32 = 2;
/// How long one tick takes.
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// How many times longer a tick takes in slow motion.
const SLOWDOWN: u32 = 4;
/// How long a frame waits for a tick. Most only take a fraction of this.
const LONGEST_WAIT: Duration = Duration::from_millis(2);
/// How long a frame reads what the game sent. A game can print faster than that, and
/// the rest is for the next frame.
const LONGEST_READ: Duration = Duration::from_millis(4);
/// A game that says nothing for this long hangs, and is ended. The AI tools wait a
/// little longer for each tick. See `mcp/game.rs`.
const PATIENCE: Duration = Duration::from_secs(4);
/// A run that is repeated in less time than this only seems to blink.
const A_MOMENT: Duration = Duration::from_millis(300);
const MOST_OUTPUT_LINES: usize = 2000;
/// In bytes. A longer line is cut, and [`CUT`] says so.
const LONGEST_OUTPUT_LINE: usize = 10_000;
const CUT: char = '\u{2026}';
/// How many of the lines that a lost game printed last are saved with its run, and
/// how many letters of each.
const LAST_LINES: usize = 10;
const LONGEST_LAST_LINE: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Stopped,
    Running,
    Frozen,
}

/// Those of its settings that change the window of a game, with nothing in what moves by itself.
fn window_wish(settings: &SettingsInfo) -> SettingsInfo {
    let SettingsInfo { full_screen, resolution, vsync, fps_cap, .. } = *settings;
    let SettingsInfo { brightness, whole_pixels, low_latency, background_fps_cap, .. } = *settings;
    SettingsInfo {
        full_screen,
        resolution,
        vsync,
        fps_cap,
        brightness,
        whole_pixels,
        low_latency,
        background_fps_cap,
        ..SettingsInfo::default()
    }
}

/// What the statistics show about the time since they asked last.
#[derive(Default)]
pub struct News {
    /// Of the ticks that were played.
    pub works: Vec<Work>,
    pub trouble: Trouble,
    /// How long a frame waited for the game.
    pub waited: Duration,
}

/// A run that should be saved.
pub struct Kept {
    pub run: SavedRun,
    /// Where it was saved before it went on.
    pub name: Option<String>,
    /// What the player had chosen at its end, as in [`Moment::chosen`].
    pub chosen: Vec<String>,
    number: u32,
}

/// The game of a project, whether it is being played or not.
pub struct Run {
    folder: PathBuf,
    program: Option<PathBuf>,
    process: Option<GameProcess>,
    is_ready: bool,
    components: Vec<ComponentInfo>,
    /// The tables of data, with the fields of their rows.
    tables: Vec<ComponentInfo>,
    phase: Phase,

    /// Counts the runs, so that a new one is not saved over the last.
    number: u32,
    /// The name it was saved under.
    name: Option<String>,
    /// Something was played that is not saved yet.
    must_keep: bool,
    kept: Option<Kept>,

    // Enough to repeat the run.
    seed: u64,
    scene: String,
    inputs: Vec<Inputs>,
    /// What the inputs mean, as the scene says it.
    actions: Actions,
    /// What the player had chosen before it. See [`Chosen::lines`](lindworm_world::Chosen::lines).
    chosen: Vec<String>,
    /// The inputs as they were with other lists of actions. When an action is removed,
    /// what was played with it is lost, unless that is undone.
    older_inputs: Vec<(Actions, Vec<Inputs>)>,
    /// What the rules want to happen to the keys. Only a game that is played gets
    /// that, and not one that is repeated or looked at.
    wish: Option<WishInfo>,
    /// The players who have to leave.
    sent_away: Vec<i32>,

    /// The tick to look at, which the game may not have reached with new code.
    tick: u32,
    moment: Option<Moment>,
    /// What was drawn one tick earlier, for smooth movement.
    previous: Option<Vec<Scenery>>,
    /// What there is to hear since the last time.
    sounds: Vec<Soundscape>,
    clock: Duration,
    /// The frozen run is shown tick by tick, as it was played.
    is_watching: bool,
    /// Somebody played it here, and did not only open it to watch.
    is_played: bool,
    /// What the game wanted from the window last. Nothing before its first moment.
    window: Option<SettingsInfo>,
    is_slow: bool,

    /// The run must be repeated, because its scene or its program changed.
    must_repeat: bool,
    /// Repeating is held back while a paint stroke goes on. What would be sent is
    /// the scene from before the stroke anyway; what was painted goes out once,
    /// when the stroke ends.
    hold_repeat: bool,
    /// The scene changed, and [`Run::change_scene`] brings it once the game can take it.
    /// Until then the run stands still.
    awaits_scene: bool,
    must_show: bool,
    open_questions: u32,
    last_answer: Instant,
    /// The last tick that was done again while a run is repeated.
    repeated: Option<u32>,
    repeats_since: Instant,

    watched: Option<u64>,
    /// The shape of what shows the game, if the game knows it already.
    told_window: Option<u16>,
    traces: Option<Traces>,
    must_trace: bool,
    /// Traces were asked for and did not come yet.
    open_traces: u32,
    /// How many of those are about the run as it was before it changed.
    old_traces: u32,
    /// The traces are about the run as it is, so a tick can be added to them.
    can_extend: bool,

    pub issues: Vec<IssueInfo>,
    strays_from: Option<u32>,
    log: Vec<(u32, String)>,
    /// Goes up when lines of the log go away, so that it is not only longer than before.
    log_version: u32,
    speed: Speed,
    news: News,
    output: Vec<String>,
    /// The game was started again after it was lost, and repeats the run. What it
    /// prints doing that was printed before.
    is_after_loss: bool,
    /// Why there is no game, if it ended by itself.
    failure: Option<String>,
    /// The scenes of the runs that were sent, for tests that count them. Without a
    /// game they would be dropped unseen.
    #[cfg(test)]
    sent_scenes: RefCell<Vec<String>>,
}

impl Run {
    pub fn new(folder: &Path) -> Run {
        Run {
            folder: folder.to_owned(),
            program: None,
            process: None,
            is_ready: false,
            components: Vec::new(),
            tables: Vec::new(),
            phase: Phase::Stopped,
            number: 0,
            name: None,
            must_keep: false,
            kept: None,
            seed: 0,
            scene: String::new(),
            inputs: Vec::new(),
            actions: Actions::default(),
            chosen: Vec::new(),
            older_inputs: Vec::new(),
            wish: None,
            sent_away: Vec::new(),
            tick: 0,
            moment: None,
            previous: None,
            sounds: Vec::new(),
            clock: Duration::ZERO,
            is_watching: false,
            is_played: false,
            window: None,
            is_slow: false,
            must_repeat: false,
            hold_repeat: false,
            awaits_scene: false,
            must_show: false,
            open_questions: 0,
            last_answer: Instant::now(),
            repeated: None,
            repeats_since: Instant::now(),
            watched: None,
            told_window: None,
            traces: None,
            must_trace: false,
            open_traces: 0,
            old_traces: 0,
            can_extend: false,
            issues: Vec::new(),
            strays_from: None,
            log: Vec::new(),
            log_version: 0,
            speed: Speed::default(),
            news: News::default(),
            output: Vec::new(),
            is_after_loss: false,
            failure: None,
            #[cfg(test)]
            sent_scenes: RefCell::new(Vec::new()),
        }
    }

    // What the panels show

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn is_watching(&self) -> bool {
        self.is_watching
    }

    /// Whether somebody plays, also while the game is frozen. Not for a saved run that is
    /// only watched.
    pub fn is_played(&self) -> bool {
        self.is_played && self.phase != Phase::Stopped
    }

    /// Whether the running game wants something else from the window than when this was
    /// asked last. What a run starts with is no change.
    pub fn has_changed_window(&mut self) -> bool {
        let Some(moment) = &self.moment else { return false };
        let now = window_wish(&moment.settings);
        let is_new = self.window.as_ref().is_some_and(|last| *last != now);
        self.window = Some(now);
        self.phase == Phase::Running && is_new
    }

    pub fn is_slow(&self) -> bool {
        self.is_slow
    }

    /// How far the game has come with doing the run again, and how far it has to go.
    /// Nothing if that only takes a moment.
    pub fn repeating(&self) -> Option<(u32, u32)> {
        let done = self.repeated.filter(|_| self.repeats_since.elapsed() > A_MOMENT)?;
        Some((done, self.inputs.len() as u32))
    }

    /// Whether there is a program that can be played.
    pub fn is_ready(&self) -> bool {
        self.is_ready
    }

    /// Whether the game has nothing left to do.
    #[cfg(test)]
    pub fn is_settled(&self) -> bool {
        let is_up_to_date = self.phase == Phase::Stopped || !self.must_repeat && !self.awaits_scene;
        self.is_ready && self.open_questions == 0 && is_up_to_date
    }

    pub fn components(&self) -> &[ComponentInfo] {
        &self.components
    }

    pub fn tables(&self) -> &[ComponentInfo] {
        &self.tables
    }

    pub fn components_mut(&mut self) -> &mut [ComponentInfo] {
        &mut self.components
    }

    /// A frozen run that nobody played.
    #[cfg(test)]
    pub fn pretend(&mut self, moment: Moment, log: &[(u32, &str)]) {
        self.is_ready = true;
        self.phase = Phase::Frozen;
        self.moment = Some(moment);
        self.log = log.iter().map(|(tick, line)| (*tick, (*line).to_owned())).collect();
    }

    /// As if its rules had taken this long.
    #[cfg(test)]
    pub fn pretend_speed(&mut self, rules: &[&str], ticks: Vec<lindworm_link::RuleTimes>) {
        self.speed = Speed::new(rules.iter().map(|rule| (*rule).to_owned()).collect());
        self.speed.replace(ticks);
    }

    /// The tick that the game was asked for, which it may not have shown yet.
    #[cfg(test)]
    pub fn wanted_tick(&self) -> u32 {
        self.tick
    }

    /// As if a game with these components was built.
    #[cfg(test)]
    pub fn know_components(&mut self, components: Vec<ComponentInfo>) {
        self.components = components;
        self.is_ready = true;
    }

    /// The same for its tables of data.
    #[cfg(test)]
    pub fn know_tables(&mut self, tables: Vec<ComponentInfo>) {
        self.tables = tables;
        self.is_ready = true;
    }

    pub fn moment(&self) -> Option<&Moment> {
        self.moment.as_ref().filter(|_| self.phase != Phase::Stopped)
    }

    /// Shows this moment, as if a game that stands still had sent it.
    #[cfg(test)]
    pub fn show_moment(&mut self, moment: Moment) {
        self.phase = Phase::Frozen;
        self.receive_moment(moment);
    }

    /// The first check of the game that did not hold in this run.
    pub fn broken_check(&self) -> Option<&BrokenCheck> {
        self.moment()?.broken.as_ref()
    }

    /// The tick on the screen, and the last tick of the run.
    pub fn ticks(&self) -> (u32, u32) {
        self.moment().map_or((0, 0), |moment| (moment.tick, moment.end))
    }

    pub fn crash(&self) -> Option<&CrashInfo> {
        self.moment()?.crash.as_ref()
    }

    /// See [`FromGame::DoesNotRepeat`].
    pub fn strays_from(&self) -> Option<u32> {
        self.strays_from
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn log(&self) -> &[(u32, String)] {
        &self.log
    }

    pub fn log_version(&self) -> u32 {
        self.log_version
    }

    /// Whole lines that the game printed. The last one may not be complete.
    pub fn output(&self) -> &[String] {
        &self.output
    }

    pub fn clear_output(&mut self) {
        self.output.clear();
    }

    pub fn traces(&self) -> Option<&Traces> {
        self.traces.as_ref().filter(|traces| Some(traces.object) == self.watched)
    }

    pub fn watched(&self) -> Option<u64> {
        self.watched
    }

    /// Whether ticks follow each other on the screen.
    pub fn is_moving(&self) -> bool {
        self.phase == Phase::Running || self.is_watching
    }

    /// What there is to hear since the last time, tick by tick.
    pub fn take_sounds(&mut self) -> Vec<Soundscape> {
        std::mem::take(&mut self.sounds)
    }

    /// What to draw now. A running game is shown between its last two ticks, so
    /// that movement is smooth on every screen.
    pub fn views(&self) -> Option<Vec<Scenery>> {
        let now = &self.moment()?.views;
        let before = self.previous.as_ref().filter(|_| self.is_moving());
        let Some(before) = before else { return Some(now.clone()) };
        // While a tick is late, what is shown must not go back to the one before.
        let is_late = self.open_questions > 0;
        let part = if is_late { 1.0 } else { self.clock.as_secs_f32() / self.pace().as_secs_f32() };
        let part = part.min(1.0);
        Some(between(before, now, part))
    }

    /// How long one tick is shown.
    fn pace(&self) -> Duration {
        if self.is_slow { TICK * SLOWDOWN } else { TICK }
    }

    /// Another number for each run, also for one that goes on in another way.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// How long its rules took.
    pub fn speed(&self) -> &Speed {
        &self.speed
    }

    pub fn take_news(&mut self) -> News {
        std::mem::take(&mut self.news)
    }

    // What the user does

    pub fn play(&mut self, seed: u64, scene: String) {
        self.begin(seed, scene, Vec::new());
        self.phase = Phase::Running;
        self.is_played = true;
    }

    /// Shows a saved run from its start, as it was played.
    pub fn open(&mut self, run: &SavedRun) {
        self.begin(run.seed, run.scene.clone(), run.inputs_to_show());
        self.phase = Phase::Frozen;
        self.is_watching = true;
        self.is_played = false;
    }

    fn begin(&mut self, seed: u64, scene: String, inputs: Vec<Inputs>) {
        self.keep(None);
        self.number += 1;
        self.name = None;
        self.seed = seed;
        let start = Scene::parse(&scene).unwrap_or_default();
        (self.actions, self.chosen) = (start.actions, start.chosen.lines(&start.game));
        self.scene = scene;
        self.inputs = inputs;
        self.older_inputs.clear();
        self.wish = None;
        self.sent_away.clear();
        self.log.clear();
        self.log_version += 1;
        self.speed.replace(Vec::new());
        self.output.clear();
        self.is_after_loss = false;
        self.tick = 0;
        self.moment = None;
        self.previous = None;
        // Ends what was going on in the last run.
        self.sounds = vec![Soundscape::default()];
        self.watched = None;
        self.traces = None;
        self.is_watching = false;
        self.window = None;
        self.must_repeat = true;
        self.awaits_scene = false;
        self.must_show = false;
        self.clock = Duration::ZERO;
        self.failure = None;
        if self.process.is_none() {
            self.start_process();
        }
    }

    /// What the player had chosen before the run, in lines.
    pub fn chosen_before(&self) -> &[String] {
        &self.chosen
    }

    pub fn stop(&mut self) {
        self.keep(None);
        // With a game to play, why the last one was lost no longer matters.
        if self.process.is_some() {
            self.failure = None;
        }
        self.phase = Phase::Stopped;
        self.awaits_scene = false;
        self.is_watching = false;
        self.watched = None;
        self.traces = None;
    }

    /// Stops a running game, or the repetition of a frozen one.
    pub fn freeze(&mut self) {
        self.is_watching = false;
        if self.phase == Phase::Running {
            self.phase = Phase::Frozen;
            self.must_trace = true;
        }
    }

    /// Looks at an earlier or later tick of the run.
    pub fn show(&mut self, tick: u32) {
        self.freeze();
        if self.phase == Phase::Frozen {
            self.tick = tick.min(self.ticks().1);
            self.must_show = true;
        }
    }

    /// Shows the frozen run from the tick on the screen to its end, or from the
    /// start if this is the end. Nothing is played or forgotten.
    pub fn watch_again(&mut self) {
        let (tick, end) = self.ticks();
        if self.phase != Phase::Frozen || end == 0 {
            return;
        }
        if tick == end {
            self.show(0);
        }
        self.is_watching = true;
        self.previous = None;
        self.clock = Duration::ZERO;
    }

    pub fn toggle_slow_motion(&mut self) {
        self.is_slow = !self.is_slow;
        self.clock = Duration::ZERO;
    }

    /// Goes on from the tick on the screen. What came after it is forgotten.
    pub fn play_on(&mut self) {
        let (tick, end) = self.ticks();
        let is_over = self.crash().is_some() && tick == end;
        if self.phase != Phase::Frozen || !self.is_ready || is_over {
            return;
        }
        self.cut(tick);
        self.failure = None;
        self.is_watching = false;
        self.is_played = true;
        self.phase = Phase::Running;
        self.clock = Duration::ZERO;
    }

    /// Goes one tick further with these inputs, even at the end.
    pub fn step(&mut self, input: Inputs) {
        let (tick, end) = self.ticks();
        if tick < end {
            self.show(tick + 1);
        } else if self.phase == Phase::Frozen
            && self.is_ready
            && self.open_questions == 0
            && self.crash().is_none()
        {
            self.inputs.truncate(tick as usize);
            self.push(input);
            self.must_trace = true;
        }
    }

    fn cut(&mut self, tick: u32) {
        if (tick as usize) < self.inputs.len() {
            // From here on, it is another run.
            self.number += 1;
            self.name = None;
        }
        self.inputs.truncate(tick as usize);
        for (_, inputs) in &mut self.older_inputs {
            inputs.truncate(tick as usize);
        }
        self.log.retain(|(logged, _)| *logged <= tick);
        self.log_version += 1;
        self.speed.cut(tick);
        self.tick = tick;
        self.traces = None;
        self.distrust_traces();
        if self.must_repeat || self.open_questions > 0 {
            // Answers may still come that are about what was cut off. Only repeating
            // what is left gives the right log and picture.
            self.must_repeat = true;
        } else {
            self.ask(ToGame::Cut { tick });
        }
    }

    /// Copies what was played since the last time, so that it can be saved. Ticks
    /// that nobody saw yet are left out. `lost` is why the game is gone.
    fn keep(&mut self, lost: Option<&str>) {
        let Some(moment) = self.moment.as_ref().filter(|_| self.must_keep) else { return };
        self.must_keep = false;
        let crash = moment.crash.clone().or_else(|| {
            let message = lost?.to_owned();
            Some(CrashInfo { tick: moment.end + 1, system: String::new(), message, place: None })
        });
        let seen = crash.as_ref().map_or(moment.end, |crash| crash.tick) as usize;
        let inputs = &self.inputs[..seen.min(self.inputs.len())];
        let mut run = SavedRun::new(Player::User, self.seed, &self.scene, inputs);
        run.log.clone_from(&self.log);
        run.crash = crash;
        let chosen = moment.chosen.clone();
        self.kept = Some(Kept { run, name: self.name.clone(), chosen, number: self.number });
    }

    /// The run that should be saved now, if there is one.
    pub fn take_kept(&mut self) -> Option<Kept> {
        self.kept.take()
    }

    /// Remembers where a run was saved, to save the same one there again.
    pub fn was_saved(&mut self, kept: &Kept, name: String) {
        if kept.number == self.number {
            self.name = Some(name);
        }
    }

    /// What the rules asked for since the last time.
    pub fn take_wish(&mut self) -> Option<WishInfo> {
        self.wish.take()
    }

    /// What a running game wants to know from the keys. Those who were told to leave are only
    /// in it once.
    pub fn take_settings(&mut self) -> Option<SettingsInfo> {
        let settings = &self.moment.as_ref().filter(|_| self.phase == Phase::Running)?.settings;
        let sent_away = std::mem::take(&mut self.sent_away);
        Some(SettingsInfo { sent_away, ..settings.clone() })
    }

    /// The object whose values are shown.
    pub fn watch(&mut self, object: Option<u64>) {
        if self.watched != object {
            self.watched = object;
            self.send_watch();
            self.must_show = self.phase == Phase::Frozen;
            self.must_trace = true;
        }
    }

    /// Repeats the run with a changed scene. `actions` are those that are in it.
    pub fn change_scene(&mut self, scene: String, actions: &Actions) {
        self.awaits_scene = false;
        if self.phase != Phase::Stopped && self.scene != scene {
            self.scene = scene;
            if !actions.reads_like(&self.actions) {
                self.translate_inputs(actions);
            }
            self.actions.clone_from(actions);
            self.is_after_loss = false;
            self.must_repeat = true;
        }
    }

    /// The scene of the run is not the one of the editor anymore.
    pub fn expect_scene(&mut self) {
        self.awaits_scene = true;
    }

    /// Holds back repeating the run while `hold` is true, as during a paint stroke.
    /// What would be sent is the scene from before the stroke anyway; what was
    /// painted goes out once when the stroke ends.
    pub fn hold_repeats(&mut self, hold: bool) {
        self.hold_repeat = hold;
    }

    /// Whether the scene should be brought now.
    pub fn wants_scene(&self) -> bool {
        self.awaits_scene && self.open_questions == 0
    }

    /// Makes the run look like a game that is connected and frozen. There is no
    /// process, so what is sent is only kept for [`Run::take_sent_scenes`].
    #[cfg(test)]
    pub fn pretend_game(&mut self) {
        self.is_ready = true;
        self.show_moment(Moment::default());
    }

    /// The scenes of the runs that were sent since the last call. The next questions
    /// go out at once, as if the game had answered everything.
    #[cfg(test)]
    pub fn take_sent_scenes(&mut self) -> Vec<String> {
        self.open_questions = 0;
        std::mem::take(&mut *self.sent_scenes.borrow_mut())
    }

    fn translate_inputs(&mut self, actions: &Actions) {
        // The saved run stays as it was played.
        self.number += 1;
        self.name = None;

        let translation = actions.since(&self.actions);
        let translated = |input: &Inputs| Pads::from_bits(input).translated(&translation);
        let mut inputs: Vec<Inputs> =
            self.inputs.iter().map(|input| translated(input).to_bits()).collect();
        let older = self.older_inputs.iter().position(|(older, _)| older.reads_like(actions));
        if let Some(place) = older {
            // More can have been played since then.
            let (_, older) = self.older_inputs.swap_remove(place);
            for (input, older) in inputs.iter_mut().zip(older) {
                *input = older;
            }
        }
        let before = std::mem::replace(&mut self.inputs, inputs);
        self.older_inputs.push((self.actions.clone(), before));
    }

    /// Repeats the run with new code.
    pub fn change_program(&mut self, program: PathBuf) {
        self.program = Some(program);
        self.is_after_loss = false;
        self.start_process();
    }

    // The connection to the game

    fn start_process(&mut self) {
        self.process = None;
        self.is_ready = false;
        self.told_window = None;
        self.must_repeat = true;
        self.open_questions = 0;
        self.repeated = None;
        self.open_traces = 0;
        self.distrust_traces();
        self.failure = None;
        self.last_answer = Instant::now();
        let Some(program) = &self.program else { return };
        match GameProcess::start(program, &self.folder) {
            Ok(process) => self.process = Some(process),
            Err(error) => self.failure = Some(format!("Cannot start the game: {error}")),
        }
    }

    fn send(&self, message: ToGame) {
        #[cfg(test)]
        {
            if let ToGame::Run { scene, .. } = &message {
                self.sent_scenes.borrow_mut().push(scene.clone());
            }
        }
        if let Some(process) = &self.process {
            process.send(message);
        }
    }

    /// Sends something that is answered with a moment.
    fn ask(&mut self, message: ToGame) {
        if self.open_questions == 0 {
            self.last_answer = Instant::now();
        }
        self.open_questions += 1;
        self.send(message);
    }

    fn send_watch(&self) {
        self.send(ToGame::Watch { object: self.watched });
    }

    /// The frozen tick could lack particles that a panel of another shape shows.
    fn tell_window(&mut self, shape: u16) {
        if self.told_window != Some(shape) {
            self.told_window = Some(shape);
            self.send(ToGame::Window { shape });
            let stands_still = self.phase == Phase::Frozen && !self.is_watching;
            self.must_show |= stands_still && self.moment.is_some();
        }
    }

    fn push(&mut self, input: Inputs) {
        self.inputs.push(input.clone());
        self.is_after_loss = false;
        self.must_keep = true;
        self.ask(ToGame::Step { input });
    }

    /// Call it every frame. `window` is the shape of what shows the game, and `next_input` is
    /// asked once for each tick what the player does in it.
    pub fn update(
        &mut self,
        elapsed: Duration,
        window: u16,
        mut next_input: impl FnMut() -> Inputs,
    ) {
        self.read(|run| run.process.as_ref()?.receive());
        self.look_for_trouble();
        if !self.is_ready || self.phase == Phase::Stopped {
            return;
        }
        self.tell_window(window);
        if self.must_repeat || self.awaits_scene {
            // One at a time, because every step of a drag changes the scene. While a
            // stroke goes on, repeating is held back, and what was painted goes out
            // once when the stroke ends.
            if self.open_questions == 0 && !self.awaits_scene && !self.hold_repeat {
                self.repeat();
            }
        } else if self.phase == Phase::Running {
            let due = self.clock + elapsed;
            self.clock = due.min(LONGEST_CATCH_UP);
            self.news.trouble.skipped += due - self.clock;
            let is_late = self.open_questions > 0 && self.clock >= self.pace();
            self.news.trouble.late += u32::from(is_late);
            let most = self.most_open_questions();
            while self.clock >= self.pace() && self.open_questions < most {
                self.clock -= self.pace();
                self.push(next_input());
            }
            self.wait_for_ticks();
        } else if self.is_watching && !self.must_show && !self.must_new_trace() {
            self.watch_on(elapsed);
        } else if self.open_questions == 0 {
            self.keep(None);
            if std::mem::take(&mut self.must_show) {
                self.ask(ToGame::Show { tick: self.tick });
            } else if self.must_new_trace() {
                self.must_trace = false;
                self.ask_for_traces();
            }
        }
    }

    /// How many ticks may be asked for in this frame. After a pause, all that were missed can
    /// be asked for at once.
    fn most_open_questions(&self) -> u32 {
        if self.open_questions > 0 { MOST_WHILE_LATE } else { MOST_OPEN_QUESTIONS }
    }

    /// Graphs should be asked for now. While others are still made, watching goes on.
    fn must_new_trace(&self) -> bool {
        self.must_trace && self.open_traces == 0
    }

    /// Takes what came, but not for longer than a frame can wait.
    fn read(&mut self, next: impl Fn(&Run) -> Option<Received>) {
        let start = Instant::now();
        while start.elapsed() < LONGEST_READ
            && let Some(received) = next(self)
        {
            self.receive(received);
        }
    }

    fn watch_on(&mut self, elapsed: Duration) {
        self.clock = (self.clock + elapsed).min(LONGEST_CATCH_UP);
        let most = self.most_open_questions();
        while self.clock >= self.pace() && self.open_questions < most {
            if self.tick >= self.ticks().1 {
                self.is_watching = self.open_questions > 0;
                return;
            }
            self.clock -= self.pace();
            self.tick += 1;
            self.ask(ToGame::Show { tick: self.tick });
        }
        self.wait_for_ticks();
    }

    /// Usually gets the newest tick on the screen without a frame of delay.
    fn wait_for_ticks(&mut self) {
        let start = Instant::now();
        while self.open_questions > 0
            && let Some(rest) = LONGEST_WAIT.checked_sub(start.elapsed())
            && let Some(received) = self.process.as_ref().and_then(|process| process.wait(rest))
        {
            self.receive(received);
        }
        self.news.waited += start.elapsed();
    }

    fn repeat(&mut self) {
        self.must_repeat = false;
        self.must_show = false;
        self.distrust_traces();
        self.repeated = Some(0);
        self.repeats_since = Instant::now();
        self.send_watch();
        // A game that was just playing goes on from its end.
        let show = if self.phase == Phase::Running { u32::MAX } else { self.tick };
        let (seed, scene, inputs) = (self.seed, self.scene.clone(), self.inputs.clone());
        self.ask(ToGame::Run { seed, scene, inputs, show });
        self.must_trace = true;
    }

    /// The run is no longer the one that they are about.
    fn distrust_traces(&mut self) {
        self.can_extend = false;
        self.old_traces = self.open_traces;
    }

    /// The last tick of the graphs, if only what came after it is missing.
    fn traced_up_to(&self) -> Option<u32> {
        let traces = self.traces().filter(|_| self.can_extend && self.open_traces == 0)?;
        Some(traces.last()).filter(|last| *last < self.ticks().1)
    }

    fn ask_for_traces(&mut self) {
        let Some(object) = self.watched else { return };
        let after = self.traced_up_to();
        // The object may have lost some components, or may be gone at this moment.
        let fields = self.components.iter().flat_map(|component| {
            let numbers = component.fields.iter().filter(|field| has_graph(&field.kind));
            numbers.map(|field| (component.name.clone(), field.name.clone()))
        });
        let fields = fields.collect();
        self.open_traces += 1;
        self.send(ToGame::Trace { object, fields, after });
    }

    fn receive(&mut self, received: Received) {
        match received {
            Received::Message(message) => {
                self.last_answer = Instant::now();
                self.receive_message(message);
            }
            Received::Output(_) if self.is_after_loss => {}
            Received::Output(text) => self.print(&text),
            Received::OtherVersion => {
                self.fail("The game was built with another version of the engine.");
            }
            Received::Ended => self.lose(ENDED_BY_ITSELF),
        }
    }

    fn receive_message(&mut self, message: FromGame) {
        match message {
            FromGame::Ready { components, tables, rules, .. } => {
                self.components = components;
                self.tables = tables;
                self.speed = Speed::new(rules);
                self.is_ready = true;
            }
            FromGame::DoesNotRepeat { tick } => self.strays_from = Some(tick),
            FromGame::Started { issues } => {
                self.issues = issues;
                self.strays_from = None;
                if !self.is_after_loss {
                    self.output.clear();
                }
            }
            FromGame::Repeating { tick } => self.repeated = Some(tick),
            // It is enough that something came. See `look_for_trouble`.
            FromGame::Working => {}
            FromGame::Repeated { log, times } => {
                self.log = log;
                self.log_version += 1;
                self.speed.replace(times);
            }
            FromGame::Traces(traces) => {
                self.can_extend = self.has_new_traces(traces.goes_on);
                self.traces = Some(traces);
            }
            FromGame::MoreTraces(more) => self.add_traces(|known| known.append(more)),
            FromGame::EarlierTraces(earlier) => self.add_traces(|known| known.prepend(earlier)),
            // They were about the run before it changed.
            FromGame::TracesDropped => {
                self.has_new_traces(false);
                self.must_trace = true;
            }
            FromGame::Moment(moment) => self.receive_moment(*moment),
            // Only the AI asks for these. See `mcp`.
            FromGame::Past(_)
            | FromGame::Values(_)
            | FromGame::History { .. }
            | FromGame::Hashes(_)
            | FromGame::Pressed { .. }
            | FromGame::Played { .. }
            | FromGame::BotDone { .. }
            | FromGame::Shortened { .. } => {}
        }
    }

    /// Counts an answer. Returns whether it is about the run as it is now.
    /// Whether an answer about graphs is about the run as it is now. One that `goes_on` is
    /// followed by the rest of the same answer.
    fn has_new_traces(&mut self, goes_on: bool) -> bool {
        let is_new = self.old_traces == 0;
        if !goes_on {
            self.open_traces = self.open_traces.saturating_sub(1);
            self.old_traces = self.old_traces.saturating_sub(1);
        }
        is_new
    }

    /// Adds more ticks to the graphs, if they fit.
    fn add_traces(&mut self, add: impl FnOnce(&mut Traces) -> bool) {
        let is_new = self.has_new_traces(false) && self.can_extend;
        if !self.traces.as_mut().filter(|_| is_new).is_some_and(add) {
            // Such as an object that lost a component. All of it is needed.
            self.can_extend = false;
            self.must_trace = true;
        }
    }

    fn receive_moment(&mut self, mut moment: Moment) {
        self.open_questions = self.open_questions.saturating_sub(1);
        let is_repetition = self.repeated.take().is_some();
        // A new run has not reached the game yet, so this is of the one before.
        let is_old = self.must_repeat && self.moment.is_none();
        if self.phase == Phase::Stopped || is_old {
            return;
        }
        if is_repetition {
            self.let_go_of_another(&moment);
        }
        // The log has all lines up to its last one, so a tick before that is known, and
        // a later one without any had none.
        if self.log.last().is_none_or(|(logged, _)| moment.tick > *logged) {
            self.log.extend(moment.log.iter().map(|line| (moment.tick, line.clone())));
        }
        if let Some(work) = moment.work.take() {
            self.speed.add(moment.tick, work.rules.clone());
            self.news.works.push(work);
        }
        if self.is_moving() {
            // After a jump, there is nothing to blend with, and only what goes on for
            // longer can be heard.
            let before = self.moment.take().filter(|before| before.tick + 1 == moment.tick);
            let mut sounds = moment.sounds.clone();
            if before.is_none() || is_repetition {
                sounds.played.clear();
            }
            self.sounds.push(sounds);
            self.previous = before.map(|before| before.views);
        }
        if self.phase == Phase::Running {
            if !is_repetition {
                if moment.wish.is_some() {
                    self.wish.clone_from(&moment.wish);
                }
                self.sent_away.extend_from_slice(&moment.settings.sent_away);
            }
            self.tick = moment.tick;
            if moment.crash.is_some() {
                self.freeze();
            }
        } else if !self.must_show && !self.is_watching {
            // The last steps arrive after freezing.
            self.tick = self.tick.max(moment.tick);
        }
        self.moment = Some(moment);
    }

    /// A changed scene can give the ID of the watched object to another one. It is
    /// let go then, and the editor finds the selected one again. While a run goes
    /// on, rules may rename it, which changes nothing.
    fn let_go_of_another(&mut self, next: &Moment) {
        let who = |moment: &Moment| {
            let found = moment.objects.iter().find(|object| Some(object.id) == self.watched)?;
            Some((found.scene_id, found.name.clone()))
        };
        if let (Some(before), Some(after)) = (self.moment.as_ref().and_then(who), who(next))
            && before != after
        {
            self.watch(None);
        }
    }

    fn print(&mut self, text: &str) {
        for part in text.split_inclusive('\n') {
            if self.output.last().is_none_or(|line| line.ends_with('\n')) {
                self.output.push(String::new());
            }
            let line = self.output.last_mut().expect("there is one now");
            add_to_line(line, part);
        }
        let too_many = self.output.len().saturating_sub(MOST_OUTPUT_LINES);
        self.output.drain(..too_many);
    }

    fn last_printed(&self) -> String {
        let first = self.output.len().saturating_sub(LAST_LINES);
        let short = |line: &String| line.trim_end().chars().take(LONGEST_LAST_LINE).collect();
        let lines: Vec<String> = self.output[first..].iter().map(short).collect();
        lines.join("\n")
    }

    /// Notices a game that hangs.
    fn look_for_trouble(&mut self) {
        let is_waiting = self.process.is_some() && (self.open_questions > 0 || !self.is_ready);
        if is_waiting && self.last_answer.elapsed() > PATIENCE {
            self.lose(NO_ANSWER);
        }
    }

    /// Gets back to the last good tick after the game was lost. If the program cannot
    /// even repeat the run, there is no game until the next build.
    fn lose(&mut self, reason: &str) {
        self.is_watching = false;
        if self.phase == Phase::Stopped {
            // Another game takes over for the next run. Only one that was lost at
            // work, so that a program which ends by itself is not started forever.
            if self.is_ready && self.open_questions > 0 {
                return self.start_process();
            }
            return self.fail(&format!("{reason}."));
        }
        if let Some(tick) = self.repeated {
            return self.fail(&format!("{reason} in tick {}.", tick + 1));
        }
        if !self.is_ready {
            return self.fail(&format!("{reason}."));
        }
        // A new run has not reached the game yet. The one before it was lost.
        let Some(end) = self.moment().map(|moment| moment.end) else {
            return self.start_process();
        };
        self.keep(Some(&lost_message(&format!("{reason}."), &self.last_printed())));
        self.inputs.truncate(end as usize);
        // The saved run ends with what was lost, and must not be written over.
        self.number += 1;
        self.name = None;
        self.start_process();
        self.phase = Phase::Frozen;
        self.tick = end;
        self.is_after_loss = true;
        self.failure = Some(format!("{reason} in tick {}.", end + 1));
    }

    fn fail(&mut self, reason: &str) {
        self.process = None;
        self.is_ready = false;
        self.open_questions = 0;
        self.repeated = None;
        self.failure = Some(reason.to_owned());
        if self.phase == Phase::Running {
            self.phase = Phase::Frozen;
        }
    }
}

fn add_to_line(line: &mut String, part: &str) {
    let room = LONGEST_OUTPUT_LINE.saturating_sub(line.len());
    if part.len() <= room {
        line.push_str(part);
        return;
    }
    if !line.ends_with(CUT) {
        line.push_str(&part[..part.floor_char_boundary(room)]);
        line.push(CUT);
    }
    if part.ends_with('\n') {
        line.push('\n');
    }
}

/// Colors and links also look like numbers, but a graph of them says nothing.
fn has_graph(kind: &FieldKind) -> bool {
    use FieldKind::{Angle, Number, Switch, Vector, Whole};
    matches!(kind, Angle | Number | Switch | Vector | Whole)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lindworm_link::ObjectInfo;
    use lindworm_world::Pad;

    use super::*;

    #[test]
    fn printed_text_becomes_lines() {
        let mut run = Run::new(Path::new("."));
        for text in ["one\ntw", "o\n", "three"] {
            run.print(text);
        }
        assert_eq!(run.output(), ["one\n", "two\n", "three"]);
    }

    #[test]
    fn a_game_that_never_stops_printing_does_not_hold_up_a_frame() {
        let mut run = Run::new(Path::new("."));
        let start = Instant::now();
        run.read(|_| {
            assert!(start.elapsed() < Duration::from_secs(10), "the frame does not end");
            Some(Received::Output("again\n".to_owned()))
        });
        assert!(!run.output().is_empty() && run.output().len() <= MOST_OUTPUT_LINES);
    }

    #[test]
    fn a_line_without_an_end_is_cut() {
        let mut run = Run::new(Path::new("."));
        // Its letters take two bytes, so the limit is inside of one.
        run.print("x");
        for _ in 0..3 {
            run.print(&"\u{f6}".repeat(LONGEST_OUTPUT_LINE / 2));
        }
        run.print("the end\nnext");
        let [line, next] = run.output() else { panic!("two lines") };
        assert_eq!(line.len(), LONGEST_OUTPUT_LINE - 1 + CUT.len_utf8() + 1);
        assert!(line.ends_with("\u{f6}\u{2026}\n"));
        assert_eq!(next, "next");
    }

    #[test]
    fn watching_a_run_is_not_playing() {
        let mut run = Run::new(Path::new("."));
        assert!(!run.is_played());
        run.play(1, String::new());
        run.moment = Some(Moment { tick: 3, end: 3, ..Moment::default() });
        assert!(run.is_played());
        run.freeze();
        run.watch_again();
        assert!(run.is_watching() && run.is_played(), "it still goes on after that");
        run.stop();
        assert!(!run.is_played());

        // One that was only opened is not played, also at its end.
        run.is_played = true;
        run.open(&SavedRun::new(Player::User, 1, "", &[]));
        assert!(!run.is_played());
        run.freeze();
        assert!(!run.is_played());
        run.is_ready = true;
        run.play_on();
        assert!(run.is_played(), "until somebody plays on");
    }

    #[test]
    fn what_a_run_starts_with_does_not_change_the_window() {
        let mut run = Run::new(Path::new("."));
        let change = |run: &mut Run, fps_cap| {
            let mut moment = Moment::default();
            moment.settings.fps_cap = fps_cap;
            run.moment = Some(moment);
            run.has_changed_window()
        };
        for _ in 0..2 {
            run.play(1, String::new());
            assert!(!run.has_changed_window(), "it has no moment yet");
            assert!(!change(&mut run, 60), "the project says so");
            assert!(!change(&mut run, 60));
            assert!(change(&mut run, 0), "the player chose the usual value");
        }
    }

    #[test]
    fn playing_on_while_the_game_is_busy_repeats_the_run() {
        let mut run = Run::new(Path::new("."));
        run.is_ready = true;
        run.phase = Phase::Frozen;
        run.moment = Some(Moment { tick: 1, end: 3, ..Moment::default() });
        run.inputs = vec![Inputs::default(); 3];
        // One tick is still on its way.
        run.open_questions = 1;
        run.play_on();
        assert!(run.must_repeat && run.open_questions == 1, "no cut, but a repetition");
        assert_eq!(run.inputs, [Inputs::default()]);
    }

    #[test]
    fn a_frozen_tick_is_drawn_again_for_a_panel_of_another_shape() {
        let mut run = Run::new(Path::new("."));
        (run.is_ready, run.phase, run.moment) = (true, Phase::Frozen, Some(Moment::default()));
        let mut asks = |window: u16| {
            run.update(Duration::ZERO, window, Inputs::default);
            std::mem::take(&mut run.open_questions)
        };
        assert_eq!([asks(0), asks(0), asks(300), asks(300)], [1, 0, 1, 0]);
    }

    #[test]
    fn a_removed_action_that_comes_back_was_still_played() {
        let list = |text: &str| Actions::parse(&format!("lindworm-actions 1\n{text}")).unwrap();
        let does = |place: u32| {
            let pad = Pad::default().with_actions([place].into_iter(), Default::default());
            Pads::from(pad).to_bits()
        };
        // No rule can ask for this key directly, so only the action knows about it.
        let (both, one) = (list("button go\n  K\nbutton jump\n"), list("button jump\n"));
        let mut run = Run::new(Path::new("."));
        run.phase = Phase::Frozen;
        run.change_scene("both".to_owned(), &both);
        run.inputs = vec![does(0), does(1), does(0)];
        let nothing = Pads::default().to_bits();

        run.change_scene("one".to_owned(), &one);
        assert_eq!(run.inputs, [nothing.clone(), does(0), nothing.clone()]);
        run.cut(2);
        run.inputs.push(does(0));
        run.change_scene("both again".to_owned(), &both);
        assert_eq!(run.inputs, [does(0), does(1), does(1)]);
        run.change_scene("one again".to_owned(), &one);
        assert_eq!(run.inputs, [nothing, does(0), does(0)]);
        assert_eq!(run.older_inputs.len(), 2, "one for each other list, and not for each change");
    }

    #[test]
    fn an_id_that_means_another_object_is_no_longer_watched() {
        let moment = |name: &str| {
            let (id, scene_id, name) = (7, Some(1), name.to_owned());
            let (part_of, parent, far_away) = (None, None, false);
            let object = ObjectInfo { id, scene_id, name, part_of, parent, far_away };
            Moment { objects: Arc::new(vec![object]), ..Moment::default() }
        };
        let mut run = Run::new(Path::new("."));
        run.phase = Phase::Frozen;
        run.watch(Some(7));
        run.receive_moment(moment("Moth"));
        // A rule renamed it.
        run.receive_moment(moment("Caught moth"));
        assert_eq!(run.watched(), Some(7));
        // The run was repeated with another scene.
        run.repeated = Some(0);
        run.receive_moment(moment("Lamp"));
        assert_eq!(run.watched(), None);
    }

    #[test]
    fn a_game_that_was_lost_over_an_old_run_is_only_replaced() {
        // After a stop, and after another run was started.
        for (phase, open_questions) in [(Phase::Stopped, 1), (Phase::Running, MOST_OPEN_QUESTIONS)]
        {
            let mut run = Run::new(Path::new("."));
            (run.is_ready, run.phase, run.open_questions) = (true, phase, open_questions);
            run.lose(NO_ANSWER);
            assert_eq!((run.phase(), run.failure(), run.open_questions), (phase, None, 0));
        }
        // One that ends by itself while nothing is asked of it is not started again.
        let mut run = Run::new(Path::new("."));
        run.is_ready = true;
        run.lose(ENDED_BY_ITSELF);
        assert!(run.failure().is_some() && !run.is_ready());
    }

    #[test]
    fn a_run_that_does_not_repeat_is_known_until_the_next_one() {
        let mut run = Run::new(Path::new("."));
        run.receive_message(FromGame::DoesNotRepeat { tick: 120 });
        assert_eq!(run.strays_from(), Some(120));
        run.receive_message(FromGame::Started { issues: Vec::new() });
        assert_eq!(run.strays_from(), None);
    }

    #[test]
    fn graphs_of_two_objects_both_have_to_arrive() {
        let mut run = Run::new(Path::new("."));
        for object in [1, 2] {
            run.watched = Some(object);
            run.ask_for_traces();
        }
        run.receive_message(FromGame::Traces(Traces::default()));
        assert_eq!(run.open_traces, 1, "the game is still busy with the second");
    }

    #[test]
    fn a_long_repetition_tells_how_far_it_is() {
        let mut run = Run::new(Path::new("."));
        run.phase = Phase::Frozen;
        run.inputs = vec![Inputs::default(); 9];
        run.repeat();
        assert_eq!(run.repeating(), None, "it has just begun");
        run.repeats_since = Instant::now().checked_sub(2 * A_MOMENT).unwrap();
        run.receive_message(FromGame::Repeating { tick: 4 });
        assert_eq!(run.repeating(), Some((4, 9)));
        run.receive_message(FromGame::Moment(Box::default()));
        assert_eq!(run.repeating(), None);
    }

    #[test]
    fn the_older_ticks_of_long_graphs_come_after_the_newest() {
        let traces = |first: u32, ticks: u32, goes_on: bool| {
            let path = (first..first + ticks).map(|tick| Some([f64::from(tick), 0.0])).collect();
            Traces { object: 7, first, path, fields: Vec::new(), goes_on }
        };
        let mut run = Run::new(Path::new("."));
        (run.phase, run.watched) = (Phase::Frozen, Some(7));
        run.moment = Some(Moment { tick: 9, end: 9, ..Moment::default() });
        run.ask_for_traces();
        run.receive_message(FromGame::Traces(traces(4, 6, true)));
        assert_eq!((run.open_traces, run.traced_up_to()), (1, None), "the rest is to come");
        run.receive_message(FromGame::EarlierTraces(traces(0, 4, false)));
        assert_eq!((run.open_traces, run.must_trace), (0, false));
        let all = run.traces().expect("there are graphs");
        assert_eq!((all.first, all.path.len(), all.goes_on), (0, 10, false));
    }

    #[test]
    fn a_step_only_adds_a_tick_to_the_graphs() {
        let traces = |first: u32, ticks: usize| {
            let path = (0..ticks).map(|tick| Some([f64::from(first) + tick as f64, 0.0])).collect();
            Traces { object: 7, first, path, fields: Vec::new(), goes_on: false }
        };
        let mut run = Run::new(Path::new("."));
        (run.phase, run.watched) = (Phase::Frozen, Some(7));
        let at_the_end = |end: u32| Some(Moment { tick: end, end, ..Moment::default() });
        run.moment = at_the_end(2);
        assert_eq!(run.traced_up_to(), None);
        run.ask_for_traces();
        run.receive_message(FromGame::Traces(traces(0, 3)));
        assert_eq!(run.traced_up_to(), None, "nothing is missing");

        run.moment = at_the_end(3);
        assert_eq!(run.traced_up_to(), Some(2));
        run.ask_for_traces();
        run.receive_message(FromGame::MoreTraces(traces(3, 1)));
        assert_eq!(run.traces(), Some(&traces(0, 4)));

        // The answer is about the run before it changed, and so is what it has.
        run.moment = at_the_end(4);
        run.ask_for_traces();
        run.repeat();
        run.must_trace = false;
        run.receive_message(FromGame::MoreTraces(traces(4, 1)));
        assert_eq!((run.traces(), run.must_trace), (Some(&traces(0, 4)), true));
        assert_eq!(run.traced_up_to(), None);
        run.ask_for_traces();
        run.receive_message(FromGame::Traces(traces(0, 5)));
        assert!(run.can_extend && run.open_traces == 0);
    }

    #[test]
    fn graphs_that_were_dropped_are_asked_for_again() {
        let mut run = Run::new(Path::new("."));
        (run.phase, run.watched) = (Phase::Frozen, Some(7));
        run.ask_for_traces();
        run.repeat();
        run.must_trace = false;
        run.receive_message(FromGame::TracesDropped);
        assert_eq!((run.open_traces, run.old_traces, run.must_trace), (0, 0, true));
        assert_eq!(run.traces(), None);
        run.ask_for_traces();
        run.receive_message(FromGame::Traces(Traces { object: 7, ..Traces::default() }));
        assert!(run.can_extend);
    }

    #[test]
    fn watching_goes_on_while_the_graphs_are_made() {
        let mut run = Run::new(Path::new("."));
        (run.is_ready, run.phase, run.is_watching) = (true, Phase::Frozen, true);
        run.moment = Some(Moment { tick: 1, end: 5, ..Moment::default() });
        (run.tick, run.open_traces, run.must_trace) = (1, 1, true);
        run.update(TICK, 0, Inputs::default);
        assert_eq!((run.tick, run.open_questions), (2, 1));
    }

    #[test]
    fn there_is_no_playing_on_without_a_game() {
        let mut run = Run::new(Path::new("."));
        run.phase = Phase::Frozen;
        run.fail("The game did not answer.");
        run.play_on();
        run.step(Inputs::default());
        assert_eq!((run.phase(), run.failure()), (Phase::Frozen, Some("The game did not answer.")));
        assert_eq!(run.open_questions, 0);
    }

    #[test]
    fn a_game_that_is_too_slow_gets_new_keys_and_not_old_ones() {
        let mut run = Run::new(Path::new("."));
        (run.is_ready, run.phase) = (true, Phase::Running);
        let asked = |run: &mut Run, elapsed: Duration| {
            let before = run.inputs.len();
            run.update(elapsed, 0, Inputs::default);
            run.inputs.len() - before
        };
        assert_eq!(asked(&mut run, 3 * TICK), 3, "a slow picture");
        assert_eq!(asked(&mut run, 3 * TICK), 0, "none of them came yet");
        run.open_questions = 1;
        assert_eq!(asked(&mut run, TICK), 1, "the next one, so that the game never waits");
        run.open_questions = 0;
        assert_eq!(asked(&mut run, TICK), 4, "all that were missed");
        let trouble = run.take_news().trouble;
        assert_eq!((trouble.late, trouble.skipped), (2, Duration::ZERO));
        run.open_questions = 0;
        asked(&mut run, LONGEST_CATCH_UP + 5 * TICK);
        let skipped = run.take_news().trouble.skipped;
        assert!(skipped >= 5 * TICK && skipped < 6 * TICK, "{skipped:?} are not made up for");
    }
}
