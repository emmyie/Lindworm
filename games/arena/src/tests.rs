//! A bot plays the game, and every run must give the same result on every
//! computer. See `docs/DETERMINISM.md`.

use std::collections::BTreeSet;

use lindworm::prelude::*;
use lindworm::testing::{
    Recording, Trial, check_independent, check_rebuild, check_rollback, check_stored_hashes,
    explore, hashes_to_store,
};
use lindworm::{Scene, Sim, Wish};

use crate::bots::steer;
use crate::menu::Does;
use crate::{World, game, menu, settings};

/// One run that is won and one that is lost, with the hashes that every computer must get.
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
    /// Every sound that was played.
    heard: BTreeSet<String>,
}

fn play(seed: u64, player: Player) -> Played {
    let mut sim = start(seed);
    let mut recording = Recording::new(seed, &scenes());
    let mut levels: Vec<String> = Vec::new();
    let mut heard = BTreeSet::new();
    let mut left = AFTER_THE_END;
    while left > 0 {
        assert!(sim.tick() < 10 * 60 * SECOND, "seed {seed} never ends");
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
    Played { recording, end: sim, levels, heard }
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
        if let Err(error) = check_stored_hashes(&played.recording, expected) {
            panic!("the run `{name}`: {error}");
        }
    }
}

#[test]
#[ignore = "stores new runs"]
fn store_runs() {
    for (name, player, _) in RUNS {
        let path = format!("{}/src/runs/{name}.txt", env!("CARGO_MANIFEST_DIR"));
        let hashes = hashes_to_store(&play(SEED, player).recording).unwrap();
        std::fs::write(path, hashes).unwrap();
    }
}

#[test]
fn the_portals_lead_through_every_arena() {
    let played = play(SEED, steer);
    assert_eq!(played.levels, ["title", "arena1", "arena2", "arena3", "ending"]);
    // The kills of all arenas are counted together: 30, 48 and 63 chasers.
    let world = played.end.game();
    assert_eq!(game::kills(world), 141);
    let time = game::time(world);
    assert!(time > 30 * SECOND as i32 && time < played.end.tick() as i32);
    assert_eq!(
        (world.saved.get("best_time"), world.saved.get("most_kills")),
        (Some(time), Some(141))
    );
}

#[test]
fn going_back_and_repeating_changes_nothing() {
    let recording = play(SEED, steer).recording;
    check_rollback(&recording, 8).unwrap();
    check_independent(&recording).unwrap();
    // On every tick, and with time for the shortcuts to build up again.
    check_rebuild(&recording, 1).unwrap();
    check_rebuild(&recording, 2 * SECOND).unwrap();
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

/// If each took the shorter way, they would meet in the middle and stop. The same goes for
/// one that turned around in a corner before.
#[test]
fn chasers_do_not_block_each_other_behind_a_wall() {
    for turns in [[0, 0], [0, 1], [1, 0], [2, 1]] {
        let mut trial = Trial::<World>::new(SEED, &scenes_at("arena3"));
        for id in trial.world.waves.ids() {
            trial.world.waves.remove(id);
        }
        // Below the wall under the player, one on each side of its middle.
        let places = [vec2!(-0.6, -5), vec2!(0.6, -5)];
        let chasers = places.map(|place| trial.world.add_scene("parts/chaser", place));
        for (id, turns) in chasers.into_iter().zip(turns) {
            trial.world.chaser[id].turns = turns;
        }
        trial.wait(2 * SECOND);
        for id in chasers {
            let place = trial.world.place[id].position;
            assert!(place.y > fx!(-4), "{turns:?}: {place:?}");
        }
    }
}

/// Around a rock that stands at the edge, one side leads into a corner.
#[test]
fn chasers_find_out_of_the_corner_beside_a_cliff() {
    let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
    for id in trial.world.waves.ids() {
        trial.world.waves.remove(id);
    }
    let player = trial.world.player.ids()[0];
    trial.world.place[player].position = vec2!(-13, 8.4);
    trial.world.add_scene("parts/chaser", vec2!(-2, 8.4));
    let health = game::health(&trial.world);
    trial.wait(5 * SECOND);
    assert!(game::health(&trial.world) < health);
}

#[test]
fn the_robot_talks_twice_in_every_arena() {
    let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
    let words = |world: &World| {
        let (_, speech) = world.speech.iter().next()?;
        speech.words.map(|text| world.text[text].text.clone())
    };
    let (_, guide) = trial.world.guide.iter().next().unwrap();
    let (hello, goodbye) = (guide.hello.clone(), guide.goodbye.clone());
    trial.wait(1);
    assert_eq!(words(&trial.world), Some(hello));

    // It leaves some time after the last word, and comes back when the fight is over.
    for id in trial.world.waves.ids() {
        trial.world.waves[id].countdown.start(fx!(60));
    }
    trial.wait(15 * SECOND);
    assert_eq!(words(&trial.world), None);
    for id in trial.world.waves.ids() {
        let waves = &mut trial.world.waves[id];
        (waves.number, waves.waiting) = (waves.count, 0);
    }
    trial.wait(1);
    assert_eq!(words(&trial.world), Some(goodbye));
}

#[test]
fn a_lucky_hit_pushes_the_others_away() {
    let speed_after = |luck: Fx| {
        let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
        for id in trial.world.waves.ids() {
            trial.world.waves.remove(id);
        }
        let hit = trial.world.add_scene("parts/chaser", vec2!(3, 0));
        let other = trial.world.add_scene("parts/chaser", vec2!(5, 0));
        for id in [hit, other] {
            trial.world.chaser[id].speed = Fx::ZERO;
        }
        let bullet = trial.world.add_scene("parts/bullet", vec2!(2.3, 0));
        trial.world.bullet[bullet].luck = luck;
        trial.world.body[bullet].velocity = vec2!(1, 0);
        trial.wait(SECOND / 6);
        (trial.world.chaser.has(hit), trial.world.body[other].velocity.x > fx!(1))
    };
    assert_eq!(speed_after(fx!(0)), (true, false));
    assert_eq!(speed_after(fx!(1)), (false, true));
}

/// The best results stay when the next round starts.
#[test]
fn the_best_results_are_kept() {
    let lose = |trial: &mut Trial<World>, kills: i32, time: i32| {
        for (_, game) in trial.world.game.iter_mut() {
            (game.health, game.kills, game.time) = (0, kills, time);
        }
        let player = trial.world.player.ids()[0];
        trial.world.objects.remove(player);
        crate::ending::lose(&mut trial.world);
        trial.wait(1);
        let (_, ending) = trial.world.ending.iter().next().unwrap();
        trial.world.text[ending.record.unwrap()].text.clone()
    };
    let again = |trial: &mut Trial<World>| {
        for _ in 0..2 {
            let start = trial.world.act(&["start"], &[], Vec2::ZERO);
            trial.step(start);
            trial.wait(1);
        }
    };
    let mut trial = Trial::<World>::new(SEED, &scenes());
    again(&mut trial);
    assert_eq!(lose(&mut trial, 12, 500), "Most kills so far!");
    again(&mut trial);
    assert_eq!(lose(&mut trial, 9, 400), "");
    // Only a game that is won has a time.
    assert_eq!(crate::best::words(&trial.world), "Most kills {#ffe08a}12{#}");
}

/// Random keys, which go on from states where something new happened.
#[test]
fn random_input_never_breaks_the_rules() {
    for (seed, arena) in (1..).zip(ARENAS) {
        if let Err(failure) = explore::<World>(seed, &scenes_at(arena), 8_000) {
            // The editor shows it under Runs.
            std::fs::create_dir_all("runs").unwrap();
            std::fs::write("runs/found.run", failure.run.write()).unwrap();
            panic!("{arena}: {failure}This run is in runs/found.run.");
        }
    }
}

#[test]
#[should_panic(expected = "tick 1 broke the check checks::everyone_is_on_the_floor: Player is at")]
fn a_player_outside_of_the_arena_is_noticed() {
    let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
    let player = trial.world.player.ids()[0];
    trial.world.place[player].position = vec2!(100, 0);
    trial.wait(1);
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
    choose(&mut sim, Does::FpsCap);
    go(&mut sim, vec2!(-1, 0));
    choose(&mut sim, Does::SmoothEdges);
    press(&mut sim, &["start"]);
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
    assert_eq!((world.settings.fps_cap, world.settings.smooth_edges), (1000, false));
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
        let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
        let world = &mut trial.world;
        world.settings.set("stick_speed", speed);
        let id = world.player.ids()[0];
        world.place[id].angle = Angle::degrees(170);
        let pad = world.act(&[], &[("aim", Angle::degrees(-170).direction())], Vec2::ZERO);
        (0..ticks).for_each(|_| trial.step(pad));
        trial.world.place[id].angle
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

/// The same after wrong guesses of what the player does, as in rollback netcode: for the
/// run that is won, through all arenas, and for one with pauses and a new round.
#[test]
fn going_back_after_wrong_guesses_changes_nothing() {
    use lindworm::testing::check_wrong_guesses;

    check_wrong_guesses(&play(SEED, steer).recording, 1..=12).unwrap();

    let mut sim = start(SEED);
    let mut recording = Recording::<World>::new(SEED, &scenes());
    let mut step = |sim: &mut Sim<World>, pad: Pad| {
        recording.push(&[pad]);
        sim.step(&[pad]);
    };
    // Leaves the title screen, stands still until the game is lost, and starts again.
    let mut rounds = 0;
    let mut fighting = 0;
    while rounds == 0 || fighting < 10 * SECOND {
        let world = sim.game();
        if is_over(world) {
            let again = world.act(&["start"], &[], Vec2::ZERO);
            for pad in [Pad::default(), again, Pad::default()] {
                step(&mut sim, pad);
            }
            rounds += 1;
        } else if sim.tick() % (3 * SECOND) == 2 * SECOND {
            // Stops the game for a moment.
            for _ in 0..2 {
                let pause = sim.game().act(&["pause"], &[], Vec2::ZERO);
                step(&mut sim, pause);
                for _ in 0..SECOND / 4 {
                    step(&mut sim, Pad::default());
                }
            }
        } else {
            let player = if rounds == 0 { stand_still } else { steer };
            let pad = player(world);
            step(&mut sim, pad);
            fighting += u32::from(rounds > 0);
        }
    }
    check_wrong_guesses(&recording, 1..=30).unwrap();
}
