use std::io::{self, Read};
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{mem, process, thread};

use lindworm_run::{History, PartLists, message_of, shorten_while};
use lindworm_world::__private::EFFECT_TABLES;
use lindworm_world::{
    Cells, EntityId, Field, Kind, Objects, Pads, Project, RandomPlayer, RunFile, Scene, Sim,
};

use crate::clock::{RuleClock, nanos};
use crate::describe::{exact_point, settings, soundscape, wish};
use crate::framing::{self, Piece, Splitter};
use crate::listed::{Listed, Listing};
use crate::maps::Maps;
use crate::process::VERSION;
use crate::{
    BrokenCheck, CrashInfo, FieldTrace, FromGame, Hashes, Inputs, IssueInfo, Moment, Named, Rows,
    Scenery, TableHashes, ToGame, Traces, Value, ValueName, Watched, Whose, Work, describe,
    describe_tables, picture,
};

/// How often the editor hears that the game still works on a long answer.
const SIGN_OF_LIFE: Duration = Duration::from_secs(1);
/// For a game whose ticks are slow, so that nobody waits long for a shorter run.
const LONGEST_SHORTENING: Duration = Duration::from_secs(20);

/// Where the last panic happened. Rules can panic on any thread.
static PANIC_PLACE: Mutex<Option<(String, u32)>> = Mutex::new(None);

/// A table that misses an object only knows its number. This puts the name in front
/// of it, so that `#4.0 has no Coin` becomes `Star (#4.0) has no Coin`.
fn name_object(message: &mut String, objects: &Objects) {
    let is_about = |id: EntityId| message.starts_with(&format!("{id:?} has no "));
    let found = objects.iter().find(|(id, object)| is_about(*id) && !object.name.is_empty());
    let Some((id, object)) = found else { return };
    let number = format!("{id:?}");
    *message = message.replacen(&number, &format!("{} ({number})", object.name), 1);
}

/// Lets the editor run this game. The process ends when the editor is done with it.
/// A program that something else started is told so, and this returns.
///
/// # Errors
///
/// If the connection broke, or if the editor sent a scene that cannot be read.
pub fn serve<W: Project>() -> io::Result<()> {
    if std::env::var_os(crate::process::MARK_OF_THE_EDITOR).is_none() {
        eprintln!("This game runs inside the Lindworm editor. Open its folder there.");
        return Ok(());
    }
    panic::set_hook(Box::new(note_place));
    // Rules and bots are caught where they run. A panic anywhere else, such as while
    // a past tick is repeated, ends the game, which then has to say why.
    panic::catch_unwind(answer_the_editor::<W>).unwrap_or_else(|panic| {
        // It may have happened while looking back, when nothing printed is shown.
        let _ = send_past(false);
        eprintln!("{}{}", message_of(&*panic), place_of_panic());
        process::exit(101)
    })
}

fn answer_the_editor<W: Project>() -> io::Result<()> {
    let messages = read_messages();
    let engine = VERSION.to_owned();
    let bots = W::BOTS.iter().map(|(name, _)| (*name).to_owned()).collect();
    let checks = W::CHECKS.iter().map(|(name, _)| (*name).to_owned()).collect();
    let rules = W::SYSTEMS.iter().map(|system| system.name.to_owned()).collect();
    let (components, tables) = (describe::<W>(), describe_tables::<W>());
    send(&FromGame::Ready { engine, components, tables, bots, checks, rules })?;
    let mut host = Host::<W>::new();
    let mut next = messages.recv().ok();
    while let Some(message) = next {
        host.handle(message)?;
        // Graphs take long, and are only made while nothing else is asked.
        let asked = host.go_on_tracing(|| messages.try_recv().ok())?;
        next = asked.or_else(|| messages.recv().ok());
    }
    Ok(())
}

/// Reads on its own thread, so that a game that hangs still notices when the
/// editor is gone.
fn read_messages() -> Receiver<ToGame> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut splitter = Splitter::default();
        let mut buffer = vec![0; 1 << 16];
        let mut input = io::stdin().lock();
        while let Ok(length @ 1..) = input.read(&mut buffer) {
            for piece in splitter.push(&buffer[..length]) {
                match piece {
                    Piece::Message(message) => {
                        if sender.send(message).is_err() {
                            return;
                        }
                    }
                    Piece::Unreadable => stop_at_unreadable(),
                    Piece::Text(_) => {}
                }
            }
        }
        process::exit(0);
    });
    receiver
}

/// Going on would leave the editor waiting for an answer.
fn stop_at_unreadable() -> ! {
    eprintln!(
        "The game cannot read a message of the editor. Both have to be built with the \
         same version of the engine."
    );
    process::exit(1)
}

/// Keeps the place of a panic, to report it together with the tick it happened in.
fn note_place(info: &PanicHookInfo<'_>) {
    let place = info.location().map(|place| (place.file().to_owned(), place.line()));
    *panic_place() = place;
}

fn panic_place() -> MutexGuard<'static, Option<(String, u32)>> {
    PANIC_PLACE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the last panic happened, to follow what it said.
fn place_of_panic() -> String {
    let place = panic_place().take();
    place.map(|(file, line)| format!(" ({file}:{line})")).unwrap_or_default()
}

fn send(message: &FromGame) -> io::Result<()> {
    framing::write(&mut io::stdout().lock(), message).map(drop)
}

/// Shows whoever waits for a long answer that the game does not hang.
fn tell_tick(tick: u32) {
    // If the editor is gone, sending the answer fails as well.
    let _ = send(&FromGame::Repeating { tick });
}

/// Does work that repeats ticks of the past, without showing again what they print.
fn in_the_past<T>(work: impl FnOnce() -> T) -> io::Result<T> {
    send_past(true)?;
    let found = work();
    send_past(false)?;
    Ok(found)
}

/// The same for work that can take long and says nothing by itself. `repeated` counts the
/// ticks, see [`History::repeated`]. If it stands still, a rule hangs, and the editor has to
/// notice that.
fn look_back<T>(repeated: Arc<AtomicU32>, work: impl FnOnce() -> T) -> io::Result<T> {
    let mut before = repeated.load(Ordering::Relaxed);
    let goes_on = move || {
        let now = repeated.load(Ordering::Relaxed);
        mem::replace(&mut before, now) != now
    };
    in_the_past(|| with_signs_of_life(goes_on, work))
}

/// The editor gives up on a game that says nothing for a while. So this says about once a
/// second that the work `goes_on`.
fn with_signs_of_life<T>(mut goes_on: impl FnMut() -> bool + Send, work: impl FnOnce() -> T) -> T {
    thread::scope(|scope| {
        let (is_working, waits) = mpsc::channel::<()>();
        scope.spawn(move || {
            while waits.recv_timeout(SIGN_OF_LIFE) == Err(RecvTimeoutError::Timeout) {
                if goes_on() {
                    // If the editor is gone, sending the answer fails as well.
                    let _ = send(&FromGame::Working);
                }
            }
        });
        let found = work();
        drop(is_working);
        found
    })
}

/// The editor reads the two streams apart from each other, so both have to know.
/// `println!` writes to one of them, and `eprintln!` and `dbg!` to the other.
fn send_past(starts: bool) -> io::Result<()> {
    let message = FromGame::Past(starts);
    send(&message)?;
    framing::write(&mut io::stderr().lock(), &message).map(drop)
}

struct Host<W: Project> {
    history: History<W>,
    /// What the run started from.
    scene: Scene,
    /// The state one tick before the end, because a running game needs it for
    /// every tick while an object is watched.
    before_end: Option<Sim<W>>,
    /// The past tick that was shown last. Mostly, the one after it comes next.
    past: Option<Past<W>>,
    /// Where the run strays when it is repeated, if the editor was told so.
    told_strays: Option<u32>,
    crash: Option<CrashInfo>,
    broken: Option<BrokenCheck>,
    watched: Option<EntityId>,
    /// What the editor has of the maps, so that only what changes is sent.
    maps: Maps,
    /// What the editor has of the list of objects, for the same reason.
    listed: Listed,
    /// The shape of what shows the game, if somebody said it. It can be another one than that
    /// in the inputs, which come from an earlier day when a run is repeated.
    window: Option<u16>,
    /// Graphs that were asked for and are not done yet.
    tracing: Option<Tracing<W>>,
    /// What the last tick took, until the editor was told.
    took: Option<Work>,
    /// How long it took to write the last moment for the editor, and how many bytes it had.
    sent: (u32, u64),
}

/// How many of the newest ticks of a run show first in the graphs. The older ones follow.
const NEWEST_TRACE: u32 = 20_000;

/// Which ticks an answer about graphs is about.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    /// The newest ones. Older ones follow.
    Newest,
    /// Those before [`Asked::Newest`].
    Earlier,
    /// Only those that came after an earlier answer.
    More,
}

/// The graphs of one object, as far as they are made. They end at the tick that was
/// the last one when they were asked for.
struct Tracing<W: Project> {
    /// The last tick that was looked at.
    sim: Sim<W>,
    first: u32,
    last: u32,
    object: EntityId,
    asked: Asked,
    fields: Vec<(String, String)>,
    path: Vec<Option<[f64; 2]>>,
    /// Of `x` and `y` for each field. A field with one number has only `x`.
    numbers: Vec<[Vec<Option<f32>>; 2]>,
}

/// Decides what to press, as a [`Bot`](lindworm_world::Bot) does.
type Choose<W> = Box<dyn FnMut(&W) -> Option<Pads>>;

struct Past<W: Project> {
    now: Sim<W>,
    /// One tick earlier, if it was needed.
    before: Option<Sim<W>>,
}

impl<W: Project> Host<W> {
    fn new() -> Host<W> {
        Host {
            history: History::new(0, &Scene::default()),
            scene: Scene::default(),
            before_end: None,
            past: None,
            told_strays: None,
            crash: None,
            broken: None,
            watched: None,
            maps: Maps::default(),
            listed: Listed::default(),
            window: None,
            tracing: None,
            took: None,
            sent: (0, 0),
        }
    }

    fn handle(&mut self, message: ToGame) -> io::Result<()> {
        match message {
            ToGame::Run { seed, scene, inputs, show } => {
                self.drop_tracing()?;
                self.run(seed, &scene, &inputs)?;
                self.show(show)
            }
            ToGame::Step { input } => {
                let before = self.watched.map(|_| self.history.end().clone());
                if self.step(&input)? {
                    self.before_end = before;
                }
                self.show(self.history.last_tick())
            }
            ToGame::Play { bot, ticks } => {
                let problem = self.play(&bot, ticks)?;
                send(&FromGame::BotDone { problem })?;
                self.show(self.history.last_tick())
            }
            ToGame::Show { tick } => self.show(tick),
            ToGame::Cut { tick } => {
                self.drop_tracing()?;
                let end = tick.min(self.history.last_tick());
                look_back(self.history.repeated(), || self.history.cut(end))?;
                self.before_end = None;
                self.past = None;
                self.crash = None;
                self.broken.take_if(|broken| broken.tick > end);
                self.show(tick)
            }
            ToGame::Window { shape } => {
                self.window = Some(shape);
                Ok(())
            }
            ToGame::Watch { object } => {
                self.watched = object.map(EntityId::from_bits);
                Ok(())
            }
            ToGame::Trace { object, fields, after } => {
                // The editor asks for one at a time. Another one waits for the first.
                self.go_on_tracing(|| None)?;
                let object = EntityId::from_bits(object);
                self.tracing = Some(self.start_tracing(object, fields, after));
                Ok(())
            }
            ToGame::Values { tick } => {
                let all = self.all_values(tick)?;
                send(&FromGame::Values(all))
            }
            ToGame::History { values, first, last } => {
                let (rows, named) = look_back(self.history.repeated(), || {
                    self.values_over_time(&values, first, last)
                })?;
                self.tell_strays()?;
                send(&FromGame::History { rows, named })
            }
            ToGame::Hashes => {
                let hashes = look_back(self.history.repeated(), || self.hashes())?;
                self.tell_strays()?;
                send(&FromGame::Hashes(hashes))
            }
            ToGame::Shorten => {
                let inputs = in_the_past(|| self.shortened())?;
                send(&FromGame::Shortened { inputs })
            }
        }
    }

    fn shortened(&self) -> Option<Vec<Inputs>> {
        let recording = self.history.recording();
        let pads = recording.ticks().map(Pads::from).collect();
        let run = RunFile {
            seed: recording.seed,
            scenes: self.scene.clone(),
            pads,
            engine: String::new(),
        };
        let start = Instant::now();
        let failure = shorten_while::<W>(&run, &mut || {
            tell_tick(0);
            start.elapsed() < LONGEST_SHORTENING
        })?;
        // One that does not fail again must not take the place of the run.
        failure.repeats().then(|| failure.run.pads.iter().map(Pads::to_bits).collect())
    }

    fn tell_strays(&mut self) -> io::Result<()> {
        let strays = self.history.strays_from();
        if let Some(tick) = strays.filter(|_| strays != self.told_strays) {
            send(&FromGame::DoesNotRepeat { tick })?;
        }
        self.told_strays = strays;
        Ok(())
    }

    fn run(&mut self, seed: u64, scene: &str, inputs: &[Inputs]) -> io::Result<()> {
        // Reading and loading a large scene takes a while, and runs no rules that could hang.
        let load = || {
            let scene = Scene::parse(scene).map_err(io::Error::other)?;
            let issues = lindworm_world::check::<W>(&scene);
            // The editor has each level in one piece. The run plays it as an export does.
            let scene = scene.in_regions();
            let history = History::new(seed, &scene);
            io::Result::Ok((scene, issues, history))
        };
        let (scene, issues, history) = with_signs_of_life(|| true, load)?;
        self.history = history;
        self.scene = scene;
        self.told_strays = None;
        self.before_end = None;
        self.past = None;
        self.crash = None;
        self.broken = None;
        let issues = issues.into_iter().map(|issue| IssueInfo {
            row: issue.row,
            scene: issue.scene,
            object: issue.object,
            component: issue.component,
            field: issue.field,
            problem: issue.problem,
        });
        send(&FromGame::Started { issues: issues.collect() })?;
        let (mut log, mut times) = (Vec::new(), Vec::new());
        for input in inputs {
            if !self.step(input)? {
                break;
            }
            let tick = self.history.last_tick();
            send(&FromGame::Repeating { tick })?;
            times.extend(self.took.take().map(|took| took.rules));
            let lines = self.history.end().game().blocks().log.lines();
            log.extend(lines.iter().map(|line| (tick, line.clone())));
        }
        send(&FromGame::Repeated { log, times })
    }

    /// Returns whether the rules could go on.
    fn step(&mut self, input: &Inputs) -> io::Result<bool> {
        if self.crash.is_some() {
            return Ok(false);
        }
        let mut clock = RuleClock::default();
        let inputs = Pads::from_bits(input);
        let result = self.history.push_or_break(&inputs, &mut |rule| clock.next(rule));
        let (rules, keeping) = clock.stop();
        let kept = self.history.bytes();
        self.took = result.is_ok().then(|| Work { rules, keeping, kept, ..Work::default() });
        let Err(crash) = result else {
            self.before_end = None;
            if self.broken.is_none() {
                self.broken = broken_check(self.history.end());
            }
            return Ok(true);
        };
        self.crash = Some(CrashInfo {
            tick: crash.tick + 1,
            system: crash.system.to_owned(),
            message: crash.message,
            place: panic_place().take(),
        });
        look_back(self.history.repeated(), || self.history.repair())?;
        // Only now is the world whole again, to ask it for names.
        let objects = self.history.end().game().blocks().objects;
        if let Some(crash) = &mut self.crash {
            name_object(&mut crash.message, objects);
        }
        // Rules that go wrong when they are repeated can end earlier than before.
        self.before_end = None;
        Ok(false)
    }

    /// Returns what is wrong with the bot, if anything is.
    fn play(&mut self, bot: &str, ticks: u32) -> io::Result<Option<String>> {
        let mut choose: Choose<W> = match W::BOTS.iter().find(|(name, _)| *name == bot) {
            Some((_, bot)) => Box::new(bot),
            None if bot == RandomPlayer::NAME => {
                let mut player = self.random_player();
                Box::new(move |world| {
                    let keys = world.blocks().keys;
                    let pads = player.press_for(keys.places());
                    // Otherwise nothing reads it, and the inputs would only get longer.
                    let first = pads.first().with_letter(None);
                    Some(if keys.is_writing() { pads } else { pads.with_first(first) })
                })
            }
            None => return Ok(Some(format!("The game has no bot called `{bot}`."))),
        };
        if self.crash.is_some() {
            return Ok(None);
        }
        for _ in 0..ticks {
            let world = self.history.end().game();
            let pads = match panic::catch_unwind(AssertUnwindSafe(|| choose(world))) {
                Ok(Some(pads)) => pads,
                Ok(None) => break,
                Err(panic) => {
                    let mut message = message_of(&*panic);
                    name_object(&mut message, world.blocks().objects);
                    return Ok(Some(format!("{message}{}", place_of_panic())));
                }
            };
            let input = pads.to_bits();
            send(&FromGame::Pressed { input: input.clone() })?;
            if !self.step(&input)? {
                break;
            }
            let log = self.history.end().game().blocks().log.lines().to_vec();
            let times = self.took.take().unwrap_or_default().rules;
            send(&FromGame::Played { log, times })?;
        }
        Ok(None)
    }

    /// One that does something else if it goes on from another tick.
    fn random_player(&self) -> RandomPlayer {
        let end = self.history.end();
        let seed = self.history.recording().seed.wrapping_add(u64::from(end.tick()) << 32);
        RandomPlayer::new(seed, end.game().blocks().keys.actions())
    }

    /// The state after a tick, and also the one before it if `needs_before`.
    fn find(&mut self, tick: u32, needs_before: bool) -> io::Result<(&Sim<W>, Option<&Sim<W>>)> {
        let earlier = tick.checked_sub(1).filter(|_| needs_before);
        if tick == self.history.last_tick() {
            if let (Some(earlier), None) = (earlier, &self.before_end) {
                self.before_end =
                    Some(look_back(self.history.repeated(), || self.history.at(earlier))?);
            }
            return Ok((self.history.end(), self.before_end.as_ref()));
        }
        let is_it = |past: &Past<W>| {
            past.now.tick() == tick && (earlier.is_none() || past.before.is_some())
        };
        let past = match self.past.take() {
            Some(past) if is_it(&past) => past,
            past => look_back(self.history.repeated(), || self.repeat(past, tick, earlier))?,
        };
        let past = self.past.insert(past);
        Ok((&past.now, past.before.as_ref()))
    }

    fn repeat(&self, last: Option<Past<W>>, tick: u32, earlier: Option<u32>) -> Past<W> {
        let state = |tick| match last {
            Some(last) => self.history.at_from(last.now, tick),
            None => self.history.at(tick),
        };
        let Some(earlier) = earlier else { return Past { now: state(tick), before: None } };
        let before = state(earlier);
        Past { now: self.history.at_from(before.clone(), tick), before: Some(before) }
    }

    fn show(&mut self, tick: u32) -> io::Result<()> {
        let end = self.history.last_tick();
        let tick = tick.min(end);
        let (watched, crash, broken) = (self.watched, self.crash.clone(), self.broken.clone());
        let (window, took, (sending, bytes)) = (self.window, self.took.take(), self.sent);
        // Taken out, because the state that is shown is borrowed from here.
        let mut maps = mem::take(&mut self.maps);
        let mut listed = mem::take(&mut self.listed);
        let (now, before) = self.find(tick, watched.is_some())?;
        let is_there = |id: &EntityId| now.game().blocks().objects.get(*id).is_some();
        let watched = watched.filter(is_there);
        let watched = watched.map(|id| values(now.game(), before.map(Sim::game), id));
        let world = now.game();
        // This can take seconds with millions of particles.
        let start = Instant::now();
        let seen = || match window {
            Some(window) => world.pictures_in(window),
            None => vec![world.picture()],
        };
        let mut views =
            with_signs_of_life(|| true, || seen().iter().map(picture).collect::<Vec<Scenery>>());
        maps.pack(&mut views);
        let picture = nanos(start.elapsed());
        let blocks = world.blocks();
        let (objects, gone_objects) =
            listed.pack(blocks.objects.iter().map(|(id, object)| Listing {
                id: id.to_bits(),
                scene_id: object.scene_id,
                part_of: object.part_of.map(EntityId::to_bits),
                name: &object.name,
                parent: object.parent.map(EntityId::to_bits),
                far_away: blocks.resting.is_far(id),
            }));
        let values = blocks.debug.values().iter();
        let moment = FromGame::Moment(Box::new(Moment {
            tick,
            end,
            objects: Arc::new(objects),
            gone_objects,
            level: blocks.objects.level().map(EntityId::to_bits),
            views,
            sounds: soundscape(&world.soundscape()),
            watched,
            log: blocks.log.lines().to_vec(),
            wish: blocks.keys.wish().map(wish),
            settings: settings(&blocks),
            chosen: blocks.chosen().lines(blocks.game),
            crash,
            broken,
            values: values.map(|named| (named.name.clone(), named.value.clone())).collect(),
            work: took.map(|took| Work { picture, sending, bytes, ..took }),
        }));
        self.maps = maps;
        self.listed = listed;
        let start = Instant::now();
        let bytes = framing::write(&mut io::stdout().lock(), &moment)?;
        self.sent = (nanos(start.elapsed()), bytes);
        Ok(())
    }

    /// The values of all objects after `tick` ticks.
    fn all_values(&mut self, tick: u32) -> io::Result<Vec<Watched>> {
        let (now, before) = self.find(tick.min(self.history.last_tick()), true)?;
        let (now, before) = (now.game(), before.map(Sim::game));
        let objects = now.blocks().objects;
        Ok(objects.iter().map(|(id, _)| values(now, before, id)).collect())
    }

    /// One row for every tick from `first` to `last`, as far as the run goes. It
    /// stops there, so that a question about early ticks of a long run is quick.
    fn values_over_time(&self, wanted: &[ValueName], first: u32, last: u32) -> (Rows, Vec<Named>) {
        let mut rows = Vec::new();
        let mut named = names_in(wanted);
        self.history.walk(first.min(self.history.last_tick()), last, |sim| {
            tell_tick(sim.tick());
            let world = sim.game();
            let tables = world.tables();
            for named in &mut named {
                follow(named, sim.tick(), world.blocks().objects);
            }
            let read = |wanted: &ValueName| {
                let (_, table) = tables.iter().find(|(name, _)| *name == wanted.component)?;
                let object = match &wanted.object {
                    None => {
                        let objects = world.blocks().objects.iter();
                        return Some(objects.filter(|(id, _)| table.has(*id)).count().to_string());
                    }
                    Some(Whose::Object(object)) => *object,
                    Some(Whose::Name(name)) => {
                        named.iter().find(|named| named.name == *name)?.objects.last()?.1
                    }
                };
                let object = EntityId::from_bits(object);
                let text = table.read(object, &wanted.field, world.blocks().objects)?;
                let field = table.fields().iter().find(|field| field.name == wanted.field)?;
                Some(shown(field, text))
            };
            rows.push(wanted.iter().map(read).collect());
        });
        (rows, named)
    }

    fn hashes(&self) -> Hashes {
        let end = self.history.end().game();
        let mut all = Vec::new();
        let mut parts = PartLists::default();
        self.history.walk(0, u32::MAX, |sim| {
            tell_tick(sim.tick());
            all.push(sim.hash() as u32);
            parts.add(sim.game());
        });
        let tables = end.tables();
        let mut hashes = Hashes { all, tables: Vec::new(), parts: Vec::new() };
        // Those that the run never used are there too, so that one which does can be compared.
        let unused = EFFECT_TABLES.into_iter().filter(|name| !parts.names().any(|it| it == *name));
        for name in parts.names().chain(unused) {
            let list: Vec<u16> = parts.list(name).map(|hash| hash as u16).collect();
            match tables.iter().find(|(table, _)| *table == name) {
                Some((_, table)) => {
                    hashes.tables.push(TableHashes::new(name, table.fields(), &list));
                }
                None => hashes.parts.push(TableHashes::new(name, &[], &list)),
            }
        }
        hashes
    }

    fn start_tracing(
        &self,
        object: EntityId,
        fields: Vec<(String, String)>,
        after: Option<u32>,
    ) -> Tracing<W> {
        let last = self.history.last_tick();
        let (first, asked) = match after {
            Some(after) => (after.saturating_add(1).min(last), Asked::More),
            None => (last.saturating_sub(NEWEST_TRACE), Asked::Newest),
        };
        Tracing::new(&self.history, object, fields, [first, last], asked)
    }

    /// Goes on with unfinished graphs, and sends them when they are done. It stops
    /// early with a message that `asked` has between two ticks.
    fn go_on_tracing(
        &mut self,
        mut asked: impl FnMut() -> Option<ToGame>,
    ) -> io::Result<Option<ToGame>> {
        while let Some(mut tracing) = self.tracing.take() {
            let history = &self.history;
            let message = look_back(self.history.repeated(), || {
                while tracing.sim.tick() < tracing.last {
                    if let Some(message) = asked() {
                        return Some(message);
                    }
                    history.walk_on(&mut tracing.sim);
                    tracing.read();
                }
                None
            })?;
            if message.is_some() {
                self.tracing = Some(tracing);
                return Ok(message);
            }
            self.tell_strays()?;
            self.tracing = tracing.earlier(&self.history);
            send(&tracing.answer())?;
        }
        Ok(None)
    }

    /// Gives up unfinished graphs, because the run changes. The editor takes them for
    /// old ones from then on, and asks again.
    fn drop_tracing(&mut self) -> io::Result<()> {
        if self.tracing.take().is_some() {
            self.tell_strays()?;
            send(&FromGame::TracesDropped)?;
        }
        Ok(())
    }
}

impl<W: Project> Tracing<W> {
    fn new(
        history: &History<W>,
        object: EntityId,
        fields: Vec<(String, String)>,
        [first, last]: [u32; 2],
        asked: Asked,
    ) -> Tracing<W> {
        let numbers = vec![Default::default(); fields.len()];
        let sim = history.walk_from(first);
        let path = Vec::new();
        let mut tracing = Tracing { sim, first, last, object, asked, fields, path, numbers };
        tracing.read();
        tracing
    }

    /// The ticks before the newest ones, if there are any.
    fn earlier(&self, history: &History<W>) -> Option<Tracing<W>> {
        let ticks = [0, self.first.checked_sub(1).filter(|_| self.asked == Asked::Newest)?];
        Some(Tracing::new(history, self.object, self.fields.clone(), ticks, Asked::Earlier))
    }

    /// Notes the tick of `sim`, if the graphs reach that far back.
    fn read(&mut self) {
        if self.sim.tick() < self.first {
            return;
        }
        let id = self.object;
        let world = self.sim.game();
        let blocks = world.blocks();
        let place = blocks.place.get(id).map(|_| blocks.objects.place(blocks.place, id));
        self.path.push(place.map(|place| exact_point(place.position)));
        let tables = world.tables();
        for ((component, field), numbers) in self.fields.iter().zip(&mut self.numbers) {
            let table = tables.iter().find(|(name, _)| name == component);
            let text = table.and_then(|(_, table)| table.read(id, field, blocks.objects));
            let mut parts = text.as_deref().unwrap_or_default().split(' ').map(as_number);
            for numbers in numbers {
                numbers.push(parts.next().flatten());
            }
        }
    }

    fn answer(self) -> FromGame {
        let object = self.object.to_bits();
        let goes_on = self.asked == Asked::Newest && self.first > 0;
        let (first, path) = (self.first, self.path);
        let mut traces = Traces { object, first, path, fields: Vec::new(), goes_on };
        for ((component, field), [x, y]) in self.fields.into_iter().zip(self.numbers) {
            let trace = |axis: &str, values| FieldTrace {
                component: component.clone(),
                field: field.clone(),
                axis: axis.to_owned(),
                values,
            };
            if y.iter().any(Option::is_some) {
                traces.fields.extend([trace("x", x), trace("y", y)]);
            } else {
                traces.fields.push(trace("", x));
            }
        }
        match self.asked {
            Asked::Newest => FromGame::Traces(traces),
            Asked::Earlier => FromGame::EarlierTraces(traces),
            Asked::More => FromGame::MoreTraces(traces),
        }
    }
}

/// The first check that finds something wrong. One that panics is broken as well, and
/// must not end the game.
fn broken_check<W: Project>(sim: &Sim<W>) -> Option<BrokenCheck> {
    W::CHECKS.iter().find_map(|(name, check)| {
        let said = panic::catch_unwind(AssertUnwindSafe(|| check(sim.game())));
        let message = said.unwrap_or_else(|panic| {
            Some(format!("it stopped: {}{}", message_of(&*panic), place_of_panic()))
        })?;
        Some(BrokenCheck { tick: sim.tick(), check: (*name).to_owned(), message })
    })
}

/// Every name in a question, once.
fn names_in(wanted: &[ValueName]) -> Vec<Named> {
    let mut names: Vec<Named> = Vec::new();
    for value in wanted {
        let Some(Whose::Name(name)) = &value.object else { continue };
        if names.iter().all(|named| named.name != *name) {
            names.push(Named { name: name.clone(), ..Named::default() });
        }
    }
    names
}

/// Goes on with the next object of this name if the last one is gone.
fn follow(named: &mut Named, tick: u32, all: &Objects) {
    let Named { name, objects, most } = named;
    let has_name = all.iter().filter(|(_, object)| object.name == *name);
    let there: Vec<u64> = has_name.map(|(id, _)| id.to_bits()).collect();
    *most = there.len().max(*most);
    if objects.last().is_none_or(|(_, last)| !there.contains(last)) {
        objects.extend(there.first().map(|first| (tick, *first)));
    }
}

fn as_number(text: &str) -> Option<f32> {
    match text {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => text.parse().ok().filter(|value: &f32| value.is_finite()),
    }
}

/// A value the way people read it. A map can have many thousands of tiles.
fn shown(field: &Field, text: String) -> String {
    if field.kind != Kind::Tiles {
        return text;
    }
    tile_count(Cells::parse(&text).map_or(0, |cells| cells.len()))
}

fn tile_count(count: usize) -> String {
    match count {
        1 => "1 tile".to_owned(),
        count => format!("{count} tiles"),
    }
}

fn values<W: Project>(now: &W, before: Option<&W>, id: EntityId) -> Watched {
    let mut parts = Vec::new();
    let old_tables = before.map(|world| (world.tables(), world.blocks().objects));
    for (place, (name, table)) in now.tables().into_iter().enumerate() {
        if !table.has(id) {
            continue;
        }
        let value = |field: &Field| {
            // The map of the game can be very large. It is counted as it is, and its text is
            // not written anew in every tick.
            let is_map = name == "tiles" && field.kind == Kind::Tiles;
            if is_map && let Some(cells) = map_of(now, id) {
                let old = before.and_then(|world| map_of(world, id)).filter(|old| *old != cells);
                let [now, before] =
                    [Some(cells), old].map(|cells| cells.map(|c| tile_count(c.len())));
                let now = now.unwrap_or_default();
                return Value { field: field.name.to_owned(), now, before };
            }
            let text = table.read(id, field.name, now.blocks().objects).unwrap_or_default();
            let old = old_tables
                .as_ref()
                .and_then(|(tables, objects)| tables[place].1.read(id, field.name, objects));
            let before = old.filter(|old| *old != text).map(|old| shown(field, old));
            Value { field: field.name.to_owned(), now: shown(field, text), before }
        };
        parts.push((name.to_owned(), table.fields().iter().map(value).collect()));
    }
    Watched { object: id.to_bits(), parts, way: way_of(now, id) }
}

fn map_of<W: Project>(world: &W, id: EntityId) -> Option<&Cells> {
    Some(&world.blocks().tiles.get(id)?.cells)
}

/// Where a pathfinder walks, from where it is.
fn way_of<W: Project>(now: &W, id: EntityId) -> Vec<[f64; 2]> {
    let blocks = now.blocks();
    let walker = blocks.pathfinder.get(id).filter(|walker| walker.is_walking());
    let Some(walker) = walker else { return Vec::new() };
    let at = blocks.objects.place(blocks.place, id).position;
    core::iter::once(at).chain(walker.route()).map(exact_point).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watched_map_is_shown_as_how_many_tiles_it_has() {
        use lindworm_world as lindworm;
        lindworm::project! {
            components {}
            systems {}
        }
        let text = "lindworm-scene 1\n\nobject 1 Map\n  place\n  tiles\n";
        let (mut world, _) = World::load(0, &lindworm::Scene::parse(text).unwrap());
        let map = world.objects.iter().next().unwrap().0;
        let fields = |watched: Watched| {
            let cells = watched.parts.into_iter().filter(|(name, _)| name == "tiles");
            let cells = cells.flat_map(|(_, values)| values).find(|value| value.field == "cells");
            cells.map(|value| (value.now, value.before)).unwrap()
        };
        let same = fields(values(&world, Some(&world), map));
        assert_eq!(same, ("0 tiles".to_owned(), None));
        let before = world.clone();
        let tile = Some(lindworm::Tile::new(0));
        world.tiles[map].cells.set(lindworm::Cell::new(3, 4), tile);
        let changed = fields(values(&world, Some(&before), map));
        assert_eq!(changed, ("1 tile".to_owned(), Some("0 tiles".to_owned())));
    }

    #[test]
    fn a_crash_names_the_object_that_lacks_a_component() {
        let mut objects = Objects::new();
        let (star, nameless) = (objects.add("Star"), objects.add(""));
        let named = |id: EntityId| {
            let mut message = format!("{id:?} has no Coin.");
            name_object(&mut message, &objects);
            message
        };
        assert_eq!(named(star), "Star (#0.0) has no Coin.");
        assert_eq!(named(nameless), "#1.0 has no Coin.");
    }

    /// Rules also run on helper threads, and whoever reports the panic is not on those.
    #[test]
    fn a_panic_on_another_thread_still_says_where_it_was() {
        let before = panic::take_hook();
        panic::set_hook(Box::new(note_place));
        let other = thread::spawn(|| panic!("on a thread of its own")).join();
        let place = place_of_panic();
        panic::set_hook(before);
        assert!(other.is_err());
        assert!(place.contains("serve.rs:"), "{place:?}");
    }
}
