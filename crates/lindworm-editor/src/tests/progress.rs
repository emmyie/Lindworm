//! What the player chose in one run and finds again in the next, with a real game.

use super::*;

/// A rule that counts in how many runs it was, as a game would count gold.
const VISITS: &str = r#"use lindworm::prelude::*;

use crate::World;

pub fn update(world: &mut World) {
    if world.tick == 1 {
        let visits = world.settings.get("visits").unwrap_or(fx!(0));
        world.settings.set("visits", visits + fx!(1));
    }
}
"#;

/// Which visit the game says this is.
fn visit(bench: &Bench) -> &[String] {
    &bench.workspace.run.moment().expect("a run").chosen
}

/// Plays for long enough that the run is saved.
fn play(bench: &mut Bench) {
    bench.perform(Action::PlayOrStop);
    bench.wait_for("half a second", |workspace| workspace.run.ticks().1 >= 40);
}

fn stop(bench: &mut Bench) {
    bench.perform(Action::PlayOrStop);
    assert_eq!(bench.workspace.run.phase(), Phase::Stopped);
    bench.frame(FRAME);
}

#[test]
fn a_run_starts_with_what_the_last_one_set_if_that_is_wanted() {
    let mut bench = Bench::with_rule("visits", VISITS);
    for _ in 0..2 {
        play(&mut bench);
        assert_eq!(visit(&bench), ["own_setting 1 visits"], "nothing is kept at first");
        stop(&mut bench);
    }
    bench.perform(Action::KeepSettings);
    play(&mut bench);
    assert_eq!(visit(&bench), ["own_setting 1 visits"]);
    // The next game can start without a stop in between.
    actions::play(&mut bench.workspace, None);
    bench.wait_for("the second visit", |workspace| workspace.run.ticks().1 >= 40);
    assert_eq!(visit(&bench), ["own_setting 2 visits"]);

    // Changing the scene repeats the run from its own start.
    bench.perform(Action::FreezeOrPlayOn);
    bench.perform(Action::AddBox);
    bench.wait_for("the box", |workspace| {
        workspace.run.moment().is_some_and(|moment| !moment.scenery.items.is_empty())
    });
    assert_eq!(visit(&bench), ["own_setting 2 visits"]);
    stop(&mut bench);

    // So does looking at an earlier run, and that changes nothing for the next one.
    bench.workspace.open_run("you-1");
    bench.wait_for("its end", |workspace| {
        let (tick, end) = workspace.run.ticks();
        end >= 40 && tick == end
    });
    assert_eq!(visit(&bench), ["own_setting 1 visits"]);
    stop(&mut bench);
    play(&mut bench);
    assert_eq!(visit(&bench), ["own_setting 3 visits"]);

    assert!(!actions::is_possible(&bench.workspace, Action::ForgetSettings));
    stop(&mut bench);
    bench.perform(Action::ForgetSettings);
    play(&mut bench);
    assert_eq!(visit(&bench), ["own_setting 1 visits"]);
    bench.close();
}
