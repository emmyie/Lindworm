//! What a game saves in one run and finds again in the next, with a real game.

use super::*;

/// A rule that counts in how many runs it was, as a game would count gold.
const VISITS: &str = r#"use lindworm::prelude::*;

use crate::World;

pub fn update(world: &mut World) {
    if world.tick == 1 {
        let visits = world.saved.get("visits").unwrap_or(0);
        world.saved.set("visits", visits + 1);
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
        assert_eq!(visit(&bench), ["saved visits = 1"], "nothing is kept at first");
        stop(&mut bench);
    }
    bench.perform(Action::KeepProgress);
    play(&mut bench);
    assert_eq!(visit(&bench), ["saved visits = 1"]);
    // The next game can start without a stop in between.
    actions::play(&mut bench.workspace, None);
    bench.wait_for("the second visit", |workspace| workspace.run.ticks().1 >= 40);
    assert_eq!(visit(&bench), ["saved visits = 2"]);

    // Changing the scene repeats the run from its own start.
    bench.perform(Action::FreezeOrPlayOn);
    bench.perform(Action::AddBox);
    bench.wait_for("the box", |workspace| {
        workspace.run.moment().is_some_and(|moment| !moment.views[0].items.is_empty())
    });
    assert_eq!(visit(&bench), ["saved visits = 2"]);
    stop(&mut bench);

    // So does looking at an earlier run, and that changes nothing for the next one.
    bench.workspace.open_run("you-1");
    bench.wait_for("its end", |workspace| {
        let (tick, end) = workspace.run.ticks();
        end >= 40 && tick == end
    });
    assert_eq!(visit(&bench), ["saved visits = 1"]);
    stop(&mut bench);
    play(&mut bench);
    assert_eq!(visit(&bench), ["saved visits = 3"]);

    assert!(!actions::is_possible(&bench.workspace, Action::ForgetProgress));
    stop(&mut bench);
    bench.perform(Action::ForgetProgress);
    play(&mut bench);
    assert_eq!(visit(&bench), ["saved visits = 1"]);
    bench.close();
}
