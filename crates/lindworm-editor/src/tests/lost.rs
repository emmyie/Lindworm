//! A game that hangs or ends by itself, with a real one.

use super::*;
use crate::runs::{Runs, Summary};

/// A rule that never ends while the left key is held, prints without an end while the
/// lower one is, and ends the program while the right one is.
const TRAP: &str = r#"use lindworm::prelude::*;

use crate::World;

pub fn update(world: &mut World) {
    println!("tick {}", world.tick);
    if world.keys.held(Button::Left) {
        println!("stuck");
        loop {
            std::thread::park();
        }
    }
    if world.keys.held(Button::Down) {
        let report = "one of many lines\n".repeat(10_000);
        loop {
            println!("{report}");
        }
    }
    if world.keys.held(Button::Right) {
        println!("giving up");
        std::process::exit(1);
    }
}
"#;

/// Makes a project with the trap in it, and builds it once.
fn trapped() -> Bench {
    let root = env::temp_dir().join(format!("lindworm-editor-trap-{}", process::id()));
    let folder = Folder::create(&root, "Trap").unwrap();
    fs::write(folder.code_path("trap.rs"), TRAP).unwrap();
    let main = fs::read_to_string(folder.code_path("main.rs")).unwrap();
    let main = main.replace("lindworm::physics,", "lindworm::physics,\n        trap::update,");
    fs::write(folder.code_path("main.rs"), format!("{main}\nmod trap;\n")).unwrap();
    let workspace = Workspace::open(folder.root()).unwrap();
    let mut bench = Bench { workspace, ui: Ui::new(Theme::default()), input: PadBits::default() };
    bench.wait_for("the build", |workspace| workspace.run.is_ready());
    bench
}

fn held(button: Button) -> PadBits {
    Pad::new([button].into_iter(), [0, 0]).to_bits()
}

/// Like [`Bench::wait_for`], for a game that is meant to be lost.
fn wait_even_if_lost(bench: &mut Bench, what: &str, is_done: impl Fn(&Workspace) -> bool) {
    let start = Instant::now();
    while !is_done(&bench.workspace) {
        assert!(!bench.workspace.builder.has_errors(), "{what}");
        assert!(start.elapsed() < LONGEST_BUILD, "waited too long for: {what}");
        bench.frame(FRAME);
        thread::sleep(FRAME / 8);
    }
}

/// Lets the game end by itself, and waits for the next one.
fn lose_it(bench: &mut Bench) {
    bench.input = held(Button::Right);
    wait_even_if_lost(bench, "the loss", |workspace| workspace.run.failure().is_some());
    bench.input = PadBits::default();
    wait_even_if_lost(bench, "another game", |workspace| workspace.run.is_settled());
}

#[test]
fn a_lost_game_does_not_stop_the_editor() {
    let mut bench = trapped();
    bench.perform(Action::PlayOrStop);
    bench.wait_for("some ticks", |workspace| workspace.run.ticks().1 >= 5);

    lose_it(&mut bench);
    let lost = bench.workspace.run.ticks().1;
    assert_eq!(bench.workspace.run.phase(), Phase::Frozen);
    // The reason stays, and repeating the run does not print it all again.
    let printed = bench.workspace.run.output().concat();
    assert!(printed.ends_with("giving up\n"), "{printed}");
    assert_eq!(printed.matches("tick 1\n").count(), 1, "{printed}");
    let saved = Runs::of(&bench.workspace.folder).load("you-1").unwrap();
    let message = saved.crash.unwrap().message;
    assert!(message.starts_with("The game ended by itself.\nIt printed:\n"), "{message}");
    assert!(message.ends_with("giving up") && message.lines().count() <= 12, "{message}");

    // What is played from there is another run, and the lost one stays.
    bench.perform(Action::FreezeOrPlayOn);
    assert_eq!(bench.workspace.run.failure(), None);
    bench.wait_for("more ticks", |workspace| workspace.run.ticks().1 >= lost + 30);
    bench.perform(Action::PlayOrStop);
    bench.frame(FRAME);
    let crash = |run: &Summary| run.crash.as_ref().map(|(tick, _)| *tick);
    let crashes: Vec<Option<u32>> = bench.workspace.runs.iter().map(crash).collect();
    assert_eq!(crashes, [None, Some(lost + 1)]);

    // It hangs, and the run is stopped before that is noticed.
    bench.perform(Action::PlayOrStop);
    bench.wait_for("some ticks", |workspace| workspace.run.ticks().1 >= 5);
    bench.input = held(Button::Left);
    for _ in 0..3 {
        bench.frame(FRAME);
    }
    bench.perform(Action::PlayOrStop);
    bench.input = PadBits::default();
    wait_even_if_lost(&mut bench, "another game", |workspace| {
        workspace.run.failure().is_some() || workspace.run.is_settled()
    });
    assert_eq!(bench.workspace.run.failure(), None);
    bench.perform(Action::PlayOrStop);
    bench.wait_for("it plays again", |workspace| workspace.run.ticks().1 >= 5);

    // It prints faster than the editor reads, and is noticed all the same.
    let last = bench.workspace.run.ticks().1;
    bench.input = held(Button::Down);
    wait_even_if_lost(&mut bench, "the flood", |workspace| workspace.run.failure().is_some());
    bench.input = PadBits::default();
    wait_even_if_lost(&mut bench, "another game", |workspace| workspace.run.is_settled());
    assert!(bench.workspace.run.ticks().1 >= last, "the run is still there");
    bench.perform(Action::FreezeOrPlayOn);
    let next = bench.workspace.run.ticks().1 + 5;
    bench.wait_for("more ticks", |workspace| workspace.run.ticks().1 >= next);

    // Once it is stopped, the reason of an earlier loss is not shown any more.
    lose_it(&mut bench);
    bench.perform(Action::PlayOrStop);
    assert_eq!(bench.workspace.run.failure(), None);
    bench.close();
}
