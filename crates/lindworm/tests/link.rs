//! Runs a game in its own process, the way the editor does. The game is this
//! same program, started a second time.

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use lindworm::Input;
use lindworm::prelude::*;
use lindworm_link::{FieldKind, FromGame, GameProcess, Moment, Received, ToGame};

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
            world.log.write("five");
        }
    }
    if world.keys.pressed(Button::X) {
        world.place[EntityId::from_bits(77)].angle = Angle::degrees(1);
    }
    while world.keys.held(Button::Z) {}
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

fn main() {
    if std::env::var_os("LINDWORM_EDITOR").is_some() {
        lindworm::serve::<World>().expect("the editor is there");
        return;
    }
    let mut game = Game::start();
    game.runs_and_repeats();
    game.sends_scenes_and_levels();
    game.lets_bots_play();
    game.reports_crashes_with_their_place();
    game.can_be_ended_while_it_hangs();
    println!("the link works");
}

struct Game {
    process: GameProcess,
    printed: String,
    /// The last tick that was done again.
    repeated: u32,
}

impl Game {
    fn start() -> Game {
        let program = std::env::current_exe().expect("this program has a path");
        let process = GameProcess::start(&program, Path::new(".")).expect("the game starts");
        let mut game = Game { process, printed: String::new(), repeated: 0 };
        let FromGame::Ready { components, bots, .. } = game.next() else { panic!("not ready") };
        assert_eq!(bots, ["pilot"]);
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
        let right = Pad::new([Button::Right].into_iter(), [0, 0]).to_bits();
        let mut last = Moment::default();
        for _ in 0..30 {
            self.process.send(ToGame::Step { input: right });
            last = self.moment();
        }
        assert_eq!((last.tick, last.end), (30, 30));
        let x = last.scenery.items[0].center[0];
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

        let fields = vec![("place".to_owned(), "position".to_owned())];
        self.process.send(ToGame::Trace { object: hero.id, fields });
        let FromGame::Traces(traces) = self.next() else { panic!("no traces") };
        assert_eq!((traces.first, traces.path.len()), (0, 31));
        assert_eq!(traces.path[5], Some(fifth.scenery.items[0].center));
        assert_eq!(traces.fields[0].values[0], Some(1.0));
        let axes: Vec<&str> = traces.fields.iter().map(|trace| trace.axis.as_str()).collect();
        assert_eq!(axes, ["x", "y"], "a vector has two graphs");

        // The same inputs with another scene end somewhere else.
        let faster = scene.replace("speed 6", "speed 8");
        self.process.send(ToGame::Run {
            seed: 1,
            scene: faster,
            inputs: vec![right; 30],
            show: 30,
        });
        let printed = self.printed.matches("five steps\n").count();
        assert_eq!(printed, 1, "looking at the past prints nothing");
        assert!(matches!(self.next(), FromGame::Started { .. }));
        let FromGame::Repeated { log } = self.next() else { panic!("not repeated") };
        assert_eq!(log, [(5, "five".to_owned())]);
        assert_eq!(self.repeated, 30);
        let x = self.moment().scenery.items[0].center[0];
        assert!((x - 5.0).abs() < 0.01, "{x}");
        self.process.send(ToGame::Cut { tick: 10 });
        assert_eq!(self.moment().end, 10);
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
        let [x, y] = Pad::from_bits(inputs[0]).mouse();
        assert!((x - half * 2).abs() <= 2 && y == expected.mouse()[1], "{x} {y}");

        let (inputs, problem) = play(SCENE.replace("position 1 0", "position 1 6"));
        let problem = problem.expect("a mistake in the bot");
        assert!(problem.starts_with("too high (") && problem.contains("link.rs:"), "{problem}");
        assert_eq!(inputs, []);
        // The tests that follow go on from ten ticks.
        let inputs = vec![0; 10];
        self.process.send(ToGame::Run { seed: 1, scene: SCENE.to_owned(), inputs, show: 10 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        assert!(matches!(self.next(), FromGame::Repeated { .. }));
        assert_eq!(self.moment().end, 10);
    }

    fn reports_crashes_with_their_place(&mut self) {
        let crash = Pad::new([Button::X].into_iter(), [0, 0]).to_bits();
        self.process.send(ToGame::Step { input: crash });
        let moment = self.moment();
        let crash = moment.crash.expect("the rules stopped");
        assert_eq!((moment.end, crash.tick, crash.system.as_str()), (10, 11, "walk"));
        assert!(crash.message.contains("has no Place"), "{}", crash.message);
        let (file, line) = crash.place.expect("a place");
        let code = include_str!("link.rs").lines().nth(line as usize - 1).unwrap();
        assert!(file.ends_with("link.rs") && code.contains("from_bits(77)"), "{file}:{line}");
        self.process.send(ToGame::Show { tick: 9 });
        assert_eq!(self.moment().tick, 9, "the past can still be seen");
    }

    fn can_be_ended_while_it_hangs(mut self) {
        let endless = Pad::new([Button::Z].into_iter(), [0, 0]).to_bits();
        let (scene, inputs) = (SCENE.to_owned(), vec![0, 0, endless, 0]);
        self.process.send(ToGame::Run { seed: 1, scene, inputs, show: 0 });
        assert!(matches!(self.next(), FromGame::Started { .. }));
        sleep(Duration::from_millis(200));
        let mut repeated = 0;
        while let Some(received) = self.process.receive() {
            let Received::Message(FromGame::Repeating { tick }) = received else {
                panic!("unexpected: {received:?}");
            };
            repeated = tick;
        }
        assert_eq!(repeated, 2, "it hangs in the third tick");
        let start = Instant::now();
        drop(self.process);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
