//! A bot plays the game, and every run must give the same result on every
//! computer. See `docs/DETERMINISM.md`.

use std::collections::BTreeSet;

use lindworm::prelude::*;
use lindworm::testing::{
    Recording, Trial, check_independent, check_rebuild, check_rollback, check_stored_hashes,
    explore, hashes_to_store,
};
use lindworm::{Scene, Sim, Wish};

use crate::bots::{steer, steer_both};
use crate::{World, game};

/// Runs that are won, alone and by two, and one that is lost, with the hashes that every
/// computer must get.
const RUNS: [(&str, Player, &str); 3] = [
    ("won", steer, include_str!("runs/won.txt")),
    ("together", steer_both, include_str!("runs/together.txt")),
    ("lost", stand_still, include_str!("runs/lost.txt")),
];
const ARENAS: [&str; 3] = ["arena1", "arena2", "arena3"];
/// The bot wins with it.
const SEED: u64 = 1;
const SECOND: u32 = 60;
/// How long the bot goes on after the game is over.
const AFTER_THE_END: u32 = 2 * SECOND;

/// What Escape does. It opens the pause menu, and closes it again.
const ESCAPE: [&str; 2] = ["pause", "menu_back"];

/// Decides what to press.
type Player = fn(&World) -> Pads;

/// Leaves the title screen, and then does nothing.
fn stand_still(world: &World) -> Pads {
    if world.title.ids().is_empty() { Pads::default() } else { steer(world) }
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
        let pads = player(sim.game());
        recording.push(&pads);
        sim.step(&pads);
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
        assert_eq!(game::health(played.end.game()) > 0, name != "lost", "{name}");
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
        sim.step(&steer(sim.game()));
    }
    assert!(game::kills(sim.game()) > 0);
    while !is_over(sim.game()) {
        sim.step(&[Pad::default()]);
    }
    let start = sim.game().act(&["menu_press"], &[], Vec2::ZERO);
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

/// Both have to get around the wall under the player, from close to its middle.
#[test]
fn chasers_do_not_block_each_other_behind_a_wall() {
    let mut trial = Trial::<World>::new(SEED, &scenes_at("arena3"));
    for id in trial.world.waves.ids() {
        trial.world.waves.remove(id);
    }
    // Below the wall, one on each side of its middle.
    let places = [vec2!(-0.6, -5), vec2!(0.6, -5)];
    let chasers = places.map(|place| trial.world.add_scene("parts/chaser", place));
    trial.wait(2 * SECOND);
    for id in chasers {
        let place = trial.world.place[id].position;
        assert!(place.y > fx!(-4), "{place:?}");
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
        (waves.number, waves.waiting) = (waves.count(), 0);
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
            let start = trial.world.act(&["menu_press"], &[], Vec2::ZERO);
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
    let mut best = Text::default();
    crate::best::show(&trial.world.saved, &mut best);
    let words = "Most kills {#ffe08a}{kills}{#}";
    assert_eq!(best.text, with_values(words, &[("kills", &12)]));
}

/// Space also shoots, and nobody stops to shoot in time.
#[test]
fn whoever_shoots_to_the_end_still_sees_the_ending() {
    let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
    crate::ending::lose(&mut trial.world);
    for held in [&["shoot", "menu_press"][..], &["menu_press"]] {
        trial.wait(1);
        assert!(is_over(&trial.world));
        let pad = trial.world.act(held, &[], Vec2::ZERO);
        trial.step(pad);
    }
    trial.wait(1);
    assert!(!is_over(&trial.world));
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

/// Every file is played in a run that is won, in one that is lost, or in the menus.
#[test]
fn everything_can_be_heard() {
    let mut menus = start(SEED);
    let mut in_menus = Vec::new();
    // Down to the settings.
    let (nothing, down) = ((None, vec2!(0, 0)), (None, vec2!(0, -1)));
    for (held, way) in [nothing, down, nothing, down, (Some("menu_press"), vec2!(0, 0))] {
        let pad = menus.game().act(held.as_slice(), &[("menu_move", way)], Vec2::ZERO);
        menus.step(&[pad]);
        in_menus.extend(menus.game().soundscape().played.into_iter().map(|sound| sound.file));
    }
    let runs = RUNS.map(|(_, player, _)| play(SEED, player).heard);
    let heard: BTreeSet<String> = runs.into_iter().flatten().chain(in_menus).collect();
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
    let held = sim.game().act(&[], &[("menu_move", way)], Vec2::ZERO);
    sim.step(&[held]);
    sim.step(&[Pad::default()]);
}

/// The menu that has the keys, and the name of what is chosen in it.
fn chosen(world: &World) -> Option<&str> {
    let open = world.overlay.iter().filter(|(_, overlay)| overlay.chosen.is_some());
    let (_, top) = open.max_by_key(|(_, overlay)| overlay.layer)?;
    top.chosen.map(|id| world.objects.name(id))
}

/// Goes down to the line with this name.
fn choose(sim: &mut Sim<World>, name: &str) {
    for _ in 0..30 {
        if chosen(sim.game()) == Some(name) {
            return;
        }
        go(sim, vec2!(0, -1));
    }
    panic!("there is no {name}");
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
    // The music is dull while the pause is open.
    let music = Effects { dull: fx!(0.7), ..Effects::default() };
    assert_eq!(sim.game().soundscape().effects, [("music".to_owned(), music)]);

    let back = sim.game().act(&ESCAPE, &[], Vec2::ZERO);
    sim.step(&[back]);
    assert_eq!(chosen(sim.game()), None);
    assert!(walk(&mut sim, SECOND).x > before.x);
    assert_eq!(sim.game().keys.pointer(), Pointer::Crosshair);
    assert_eq!(sim.game().soundscape().effects, []);
}

#[test]
fn settings_can_be_changed_and_stay() {
    let mut sim = Sim::<World>::new(SEED, &scenes_at("arena1"));
    press(&mut sim, &["shoot", "pause"]);
    choose(&mut sim, "Settings");
    press(&mut sim, &["menu_press"]);
    choose(&mut sim, "Window mode");
    press(&mut sim, &["menu_press"]);
    for (name, way) in [
        ("Resolution", vec2!(-1, 0)),
        ("FPS cap", vec2!(-1, 0)),
        ("Smooth edges", vec2!(1, 0)),
        ("Music", vec2!(-1, 0)),
        ("Mouse speed", vec2!(1, 0)),
        ("Stick speed", vec2!(-1, 0)),
    ] {
        choose(&mut sim, name);
        go(&mut sim, way);
    }
    choose(&mut sim, "Shoot");
    let start = sim.game().act(&["menu_press"], &[], Vec2::ZERO);
    sim.step(&[start]);
    assert_eq!(sim.game().keys.wish(), Some(&Wish::NewKey("shoot".to_owned())));

    // Back to the pause, and then to the start.
    press(&mut sim, &["menu_back"]);
    assert_eq!(chosen(sim.game()), Some("Settings"));
    choose(&mut sim, "Start over");
    press(&mut sim, &["menu_press"]);
    let world = sim.game();
    assert_eq!((world.level(), chosen(world)), (Some("arena1"), None));
    assert_eq!((world.settings.full_screen, world.settings.resolution), (true, 1440));
    assert_eq!((world.settings.fps_cap, world.settings.smooth_edges), (1000, false));
    assert_eq!((world.settings.mouse_speed, world.sounds.volume("music")), (fx!(1.1), fx!(0.9)));
    assert_eq!(world.settings.get("stick_speed"), Some(fx!(0.9)));
}

#[test]
fn the_title_leads_to_the_game_and_out_of_it() {
    let mut sim = start(SEED);
    sim.step(&[Pad::default()]);
    press(&mut sim, &["menu_back"]);
    choose(&mut sim, "Quit");
    let quit = sim.game().act(&["menu_press"], &[], Vec2::ZERO);
    sim.step(&[quit]);
    assert_eq!(sim.game().keys.wish(), Some(&Wish::Quit));
    choose(&mut sim, "Play");
    // A controller has one button for both.
    let start = sim.game().act(&["menu_press", "pause"], &[], Vec2::ZERO);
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
            let again = world.act(&["menu_press"], &[], Vec2::ZERO);
            for pad in [Pad::default(), again, Pad::default()] {
                step(&mut sim, pad);
            }
            rounds += 1;
        } else if sim.tick() % (3 * SECOND) == 2 * SECOND {
            // Stops the game for a moment.
            for _ in 0..2 {
                let pause = sim.game().act(&ESCAPE, &[], Vec2::ZERO);
                step(&mut sim, pause);
                for _ in 0..SECOND / 4 {
                    step(&mut sim, Pad::default());
                }
            }
        } else {
            let player = if rounds == 0 { stand_still } else { steer };
            let pad = player(world).first();
            step(&mut sim, pad);
            fighting += u32::from(rounds > 0);
        }
    }
    check_wrong_guesses(&recording, 1..=30).unwrap();
}

/// A fight for two in the first arena, and nobody has joined yet.
fn duo() -> Trial<World> {
    let mut trial = Trial::<World>::new(SEED, &scenes_at("arena1"));
    trial.world.game.iter_mut().for_each(|(_, game)| game.players = 2);
    trial.wait(2);
    trial
}

fn two(one: Pad, other: Pad) -> Pads {
    Pads::of_players([one, other])
}

/// The numbers of the players who are in the arena.
fn in_arena(trial: &Trial<World>) -> Vec<i32> {
    trial.world.player.iter().map(|(_, player)| player.number).collect()
}

#[test]
fn two_can_play_together() {
    let played = play(SEED, steer_both);
    assert_eq!(played.levels, ["title", "arena1", "arena2", "arena3", "ending"]);
    let alone = play(SEED, steer).end;
    assert!(game::kills(played.end.game()) > game::kills(alone.game()), "more come for two");
}

#[test]
fn a_second_player_comes_and_goes() {
    let mut trial = duo();
    let hint = |trial: &Trial<World>| {
        let mut texts = trial.world.text.iter();
        texts.any(|(_, text)| text.text.starts_with("Player 2: press"))
    };
    assert_eq!((in_arena(&trial), hint(&trial)), (vec![1], true));
    trial.step(two(Pad::default(), Pad::default()));
    trial.step(two(Pad::default(), Pad::default()));
    assert_eq!((in_arena(&trial), hint(&trial)), (vec![1, 2], false));
    let place = |trial: &Trial<World>, player: usize| {
        trial.world.place[trial.world.player.ids()[player]].position
    };
    let before = [place(&trial, 0), place(&trial, 1)];
    let right = trial.world.act(&[], &[("move", vec2!(1, 0))], Vec2::ZERO);
    for _ in 0..20 {
        trial.step(two(Pad::default(), right));
    }
    assert!(place(&trial, 1).x > before[1].x + fx!(1), "player 2 walks");
    assert!(place(&trial, 0).x < before[1].x + fx!(1), "player 1 does not");

    // The controller is gone. The game waits, and goes on without that player.
    trial.step(two(Pad::default(), Pad::lost()));
    trial.step(two(Pad::default(), Pad::lost()));
    assert!(trial.world.is_paused());
    let go_on = trial.world.act(&["menu_back"], &[], Vec2::ZERO);
    trial.step(two(go_on, Pad::lost()));
    for _ in 0..3 {
        trial.step(two(Pad::default(), Pad::lost()));
    }
    assert!(!trial.world.is_paused());
    assert_eq!(trial.world.keys.sent_away(), [2]);
    trial.wait(2);
    assert_eq!(in_arena(&trial), [1]);
}

#[test]
fn chasers_run_after_whoever_is_closest() {
    let mut trial = duo();
    trial.step(two(Pad::default(), Pad::default()));
    trial.step(two(Pad::default(), Pad::default()));
    let players = trial.world.player.ids();
    trial.world.place[players[0]].position = vec2!(-10, 0);
    trial.world.place[players[1]].position = vec2!(10, 0);
    let chaser = trial.world.add_scene("parts/chaser", vec2!(5, 0));
    for _ in 0..30 {
        trial.step(two(Pad::default(), Pad::default()));
    }
    assert!(trial.world.place[chaser].position.x > fx!(6), "to player 2 on the right");
}
