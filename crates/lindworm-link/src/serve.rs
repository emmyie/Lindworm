use std::cell::RefCell;
use std::io::{self, Read};
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver};
use std::{process, thread};

use lindworm_run::{History, message_of};
use lindworm_world::{EntityId, Input, Pad, Project, Scene, Sim};

use crate::describe::point;
use crate::framing::{self, Piece, Splitter};
use crate::{
    CrashInfo, FieldTrace, FromGame, IssueInfo, Moment, ObjectInfo, ToGame, Traces, Value,
    ValueName, Watched, describe, picture,
};

/// A longer run is only traced in its last part.
const LONGEST_TRACE: u32 = 20_000;

thread_local! {
    static PANIC_PLACE: RefCell<Option<(String, u32)>> = const { RefCell::new(None) };
}

/// Lets the editor run this game. It returns when the editor is done.
///
/// # Errors
///
/// If the program was started by something else than the editor, or if the
/// connection broke.
pub fn serve<W: Project>() -> io::Result<()> {
    if std::env::var_os(crate::process::MARK_OF_THE_EDITOR).is_none() {
        eprintln!("This game runs inside the Lindworm editor. Open its folder there.");
        return Ok(());
    }
    // Panics are reported together with the tick they happened in.
    panic::set_hook(Box::new(|info| {
        let place = info.location().map(|place| (place.file().to_owned(), place.line()));
        PANIC_PLACE.set(place);
    }));
    let messages = read_messages();
    let engine = env!("CARGO_PKG_VERSION").to_owned();
    let bots = W::BOTS.iter().map(|(name, _)| (*name).to_owned()).collect();
    send(&FromGame::Ready { engine, components: describe::<W>(), bots })?;
    let mut host = Host::<W>::new();
    for message in messages {
        host.handle(message)?;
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
                if let Piece::Message(message) = piece
                    && sender.send(message).is_err()
                {
                    return;
                }
            }
        }
        process::exit(0);
    });
    receiver
}

fn send(message: &FromGame) -> io::Result<()> {
    framing::write(&mut io::stdout().lock(), message)
}

struct Host<W: Project> {
    history: History<W>,
    /// The state one tick before the end, because a running game needs it for
    /// every tick.
    before_end: Option<Sim<W>>,
    crash: Option<CrashInfo>,
    watched: Option<EntityId>,
}

impl<W: Project> Host<W> {
    fn new() -> Host<W> {
        Host {
            history: History::new(0, &Scene::default()),
            before_end: None,
            crash: None,
            watched: None,
        }
    }

    fn handle(&mut self, message: ToGame) -> io::Result<()> {
        match message {
            ToGame::Run { seed, scene, inputs, show } => {
                self.run(seed, &scene, &inputs)?;
                self.show(show)
            }
            ToGame::Step { input } => {
                self.step(input);
                self.show(self.history.last_tick())
            }
            ToGame::Play { bot, ticks } => {
                let problem = self.play(&bot, ticks)?;
                send(&FromGame::BotDone { problem })?;
                self.show(self.history.last_tick())
            }
            ToGame::Show { tick } => self.show(tick),
            ToGame::Cut { tick } => {
                self.history = self.history.branch(tick.min(self.history.last_tick()));
                self.before_end = None;
                self.crash = None;
                self.show(tick)
            }
            ToGame::Watch { object } => {
                self.watched = object.map(EntityId::from_bits);
                Ok(())
            }
            ToGame::Trace { object, fields } => {
                send(&FromGame::Past(true))?;
                let traces = self.trace(EntityId::from_bits(object), fields);
                send(&FromGame::Past(false))?;
                send(&FromGame::Traces(traces))
            }
            ToGame::Values { tick } => {
                send(&FromGame::Past(true))?;
                let tick = tick.min(self.history.last_tick());
                let now = self.history.at(tick);
                let before = tick.checked_sub(1).map(|before| self.history.at(before));
                let before = before.as_ref().map(|sim| sim.game());
                let objects = now.game().blocks().objects;
                let all = objects.iter().map(|(id, _)| values(now.game(), before, id)).collect();
                send(&FromGame::Past(false))?;
                send(&FromGame::Values(all))
            }
            ToGame::History { values, first, last } => {
                send(&FromGame::Past(true))?;
                let history = self.values_over_time(&values, first, last);
                send(&FromGame::Past(false))?;
                send(&FromGame::History(history))
            }
        }
    }

    fn run(&mut self, seed: u64, scene: &str, inputs: &[u64]) -> io::Result<()> {
        // The editor only sends scenes that it could read itself.
        let scene = Scene::parse(scene).unwrap_or_default();
        let issues = lindworm_world::check::<W>(&scene);
        self.history = History::new(seed, &scene);
        self.before_end = None;
        self.crash = None;
        let issues = issues.into_iter().map(|issue| IssueInfo {
            scene: issue.scene,
            object: issue.object,
            component: issue.component,
            field: issue.field,
            problem: issue.problem,
        });
        send(&FromGame::Started { issues: issues.collect() })?;
        let mut log = Vec::new();
        for input in inputs {
            if !self.step(*input) {
                break;
            }
            let tick = self.history.last_tick();
            send(&FromGame::Repeating { tick })?;
            let lines = self.history.end().game().blocks().log.lines();
            log.extend(lines.iter().map(|line| (tick, line.clone())));
        }
        send(&FromGame::Repeated { log })
    }

    /// Returns whether the rules could go on.
    fn step(&mut self, input: u64) -> bool {
        if self.crash.is_some() {
            return false;
        }
        let before = self.history.end().clone();
        let Err(crash) = self.history.push(&[Pad::from_bits(input)]) else {
            self.before_end = Some(before);
            return true;
        };
        self.crash = Some(CrashInfo {
            tick: crash.tick + 1,
            system: crash.system.to_owned(),
            message: crash.message,
            place: PANIC_PLACE.take(),
        });
        false
    }

    /// Returns what is wrong with the bot, if anything is.
    fn play(&mut self, bot: &str, ticks: u32) -> io::Result<Option<String>> {
        let Some((_, bot)) = W::BOTS.iter().find(|(name, _)| *name == bot) else {
            return Ok(Some(format!("The game has no bot called `{bot}`.")));
        };
        if self.crash.is_some() {
            return Ok(None);
        }
        for _ in 0..ticks {
            let world = self.history.end().game();
            let pad = match panic::catch_unwind(AssertUnwindSafe(|| bot(world))) {
                Ok(Some(pad)) => pad,
                Ok(None) => break,
                Err(panic) => {
                    let place = PANIC_PLACE.take();
                    let place = place.map(|(file, line)| format!(" ({file}:{line})"));
                    let place = place.unwrap_or_default();
                    return Ok(Some(format!("{}{place}", message_of(&*panic))));
                }
            };
            let input = pad.to_bits();
            send(&FromGame::Pressed { input })?;
            if !self.step(input) {
                break;
            }
            let log = self.history.end().game().blocks().log.lines().to_vec();
            send(&FromGame::Played { log })?;
        }
        Ok(None)
    }

    fn show(&self, tick: u32) -> io::Result<()> {
        let end = self.history.last_tick();
        let tick = tick.min(end);
        send(&FromGame::Past(true))?;
        let now = if tick == end { self.history.end().clone() } else { self.history.at(tick) };
        let before = match &self.before_end {
            Some(before) if tick == end => Some(before.clone()),
            _ => tick.checked_sub(1).map(|before| self.history.at(before)),
        };
        send(&FromGame::Past(false))?;
        let world = now.game();
        let blocks = world.blocks();
        let objects = blocks.objects.iter().map(|(id, object)| ObjectInfo {
            id: id.to_bits(),
            scene_id: object.scene_id,
            part_of: object.part_of.map(EntityId::to_bits),
            name: object.name.clone(),
            parent: object.parent.map(EntityId::to_bits),
        });
        let watched = self.watched.filter(|id| blocks.objects.get(*id).is_some());
        send(&FromGame::Moment(Box::new(Moment {
            tick,
            end,
            objects: objects.collect(),
            level: blocks.objects.level().map(EntityId::to_bits),
            scenery: picture(&world.picture()),
            watched: watched.map(|id| values(world, before.as_ref().map(|sim| sim.game()), id)),
            log: blocks.log.lines().to_vec(),
            crash: self.crash.clone(),
        })))
    }

    fn values_over_time(
        &self,
        wanted: &[ValueName],
        first: u32,
        last: u32,
    ) -> Vec<Vec<Option<String>>> {
        let mut rows = Vec::new();
        self.history.walk(first.min(self.history.last_tick()), |sim| {
            if sim.tick() > last {
                return;
            }
            let world = sim.game();
            let tables = world.tables();
            let read = |wanted: &ValueName| {
                let (_, table) = tables.iter().find(|(name, _)| *name == wanted.component)?;
                let object = EntityId::from_bits(wanted.object);
                table.read(object, &wanted.field, world.blocks().objects)
            };
            rows.push(wanted.iter().map(read).collect());
        });
        rows
    }

    fn trace(&self, id: EntityId, fields: Vec<(String, String)>) -> Traces {
        let end = self.history.last_tick();
        let first = end.saturating_sub(LONGEST_TRACE);
        let mut path = Vec::new();
        let mut numbers: Vec<[Vec<Option<f32>>; 2]> = vec![Default::default(); fields.len()];
        self.history.walk(first, |sim| {
            let world = sim.game();
            let blocks = world.blocks();
            let place = blocks.place.get(id).map(|_| blocks.objects.place(blocks.place, id));
            path.push(place.map(|place| point(place.position)));
            let tables = world.tables();
            for ((component, field), numbers) in fields.iter().zip(&mut numbers) {
                let table = tables.iter().find(|(name, _)| name == component);
                let text = table.and_then(|(_, table)| table.read(id, field, blocks.objects));
                let mut parts = text.as_deref().unwrap_or_default().split(' ').map(as_number);
                for numbers in numbers {
                    numbers.push(parts.next().flatten());
                }
            }
        });
        let mut traces = Traces { object: id.to_bits(), first, path, fields: Vec::new() };
        for ((component, field), [x, y]) in fields.into_iter().zip(numbers) {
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
        traces
    }
}

fn as_number(text: &str) -> Option<f32> {
    match text {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => text.parse().ok().filter(|value: &f32| value.is_finite()),
    }
}

fn values<W: Project>(now: &W, before: Option<&W>, id: EntityId) -> Watched {
    let mut parts = Vec::new();
    let old_tables = before.map(|world| (world.tables(), world.blocks().objects));
    for (place, (name, table)) in now.tables().into_iter().enumerate() {
        if !table.has(id) {
            continue;
        }
        let value = |field: &lindworm_world::Field| {
            let text = table.read(id, field.name, now.blocks().objects).unwrap_or_default();
            let old = old_tables
                .as_ref()
                .and_then(|(tables, objects)| tables[place].1.read(id, field.name, objects));
            let before = old.filter(|old| *old != text);
            Value { field: field.name.to_owned(), now: text, before }
        };
        parts.push((name.to_owned(), table.fields().iter().map(value).collect()));
    }
    Watched { object: id.to_bits(), parts }
}
