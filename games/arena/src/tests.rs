//! A bot plays the game, and every run must give the same result on every
//! computer. See `docs/DETERMINISM.md`.

use lindworm::prelude::*;
use lindworm::testing::{Recording, check_independent, check_rollback};
use lindworm::{Pad, Rng, Scene, Sim};

use crate::World;

const SCENE: &str = include_str!("../scenes/main.scene");
/// One run that is won and one that is lost, with the hash of every second.
const RUNS: [(&str, Player, &str); 2] = [
    ("won", bot, include_str!("runs/won.txt")),
    ("lost", stand_still, include_str!("runs/lost.txt")),
];
const SEED: u64 = 1;
const SECOND: u32 = 60;
/// How long the bot goes on after the game is over.
const AFTER_THE_END: u32 = 2 * SECOND;

/// Decides what to press.
type Player = fn(&World) -> Pad;

fn stand_still(_: &World) -> Pad {
    Pad::default()
}

fn start(seed: u64) -> Sim<World> {
    Sim::new(seed, &Scene::parse(SCENE).unwrap())
}

fn is_over(world: &World) -> bool {
    world.ending.iter().any(|(id, _)| world.place[id].position == Vec2::ZERO)
}

/// Keeps away from the chasers, stays near the middle, and shoots at the closest
/// one.
fn bot(world: &World) -> Pad {
    let Some(player) = world.player.ids().first().map(|id| world.place[*id].position) else {
        return Pad::default();
    };
    let chasers = world.chaser.ids().into_iter().map(|id| world.place[id].position - player);
    let mut chasers: Vec<Vec2> = chasers.collect();
    chasers.sort_by_key(|way| way.length_squared());

    let mut wanted = player * fx!(-0.125);
    for way in chasers.iter().filter(|way| way.is_within(fx!(5), Vec2::ZERO)) {
        wanted += way.normalized_or(Vec2::ZERO) * fx!(-1);
    }
    if let Some(way) = chasers.first() {
        wanted += way.normalized_or(Vec2::ZERO).turned_by(Angle::degrees(90)) * fx!(0.5);
    }
    let mut held = Vec::new();
    for (part, more, less) in [(wanted.x, Button::D, Button::A), (wanted.y, Button::W, Button::S)] {
        if part.abs() > fx!(0.3) {
            held.push(if part > Fx::ZERO { more } else { less });
        }
    }
    let aim = chasers.first().map_or(Vec2::ZERO, |way| *way);
    if chasers.first().is_some_and(|way| way.is_within(fx!(11), Vec2::ZERO)) {
        held.push(Button::MouseLeft);
    }
    // The view is 20 high, and its middle is the middle of the world.
    let unit = Fx::int(Pad::MOUSE_UNIT.into()) / fx!(10);
    let mouse = [player.x + aim.x, player.y + aim.y].map(|part| (part * unit).floor() as i16);
    Pad::new(held.into_iter(), mouse)
}

/// Plays one game. Returns the recording, whether it was won, and the hash of
/// every second.
fn play(seed: u64, player: Player) -> (Recording<World>, bool, String) {
    let mut sim = start(seed);
    let mut recording = Recording::new(seed, &Scene::parse(SCENE).unwrap());
    let mut hashes = String::new();
    let mut left = AFTER_THE_END;
    while left > 0 {
        assert!(sim.tick() < 5 * 60 * SECOND, "seed {seed} never ends");
        if sim.tick().is_multiple_of(SECOND) {
            hashes.push_str(&format!("{:016x}\n", sim.hash()));
        }
        let pad = player(sim.game());
        recording.push(&[pad]);
        sim.step(&[pad]);
        left -= u32::from(is_over(sim.game()));
    }
    (recording, !sim.game().player.ids().is_empty(), hashes)
}

#[test]
fn the_scene_fits_the_game() {
    let (world, issues) = World::load(0, &Scene::parse(SCENE).unwrap());
    assert_eq!(issues, []);
    assert_eq!((world.player.ids().len(), world.gate.ids().len()), (1, 4));
}

/// If this fails although the rules were changed on purpose, run
/// `cargo test -- --ignored` to store the new runs.
#[test]
fn runs_are_the_same_on_every_computer() {
    for (name, player, expected) in RUNS {
        let (_, has_won, hashes) = play(SEED, player);
        assert_eq!(has_won, name == "won");
        let same = hashes.lines().zip(expected.lines()).take_while(|(a, b)| a == b).count();
        assert!(hashes == expected, "the run `{name}` differs after {same} seconds");
    }
}

#[test]
#[ignore = "stores new runs"]
fn store_runs() {
    for (name, player, _) in RUNS {
        let path = format!("{}/src/runs/{name}.txt", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, play(SEED, player).2).unwrap();
    }
}

#[test]
fn going_back_and_repeating_changes_nothing() {
    let (recording, ..) = play(SEED, bot);
    check_rollback(&recording, 8).unwrap();
    check_independent(&recording).unwrap();
}

/// No chaser gets stuck behind a wall.
#[test]
fn every_game_comes_to_an_end() {
    for seed in 1..=12 {
        play(seed, bot);
    }
}

#[test]
fn a_new_round_starts_with_everything() {
    let mut sim = start(SEED);
    while !is_over(sim.game()) {
        sim.step(&[Pad::default()]);
    }
    let press = |button| Pad::new([button].into_iter(), [0, 0]);
    sim.step(&[press(Button::X)]);
    sim.step(&[press(Button::R)]);
    let world = sim.game();
    assert!(!is_over(world));
    assert_eq!(world.chaser.ids(), []);
    assert!(world.player.iter().all(|(_, player)| player.health == 5));
}

#[test]
fn random_input_never_breaks_the_rules() {
    for seed in 0..15 {
        let mut random = Rng::new(seed, 99);
        let mut sim = start(seed);
        let mut pad = Pad::default();
        while sim.tick() < 1_500 {
            // Holding keys for a while gets further than pure noise.
            if random.below(20) == 0 {
                let bits = random.next_u32();
                let held = Button::ALL.iter().enumerate();
                let held = held.filter(|(bit, _)| bits >> bit & 1 == 1).map(|(_, button)| *button);
                let mouse = [random.next_u32(), random.next_u32()].map(|part| part as i16);
                pad = Pad::new(held, mouse);
            }
            sim.step(&[pad]);
            let world = sim.game();
            for id in world.player.ids().into_iter().chain(world.chaser.ids()) {
                let Vec2 { x, y } = world.place[id].position;
                let is_inside = x.abs() < fx!(16) && y.abs() < fx!(9);
                assert!(is_inside, "seed {seed}, tick {}: {x} {y}", sim.tick());
            }
        }
    }
}
