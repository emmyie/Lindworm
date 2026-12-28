//! The whole way from an empty project to a game that runs, and what the manual
//! says about it.

mod keys;
mod lost;
mod progress;

use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use lindworm_app::{Controls, Screen as Window};
use lindworm_link::{DrawnLook, FieldKind, Inputs, Moment};
use lindworm_plugin::Plugin;
use lindworm_run::ENGINE_VERSION;
use lindworm_ui::{Id, Shortcut, Theme, Ui};
use lindworm_world::{Button, DataRow, Pad, Pads, Part, Piece, pieces};
use serde_json::{Value, json};
use theme_editor::ThemeEditor;

use crate::actions::{self, ACTIONS, Action};
use crate::mcp::{self, Home};
use crate::names::title;
use crate::pictures::tests::write;
use crate::plugins::Plugins;
use crate::programs;
use crate::project::{Folder, MAIN_FILE};
use crate::run::Phase;
use crate::runs::Runs;
use crate::themes::ThemeFiles;
use crate::view::{self, Around};
use crate::workspace::{Screen, Workspace};

const FRAME: Duration = Duration::from_millis(16);
/// The first build also builds the engine.
const LONGEST_BUILD: Duration = Duration::from_secs(300);
const FIRST_GAME: &str = include_str!("../../../docs/manual/first-game.md");
const CODE: &str = include_str!("../../../docs/manual/code.md");
const EDITOR: &str = include_str!("../../../docs/manual/editor.md");
const FILES: &str = include_str!("../../../docs/manual/files.md");
const INPUT: &str = include_str!("../../../docs/manual/input.md");
const INTERFACE: &str = include_str!("../../../docs/manual/interface.md");
const EFFECTS: &str = include_str!("../../../docs/manual/effects.md");
const PLAYERS: &str = include_str!("../../../docs/manual/players.md");
const OBJECTS: &str = include_str!("../../../docs/manual/objects.md");
const SOUND: &str = include_str!("../../../docs/manual/sound.md");
const TABLES: &str = include_str!("../../../docs/manual/tables.md");
const TRANSLATIONS: &str = include_str!("../../../docs/manual/translations.md");
const WAYS: &str = include_str!("../../../docs/manual/ways.md");
/// A little more than a tick of the game.
const ONE_TICK: Duration = Duration::from_millis(17);

struct Bench {
    workspace: Workspace,
    ui: Ui,
    input: Inputs,
}

impl Bench {
    /// Makes an empty project in a folder of its own and builds it.
    fn new(name: &str) -> Bench {
        let root = env::temp_dir().join(format!("lindworm-editor-{name}-{}", process::id()));
        Bench::open(&Folder::create(&root, name).unwrap())
    }

    /// The same with a file of code that has a rule called `update`.
    fn with_rule(name: &str, code: &str) -> Bench {
        let root = env::temp_dir().join(format!("lindworm-editor-{name}-{}", process::id()));
        let folder = Folder::create(&root, name).unwrap();
        fs::write(folder.code_path(&format!("{name}.rs")), code).unwrap();
        let main = fs::read_to_string(folder.code_path("main.rs")).unwrap();
        let rules = format!("lindworm::physics,\n        {name}::update,");
        let main = main.replace("lindworm::physics,", &rules);
        fs::write(folder.code_path("main.rs"), format!("{main}\nmod {name};\n")).unwrap();
        Bench::open(&folder)
    }

    fn open(folder: &Folder) -> Bench {
        let workspace = Workspace::open(folder.root()).unwrap();
        let mut bench =
            Bench { workspace, ui: Ui::new(Theme::default()), input: Inputs::default() };
        bench.wait_for("the first build", |workspace| workspace.run.is_ready());
        bench
    }

    /// Stops the game and deletes the project.
    fn close(self) {
        let root = self.workspace.folder.root().to_owned();
        drop(self);
        fs::remove_dir_all(root).unwrap();
    }

    /// Updates and draws the editor until something is the case.
    fn wait_for(&mut self, what: &str, is_done: impl Fn(&Workspace) -> bool) {
        let start = Instant::now();
        while !is_done(&self.workspace) {
            self.wait_a_frame(what, start, FRAME);
        }
    }

    /// One frame of a wait that began at `start`. It fails if the wait cannot end.
    fn wait_a_frame(&mut self, what: &str, start: Instant, elapsed: Duration) {
        let problems = &self.workspace.builder.problems;
        assert!(!self.workspace.builder.has_errors(), "{what}: {problems:?}");
        assert_eq!(self.workspace.run.failure(), None, "{what}");
        assert!(start.elapsed() < LONGEST_BUILD, "waited too long for: {what}");
        self.frame(elapsed);
        thread::sleep(Duration::from_millis(2));
    }

    /// Draws frames until something is the case, and expects that the only object
    /// never moves back to the left.
    fn watch_it_move_right(
        &mut self,
        what: &str,
        elapsed: Duration,
        is_done: impl Fn(&Workspace) -> bool,
    ) {
        let start = Instant::now();
        let mut before = f32::MIN;
        while !is_done(&self.workspace) {
            self.wait_a_frame(what, start, elapsed);
            let shown = self.workspace.run.views().expect("a run")[0].items[0].center[0];
            assert!(shown >= before, "it jumps back from {before} to {shown}");
            before = shown;
        }
    }

    /// Plays tick by tick, so that the keys always answer what is on the screen.
    fn steer_until(
        &mut self,
        what: &str,
        keys: impl Fn(&Moment) -> Inputs,
        is_done: impl Fn(&Moment) -> bool,
    ) {
        let start = Instant::now();
        loop {
            let moment = self.workspace.run.moment().expect("a run");
            if is_done(moment) {
                return;
            }
            self.input = keys(moment);
            let end = moment.end;
            self.wait_a_frame(what, start, ONE_TICK);
            while self.workspace.run.ticks().1 == end {
                self.wait_a_frame(what, start, Duration::ZERO);
            }
        }
    }

    fn frame(&mut self, elapsed: Duration) {
        let input = self.input.clone();
        self.workspace.update(elapsed, |_| input.clone());
        self.draw();
    }

    fn draw(&mut self) {
        let controls = Controls::default();
        let screen = Window { size: [1280.0, 720.0], scale: 1.0 };
        let window = self.ui.begin(&controls, screen, FRAME);
        let mut themes = ThemeFiles::built_in();
        let mut plugins = Plugins::default();
        let mut around = Around { themes: &mut themes, plugins: &mut plugins, recent: &[] };
        view::show(&mut self.workspace, &mut self.ui, &controls, &mut around, window);
        self.ui.end();
    }

    fn perform(&mut self, action: Action) {
        actions::perform(&mut self.workspace, &mut self.ui, action);
    }

    /// Where the only object is now.
    fn position(&self) -> f32 {
        self.workspace.run.moment().expect("a run").views[0].items[0].center[0]
    }
}

#[test]
fn a_project_from_an_empty_folder_to_a_game_shared_with_an_ai() {
    let mut bench = Bench::new("trial");

    // The new component comes with a rule that follows the arrow keys at 3 units
    // per second.
    bench.perform(Action::AddBox);
    bench.workspace.new_component("Walker", "src").unwrap();
    bench.wait_for("the component", |workspace| {
        workspace.run.is_ready() && workspace.component("walker").is_some()
    });
    assert!(bench.workspace.save());

    bench.input = hold(Button::Right);
    bench.perform(Action::PlayOrStop);
    bench.wait_for("the first ticks", |workspace| workspace.run.ticks().1 >= 2);
    assert!(view::has_controls(&bench.workspace, &bench.ui));
    bench.ui.type_in(Id::new("a field"), "");
    assert!(!view::has_controls(&bench.workspace, &bench.ui), "typing does not move the player");
    bench.ui.finish_typing();
    // A fast screen shows several pictures per tick.
    bench.watch_it_move_right("a second of play", FRAME / 4, |workspace| {
        workspace.run.ticks().1 >= 60
    });
    bench.perform(Action::FreezeOrPlayOn);
    watch_the_run_again(&mut bench);
    bench.workspace.run.show(60);
    bench.wait_for("tick 60", |workspace| workspace.run.ticks().0 == 60);
    let slow = bench.position();
    assert!((slow - 3.0).abs() < 0.01, "3 units in a second: {slow}");

    let path = bench.workspace.folder.code_path("walker.rs");
    let code = fs::read_to_string(&path).unwrap();
    fs::write(&path, code.replace("* STEP", "* STEP * fx!(2)")).unwrap();
    bench.wait_for("the new rule", |workspace| {
        let moment = workspace.run.moment();
        moment.is_some_and(|moment| moment.views[0].items[0].center[0] > slow + 1.0)
    });
    assert_eq!(bench.workspace.run.ticks().0, 60, "it is still the same moment");
    assert_eq!(bench.workspace.run.phase(), Phase::Frozen);
    assert!((bench.position() - 6.0).abs() < 0.01, "twice as fast");

    bench.workspace.select(bench.workspace.selection.first().copied());
    bench.wait_for("its values", |workspace| workspace.run.traces().is_some());
    for screen in [Screen::Scene, Screen::Code, Screen::Play] {
        bench.workspace.screen = screen;
        bench.draw();
    }
    share_the_project_with_an_ai(&mut bench);
    bench.close();
}

/// Expects a run in which a box moved by 3 units in the first second, and code
/// that makes it twice as fast by now.
fn share_the_project_with_an_ai(bench: &mut Bench) {
    let folder = bench.workspace.folder.root().to_owned();
    let home =
        Home { folder, recent: Vec::new, kept: Default::default(), calls: Default::default() };
    let ask = |tool: &str, arguments: Value| mcp::call(tool, &arguments, &home).expect(tool);
    assert_eq!(bench.workspace.runs.first().map(|run| run.listed.name.as_str()), Some("you-1"));

    let position = json!([{ "object": "box", "component": "place", "field": "position" }]);
    let table = ask("history", json!({ "values": position, "last": 60 })).unwrap();
    assert!(table.contains("The code changed after this run was saved"), "{table}");
    let last = table.lines().last().and_then(|row| row.strip_prefix("60 | ")).expect("tick 60");
    let x: f32 = last.split(' ').next().unwrap().parse().unwrap();
    assert!((x - 6.0).abs() < 0.01, "{table}");

    let right = json!([
        { "object": "box", "component": "place", "field": "position", "when": "x > 3" },
        { "component": "place", "when": "= 1" },
        { "component": "walker" }
    ]);
    let told = ask("history", json!({ "values": right, "last": 60 })).unwrap();
    let start = told.split_once("place.position x > 3: once\n  from tick ");
    let start: u32 = start.unwrap().1.split_once(" to the end").unwrap().0.parse().unwrap();
    let place = |tick: u32| {
        let table = json!({ "values": position, "first": tick, "last": tick });
        let table = ask("history", table).unwrap();
        let row = table.lines().last().and_then(|row| row.split_once(" | ")).expect("a row");
        row.1.split(' ').next().unwrap().parse::<f32>().unwrap()
    };
    assert!(place(start) > 3.0 && place(start - 1) <= 3.0, "{told}");
    let whole =
        json!([{ "object": "box", "component": "place", "field": "position", "when": "> 3" }]);
    let problem = ask("history", json!({ "values": whole })).unwrap_err();
    assert!(problem.contains("for a vector, `x > 3`"), "{problem}");
    assert!(told.contains("number of place = 1: once\n  from tick 0 to the end"), "{told}");
    assert!(told.contains("tick | number of walker\n0 | 1\n60 | 1\n"), "{told}");
    let whose = json!([{ "component": "place", "field": "position" }]);
    let problem = ask("history", json!({ "values": whose })).unwrap_err();
    assert!(problem.contains("Whose `position`?"), "{problem}");

    let add = |name: &str, components: Value| {
        ask(
            "edit_scene",
            json!({ "changes": [{ "op": "add", "name": name, "components": components }] }),
        )
    };
    let problem = add("Wrong", json!({ "walker": { "height": 3 } })).unwrap_err();
    assert!(problem.contains("no field called `height`"), "{problem}");
    let problem = add("Wrong", json!({ "place": { "position": "up" } })).unwrap_err();
    assert!(problem.contains("`up` is not two numbers"), "{problem}");
    add("Signpost", json!({ "place": { "position": [1, 2.5] } })).unwrap();
    bench.wait_for("the change of the scene", |workspace| {
        let mut objects = workspace.document.scene().objects.iter();
        objects.any(|object| object.name == "Signpost")
    });
    assert!(bench.workspace.are_scenes_saved());

    share_a_picture_with_an_ai(bench, &ask);
    let played = ask("play", json!({ "run": "you-1", "note": "Faster" })).unwrap();
    assert!(played.contains("Saved as ai-1") && played.contains("The log is the same"), "{played}");
    let seen = ask("look", json!({ "run": "ai-1", "tick": 60, "objects": ["Signpost"] })).unwrap();
    assert!(seen.contains("position: 1 2.5"), "{seen}");
    bench.wait_for("the run of the AI", |workspace| workspace.runs[0].note == "Faster");
    bench.workspace.open_run("ai-1");
    bench.wait_for("its end", |workspace| {
        let (tick, end) = workspace.run.ticks();
        end >= 60 && tick == end
    });
    assert_eq!(bench.workspace.runs.len(), 2, "looking at a run does not save it again");
    a_run_of_another_version_says_so(bench);

    let problem = ask("play", json!({ "inputs": [{ "ticks": 9, "bot": "eager" }] })).unwrap_err();
    assert!(problem.contains("It has none yet"), "{problem}");
    let folder = &bench.workspace.folder;
    let code = "use lindworm::prelude::*;\n\nuse crate::World;\n
pub fn eager(world: &World) -> Option<Pad> {
    let (id, _) = world.walker.iter().next()?;
    let place = world.place[id].position;
    (place.x < fx!(1)).then(|| world.press(&[Button::Right], place))
}\n";
    fs::write(folder.code_path("pilots.rs"), code).unwrap();
    let main = fs::read_to_string(folder.code_path("main.rs")).unwrap();
    let main = main.replace("lindworm::project! {", "mod pilots;\n\nlindworm::project! {");
    let main = main
        .replace("physics,\n    }", "physics,\n    }\n    bots {\n        pilots::eager,\n    }");
    fs::write(folder.code_path("main.rs"), main).unwrap();
    let orders = json!([{ "ticks": 600, "bot": "eager" }]);
    let played = ask("play", json!({ "inputs": orders })).unwrap();
    // It walks one unit at 6 units per second. Rounding can cost one more tick.
    let ticks =
        played.split_once("stopped after tick ").and_then(|(_, rest)| rest.split('.').next());
    let ticks = ticks.unwrap_or_else(|| panic!("the bot did not stop: {played}"));
    assert!(["10", "11"].contains(&ticks), "{played}");
    let values = json!([
        { "object": "box", "component": "place", "field": "position" },
        { "object": "box", "component": "place", "field": "angle" },
        { "object": "Ghost", "component": "place", "field": "angle" }
    ]);
    let series = json!({ "inputs": orders, "games": 3, "seed": 5, "values": values });
    let played = ask("play", series).unwrap();
    let line =
        format!("seed 7: {ticks} ticks. The bot `pilots::eager` stopped after tick {ticks}. ");
    assert!(played.contains(&line), "{played}");
    assert!(played.contains("\nIn 3 games:\n  box.place.position: "), "{played}");
    assert!(
        played.contains(" in 3\n  box.place.angle: smallest 0, middle 0, largest 0\n"),
        "{played}"
    );
    assert!(played.contains("Ghost.place.angle: not there in 3 of 3"), "{played}");
    let told = "No game had Ghost.place.angle. The last one ended with: ";
    assert!(played.contains(told) && played.contains(", Signpost, Lamp"), "{played}");
    let wrong = json!([{ "object": "box", "component": "place", "field": "hight" }]);
    let problem = ask("play", json!({ "inputs": orders, "values": wrong })).unwrap_err();
    assert!(problem.contains("no field called `hight`"), "{problem}");
    // The end of a game is the same in a series and on its own.
    let single = json!({ "run": "ai-2", "values": values });
    let single = ask("play", single).unwrap();
    let end = single.lines().find_map(|line| line.strip_prefix("At the end: ")).expect("values");
    assert!(end.starts_with("box.place.position: 1"), "{single}");
    assert!(played.contains(&format!("{ticks}. {end}")), "{played} but {single}");
    let listed = ask("project", json!({})).unwrap();
    assert!(listed.contains("Bots for `play`: pilots::eager"), "{listed}");
    assert!(listed.contains("ai-3") && !listed.contains("ai-4"), "a series is not saved: {listed}");

    let path = folder.code_path("pilots.rs");
    let check = "\npub fn stays_near(world: &World) -> Option<String> {
    let (id, _) = world.walker.iter().next()?;
    let x = world.place[id].position.x;
    (x > fx!(0.5)).then(|| format!(\"at {x}\"))\n}\n";
    fs::write(&path, code.to_owned() + check).unwrap();
    let main = fs::read_to_string(folder.code_path("main.rs")).unwrap();
    let list = "pilots::eager,\n    }\n    checks {\n        pilots::stays_near,\n    }";
    let checked = main.replace("pilots::eager,\n    }", list);
    fs::write(folder.code_path("main.rs"), checked).unwrap();
    let played = ask("play", json!({ "inputs": orders, "games": 2 })).unwrap();
    let lines = played.matches(", broke the check `pilots::stays_near` in tick ").count();
    assert!(lines == 2 && played.contains(&format!("{ticks} ticks, broke")), "{played}");
    let listed = ask("project", json!({})).unwrap();
    assert!(listed.contains("Checked after every tick: pilots::stays_near"), "{listed}");
    // The random player finds it as well, and what it did can be repeated.
    let anything = json!([{ "ticks": 1200, "bot": "random" }]);
    let found = ask("play", json!({ "inputs": anything, "games": 5 })).unwrap();
    // Only the walk to where the check fails is left, at 6 units per second.
    let (_, after) = found.split_once(". Saved as ai-6, shortened to ").expect("the first");
    let (ticks, _) = after.split_once(" ticks.").expect("how long it is");
    assert!(["6", "7"].contains(&ticks), "{found}");
    let again = ask("play", json!({ "run": "ai-6" })).unwrap();
    assert!(again.contains(&format!("Saved as ai-9: {ticks} ticks")), "{again}");
    assert!(again.contains("`pilots::stays_near`"), "{again}");
    assert!(again.contains("The state is the same on all "), "{again}");
    let seen = ask("look", json!({ "run": "ai-2", "tick": 1 })).unwrap();
    assert!(seen.contains("The check `pilots::stays_near` does not hold in tick "), "{seen}");
    fs::write(&path, code).unwrap();
    fs::write(folder.code_path("main.rs"), main).unwrap();
    for number in 4..=9 {
        // The next steps count on from the third.
        let _ = fs::remove_file(folder.root().join(format!(".lindworm/runs/ai-{number}.json")));
    }

    try_changes_with_an_ai(bench, &ask);

    // The log stays empty, so only the state tells that this changed something.
    let path = bench.workspace.folder.code_path("walker.rs");
    let code = fs::read_to_string(&path).unwrap();
    fs::write(&path, code.replace("* fx!(2)", "* fx!(3)")).unwrap();
    let played = ask("play", json!({ "run": "ai-1" })).unwrap();
    assert!(
        played.contains("The log is the same. The first tick with another state is "),
        "{played}"
    );
    let (_, first) = played.split_once("another state is ").unwrap();
    let (first, components) = first.split_once(". ").unwrap();
    assert_eq!(
        components.lines().next(),
        Some(format!("Other values: `place` from tick {first} on.").as_str())
    );

    // A field that nothing uses changes the state from the start on, but not the rest.
    let code = fs::read_to_string(&path).unwrap();
    fs::write(&path, code.replace("pub speed: Fx,", "pub speed: Fx,\n    pub height: Fx,"))
        .unwrap();
    let played = ask("play", json!({ "run": "ai-1" })).unwrap();
    assert!(played.contains("another one from the start on"), "{played}");
    assert!(played.contains(&format!("Other values: `place` from tick {first} on. ")), "{played}");
    assert!(played.contains("Not compared: `walker`, which has other fields now."), "{played}");
}

fn a_run_of_another_version_says_so(bench: &mut Bench) {
    let runs = Runs::of(&bench.workspace.folder);
    for name in ["you-1", "ai-1"] {
        assert_eq!(runs.load(name).unwrap().engine, ENGINE_VERSION, "{name}");
    }
    let mut old = runs.load("ai-1").unwrap();
    old.engine = "0.0.1".to_owned();
    runs.write("ai-1", &old).unwrap();
    bench.workspace.open_run("ai-1");
    let told = bench.workspace.notice.as_ref().map(|notice| notice.text.as_str());
    assert!(told.is_some_and(|told| told.contains("from Lindworm 0.0.1")), "{told:?}");
}

/// Plays with a scene that the files do not have.
fn try_changes_with_an_ai(bench: &mut Bench, ask: &dyn Fn(&str, Value) -> Result<String, String>) {
    let scene = bench.workspace.folder.root().join("scenes/main.scene");
    let before = fs::read_to_string(&scene).unwrap();
    let place = |x: i32| {
        let components = json!({ "place": { "position": [x, 7] } });
        json!([{ "op": "set", "object": "Signpost", "components": components }])
    };
    let values = json!([{ "object": "Signpost", "component": "place", "field": "position" }]);
    let tried = json!({ "inputs": [{ "ticks": 5 }], "changes": place(4), "values": values });
    let played = ask("play", tried).unwrap();
    assert!(played.contains("Saved as ai-4"), "{played}");
    assert!(played.contains("with 1 change that the files of the project do not have"), "{played}");
    assert!(played.contains("At the end: Signpost.place.position: 4 7"), "{played}");
    assert_eq!(fs::read_to_string(&scene).unwrap(), before);
    let seen = ask("look", json!({ "run": "ai-4", "objects": ["Signpost"] })).unwrap();
    assert!(seen.contains("position: 4 7"), "{seen}");

    let without = ask("play", json!({ "run": "ai-4", "values": values })).unwrap();
    assert!(without.contains("Signpost.place.position: 1 2.5"), "{without}");
    let changes = place(4).to_string();
    let told = format!("Give them again to keep them: {changes}\n");
    assert!(without.contains(&told), "{without}");
    assert!(without.contains("because the scenes were changed"), "{without}");
    let with = ask("play", json!({ "run": "ai-4", "changes": place(4) })).unwrap();
    assert!(with.contains("The state is the same on all 5 ticks"), "{with}");
    assert!(!with.contains("Give them again"), "{with}");

    let wrong = json!([{ "op": "set", "object": "Signpost", "components": { "place": { "angle": "up" } } }]);
    let problem = ask("play", json!({ "inputs": [{ "ticks": 5 }], "changes": wrong })).unwrap_err();
    assert!(problem.contains("The game cannot use this:"), "{problem}");

    let path = bench.workspace.folder.code_path("main.rs");
    let main = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{main}\nfn broken() {{\n")).unwrap();
    let problem = ask("edit_scene", json!({ "changes": place(4) })).unwrap_err();
    assert!(problem.starts_with("The code does not build:"), "{problem}");
    assert!(problem.ends_with("\nNothing was saved."), "{problem}");
    fs::write(&path, main).unwrap();
}

/// Cuts a picture into frames, and uses their names in the same step.
fn share_a_picture_with_an_ai(
    bench: &mut Bench,
    ask: &dyn Fn(&str, Value) -> Result<String, String>,
) {
    write(&bench.workspace.folder, "lamp.png", 32, 16);
    let edit = |name: &str| {
        let glow = json!({ "glow": { "frames": [0, 1], "speed": 2.5 } });
        let parts = json!({ "place": {}, "sprite": { "picture": "lamp.png" }, "animation": { "frames": name } });
        json!({ "changes": [
            { "op": "picture", "picture": "lamp.png", "columns": 2, "animations": glow },
            { "op": "add", "name": "Lamp", "components": parts }
        ] })
    };
    let problem = ask("edit_scene", edit("glwo")).unwrap_err();
    assert!(problem.contains("`glwo` is not an animation of lamp.png"), "{problem}");
    ask("edit_scene", edit("glow")).unwrap();
    let listed = ask("project", json!({})).unwrap();
    let about = "lamp.png: 32 x 16 pixels, 2 frames, glow 0-1 (2.5 per second)";
    assert!(listed.contains(about) && !listed.contains("Problem"), "{listed}");
    bench.wait_for("the lamp", |workspace| workspace.sheet("lamp.png").columns == 2);
    assert!(bench.workspace.findings().is_empty() && bench.workspace.run.issues.is_empty());
}

/// Expects a frozen run whose object only moves to the right.
fn watch_the_run_again(bench: &mut Bench) {
    bench.wait_for("the last ticks", |workspace| workspace.run.traces().is_some());
    let end = bench.workspace.run.ticks().1;
    bench.perform(Action::WatchAgain);
    // Several ticks can arrive in one frame, so not one of the first may be seen.
    bench.wait_for("an earlier tick", |workspace| workspace.run.ticks().0 < end);
    bench
        .watch_it_move_right("the end of the run", FRAME, |workspace| !workspace.run.is_watching());
    assert_eq!(bench.workspace.run.ticks(), (end, end), "nothing is forgotten");
    assert_eq!(bench.workspace.run.phase(), Phase::Frozen);

    bench.perform(Action::ToStart);
    bench.wait_for("the start", |workspace| workspace.run.ticks().0 == 0);
    bench.perform(Action::SlowMotion);
    bench.perform(Action::WatchAgain);
    for _ in 0..40 {
        bench.frame(FRAME);
    }
    assert!(bench.workspace.run.ticks().0 <= 10, "a quarter of the speed");
    bench.wait_for("slow motion", |workspace| workspace.run.ticks().0 >= 10);
    bench.perform(Action::SlowMotion);
    bench.perform(Action::FreezeOrPlayOn);
    assert!(!bench.workspace.run.is_watching());
    assert_eq!(bench.workspace.run.ticks().1, end, "freezing it does not play on");
}

/// Every file that a page shows as "Replace the content of `src/…`".
fn files_in(page: &'static str) -> Vec<(&'static str, &'static str)> {
    let parts = page.split("Replace the content of `src/").skip(1);
    let read = |part: &'static str| {
        let (file, rest) = part.split_once('`')?;
        let (_, code) = rest.split_once("```rust\n")?;
        Some((file, code.split_once("```")?.0))
    };
    parts.map(|part| read(part).expect("a file name, then its code")).collect()
}

/// All examples of a page as one file. They use the components of the first game.
fn examples_in(page: &str) -> String {
    let parts = page.split("```rust\n").skip(1);
    let examples: Vec<&str> = parts.filter_map(|part| Some(part.split_once("```")?.0)).collect();
    let begin = "use lindworm::prelude::*;\n\nuse crate::World;\n\n";
    // One that is a whole file has the same lines at its start.
    format!("{begin}{}", examples.join("\n").replace(begin, ""))
}

/// Draws the objects of the manual's first game, in the order of its steps.
fn draw_the_first_game(bench: &mut Bench) {
    let part = |component: &str, field: &str, value: &str| Part {
        component: component.to_owned(),
        fields: vec![(field.to_owned(), value.to_owned())],
    };
    bench.perform(Action::AddCamera);
    let flat = part("shape", "size", "2 0.5");
    bench.workspace.add_object("Basket", None, [0.0, -4.25], vec![flat]);
    bench.workspace.new_component("Basket", "src").unwrap();
    let zero = part("text", "text", "0");
    bench.workspace.add_object("Score", None, [0.0, 4.0], vec![zero]);
    bench.workspace.new_component("Score", "src").unwrap();
    let basket = bench.workspace.document.scene().objects.iter().find(|o| o.name == "Basket");
    let basket = basket.expect("the basket").id;
    bench.workspace.select(Some(basket));
    bench.workspace.add_component("collider");
    bench.workspace.select(None);
    bench.workspace.new_component("Star", "src").unwrap();
    bench.workspace.add_object("Rain", None, [0.0, 0.0], Vec::new());
    bench.workspace.new_component("Rain", "src").unwrap();
}

/// The points that the score of the first game shows.
fn points(moment: &Moment) -> i32 {
    let text = |look: &DrawnLook| match look {
        DrawnLook::Text(words) => words.text.parse().ok(),
        _ => None,
    };
    moment.views[0].items.iter().find_map(|item| text(&item.look)).expect("the score")
}

/// The keys that bring the basket under the lowest star.
fn catch(moment: &Moment) -> Inputs {
    let places = |name: &'static str| {
        let named = moment.objects.iter().filter(move |object| object.name == name);
        named.filter_map(|object| {
            let drawn = moment.views[0].items.iter().find(|item| item.object == object.id);
            drawn.map(|item| item.center)
        })
    };
    let Some(basket) = places("Basket").next() else { return Inputs::default() };
    let Some(star) = places("Star").min_by(|a, b| a[1].total_cmp(&b[1])) else {
        return Inputs::default();
    };
    match star[0] - basket[0] {
        way if way > 0.5 => hold(Button::Right),
        way if way < -0.5 => hold(Button::Left),
        _ => Inputs::default(),
    }
}

fn hold(button: Button) -> Inputs {
    Pads::from(Pad::new([button].into_iter(), [0, 0])).to_bits()
}

#[test]
fn the_first_game_of_the_manual_works() {
    let mut bench = Bench::new("first-game");
    let files = files_in(FIRST_GAME);
    let names: Vec<&str> = files.iter().map(|(file, _)| file.trim_end_matches(".rs")).collect();
    assert_eq!(names, ["basket", "score", "star", "rain"]);
    draw_the_first_game(&mut bench);
    bench.workspace.new_code_file("Recipes", "src").unwrap();
    assert!(bench.workspace.save());
    // No build may see only some of the files.
    bench.wait_for("the new components", |workspace| {
        let is_known = |name: &&str| workspace.component(name).is_some();
        workspace.run.is_ready() && names.iter().all(is_known)
    });
    for (file, code) in files {
        fs::write(bench.workspace.folder.code_path(file), code).unwrap();
    }
    let recipes = bench.workspace.folder.code_path("recipes.rs");
    // What comes before this in the page is a file of its own.
    let (_, texts) = TRANSLATIONS.split_once("## Texts in code").expect("the examples");
    let (_, ways) = WAYS.split_once("## Send them somewhere").expect("the examples");
    let pages = [CODE, INPUT, INTERFACE, SOUND, EFFECTS, PLAYERS, texts, ways].join("\n");
    fs::write(recipes, examples_in(&pages)).unwrap();
    // Four of the examples have a component of their own.
    let main = bench.workspace.folder.read(MAIN_FILE).unwrap();
    let own = "components {\n        portal: recipes::Portal,\n        talk: recipes::Talk,\n        \
               wand: recipes::Wand,\n        hero: recipes::Hero,";
    let main = main.replacen("components {", own, 1);
    bench.workspace.folder.write(MAIN_FILE, &main).unwrap();
    bench.wait_for("the rules of the manual", |workspace| {
        let has = |component: &str, field: &str| {
            let component = workspace.component(component);
            component.is_some_and(|info| info.fields.iter().any(|info| info.name == field))
        };
        workspace.run.is_ready() && has("rain", "pause") && has("score", "points")
    });

    bench.perform(Action::PlayOrStop);
    bench.wait_for("the first tick", |workspace| workspace.run.ticks().1 >= 1);
    bench.steer_until("a caught star", catch, |moment| points(moment) >= 1);
    assert!(bench.workspace.run.log().iter().any(|(_, line)| line == "Caught a star"));
    // Far to one side, the basket soon lets a star fall past.
    bench.steer_until("a new round", |_| hold(Button::Left), |moment| points(moment) == 0);
    assert_eq!(bench.workspace.run.crash(), None);

    // One of the tests repeats this run.
    bench.perform(Action::PlayOrStop);
    bench.frame(FRAME);
    bench.workspace.keep_for_test("you-1", "lost-star");
    run_the_tests_of(&bench.workspace.folder);
    bench.workspace.open_run("lost-star.run");
    bench.wait_for("its end", |workspace| {
        let (tick, end) = workspace.run.ticks();
        end > 0 && tick == end
    });
    assert_eq!(points(bench.workspace.run.moment().expect("a run")), 0);
    add_the_table_of_the_manual(&mut bench);
    translate_the_game_of_the_manual(&mut bench);
    bench.close();
}

/// Follows the first steps of the page about tables, which change the first game.
fn add_the_table_of_the_manual(bench: &mut Bench) {
    bench.perform(Action::PlayOrStop);
    bench.workspace.new_table("Prizes", "src").unwrap();
    let folder = &bench.workspace.folder;
    for (file, code) in files_in(TABLES) {
        fs::write(folder.code_path(file), code).unwrap();
    }
    let changed = TABLES.split("```rust\n").find(|part| part.starts_with("fn drop_a_star"));
    let changed = changed.and_then(|part| part.split_once("```")).expect("the changed rule").0;
    let rain = folder.read("src/rain.rs").unwrap();
    let (before, _) = rain.split_once("fn drop_a_star").expect("the rule of the first game");
    fs::write(folder.code_path("rain.rs"), format!("{before}{changed}")).unwrap();
    let rows = [("comet", "3"), ("golden comet", "3")];
    for (name, points) in rows {
        let fields = vec![("points".to_owned(), points.to_owned())];
        let row = DataRow { name: name.to_owned(), fields, ..DataRow::default() };
        bench.workspace.add_row("prizes", None, row);
    }
    bench.wait_for("the table of the manual", |workspace| {
        let info = workspace.table_info("prizes");
        workspace.run.is_ready() && info.is_some_and(|info| info.fields.len() == 3)
    });
    bench.workspace.screen = Screen::Data;
    bench.draw();
    bench.perform(Action::PlayOrStop);
    bench.wait_for("the first tick", |workspace| workspace.run.ticks().1 >= 1);
    bench.steer_until("a caught comet", catch, |moment| points(moment) > 0);
    assert_eq!(points(bench.workspace.run.moment().expect("a run")), 3);
}

fn in_letters(piece: &Piece) -> String {
    match piece {
        Piece::Letters(letters) => letters.to_string(),
        _ => String::new(),
    }
}

/// Follows the first steps of the page about other languages.
fn translate_the_game_of_the_manual(bench: &mut Bench) {
    bench.perform(Action::PlayOrStop);
    for (file, code) in files_in(TRANSLATIONS) {
        fs::write(bench.workspace.folder.code_path(file), code).unwrap();
    }
    let points = "{points} {points|one=star|other=stars}";
    bench.wait_for("the text in the code", |workspace| {
        let is_built = workspace.is_built() && workspace.run.is_settled();
        is_built && workspace.texts().iter().any(|said| said.text == points)
    });
    bench.workspace.add_language("nl");
    let sterren = "{points} {points|one=ster|other=sterren}";
    assert!(TRANSLATIONS.contains(sterren));
    bench.workspace.translate("nl", points, sterren);
    bench.workspace.show_language("nl");
    bench.workspace.screen = Screen::Data;
    bench.draw();
    bench.perform(Action::PlayOrStop);
    bench.wait_for("the first tick", |workspace| workspace.run.ticks().1 >= 1);
    let letters = |look: &DrawnLook| match look {
        DrawnLook::Text(words) => pieces(&words.text).iter().map(in_letters).collect(),
        _ => String::new(),
    };
    let is_dutch = |moment: &Moment| {
        moment.views[0].items.iter().any(|item| letters(&item.look) == "0 sterren")
    };
    bench.steer_until("the Dutch words", |_| Inputs::default(), is_dutch);
}

/// `cargo build` leaves tests out, so the one that the manual shows needs this.
fn run_the_tests_of(folder: &Folder) {
    let done = programs::command("cargo")
        .args(["test", "--color=never"])
        .current_dir(folder.root())
        .env("CARGO_TARGET_DIR", folder.working_folder().join("build"))
        .output()
        .expect("cargo");
    let [output, errors] =
        [&done.stdout, &done.stderr].map(|text| String::from_utf8_lossy(text).into_owned());
    assert!(done.status.success(), "{output}{errors}");
    for test in ["tests::stars_fall", "old_mistakes::a_lost_star_starts_a_new_round"] {
        assert!(output.contains(&format!("test recipes::{test} ... ok")), "{output}");
    }
}

/// Whoever adds a field to a built-in component also has to explain it.
#[test]
fn the_manual_explains_every_field() {
    for component in lindworm_link::describe::<crate::stage::World>() {
        let heading = format!("### {}\n", title(&component.name));
        let section = OBJECTS.split_once(&heading).map(|(_, rest)| rest).unwrap_or_default();
        let section = section.split("\n### ").next().unwrap_or_default();
        // Those that only rules set are for whoever looks at a running game.
        let fields = component.fields.iter().filter(|field| field.kind != FieldKind::Hidden);
        for field in fields {
            let row = format!("| {} |", title(&field.name));
            assert!(section.contains(&row), "the manual does not explain {row} of {heading}");
        }
    }
}

#[test]
fn the_manual_names_what_the_theme_editor_does() {
    for action in ThemeEditor::default().actions() {
        let name = format!("**{}**", action.name);
        assert!(FILES.contains(&name), "the manual does not explain {name}");
    }
}

/// Whoever adds something to the editor also has to explain it.
#[test]
fn the_manual_names_every_action() {
    for info in ACTIONS {
        let name = format!("**{}**", info.name);
        assert!(EDITOR.contains(&name), "the manual does not explain {name}");
        let key = info.first_shortcut.map_or(String::new(), Shortcut::text);
        let row = format!("| {name} | {key} |");
        assert!(key.is_empty() || EDITOR.contains(&row), "the manual does not have the row {row}");
    }
}
