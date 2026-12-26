//! Plants mistakes in a tiny game that blind play rarely gets to, to show that
//! exploration finds them and that the runs get short.

extern crate lindworm_world as lindworm;

use std::sync::atomic::{AtomicBool, Ordering};

use lindworm_run::{Failure, explore, shorten, shorten_while};
use lindworm_sim::Sim;
use lindworm_world::{
    Button, Component, Fx, Pad, Pads, Project, RandomPlayer, RunFile, STEP, Scene, Vec2, fx, vec2,
};

/// Walks in a corridor. Whoever leaves it at the sides starts again.
#[derive(Component)]
pub struct Walker {
    #[default(6)]
    pub speed: Fx,
    pub age: i32,
    /// Which mistake is planted.
    pub fault: i32,
}

const NONE: i32 = 0;
const FAR_PLACE: i32 = 1;
const IN_THE_CAVE: i32 = 2;
const TWO_KEYS: i32 = 3;
const LONG_TIME: i32 = 4;
const PANIC: i32 = 5;
/// Two checks that a shorter run could mix up.
const TWO_CHECKS: i32 = 6;
const ONCE: i32 = 7;
const WHEEL: i32 = 8;

// Only one test plants this.
static HAS_FAILED: AtomicBool = AtomicBool::new(false);

fn walk(world: &mut World) {
    let way = world.keys.direction_of("move");
    for id in world.walker.ids() {
        let walker = &mut world.walker[id];
        walker.age += 1;
        let (speed, fault) = (walker.speed, walker.fault);
        let mut position = world.place[id].position + way * speed * STEP;
        if position.y.abs() > fx!(2) {
            position = Vec2::ZERO;
        }
        position.x = position.x.max(fx!(-4));
        if fault == IN_THE_CAVE && world.level().is_none() && position.x > fx!(8) {
            position = Vec2::ZERO;
            world.open_level("cave");
        }
        world.place[id].position = position;
        assert!(fault != PANIC || position.x < fx!(12), "fell off at {}", position.x.floor());
    }
}

fn walker(world: &World) -> Option<(Vec2, &Walker)> {
    let (id, walker) = world.walker.iter().next()?;
    Some((world.place[id].position, walker))
}

fn stays_well(world: &World) -> Option<String> {
    let (position, walker) = walker(world)?;
    let is_wrong = match walker.fault {
        FAR_PLACE => position.x > fx!(20),
        IN_THE_CAVE => world.level().is_some() && position.x < fx!(-3),
        TWO_KEYS => position.x > fx!(8) && world.keys.held("jump") && world.keys.pressed("shoot"),
        LONG_TIME => walker.age >= 3000,
        TWO_CHECKS => position.x > fx!(8) && world.keys.held("jump"),
        WHEEL => world.keys.wheel() < 0 && world.keys.uses_controller(),
        ONCE => walker.age > 100 && !HAS_FAILED.swap(true, Ordering::Relaxed),
        _ => false,
    };
    is_wrong.then(|| format!("something is wrong at {}", position.x.floor()))
}

fn jumps_far_enough(world: &World) -> Option<String> {
    let (position, walker) = walker(world)?;
    let is_early = position.x < fx!(2) && world.keys.held("jump");
    (walker.fault == TWO_CHECKS && is_early).then(|| "jumped early".to_owned())
}

lindworm::project! {
    components { walker: Walker, }
    systems { walk, }
    checks { stays_well, jumps_far_enough, }
}

const SEED: u64 = 1;
/// Ticks that are explored, and that blind play gets as well.
const TICKS: u32 = 60_000;

fn scenes(fault: i32) -> Scene {
    let main = format!(
        "lindworm-scene 1\n\nobject 00000001 Walker\n  place\n  walker\n    fault {fault}\n"
    );
    let actions = "lindworm-actions 1\n\ndirection move\n\nbutton jump\n\nbutton shoot\n";
    let scene = Scene::gather(&main, &[("cave", "lindworm-scene 1\n")], &[]).unwrap();
    scene.with_actions(Some(actions)).unwrap()
}

/// Random keys from the start, without going back.
fn blind_play_finds(fault: i32) -> bool {
    let scenes = scenes(fault);
    let mut player = RandomPlayer::new(SEED, &scenes.actions);
    let mut sim = Sim::<World>::new(SEED, &scenes);
    (0..TICKS).any(|_| {
        sim.step(&[player.press()]);
        stays_well(sim.game()).is_some()
    })
}

fn found(fault: i32) -> Box<Failure> {
    explore::<World>(SEED, &scenes(fault), TICKS).expect_err("the mistake was not found")
}

/// The first tick after which the check does not hold.
fn first_broken(run: &RunFile) -> Option<usize> {
    let mut sim = Sim::<World>::new(run.seed, &run.scenes);
    let step = |pads: &Pads| {
        sim.step(pads);
        stays_well(sim.game()).is_some()
    };
    run.pads.iter().position(step).map(|at| at + 1)
}

/// Fails in its last tick, also after a trip through a file, and got much shorter.
fn assert_short(failure: &Failure, most: usize) {
    let run = RunFile::parse(&failure.run.write()).unwrap();
    assert_eq!(first_broken(&run), Some(run.pads.len()), "{failure}");
    assert!(run.pads.len() <= most, "{failure}");
    assert!(failure.ticks_before as usize >= run.pads.len());
}

#[test]
fn a_far_place_is_reached_that_blind_play_misses() {
    assert!(!blind_play_finds(FAR_PLACE));
    // The walk there takes 200 ticks.
    assert_short(&found(FAR_PLACE), 230);
}

#[test]
fn a_mistake_in_the_next_level_is_found() {
    // 80 ticks to the door and 30 back, and a few detours that are left.
    assert_short(&found(IN_THE_CAVE), 150);
}

/// Here, the walker was back at the start a few times before it got there.
#[test]
fn ticks_before_the_walker_started_again_are_taken_out() {
    let failure = explore::<World>(4, &scenes(FAR_PLACE), TICKS).unwrap_err();
    assert_short(&failure, 230);
}

#[test]
fn two_keys_at_a_place_are_found_and_the_rest_is_let_go() {
    let failure = found(TWO_KEYS);
    assert_short(&failure, 110);
    let text = failure.to_string();
    let last = text.lines().last().unwrap();
    assert!(last.contains("jump, shoot"), "{text}");
}

#[test]
fn a_mistake_that_takes_long_is_found() {
    let failure = found(LONG_TIME);
    assert_short(&failure, 3000);
    // Nothing needs to be pressed for it.
    assert!(failure.to_string().contains("\n  3000 x nothing\n"), "{failure}");
}

#[test]
fn a_game_without_a_mistake_passes_and_gets_far() {
    let explored = explore::<World>(SEED, &scenes(NONE), TICKS).unwrap();
    assert_eq!(explored.levels, [""; 0]);
}

#[test]
fn the_same_seed_gives_the_same_run() {
    assert_eq!(found(TWO_KEYS).run, found(TWO_KEYS).run);
}

/// Without the walk before the jump, the other check would fail. That one must not take
/// the place of the one that the run fails with.
#[test]
fn shortening_keeps_to_the_same_check() {
    let scenes = scenes(TWO_CHECKS);
    let (world, _) = World::load(SEED, &scenes);
    let right = [("move", vec2!(1, 0))];
    let mut pads = vec![Pads::from(world.act(&[], &right, Vec2::ZERO)); 40];
    pads.resize(100, world.act(&["jump"], &right, Vec2::ZERO).into());
    let failure =
        shorten::<World>(&RunFile { seed: SEED, scenes, pads, ..RunFile::default() }).unwrap();
    assert_eq!(failure.check(), Some("stays_well"), "{failure}");
    assert_short(&failure, 81);
}

/// Whatever a player can do is let go if the mistake does not need it.
#[test]
fn a_shorter_run_has_no_letters_and_no_window_that_it_does_not_need() {
    let pad = Pad::new([Button::A].into_iter(), [100, -100])
        .with_letter(Some('\u{1f600}'))
        .with_wheel(-2)
        .with_window(1000)
        .with_controller(true);
    let pads = vec![Pads::from(pad); 20];
    let run = RunFile { seed: SEED, scenes: scenes(WHEEL), pads, ..RunFile::default() };
    let failure = shorten::<World>(&run).unwrap();
    let needed = Pad::default().with_wheel(-2).with_controller(true);
    assert_eq!(failure.run.pads, [Pads::from(needed)], "{failure}");
    assert!(failure.to_string().contains("\n  1 x wheel -2, a controller\n"), "{failure}");
}

/// Whoever waits for a slow game has to hear from it, and can give up, also while the
/// whole run is played for the first time.
#[test]
fn shortening_asks_in_every_tick_whether_to_go_on() {
    let pads = vec![Pads::default(); 4000];
    let run = RunFile { seed: SEED, scenes: scenes(LONG_TIME), pads, ..RunFile::default() };
    let shorten_for = |longest: u32| {
        let mut asked = 0;
        let mut go_on = || {
            asked += 1;
            asked <= longest
        };
        (shorten_while::<World>(&run, &mut go_on), asked)
    };
    let (failure, asked) = shorten_for(100);
    assert!(failure.is_none() && asked == 101, "asked {asked} times");
    // It fails after 3000 ticks. With one more, those are played again to make sure that
    // it repeats, and that says so as well.
    let (failure, asked) = shorten_for(3001);
    assert_eq!(failure.expect("it got to the mistake").run.pads.len(), 3000);
    assert!(asked > 6000, "asked {asked} times");
}

#[test]
fn a_run_without_a_mistake_is_not_shortened() {
    let run = RunFile {
        seed: SEED,
        scenes: scenes(NONE),
        pads: vec![Pads::default(); 100],
        ..RunFile::default()
    };
    assert!(shorten::<World>(&run).is_none());
}

/// A check that uses something outside of the world, and only fails the first time.
#[test]
fn a_mistake_that_does_not_happen_again_is_told_as_such() {
    let failure = found(ONCE);
    assert!(failure.to_string().contains("It does not happen again"), "{failure}");
}

/// Where a panic aborts, as on the web, nothing can go on after it.
#[cfg(panic = "unwind")]
#[test]
fn a_panic_is_found_and_the_run_shortened() {
    let failure = found(PANIC);
    let text = failure.to_string();
    assert!(failure.check().is_none() && text.contains("in system `walk`: fell off"), "{text}");
    assert!(failure.run.pads.len() <= 140, "{text}");
}
