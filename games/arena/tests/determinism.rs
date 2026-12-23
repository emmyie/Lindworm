//! Checks that the arena follows `docs/DETERMINISM.md`. The same tests run on
//! Linux, on Windows and as WebAssembly.

#![allow(clippy::disallowed_types, reason = "tests are not game rules")]

use arena::{
    ARENA_HALF, Arena, ArenaInput, ENEMY_RADIUS, Outcome, PLAYER_HEALTH, PLAYER_RADIUS, WALLS,
};
use lindworm_run::{Replay, check_independent, check_rollback, compare, play};
use lindworm_sim::{Fx, Input, Rng, Sim, Vec2};

const RECORDINGS: &[(&str, &str)] = &[
    (include_str!("runs/bot-won.replay"), include_str!("runs/bot-won.hashes")),
    (include_str!("runs/bot-lost.replay"), include_str!("runs/bot-lost.hashes")),
];

fn recordings() -> impl Iterator<Item = (Replay, Vec<u64>)> {
    RECORDINGS.iter().map(|(replay, hashes)| {
        let hashes = hashes.lines().map(|line| u64::from_str_radix(line, 16).unwrap()).collect();
        (Replay::parse(replay).unwrap(), hashes)
    })
}

/// If this fails after an intended rules change, update the stored hashes. See
/// "Changing the rules" in `docs/DETERMINISM.md`.
#[test]
fn recorded_runs_give_the_stored_hash_on_every_tick() {
    for (replay, expected) in recordings() {
        let actual = play::<Arena>(&replay).unwrap();
        compare(&expected, &actual, "replaying a stored run").unwrap();
    }
}

#[test]
fn the_stored_runs_cover_winning_and_losing() {
    let outcomes = recordings().map(|(replay, _)| {
        let mut sim = Sim::<Arena>::new(replay.seed);
        replay.ticks().for_each(|inputs| sim.step(&inputs));
        sim.game().outcome
    });
    assert_eq!(outcomes.collect::<Vec<_>>(), [Outcome::Won, Outcome::Lost]);
}

#[test]
fn rolling_back_eight_ticks_every_tick_changes_nothing() {
    for (replay, _) in recordings() {
        check_rollback::<Arena>(&replay, 8).unwrap();
    }
}

#[test]
fn two_games_do_not_affect_each_other() {
    for (replay, _) in recordings() {
        check_independent::<Arena>(&replay).unwrap();
    }
}

#[test]
fn inputs_survive_being_recorded() {
    let mut rng = Rng::new(3, 0);
    for _ in 0..1_000 {
        let input = random_input(&mut rng);
        assert_eq!(ArenaInput::from_bits(input.to_bits()), input);
    }
    assert_eq!(ArenaInput::from_bits(u64::MAX).move_x, -1, "any bits are accepted");
    assert_eq!(ArenaInput::from_bits(0x80).move_x, -127, "full speed is the limit");
}

/// Random play from many seeds. The rules may never panic, and nobody may
/// leave the arena or end up inside a wall.
#[test]
fn random_input_never_breaks_the_rules() {
    for seed in 0..40 {
        let mut rng = Rng::new(seed, 99);
        let mut sim = Sim::<Arena>::new(seed);
        let mut input = ArenaInput::default();
        while sim.tick() < 1_500 {
            // Holding inputs for a while gets further than pure noise.
            if rng.below(20) == 0 {
                input = random_input(&mut rng);
            }
            sim.step(&[input]);
            check_state(&sim);
        }
    }
}

fn random_input(rng: &mut Rng) -> ArenaInput {
    ArenaInput::from_bits(u64::from(rng.next_u32()) | u64::from(rng.below(2)) << 32)
}

fn check_state(sim: &Sim<Arena>) {
    let arena = sim.game();
    assert!(arena.player.health <= PLAYER_HEALTH, "tick {}", sim.tick());
    let movers = arena.enemies.iter().map(|(_, enemy)| (enemy.position, ENEMY_RADIUS));
    for (position, radius) in movers.chain([(arena.player.position, PLAYER_RADIUS)]) {
        check_position(position, radius, sim.tick());
    }
}

fn check_position(position: Vec2, radius: Fx, tick: u32) {
    // Rounding may leave a circle a hair inside a wall, which is harmless.
    let radius = radius - Fx::ratio(1, 1_000);
    assert!(
        position.x.abs() <= ARENA_HALF.x - radius && position.y.abs() <= ARENA_HALF.y - radius,
        "tick {tick}: {position:?} is outside the arena"
    );
    assert!(
        !WALLS.iter().any(|wall| wall.touches(position, radius)),
        "tick {tick}: {position:?} is inside a wall"
    );
}
