//! A bot plays the game, and every run must give the same result on every
//! computer. See `docs/DETERMINISM.md`.

use std::collections::BTreeSet;

use lindworm::prelude::*;
use lindworm::testing::{Recording, check_independent, check_rollback};
use lindworm::{Game, Rng, Scene, Sim, Tick, Ways, Wish};

use crate::bots::steer;
use crate::menu::Does;
use crate::{World, game, menu, settings};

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
    /// Every sound that was played.
    heard: BTreeSet<String>,
}

fn play(seed: u64, player: Player) -> Played {
    let mut sim = start(seed);
    let mut recording = Recording::new(seed, &scenes());
    let mut levels: Vec<String> = Vec::new();
    let mut hashes = String::new();
    let mut heard = BTreeSet::new();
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
        let now = sim.game().soundscape();
        heard.extend(now.played.into_iter().map(|sound| sound.file));
        heard.extend(now.going.into_iter().map(|sound| sound.heard.file));
        left -= u32::from(is_over(sim.game()));
    }
    Played { recording, end: sim, levels, hashes, heard }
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
                let mut ways = Ways::default();
                for (way, bytes) in ways.iter_mut().zip([walk, aim]) {
                    *way = [bytes[0] as i8, bytes[1] as i8];
                }
                pad = Pad::new([].into_iter(), mouse).with_actions(held, ways);
            }
            sim.step(&[pad]);
            let world = sim.game();
            for id in world.player.ids().into_iter().chain(world.chaser.ids()) {
                let position = world.objects.place(&world.place, id).position;
                let map = world.tiles.ids()[0];
                let cell = world.cell_at(map, position);
                let is_on_the_floor =
                    world.tile(map, cell).is_some() && world.tile_kind(map, cell).is_none();
                assert!(is_on_the_floor, "seed {seed}, tick {}: {position:?}", sim.tick());
            }
        }
    }
}

/// Every file is played in a run that is won or in one that is lost.
#[test]
fn everything_can_be_heard() {
    let runs = RUNS.map(|(_, player, _)| play(SEED, player).heard);
    let heard: BTreeSet<String> = runs.into_iter().flatten().collect();
    let files = lindworm::sounds!().iter().map(|(name, _)| (*name).to_owned());
    assert_eq!(heard, files.collect());
}

/// Presses and lets go of one action after the other.
fn press(sim: &mut Sim<World>, actions: &[&str]) {
    for action in actions {
        let held = sim.game().act(&[*action], &[], Vec2::ZERO);
        sim.step(&[held]);
        sim.step(&[Pad::default()]);
    }
}

/// Pushes a direction and lets go of it again.
fn go(sim: &mut Sim<World>, way: Vec2) {
    let held = sim.game().act(&[], &[("move", way)], Vec2::ZERO);
    sim.step(&[held]);
    sim.step(&[Pad::default()]);
}

/// Goes down to the row that does this.
fn choose(sim: &mut Sim<World>, does: Does) {
    let chosen = |world: &World| menu::chosen(world).map(|row| world.row[row].does);
    for _ in 0..20 {
        if chosen(sim.game()) == Some(does) {
            return;
        }
        go(sim, vec2!(0, -1));
    }
    panic!("no row does {does:?}");
}

#[test]
fn a_fight_can_be_paused() {
    let mut sim = Sim::<World>::new(SEED, &scenes_at("arena1"));
    let walk = |sim: &mut Sim<World>, ticks: u32| {
        for _ in 0..ticks {
            let pad = sim.game().act(&[], &[("move", vec2!(1, 0))], Vec2::ZERO);
            sim.step(&[pad]);
        }
        let world = sim.game();
        world.place[world.player.ids()[0]].position
    };
    walk(&mut sim, SECOND);
    press(&mut sim, &["pause"]);
    let before = walk(&mut sim, 1);
    assert_eq!(walk(&mut sim, SECOND), before);
    assert_eq!(sim.game().keys.pointer(), Pointer::Arrow);

    press(&mut sim, &["pause"]);
    assert_eq!(sim.game().menu.ids(), []);
    assert!(walk(&mut sim, SECOND).x > before.x);
    assert_eq!(sim.game().keys.pointer(), Pointer::Crosshair);
}

#[test]
fn settings_can_be_changed_and_stay() {
    let mut sim = Sim::<World>::new(SEED, &scenes_at("arena1"));
    press(&mut sim, &["shoot", "pause"]);
    choose(&mut sim, Does::Settings);
    press(&mut sim, &["start"]);
    choose(&mut sim, Does::FullScreen);
    press(&mut sim, &["start"]);
    choose(&mut sim, Does::Resolution);
    go(&mut sim, vec2!(-1, 0));
    choose(&mut sim, Does::Music);
    go(&mut sim, vec2!(-1, 0));
    choose(&mut sim, Does::MouseSpeed);
    go(&mut sim, vec2!(1, 0));
    choose(&mut sim, Does::KeyToShoot);
    let start = sim.game().act(&["start"], &[], Vec2::ZERO);
    sim.step(&[start]);
    assert_eq!(sim.game().keys.wish(), Some(&Wish::NewKey("shoot".to_owned())));

    // Back to the pause, and then to the start.
    press(&mut sim, &["back"]);
    assert_eq!(sim.game().menu.ids().len(), 1);
    choose(&mut sim, Does::StartOver);
    press(&mut sim, &["start"]);
    let world = sim.game();
    assert_eq!(world.menu.ids(), []);
    assert_eq!((world.settings.full_screen, world.settings.resolution), (true, 1440));
    let tenths = [Does::MouseSpeed, Does::Music].map(|does| settings::tenths(world, does));
    assert_eq!(tenths, [11, 9]);
}

#[test]
fn bars_can_be_dragged_with_the_mouse() {
    let mut sim = Sim::<World>::new(SEED, &scenes_at("arena1"));
    press(&mut sim, &["pause"]);
    choose(&mut sim, Does::Settings);
    press(&mut sim, &["start"]);
    let world = sim.game();
    let row = world.row.iter().find(|(_, row)| row.does == Does::Effects).unwrap().1;
    let bar = row.bar.unwrap();
    let place = world.objects.place(&world.place, bar).position;
    let width = world.shape[bar].size.x;
    // Also far beyond the end of the bar, and in another row.
    for (way, volume) in [(fx!(-0.2), 3), (fx!(0.3), 8), (fx!(-3), 0)] {
        let up = if way < fx!(-1) { fx!(2) } else { fx!(0) };
        let mouse = place + Vec2 { x: width * way, y: up };
        let mouse = sim.game().act(&[], &[], mouse).mouse();
        sim.step(&[Pad::new([Button::MouseLeft].into_iter(), mouse)]);
        assert_eq!(settings::tenths(sim.game(), Does::Effects), volume);
    }
}

#[test]
fn the_title_leads_to_the_game_and_out_of_it() {
    let mut sim = start(SEED);
    sim.step(&[Pad::default()]);
    press(&mut sim, &["back"]);
    choose(&mut sim, Does::Quit);
    let start = sim.game().act(&["start"], &[], Vec2::ZERO);
    sim.step(&[start]);
    assert_eq!(sim.game().keys.wish(), Some(&Wish::Quit));
    choose(&mut sim, Does::Play);
    // A controller has one button for both.
    let start = sim.game().act(&["start", "pause"], &[], Vec2::ZERO);
    sim.step(&[start]);
    assert_eq!(sim.game().level(), Some("arena1"));
}

/// The shorter way around, at the speed that the player chose.
#[test]
fn the_player_turns_to_the_stick() {
    let angle_after = |speed: Fx, ticks: u32| {
        let (mut world, _) = World::load(SEED, &scenes_at("arena1"));
        world.settings.set("stick_speed", speed);
        let id = world.player.ids()[0];
        world.place[id].angle = Angle::degrees(170);
        let pad = world.act(&[], &[("aim", Angle::degrees(-170).direction())], Vec2::ZERO);
        for number in 1..=ticks {
            for system in World::SYSTEMS {
                (system.run)(&mut world, &Tick { number, inputs: &[pad] });
            }
        }
        world.place[id].angle
    };
    let is_near = |angle: Angle, degrees: i32| {
        let off = angle.raw().wrapping_sub(Angle::degrees(degrees).raw()).cast_signed();
        off.unsigned_abs() < Angle::degrees(2).raw()
    };
    assert!(is_near(angle_after(fx!(1), 1), 190));
    let slow = angle_after(fx!(0.3), 3);
    assert!(is_near(slow, 175), "{slow:?}");
    assert!(is_near(angle_after(fx!(0.3), SECOND), 190));
}
