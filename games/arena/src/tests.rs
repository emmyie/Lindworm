//! A bot plays the game, and every run must give the same result on every
//! computer. See `docs/DETERMINISM.md`.

use lindworm::prelude::*;
use lindworm::testing::{Recording, check_independent, check_rollback};
use lindworm::{Game, Pad, Rng, Scene, Sim, Tick};

use crate::bots::steer;
use crate::{World, game};

/// One run that is won and one that is lost, with the hash of every second.
const RUNS: [(&str, Player, &str); 2] = [
    ("won", steer, include_str!("runs/won.txt")),
    ("lost", stand_still, include_str!("runs/lost.txt")),
];
const ARENAS: [&str; 3] = ["arena1", "arena2", "arena3"];
/// The bot wins with it.
const SEED: u64 = 1;
const SECOND: u32 = 60;
/// How long the bot goes on after the game is over.
const AFTER_THE_END: u32 = 2 * SECOND;

/// Decides what to press.
type Player = fn(&World) -> Pad;

/// Leaves the title screen, and then does nothing.
fn stand_still(world: &World) -> Pad {
    if world.title.ids().is_empty() { Pad::default() } else { steer(world) }
}

fn scenes() -> Scene {
    lindworm::start_scene!("../scenes/main.scene").unwrap()
}

/// The game without its title screen, as with "Play this scene" in the editor.
fn scenes_at(level: &str) -> Scene {
    Scene { level: Some(level.to_owned()), ..scenes() }
}

fn start(seed: u64) -> Sim<World> {
    Sim::new(seed, &scenes())
}

fn is_over(world: &World) -> bool {
    !world.ending.ids().is_empty()
}

struct Played {
    recording: Recording<World>,
    end: Sim<World>,
    /// Every level that was open, in order.
    levels: Vec<String>,
    /// The hash of every second.
    hashes: String,
}

fn play(seed: u64, player: Player) -> Played {
    let mut sim = start(seed);
    let mut recording = Recording::new(seed, &scenes());
    let mut levels: Vec<String> = Vec::new();
    let mut hashes = String::new();
    let mut left = AFTER_THE_END;
    while left > 0 {
        assert!(sim.tick() < 10 * 60 * SECOND, "seed {seed} never ends");
        if sim.tick().is_multiple_of(SECOND) {
            hashes.push_str(&format!("{:016x}\n", sim.hash()));
        }
        let pad = player(sim.game());
        recording.push(&[pad]);
        sim.step(&[pad]);
        if let Some(level) = sim.game().level()
            && levels.last().is_none_or(|last| last != level)
        {
            levels.push(level.to_owned());
        }
        left -= u32::from(is_over(sim.game()));
    }
    Played { recording, end: sim, levels, hashes }
}

#[test]
fn the_scenes_fit_the_game() {
    assert_eq!(lindworm::check::<World>(&scenes()), []);
    for arena in ARENAS {
        let (world, _) = World::load(0, &scenes_at(arena));
        let count = (world.player.ids().len(), world.portal.ids().len(), world.waves.ids().len());
        assert_eq!(count, (1, 1, 1), "{arena}");
        assert!(world.gate.ids().len() >= 4, "{arena}");
    }
}

/// If this fails although the rules were changed on purpose, run
/// `cargo test -- --ignored` to store the new runs.
#[test]
fn runs_are_the_same_on_every_computer() {
    for (name, player, expected) in RUNS {
        let played = play(SEED, player);
        assert_eq!(game::health(played.end.game()) > 0, name == "won");
        let lines = played.hashes.lines().zip(expected.lines());
        let same = lines.take_while(|(a, b)| a == b).count();
        assert!(played.hashes == expected, "the run `{name}` differs after {same} seconds");
    }
}

#[test]
#[ignore = "stores new runs"]
fn store_runs() {
    for (name, player, _) in RUNS {
        let path = format!("{}/src/runs/{name}.txt", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, play(SEED, player).hashes).unwrap();
    }
}

#[test]
fn the_portals_lead_through_every_arena() {
    let played = play(SEED, steer);
    assert_eq!(played.levels, ["title", "arena1", "arena2", "arena3", "ending"]);
    // The kills of all arenas are counted together: 30, 48 and 63 chasers.
    assert_eq!(game::kills(played.end.game()), 141);
}

#[test]
fn going_back_and_repeating_changes_nothing() {
    let recording = play(SEED, steer).recording;
    check_rollback(&recording, 8).unwrap();
    check_independent(&recording).unwrap();
}

/// No chaser gets stuck behind a wall, and no bot in front of one.
#[test]
fn every_game_comes_to_an_end() {
    for seed in 1..=12 {
        play(seed, steer);
    }
}

#[test]
fn a_new_round_starts_with_everything() {
    let mut sim = start(SEED);
    // Long enough to shoot some chasers.
    while sim.tick() < 10 * SECOND {
        sim.step(&[steer(sim.game())]);
    }
    assert!(game::kills(sim.game()) > 0);
    while !is_over(sim.game()) {
        sim.step(&[Pad::default()]);
    }
    let start = sim.game().act(&["start"], &[], Vec2::ZERO);
    for pad in [Pad::default(), start, Pad::default()] {
        sim.step(&[pad]);
    }
    let world = sim.game();
    assert_eq!(world.level(), Some("title"));
    assert!(!is_over(world));
    assert_eq!((game::health(world), game::kills(world), world.chaser.ids()), (5, 0, vec![]));

    sim.step(&[start]);
    assert_eq!((sim.game().level(), sim.game().player.ids().len()), (Some("arena1"), 1));
}

/// The walls are inside of the level, and what rules add is not.
#[test]
fn bullets_do_not_fly_through_walls() {
    let mut sim = Sim::<World>::new(SEED, &scenes_at("arena1"));
    let mut furthest = Fx::ZERO;
    // No chaser can be in the way this early.
    while sim.tick() < SECOND {
        let world = sim.game();
        let wall = vec2!(11, 0);
        sim.step(&[world.act(&["shoot"], &[], wall)]);
        for id in sim.game().bullet.ids() {
            furthest = furthest.max(sim.game().place[id].position.x);
        }
    }
    assert!(furthest > fx!(9) && furthest < fx!(11), "{furthest}");
}

/// If each took the shorter way, they would meet in the middle and stop.
#[test]
fn chasers_do_not_block_each_other_behind_a_wall() {
    let (mut world, _) = World::load(SEED, &scenes_at("arena3"));
    for id in world.waves.ids() {
        world.waves.remove(id);
    }
    // Below the wall under the player, one on each side of its middle.
    let places = [vec2!(-0.6, -5), vec2!(0.6, -5)];
    let chasers = places.map(|place| world.add_scene("parts/chaser", place));
    for number in 0..2 * SECOND {
        for system in World::SYSTEMS {
            (system.run)(&mut world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
    for id in chasers {
        assert!(world.place[id].position.y > fx!(-4), "{:?}", world.place[id].position);
    }
}

#[test]
fn random_input_never_breaks_the_rules() {
    for (seed, arena) in (0..15).zip(ARENAS.iter().cycle()) {
        let mut random = Rng::new(seed, 99);
        let mut sim = Sim::<World>::new(seed, &scenes_at(arena));
        let mut pad = Pad::default();
        while sim.tick() < 1_500 {
            // Holding keys for a while gets further than pure noise.
            if random.below(20) == 0 {
                let bits = random.next_u32();
                let held = (0..3).filter(|place| bits >> place & 1 == 1);
                let mouse = [random.next_u32(), random.next_u32()].map(|part| part as i16);
                let [walk, aim] = [random.next_u32(), random.next_u32()].map(u32::to_le_bytes);
                let ways = [walk, aim].map(|bytes| [bytes[0] as i8, bytes[1] as i8]);
                pad = Pad::new([].into_iter(), mouse).with_actions(held, ways);
            }
            sim.step(&[pad]);
            let world = sim.game();
            for id in world.player.ids().into_iter().chain(world.chaser.ids()) {
                let Vec2 { x, y } = world.objects.place(&world.place, id).position;
                let is_inside = x.abs() < fx!(16) && y.abs() < fx!(9);
                assert!(is_inside, "seed {seed}, tick {}: {x} {y}", sim.tick());
            }
        }
    }
}
