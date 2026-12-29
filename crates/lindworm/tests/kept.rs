//! A run in a file, and the test that repeats it.

use lindworm::prelude::*;
use lindworm::testing::{RandomPlayer, Recording, check_rollback, kept_run, play, play_to_end};
use lindworm::{Actions, RunFile, Scene, Sim};

/// Walks to the right as long as the key is held.
#[derive(Component)]
struct Walker {
    pub speed: Fx,
}

mod walker {
    use super::*;

    pub fn update(world: &mut World) {
        for id in world.walker.ids() {
            if world.keys.held("go") {
                world.place[id].position.x += world.walker[id].speed * STEP;
                let steps = world.saved.get("steps").unwrap_or(0);
                world.saved.set("steps", steps + 1);
            }
            assert!(world.place[id].position.x < fx!(3), "it fell off");
        }
    }

    pub fn stays_near(world: &World) -> Option<String> {
        let mut places = world.place.iter();
        places.any(|(_, place)| place.position.x > fx!(2)).then(|| "too far".to_owned())
    }
}

lindworm::project! {
    components {
        walker: Walker,
    }
    systems {
        walker::update,
    }
    checks {
        walker::stays_near,
    }
}

const SCENES: &str = "lindworm-scene 1

object 00000001 Walker
  place
  walker
    speed 6
";

fn actions(text: &str) -> Actions {
    Actions::parse(&format!("lindworm-actions 1\n\n{text}")).unwrap()
}

fn scenes() -> Scene {
    Scene { actions: actions("button go\n  D\n"), ..Scene::parse(SCENES).unwrap() }
}

/// A file with a run in which the key is held for this long, after a second without it.
fn walk(ticks: u32) -> String {
    let start = Sim::<World>::new(1, &scenes());
    let go = start.game().act(&["go"], &[], Vec2::ZERO);
    let mut pads = vec![Pads::default(); 60];
    pads.extend((0..ticks).map(|_| Pads::from(go)));
    RunFile { seed: 1, scenes: scenes(), pads, ..RunFile::default() }.write()
}

#[test]
fn a_crash_comes_at_the_same_tick() {
    let run = kept_run::<World>(&walk(100), &scenes().actions).unwrap();
    // 3 units at 6 per second take half a second, but a step of 6/60 rounds down
    // in Fx, so the 31st moving step is the one that reaches 3: tick 90.
    let crash = play(&run).unwrap_err().to_string();
    assert!(crash.contains("at tick 90"), "{crash}");
    assert!(crash.contains("it fell off"), "{crash}");
}

#[test]
fn the_end_is_there_to_look_at_unless_a_check_fails() {
    let run = kept_run::<World>(&walk(10), &scenes().actions).unwrap();
    let end = play_to_end(&run).unwrap();
    let (_, place) = end.game().place.iter().next().unwrap();
    assert!(place.position.x > fx!(0.9) && end.tick() == 70, "{}", place.position.x);

    let run = kept_run::<World>(&walk(25), &scenes().actions).unwrap();
    let Err(problem) = play_to_end(&run) else { panic!("it went too far") };
    assert!(problem.contains("broke the check") && problem.contains("too far"), "{problem}");
}

#[test]
fn an_action_in_another_place_still_does_the_same() {
    // Another one comes first, so that the old place would be wrong.
    let now = actions("button jump\n  Space\n\nbutton go\n  D\n");
    let run = kept_run::<World>(&walk(10), &now).unwrap();
    let end = play_to_end(&run).unwrap();
    let (_, place) = end.game().place.iter().next().unwrap();
    assert!(place.position.x > fx!(0.9), "{}", place.position.x);
}

#[test]
fn a_run_starts_with_what_was_saved_before_it() {
    let far =
        walk(10).replacen("lindworm-scene 1\n", "lindworm-scene 1\n\nsaved steps = 40000\n", 1);
    let run = kept_run::<World>(&far, &scenes().actions).unwrap();
    assert_eq!(play_to_end(&run).unwrap().game().saved.get("steps"), Some(40_010));
    check_rollback(&run, 8).unwrap();
    let new = kept_run::<World>(&walk(10), &scenes().actions).unwrap();
    assert_ne!(play(&new).unwrap()[70], play(&run).unwrap()[70], "it is a part of the state");
}

#[test]
fn a_run_that_does_not_fit_the_code_is_not_played() {
    let old = walk(10).replace("    speed 6", "    pace 6");
    let Err(problem) = kept_run::<World>(&old, &scenes().actions) else { panic!("it was read") };
    assert!(problem.contains("do not fit the code. main: Walker.walker.pace: "), "{problem}");
}

#[test]
fn random_runs_come_out_the_same_from_a_file() {
    let mut player = RandomPlayer::new(3, &scenes().actions);
    let mut recording = Recording::<World>::new(3, &scenes());
    let pads: Vec<Pads> = (0..200).map(|_| player.press_for(3)).collect();
    pads.iter().for_each(|pads| recording.push(pads));
    let file = RunFile { seed: 3, scenes: scenes(), pads, ..RunFile::default() }.write();
    let run = kept_run::<World>(&file, &scenes().actions).unwrap();
    assert_eq!(play(&run), play(&recording));
}

#[test]
fn a_wrong_field_is_named() {
    let text = SCENES.replace("speed 6", "sped 6");
    let scene = Scene::parse(&text).unwrap();
    let problems = lindworm::testing::problems::<World>(&scene);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("main: Walker.walker.sped: "), "{problems:?}");
    assert_eq!(lindworm::testing::problems::<World>(&scenes()), Vec::<String>::new());
    // A problem with all of a table has no row and no field to name.
    let table = Scene::parse("lindworm-scene 1\n\ntable ghosts\n").unwrap();
    let problems = lindworm::testing::problems::<World>(&table);
    assert_eq!(problems, ["ghosts: the game has no such table"]);
}
