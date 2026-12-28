//! Runs a game in its own process, the way the editor does. The game is this
//! same program, started a second time.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use lindworm::prelude::*;
use lindworm_link::{
    Drawn, DrawnLook, FieldKind, FromGame, GameProcess, Hashes, Inputs, Moment, Received, ToGame,
    Traces, ValueName, Whose,
};

/// Walks where the arrow keys point.
#[derive(Component)]
struct Walker {
    #[default(3)]
    #[range(0..=10)]
    speed: Fx,
    #[hidden]
    steps: u32,
}

fn walk(world: &mut World) {
    let direction = world.keys.direction();
    for (id, walker) in world.walker.iter_mut() {
        world.place[id].position += direction * walker.speed * STEP;
        if direction != Vec2::ZERO {
            walker.steps += 1;
        }
        if walker.steps == 5 {
            println!("five steps");
            eprintln!("five more");
            world.log.write("five");
        }
    }
    if world.keys.pressed(Button::X) {
        world.place[EntityId::from_bits(77)].angle = Angle::degrees(1);
    }
    while world.keys.held(Button::Z) {}
    if world.keys.held(Button::C) {
        sleep(Duration::from_millis(1));
    }
    if world.keys.pressed(Button::A) {
        eprintln!("here");
    }
    if world.keys.held(Button::Q) {
        static TIMES: AtomicU32 = AtomicU32::new(0);
        world.walker.iter_mut().for_each(|(_, walker)| {
            walker.steps = 100 + TIMES.fetch_add(1, Ordering::Relaxed);
        });
    }
    if world.keys.pressed(Button::E) {
        if let Some(old) = world.objects.find("Spark") {
            world.objects.remove(old);
        }
        let position = vec2!(1, 0) * Fx::int(world.tick as i32);
        let new = world.objects.add("Spark");
        world.place.set(new, Place { position, ..Place::default() });
    }
    if world.keys.pressed(Button::S) {
        panic_only_when_repeated();
    }
    if world.keys.pressed(Button::W) {
        end_with_last_words();
    }
    if world.keys.pressed(Button::V) {
        panic_only_twice();
    }
    if world.keys.held(Button::T) {
        sleep(Duration::from_millis(50));
    }
    if world.keys.pressed(Button::R) {
        hang_only_when_repeated();
    }
}

/// Set in a second program, which only writes what the game says last.
const LAST_WORDS: &str = "LINDWORM_TEST_LAST_WORDS";

/// Ends the game, while something is still on the way on the error stream. A second
/// program holds that stream open, so that the words come late on every computer.
fn end_with_last_words() {
    let program = std::env::current_exe().expect("this program has a path");
    let mut words = Command::new(program);
    words.env(LAST_WORDS, "1").stdin(Stdio::null()).stdout(Stdio::null());
    words.spawn().expect("the program starts");
    std::process::exit(3);
}

/// Rules must not do this. It stands for one that goes wrong only when a tick is
/// repeated, outside of where crashes are caught.
fn panic_only_when_repeated() {
    static SEEN: AtomicBool = AtomicBool::new(false);
    assert!(!SEEN.swap(true, Ordering::Relaxed), "only the second time");
}

/// The same for one that never ends.
fn hang_only_when_repeated() {
    static SEEN: AtomicBool = AtomicBool::new(false);
    while SEEN.swap(true, Ordering::Relaxed) {
        sleep(Duration::from_millis(10));
    }
}

/// Rules must not do this either. It stands for one that uses something outside of
/// the world, and so goes wrong in a run but not when that is repeated later.
fn panic_only_twice() {
    static TIMES: AtomicU32 = AtomicU32::new(0);
    assert!(TIMES.fetch_add(1, Ordering::Relaxed) >= 2, "only twice");
}

/// Walks to the right for three ticks, and fails where the walker began too far
/// up.
fn pilot(world: &World) -> Option<Pad> {
    let place = &world.place[world.walker.ids()[0]];
    assert!(place.position.y < fx!(5), "too high");
    (world.tick < 3).then(|| world.press(&[Button::Right], vec2!(2, -5)))
}

lindworm::project! {
    components { walker: Walker }
    systems { walk, lindworm::physics }
    bots { pilot }
    checks { is_low, is_near }
}

fn is_low(world: &World) -> Option<String> {
    let place = world.walker.iter().map(|(id, _)| &world.place[id]).next()?;
    assert!(place.position.y < fx!(15), "out of sight");
    None
}

fn is_near(world: &World) -> Option<String> {
    let place = world.walker.iter().map(|(id, _)| &world.place[id]).next()?;
    (place.position.x > fx!(10)).then(|| format!("{} is too far", place.position.x))
}

const SCENE: &str = "lindworm-scene 1

object 0000002a Hero
  place
    position 1 0
  shape
  walker
    speed 6
    wings 2
";

/// A pathfinder that is sent to another object, with nothing in the way.
const PATHS: &str = "lindworm-scene 1

object 00000001 Goal
  place
    position 4 2

object 00000002 Chaser
  place
  pathfinder
    to 00000001
";

/// One tick in which the only player holds these keys.
fn holding(keys: &[Button]) -> Inputs {
    Pads::from(Pad::new(keys.iter().copied(), [0, 0])).to_bits()
}

fn main() {
    if std::env::var_os(LAST_WORDS).is_some() {
        sleep(Duration::from_millis(300));
        eprintln!("last words");
        return;
    }
    if std::env::var_os("LINDWORM_EDITOR").is_some() {
        lindworm::serve::<World>().expect("the editor is there");
        return;
    }
    let mut game = Game::start();
    game.runs_and_repeats();
    game.forgets_a_past_that_was_cut();
    game.forgets_what_was_before_a_cut_end();
    game.leaves_out_only_what_the_window_cannot_show();
    game.says_that_it_works_on_a_slow_answer();
    game.tells_how_long_its_rules_took();
    game.sends_scenes_and_levels();
    game.follows_a_name();
    game.remembers_a_broken_check();
    game.tells_the_way_of_a_pathfinder();
    game.lets_bots_play();
    game.tells_that_a_run_does_not_repeat();
    game.does_not_shorten_what_does_not_repeat();
    game.reports_crashes_with_their_place();
    game.can_be_ended_while_it_hangs();
    Game::start().tells_everything_before_its_end();
    Game::start().says_why_it_ends_outside_of_a_tick();
    Game::start().answers_while_graphs_are_made();
    Game::start().traces_a_long_run_in_two_parts();
    Game::start().does_not_pretend_to_work_while_it_hangs();
    a_message_that_cannot_be_read_ends_it();
    println!("the link works");
}

/// Such as from an editor that was built with another version of the engine.
fn a_message_that_cannot_be_read_ends_it() {
    let program = std::env::current_exe().expect("this program has a path");
    let mut game = Command::new(program);
    game.env("LINDWORM_EDITOR", "1").stdin(Stdio::piped());
    let mut game = game.stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("it starts");
    let mut input = game.stdin.take().expect("a pipe");
    // The mark of a message, its length, and a content that means nothing.
    input
        .write_all(&[0xFF, b'L', b'W', 0xFE, 1, 0, 0, 0, 0, 0, 0, 0, 0xFF])
        .expect("the game reads");
    // The input stays open, so only the message can end the game.
    let start = Instant::now();
    while game.try_wait().expect("the game can be asked").is_none() {
        assert!(start.elapsed() < Duration::from_secs(10), "the game goes on");
        sleep(Duration::from_millis(10));
    }
    let output = game.wait_with_output().expect("the game has ended");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("cannot read a message of the editor"), "{said}");
}

struct Game {
    process: GameProcess,
    rules: Vec<String>,
    printed: String,
    /// The last tick that was done again.
    repeated: u32,
    signs_of_life: u32,
}

impl Game {
    fn start() -> Game {
        let program = std::env::current_exe().expect("this program has a path");
        let process = GameProcess::start(&program, Path::new(".")).expect("the game starts");
        let mut game = Game {
            process,
            rules: Vec::new(),
            printed: String::new(),
            repeated: 0,
            signs_of_life: 0,
        };
        let FromGame::Ready { components, bots, checks, rules, .. } = game.next() else {
            panic!("not ready")
        };
        game.rules = rules;
        assert_eq!((bots.as_slice(), checks.len()), (["pilot".to_owned()].as_slice(), 2));
        let walker = components.iter().find(|component| component.name == "walker").unwrap();
        assert_eq!(walker.doc, "Walks where the arrow keys point.");
        let [speed, steps] = walker.fields.as_slice() else { panic!("two fields") };
        assert_eq!((speed.default.as_str(), speed.range), ("3", Some([0.0, 10.0])));
        assert_eq!(steps.kind, FieldKind::Hidden);
        game
    }

    fn next(&mut self) -> FromGame {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            match self.process.receive() {
                Some(Received::Message(FromGame::Repeating { tick })) => self.repeated = tick,
                Some(Received::Message(FromGame::Working)) => self.signs_of_life += 1,
                Some(Received::Message(message)) => return message,
                Some(Received::Output(text)) => self.printed.push_str(&text),
                Some(other) => panic!("unexpected: {other:?}"),
                None => sleep(Duration::from_millis(1)),
            }
        }
        panic!("the game does not answer");
    }

    fn moment(&mut self) -> Moment {
        match self.next() {
            FromGame::Moment(moment) => *moment,
            other => panic!("expected a moment, got {other:?}"),
        }
    }

    fn runs_and_repeats(&mut self) {
        let scene = SCENE.to_owned();
        self.process.send(ToGame::Run { seed: 1, scene: scene.clone(), inputs: vec![], show: 0 });
        let FromGame::Started { issues } = self.next() else { panic!("not started") };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!((issues[0].object, issues[0].field.as_str()), (0x2a, "wings"));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let hero = self.moment().objects[0].clone();
        assert_eq!((hero.name.as_str(), hero.scene_id), ("Hero", Some(0x2a)));

        self.process.send(ToGame::Watch { object: Some(hero.id) });
        let right = holding(&[Button::Right]);
        let mut last = Moment::default();
        for _ in 0..30 {
            self.process.send(ToGame::Step { input: right.clone() });
            last = self.moment();
        }
        assert_eq!((last.tick, last.end), (30, 30));
        let x = last.views[0].items[0].center[0];
        assert!((x - 4.0).abs() < 0.01, "half a second at 6 per second from 1: {x}");
        let watched = last.watched.expect("the hero is watched");
        let (_, walker) = watched.parts.iter().find(|(name, _)| name == "walker").unwrap();
        assert_eq!((walker[1].now.as_str(), walker[1].before.as_deref()), ("30", Some("29")));
        assert_eq!(walker[0].before, None, "the speed stays the same");

        self.process.send(ToGame::Show { tick: 5 });
        let fifth = self.moment();
        assert_eq!(
            (fifth.tick, fifth.end, fifth.log.as_slice()),
            (5, 30, ["five".to_owned()].as_slice())
        );
        let watched = fifth.watched.as_ref().expect("the hero was there");
        let (_, walker) = watched.parts.iter().find(|(name, _)| name == "walker").unwrap();
        assert_eq!((walker[1].now.as_str(), walker[1].before.as_deref()), ("5", Some("4")));

        self.shows_the_same_in_any_order();

        let fields = vec![("place".to_owned(), "position".to_owned())];
        let trace = |after| ToGame::Trace { object: hero.id, fields: fields.clone(), after };
        self.process.send(trace(None));
        let FromGame::Traces(traces) = self.next() else { panic!("no traces") };
        self.process.send(trace(Some(12)));
        let FromGame::MoreTraces(rest) = self.next() else { panic!("no traces") };
        assert_eq!((rest.first, rest.path.len()), (13, 18));
        let mut both = traces.clone();
        both.path.truncate(13);
        both.fields.iter_mut().for_each(|trace| trace.values.truncate(13));
        assert!(both.append(rest) && both == traces);
        assert!(!both.append(traces.clone()), "these ticks are known");
        assert_eq!((traces.first, traces.path.len()), (0, 31));
        let view = &fifth.views[0];
        assert_eq!(traces.path[5], Some(view.in_world(view.items[0].center)));
        assert_eq!(traces.fields[0].values[0], Some(1.0));
        let axes: Vec<&str> = traces.fields.iter().map(|trace| trace.axis.as_str()).collect();
        assert_eq!(axes, ["x", "y"], "a vector has two graphs");

        self.process.send(ToGame::Values { tick: 20 });
        let FromGame::Values(all) = self.next() else { panic!("no values") };
        assert_eq!(all.len(), 1);
        let speed = ValueName {
            object: Some(Whose::Object(hero.id)),
            component: "walker".to_owned(),
            field: "speed".to_owned(),
        };
        let count = |component: &str| {
            let (component, field) = (component.to_owned(), String::new());
            ValueName { object: None, component, field }
        };
        let values = vec![speed, count("walker"), count("text"), count("nonsense")];
        self.process.send(ToGame::History { values, first: 3, last: 7 });
        let FromGame::History { rows, named } = self.next() else { panic!("no history") };
        assert!(named.is_empty());
        let row = [Some("6"), Some("1"), Some("0"), None].map(|text| text.map(str::to_owned));
        assert_eq!(rows, vec![row.to_vec(); 5]);
        assert_eq!(self.repeated, 7, "a long answer says how far it is");
        self.process.send(ToGame::Hashes);
        let FromGame::Hashes(Hashes { mut all, tables, parts }) = self.next() else {
            panic!("no hashes")
        };
        assert_eq!(self.repeated, 30);
        assert_eq!(all.len(), 31, "the start and each tick");
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 31, "the hero moves in each tick");
        let table = |name: &str| tables.iter().find(|table| table.component == name).unwrap();
        assert_eq!(table("place").first_difference(table("place")), None);
        assert_eq!(table("text").first_difference(table("sound")), None, "nothing has them");
        let names: Vec<&str> = parts.iter().map(|part| part.component.as_str()).collect();
        assert!(names.contains(&"random numbers") && !names.contains(&"place"), "{names:?}");
        assert_eq!(table("place").first_difference(table("text")), Some(0));
        self.process.send(ToGame::Cut { tick: 10 });
        assert_eq!(self.moment().end, 10);
        // A tick that prints something, to know that all from before has arrived.
        let here = holding(&[Button::A]);
        self.process.send(ToGame::Step { input: here });
        self.moment();
        self.wait_for_text("here\n");
        for line in ["five steps\n", "five more\n"] {
            assert_eq!(self.printed.matches(line).count(), 1, "looking back prints nothing");
        }

        // The same inputs with another scene end somewhere else.
        let faster = scene.replace("speed 6", "speed 8");
        self.process.send(ToGame::Run {
            seed: 1,
            scene: faster,
            inputs: vec![right; 30],
            show: 30,
        });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        let FromGame::Repeated { log, .. } = self.next() else { panic!("not repeated") };
        assert_eq!(log, [(5, "five".to_owned())]);
        assert_eq!(self.repeated, 30);
        let x = self.moment().views[0].items[0].center[0];
        assert!((x - 5.0).abs() < 0.01, "{x}");
    }

    fn wait_for_text(&mut self, text: &str) {
        let start = Instant::now();
        while !self.printed.contains(text) {
            assert!(start.elapsed() < Duration::from_secs(10), "no `{text}`: {}", self.printed);
            match self.process.wait(Duration::from_millis(100)) {
                Some(Received::Output(more)) => self.printed.push_str(&more),
                Some(other) => panic!("unexpected: {other:?}"),
                None => {}
            }
        }
    }

    /// The tick that was shown last stays in memory, but only until another run has it.
    fn forgets_a_past_that_was_cut(&mut self) {
        let right = holding(&[Button::Right]);
        let (scene, inputs) = (SCENE.to_owned(), vec![right; 30]);
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 20 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        assert_eq!(self.moment().tick, 20);
        self.process.send(ToGame::Cut { tick: 10 });
        let x_of = |moment: &Moment| moment.views[0].items[0].center[0];
        let stands = x_of(&self.moment());
        for _ in 0..15 {
            self.process.send(ToGame::Step { input: Vec::new() });
            self.moment();
        }
        self.process.send(ToGame::Show { tick: 20 });
        let moment = self.moment();
        assert_eq!((moment.tick, moment.end), (20, 25));
        assert_eq!(x_of(&moment), stands, "nobody walked on after the cut");
    }

    /// The same for the values one tick before the end, which are shown next to the new ones.
    fn forgets_what_was_before_a_cut_end(&mut self) {
        let right = holding(&[Button::Right]);
        let (scene, inputs) = (SCENE.to_owned(), vec![right; 30]);
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let hero = self.moment().objects[0].id;
        self.process.send(ToGame::Watch { object: Some(hero) });
        self.process.send(ToGame::Show { tick: 30 });
        self.moment();
        // This one is worked out from the past, and the other one is the new end.
        self.process.send(ToGame::Show { tick: 10 });
        let expected = self.moment().watched;
        self.process.send(ToGame::Cut { tick: 10 });
        assert_eq!(self.moment().watched, expected);
    }

    /// A run can be looked at in a window of another shape than the one it was played in.
    fn leaves_out_only_what_the_window_cannot_show(&mut self) {
        // The view is 20 high, and this is far above it.
        let high = "place\n    position 0 70\n  particles\n    speed 0\n    ahead true";
        let scene = SCENE.replace("place\n    position 1 0", high);
        self.process.send(ToGame::Run { seed: 1, scene, inputs: vec![vec![]; 9], show: 9 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let dots = |moment: Moment| {
            let count = |item: &Drawn| match &item.look {
                DrawnLook::Particles(swarm) => swarm.dots.len(),
                _ => 0,
            };
            moment.views[0].items.iter().map(count).sum::<usize>()
        };
        let all = dots(self.moment());
        assert!(all > 0, "nobody said how it is shown");
        let mut show_in = |width: u16, height: u16| {
            let shape = Pad::WINDOW_UNIT * width / height;
            self.process.send(ToGame::Window { shape });
            self.process.send(ToGame::Show { tick: 9 });
            dots(self.moment())
        };
        assert_eq!([show_in(2, 1), show_in(1, 5), show_in(2, 1)], [0, all, 0]);
    }

    /// The editor could not notice it otherwise.
    fn does_not_pretend_to_work_while_it_hangs(mut self) {
        let hangs = holding(&[Button::R]);
        let mut inputs = vec![holding(&[]); 9];
        inputs[3] = hangs;
        self.process.send(ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: 9 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        self.moment();
        self.process.send(ToGame::Show { tick: 7 });
        let mut signs = 0;
        while let Some(received) = self.process.wait(Duration::from_millis(1500)) {
            assert!(matches!(received, Received::Message(FromGame::Working)), "{received:?}");
            signs += 1;
            assert!(signs < 3, "it says that it works for ever");
        }
    }

    /// The editor would otherwise take it for a game that hangs.
    fn says_that_it_works_on_a_slow_answer(&mut self) {
        let slow = holding(&[Button::T]);
        let (scene, inputs) = (SCENE.to_owned(), vec![slow; 50]);
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 50 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        self.moment();
        self.signs_of_life = 0;
        self.process.send(ToGame::Show { tick: 45 });
        assert_eq!(self.moment().tick, 45);
        assert!(self.signs_of_life > 0, "it took more than two seconds");
    }

    /// Going back always starts from a snapshot, and going forward from the last tick
    /// that was shown.
    /// Of every tick that is played, one time for each rule. A tick that is only looked at
    /// again has none.
    fn tells_how_long_its_rules_took(&mut self) {
        let rule = self.rules.iter().position(|rule| rule.ends_with("walk")).expect("a rule");
        let least = 50_000_000;
        let is_slow = |times: &[u32]| {
            let slowest = times.iter().max().expect("there are rules");
            times[rule] >= least && *slowest == times[rule]
        };
        let slow = holding(&[Button::T]);
        let inputs = vec![holding(&[]), slow.clone(), holding(&[])];
        let scene = SCENE.to_owned();
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 3 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        let FromGame::Repeated { times, .. } = self.next() else { panic!("not repeated") };
        assert_eq!([times.len(), times[0].len()], [3, self.rules.len()]);
        assert!(is_slow(&times[1]) && !is_slow(&times[2]), "{times:?}");
        assert_eq!(self.moment().work, None, "all were told already");

        self.process.send(ToGame::Step { input: slow });
        let work = self.moment().work.expect("it was played");
        assert!(is_slow(&work.rules) && work.picture > 0 && work.bytes > 0, "{work:?}");
        self.process.send(ToGame::Show { tick: 2 });
        assert_eq!(self.moment().work, None);
    }

    fn shows_the_same_in_any_order(&mut self) {
        let mut show = |tick: u32| {
            self.process.send(ToGame::Show { tick });
            format!("{:?}", self.moment())
        };
        let mut backward: Vec<String> = (0..=30).rev().map(&mut show).collect();
        backward.reverse();
        let forward: Vec<String> = (0..=30).map(&mut show).collect();
        assert_eq!(forward, backward);
        for tick in [7, 9, 9, 8, 30, 29, 0, 1] {
            assert_eq!(show(tick), backward[tick as usize]);
        }
    }

    fn tells_that_a_run_does_not_repeat(&mut self) {
        let strange = holding(&[Button::Q]);
        let inputs = vec![strange; 130];
        self.process.send(ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        self.moment();
        self.process.send(ToGame::Hashes);
        assert!(matches!(self.next(), FromGame::DoesNotRepeat { tick: 60 }));
        assert!(matches!(self.next(), FromGame::Hashes(_)));
        self.process.send(ToGame::Hashes);
        assert!(matches!(self.next(), FromGame::Hashes(_)), "it is told once");
    }

    fn sends_scenes_and_levels(&mut self) {
        let scene =
            format!("{SCENE}\nlevel cave\n\nscene cave\n\nobject 00000001 Post\n  place\n  flag\n");
        self.process.send(ToGame::Run { seed: 1, scene, inputs: vec![], show: 0 });
        let FromGame::Started { issues } = self.next() else { panic!("not started") };
        let found: Vec<_> = issues.iter().map(|issue| (&*issue.scene, &*issue.component)).collect();
        assert_eq!(found, [("", "walker"), ("cave", "flag")]);
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let moment = self.moment();
        let [hero, level, post] = moment.objects.as_slice() else { panic!("{moment:?}") };
        assert_eq!((hero.part_of, level.name.as_str()), (None, "cave"));
        assert_eq!((moment.level, post.part_of), (Some(level.id), Some(level.id)));
    }

    /// In every tick with E, another spark takes the place of the last one.
    fn tells_the_way_of_a_pathfinder(&mut self) {
        let scene = PATHS.to_owned();
        self.process.send(ToGame::Run { seed: 1, scene, inputs: vec![], show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let objects = self.moment().objects;
        let chaser = objects.iter().find(|object| object.name == "Chaser").expect("in the scene");
        self.process.send(ToGame::Watch { object: Some(chaser.id) });
        self.process.send(ToGame::Step { input: holding(&[]) });
        let way = self.moment().watched.expect("the chaser is watched").way;
        let [from, to] = way.as_slice() else { panic!("a straight way: {way:?}") };
        assert!(from[0] < 0.1 && from[1] < 0.1, "it starts where the chaser is: {from:?}");
        assert!((to[0] - 4.0).abs() < 0.01 && (to[1] - 2.0).abs() < 0.01, "{to:?}");
        for _ in 0..120 {
            self.process.send(ToGame::Step { input: holding(&[]) });
            self.moment();
        }
        self.process.send(ToGame::Step { input: holding(&[]) });
        let arrived = self.moment().watched.expect("still watched");
        assert!(arrived.way.is_empty(), "nothing is left of the way: {:?}", arrived.way);
    }

    fn follows_a_name(&mut self) {
        let new = [Button::E];
        let inputs = [&[], &new[..], &[], &new, &[]].map(holding).to_vec();
        self.process.send(ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        self.moment();
        let value = |name: &str| ValueName {
            object: Some(Whose::Name(name.to_owned())),
            component: "place".to_owned(),
            field: "position".to_owned(),
        };
        let values = vec![value("Spark"), value("Hero"), value("Nobody")];
        self.process.send(ToGame::History { values, first: 0, last: 5 });
        let FromGame::History { rows, named } = self.next() else { panic!("no history") };
        let places: Vec<Option<&str>> = rows.iter().map(|row| row[0].as_deref()).collect();
        assert_eq!(places, [None, None, Some("2 0"), Some("2 0"), Some("4 0"), Some("4 0")]);
        assert!(rows.iter().all(|row| row[1].is_some() && row[2].is_none()));
        let [spark, hero, nobody] = named.as_slice() else { panic!("{named:?}") };
        let ticks: Vec<u32> = spark.objects.iter().map(|(tick, _)| *tick).collect();
        assert_eq!((ticks.as_slice(), spark.most), ([2, 4].as_slice(), 1));
        assert_ne!(spark.objects[0].1, spark.objects[1].1);
        assert_eq!((hero.objects.len(), hero.most), (1, 1));
        assert_eq!((nobody.objects.len(), nobody.most), (0, 0));
    }

    fn remembers_a_broken_check(&mut self) {
        let right = holding(&[Button::Right]);
        let mut play = |scene: String, inputs: Vec<_>| {
            self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 0 });
            assert!(matches!(self.next(), FromGame::Started { .. }));
            assert!(matches!(self.next(), FromGame::Repeated { .. }));
            self.moment()
        };
        let moment = play(SCENE.replace("position 1 0", "position 1 20"), vec![right.clone()]);
        let broken = moment.broken.expect("a check that panics");
        assert_eq!((broken.tick, broken.check.as_str()), (1, "is_low"));
        let said = "it stopped: out of sight (";
        assert!(broken.message.starts_with(said) && broken.message.contains("link.rs:"));

        // From 1 to 10 with 6 units per second.
        let moment = play(SCENE.to_owned(), vec![right.clone(); 120]);
        assert_eq!((moment.tick, moment.end), (0, 120), "the run goes on");
        let broken = moment.broken.expect("it walks too far");
        assert!((90..=92).contains(&broken.tick) && broken.check == "is_near", "{broken:?}");
        assert!(broken.message.starts_with("10.") && broken.message.ends_with(" is too far"));
        for (cut, is_broken) in [(100, true), (broken.tick, true), (broken.tick - 1, false)] {
            self.process.send(ToGame::Cut { tick: cut });
            assert_eq!(self.moment().broken.is_some(), is_broken, "cut at {cut}");
        }
        self.process.send(ToGame::Step { input: right.clone() });
        assert_eq!(self.moment().broken, Some(broken.clone()));
        self.shortens_a_run_that_fails(broken.tick);
    }

    /// Of the run that is there, which walks too far after this many ticks.
    fn shortens_a_run_that_fails(&mut self, broken: u32) {
        self.process.send(ToGame::Shorten);
        let mut answer = self.next();
        while matches!(answer, FromGame::Past(_) | FromGame::Repeating { .. }) {
            answer = self.next();
        }
        let FromGame::Shortened { inputs: Some(inputs) } = answer else { panic!("{answer:?}") };
        // Nothing can be left out of a straight walk, apart from what came after it.
        assert_eq!(inputs.len(), broken as usize);
        self.process.send(ToGame::Show { tick: 0 });
        assert_eq!(self.moment().tick, 0, "the run stays as it was");
    }

    fn lets_bots_play(&mut self) {
        let mut play = |scene: String| {
            self.process.send(ToGame::Run { seed: 1, scene, inputs: vec![], show: 0 });
            assert!(matches!(self.next(), FromGame::Started { .. }));
            assert!(matches!(self.next(), FromGame::Repeated { .. }));
            self.moment();
            self.process.send(ToGame::Play { bot: "pilot".to_owned(), ticks: 10 });
            let mut inputs = Vec::new();
            let mut ticks = 0;
            loop {
                match self.next() {
                    FromGame::Pressed { input } => inputs.push(input),
                    FromGame::Played { .. } => ticks += 1,
                    FromGame::BotDone { problem } => {
                        assert_eq!((inputs.len(), self.moment().end), (ticks, ticks as u32));
                        return (inputs, problem);
                    }
                    other => panic!("unexpected: {other:?}"),
                }
            }
        };
        // The view is 10 high, and its middle is at 0.
        let half = Pad::MOUSE_UNIT / 5;
        let expected = Pad::new([Button::Right].into_iter(), [half * 2, -Pad::MOUSE_UNIT]);
        let (inputs, problem) = play(SCENE.to_owned());
        assert_eq!((inputs.len(), problem), (3, None), "it stops by itself");
        let [x, y] = Pads::from_bits(&inputs[0]).first().mouse();
        assert!((x - half * 2).abs() <= 2 && y == expected.mouse()[1], "{x} {y}");

        let (inputs, problem) = play(SCENE.replace("position 1 0", "position 1 6"));
        let problem = problem.expect("a mistake in the bot");
        assert!(problem.starts_with("too high (") && problem.contains("link.rs:"), "{problem}");
        assert!(inputs.is_empty());
    }

    /// The run crashes, and crashes again when shortening plays it first. Later tries
    /// do not, so there is no shorter run that fails.
    fn does_not_shorten_what_does_not_repeat(&mut self) {
        let inputs = [&[], &[], &[Button::V][..], &[]].map(holding).to_vec();
        self.process.send(ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        while !matches!(self.next(), FromGame::Repeated { .. }) {}
        self.moment();
        self.process.send(ToGame::Shorten);
        let mut answer = self.next();
        while matches!(answer, FromGame::Past(_)) {
            answer = self.next();
        }
        let FromGame::Shortened { inputs } = answer else { panic!("{answer:?}") };
        assert_eq!(inputs, None, "a run that does not fail must not replace one that does");
    }

    fn reports_crashes_with_their_place(&mut self) {
        let inputs = vec![holding(&[Button::Right]); 10];
        let printed = |game: &Game| game.printed.matches("five steps\n").count();
        let before = printed(self);
        self.process.send(ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: 10 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        assert_eq!(self.moment().end, 10);
        let crash = holding(&[Button::X]);
        self.process.send(ToGame::Step { input: crash });
        let moment = self.moment();
        let crash = moment.crash.expect("the rules stopped");
        assert_eq!((moment.end, crash.tick, crash.system.as_str()), (10, 11, "walk"));
        assert!(crash.message.contains("has no Place"), "{}", crash.message);
        let (file, line) = crash.place.expect("a place");
        let code = include_str!("link.rs").lines().nth(line as usize - 1).unwrap();
        assert!(file.ends_with("link.rs") && code.contains("from_bits(77)"), "{file}:{line}");
        assert_eq!(printed(self), before + 1, "going back to the last good tick prints nothing");
        self.process.send(ToGame::Show { tick: 9 });
        assert_eq!(self.moment().tick, 9, "the past can still be seen");
    }

    fn can_be_ended_while_it_hangs(mut self) {
        let endless = holding(&[Button::Z]);
        let inputs = vec![holding(&[]), holding(&[]), endless, holding(&[])];
        let scene = SCENE.to_owned();
        self.repeated = 0;
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        let start = Instant::now();
        while self.repeated < 2 {
            assert!(start.elapsed() < Duration::from_secs(10), "no second tick");
            match self.process.wait(Duration::from_millis(100)) {
                Some(Received::Message(FromGame::Repeating { tick })) => self.repeated = tick,
                Some(other) => panic!("unexpected: {other:?}"),
                None => {}
            }
        }
        // The game hangs in the third tick, so nothing follows.
        let after = self.process.wait(Duration::from_millis(200));
        assert!(after.is_none(), "{after:?}");
        let start = Instant::now();
        drop(self.process);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    fn tells_everything_before_its_end(mut self) {
        let end = holding(&[Button::W]);
        let scene = SCENE.to_owned();
        self.process.send(ToGame::Run { seed: 1, scene, inputs: vec![end], show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        self.wait_for_the_end();
        assert_eq!(self.printed, "last words\n");
    }

    fn says_why_it_ends_outside_of_a_tick(mut self) {
        let once = holding(&[Button::S]);
        let scene = SCENE.to_owned();
        let inputs = vec![once, holding(&[])];
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 2 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        self.moment();
        // Looking at the first tick repeats it.
        self.process.send(ToGame::Show { tick: 1 });
        self.wait_for_the_end();
        let why = "only the second time (";
        assert!(self.printed.starts_with(why), "{}", self.printed);
        assert!(self.printed.contains("link.rs:"), "{}", self.printed);
    }

    fn traces(&mut self) -> Traces {
        match self.next() {
            FromGame::Traces(traces) | FromGame::MoreTraces(traces) => traces,
            other => panic!("expected traces, got {other:?}"),
        }
    }

    /// The newest ticks show first. A run can be of any length.
    fn traces_a_long_run_in_two_parts(mut self) {
        let inputs = vec![holding(&[]); 25_000];
        let run = ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: u32::MAX };
        self.process.send(run);
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let hero = self.moment().objects[0].id;
        let fields = vec![("place".to_owned(), "position".to_owned())];
        self.process.send(ToGame::Trace { object: hero, fields, after: None });
        let mut traces = self.traces();
        let expected = (5_000, 20_001, true);
        assert_eq!((traces.first, traces.path.len(), traces.goes_on), expected);
        let FromGame::EarlierTraces(earlier) = self.next() else { panic!("no older ticks") };
        assert!(traces.prepend(earlier));
        assert_eq!((traces.first, traces.path.len(), traces.goes_on), (0, 25_001, false));
        assert_eq!(traces.path[0], traces.path[25_000], "nothing was pressed");
    }

    /// Graphs are made between the messages, and are as if nothing else had come.
    fn answers_while_graphs_are_made(mut self) {
        // Walks to and fro, and lets sparks appear. The last ticks take long, so that
        // the graphs are not done before the next message arrives.
        let inputs: Vec<_> = (0..4000_u32)
            .map(|tick| {
                let mut held = vec![if tick / 40 % 2 == 0 { Button::Right } else { Button::Left }];
                held.extend((tick == 10).then_some(Button::A));
                held.extend((tick % 300 == 7).then_some(Button::E));
                held.extend((tick >= 3400).then_some(Button::C));
                holding(&held)
            })
            .collect();
        let run =
            || ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs: inputs.clone(), show: 9999 };
        self.process.send(run());
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        let hero = self.moment().objects[0].id;
        let fields = [("place", "position"), ("walker", "steps")]
            .map(|(component, field)| (component.to_owned(), field.to_owned()));
        let trace = |after| ToGame::Trace { object: hero, fields: fields.to_vec(), after };

        let afters = [None, Some(12), Some(3000)];
        let alone = afters.map(|after| {
            self.process.send(trace(after));
            self.traces()
        });
        assert_eq!((alone[0].path.len(), alone[1].first, alone[2].first), (4001, 13, 3001));

        // What is asked meanwhile is answered first.
        for (after, expected) in afters.into_iter().zip(&alone) {
            self.process.send(trace(after));
            self.process.send(ToGame::Watch { object: Some(hero) });
            self.process.send(ToGame::Show { tick: 20 });
            self.process.send(ToGame::Values { tick: 3 });
            let steps = ValueName {
                object: Some(Whose::Object(hero)),
                component: "walker".to_owned(),
                field: "steps".to_owned(),
            };
            self.process.send(ToGame::History { values: vec![steps], first: 3, last: 7 });
            assert_eq!(self.moment().tick, 20);
            assert!(matches!(self.next(), FromGame::Values(_)));
            assert!(matches!(self.next(), FromGame::History { .. }));
            assert!(self.traces() == *expected, "after {after:?}");
        }

        // Questions at many places of the way.
        self.process.send(trace(None));
        let mut shown = 0;
        loop {
            self.process.send(ToGame::Show { tick: shown * 397 % 4000 });
            match self.next() {
                FromGame::Moment(_) => shown += 1,
                FromGame::Traces(traces) => {
                    assert!(traces == alone[0], "after {shown} others");
                    self.moment();
                    break;
                }
                other => panic!("unexpected: {other:?}"),
            }
            sleep(Duration::from_millis(20));
        }
        assert!(shown > 3, "{shown}");

        // One after the other.
        self.process.send(trace(None));
        self.process.send(trace(Some(12)));
        assert!(self.traces() == alone[0]);
        assert!(self.traces() == alone[1]);

        // A step adds a tick. The graphs still end where they did when asked for.
        self.process.send(trace(None));
        self.process.send(ToGame::Step { input: holding(&[Button::Right]) });
        assert_eq!(self.moment().end, 4001);
        assert!(self.traces() == alone[0]);

        // A run that changes drops them, and the next ones are as before.
        self.process.send(trace(None));
        self.process.send(ToGame::Cut { tick: 4000 });
        assert!(matches!(self.next(), FromGame::TracesDropped));
        assert_eq!(self.moment().end, 4000);
        self.process.send(trace(None));
        self.process.send(run());
        assert!(matches!(self.next(), FromGame::TracesDropped));
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        self.moment();
        self.process.send(trace(None));
        assert!(self.traces() == alone[0]);

        // Each run printed it once, and looking back, also in parts, did not.
        self.process.send(ToGame::Step { input: holding(&[Button::W]) });
        self.wait_for_the_end();
        assert_eq!(self.printed.matches("here\n").count(), 2, "{}", self.printed);
    }

    /// Takes what is printed until the game is gone.
    fn wait_for_the_end(&mut self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            match self.process.wait(Duration::from_millis(100)) {
                Some(Received::Output(text)) => self.printed.push_str(&text),
                Some(Received::Ended) => return,
                Some(other) => panic!("unexpected: {other:?}"),
                None => {}
            }
        }
        panic!("the game did not end");
    }
}
