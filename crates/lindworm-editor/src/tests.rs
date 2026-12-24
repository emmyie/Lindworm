//! The whole way from an empty project to a game that runs, and what the manual
//! says about it.

use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use lindworm_app::{Controls, Screen as Window};
use lindworm_ui::{Id, Theme, Ui};
use lindworm_world::{Button, Input as _, Pad};
use serde_json::{Value, json};

use crate::actions::{self, ACTIONS, Action};
use crate::mcp::{self, Home};
use crate::names::title;
use crate::pictures::tests::write;
use crate::project::{Folder, MAIN_FILE};
use crate::run::Phase;
use crate::view::{self, Around, Themes};
use crate::workspace::{Screen, Workspace};

const FRAME: Duration = Duration::from_millis(16);
/// The first build also builds the engine.
const LONGEST_BUILD: Duration = Duration::from_secs(300);
const FIRST_GAME: &str = include_str!("../../../docs/manual/first-game.md");
const CODE: &str = include_str!("../../../docs/manual/code.md");
const EDITOR: &str = include_str!("../../../docs/manual/editor.md");
const OBJECTS: &str = include_str!("../../../docs/manual/objects.md");
/// The components that come with the engine. They are listed first.
const BUILT_IN: usize = 9;

struct Bench {
    workspace: Workspace,
    ui: Ui,
    input: u64,
}

impl Bench {
    /// Makes an empty project in a folder of its own and builds it.
    fn new(name: &str) -> Bench {
        let root = env::temp_dir().join(format!("lindworm-editor-{name}-{}", process::id()));
        let folder = Folder::create(&root, name).unwrap();
        let workspace = Workspace::open(folder.root()).unwrap();
        let mut bench = Bench { workspace, ui: Ui::new(Theme::default()), input: 0 };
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
            let problems = &self.workspace.builder.problems;
            assert!(!self.workspace.builder.has_errors(), "{what}: {problems:?}");
            assert_eq!(self.workspace.run.failure(), None, "{what}");
            assert!(start.elapsed() < LONGEST_BUILD, "waited too long for: {what}");
            self.frame(FRAME);
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn frame(&mut self, elapsed: Duration) {
        self.workspace.update(elapsed, self.input);
        self.draw();
    }

    fn draw(&mut self) {
        let controls = Controls::default();
        let screen = Window { size: [1280.0, 720.0], scale: 1.0 };
        let window = self.ui.begin(&controls, screen, FRAME);
        let themes = Themes { names: Vec::new(), current: String::new() };
        let around = Around { themes: &themes, recent: &[] };
        view::show(&mut self.workspace, &mut self.ui, &controls, &around, window);
        self.ui.end();
    }

    fn perform(&mut self, action: Action) {
        actions::perform(&mut self.workspace, &mut self.ui, action);
    }

    /// Where the only object is now.
    fn position(&self) -> f32 {
        self.workspace.run.moment().expect("a run").scenery.items[0].center[0]
    }
}

#[test]
fn a_changed_rule_shows_the_same_moment_again() {
    let mut bench = Bench::new("trial");

    // The new component comes with a rule that follows the arrow keys at 3 units
    // per second.
    bench.perform(Action::AddBox);
    bench.workspace.new_component("Walker", "src").unwrap();
    bench.wait_for("the component", |workspace| {
        workspace.run.is_ready() && workspace.component("walker").is_some()
    });
    assert!(bench.workspace.save());

    bench.input = Pad::new([Button::Right].into_iter(), [0, 0]).to_bits();
    bench.perform(Action::PlayOrStop);
    bench.wait_for("the first ticks", |workspace| workspace.run.ticks().1 >= 2);
    assert!(view::has_controls(&bench.workspace, &bench.ui));
    bench.ui.type_in(Id::new("a field"), "");
    assert!(!view::has_controls(&bench.workspace, &bench.ui), "typing does not move the player");
    bench.ui.finish_typing();
    // A fast screen shows several pictures per tick.
    let mut before = f32::MIN;
    while bench.workspace.run.ticks().1 < 60 {
        bench.frame(FRAME / 4);
        let shown = bench.workspace.run.scenery().expect("a run").items[0].center[0];
        assert!(shown >= before, "it jumps back from {before} to {shown}");
        before = shown;
    }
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
        moment.is_some_and(|moment| moment.scenery.items[0].center[0] > slow + 1.0)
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
    let home = Home { folder: bench.workspace.folder.root().to_owned(), recent: Vec::new };
    let ask = |tool: &str, arguments: Value| mcp::call(tool, &arguments, &home).expect(tool);
    assert_eq!(bench.workspace.runs.first().map(|run| run.listed.name.as_str()), Some("you-1"));

    let position = json!([{ "object": "box", "component": "place", "field": "position" }]);
    let table = ask("history", json!({ "values": position, "last": 60 })).unwrap();
    assert!(table.contains("The code changed after this run was saved"), "{table}");
    let last = table.lines().last().and_then(|row| row.strip_prefix("60 | ")).expect("tick 60");
    let x: f32 = last.split(' ').next().unwrap().parse().unwrap();
    assert!((x - 6.0).abs() < 0.01, "{table}");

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
    let played = ask("play", json!({ "inputs": orders, "games": 3, "seed": 5 })).unwrap();
    assert!(played.contains(&format!("seed 7: {ticks} ticks")), "{played}");
    let listed = ask("project", json!({})).unwrap();
    assert!(listed.contains("Bots for `play`: pilots::eager"), "{listed}");
    assert!(listed.contains("ai-2") && !listed.contains("ai-3"), "a series is not saved: {listed}");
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
    bench.wait_for("the start", |workspace| workspace.run.ticks().0 < 5);
    let mut before = f32::MIN;
    while bench.workspace.run.is_watching() {
        bench.frame(FRAME);
        let shown = bench.workspace.run.scenery().expect("a run").items[0].center[0];
        assert!(shown >= before, "it jumps back from {before} to {shown}");
        before = shown;
    }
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
    format!("use lindworm::prelude::*;\n\nuse crate::World;\n\n{}", examples.join("\n"))
}

#[test]
fn the_first_game_of_the_manual_works() {
    let mut bench = Bench::new("first-game");
    let files = files_in(FIRST_GAME);
    let names: Vec<&str> = files.iter().map(|(file, _)| file.trim_end_matches(".rs")).collect();
    assert_eq!(names, ["basket", "score", "star", "rain"]);
    bench.perform(Action::AddCamera);
    for (name, component) in [("Basket", "shape"), ("Score", "text"), ("Rain", "place")] {
        bench.workspace.add_object(name, None, [0.0, -4.25], Vec::new());
        if component != "place" {
            bench.workspace.add_component(component);
        }
        bench.workspace.new_component(name, "src").unwrap();
    }
    bench.workspace.select(None);
    bench.workspace.new_component("Star", "src").unwrap();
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
    fs::write(recipes, examples_in(CODE)).unwrap();
    // One of the examples has a component of its own.
    let main = bench.workspace.folder.read(MAIN_FILE).unwrap();
    let main = main.replacen("components {", "components {\n        portal: recipes::Portal,", 1);
    bench.workspace.folder.write(MAIN_FILE, &main).unwrap();
    bench.wait_for("the rules of the manual", |workspace| {
        let has = |component: &str, field: &str| {
            let component = workspace.component(component);
            component.is_some_and(|info| info.fields.iter().any(|info| info.name == field))
        };
        workspace.run.is_ready() && has("rain", "pause") && has("score", "points")
    });
    for component in &bench.workspace.run.components()[..BUILT_IN] {
        let heading = format!("### {}\n", title(&component.name));
        let section = OBJECTS.split_once(&heading).map(|(_, rest)| rest).unwrap_or_default();
        let section = section.split("\n### ").next().unwrap_or_default();
        for field in &component.fields {
            let row = format!("| {} |", title(&field.name));
            assert!(section.contains(&row), "the manual does not explain {row} of {heading}");
        }
    }

    bench.perform(Action::PlayOrStop);
    bench.wait_for("the first star to come down", |workspace| workspace.run.ticks().1 >= 140);
    bench.perform(Action::FreezeOrPlayOn);
    let is_caught = !bench.workspace.run.log().is_empty();
    // Without any star, a new round has just begun.
    let mut has_new_round = false;
    for tick in 100..=140 {
        bench.workspace.run.show(tick);
        bench.wait_for("a tick", |workspace| workspace.run.ticks().0 == tick);
        let objects = &bench.workspace.run.moment().expect("a run").objects;
        has_new_round |= !objects.iter().any(|object| object.name == "Star");
    }
    // The star falls somewhere else in every run.
    assert_ne!(is_caught, has_new_round, "it is either caught or falls past");
    assert_eq!(bench.workspace.run.crash(), None);
    bench.close();
}

/// Whoever adds something to the editor also has to explain it.
#[test]
fn the_manual_names_every_action() {
    for info in ACTIONS {
        let name = format!("**{}**", info.name);
        assert!(EDITOR.contains(&name), "the manual does not explain {name}");
        let key = info.shortcut.text();
        let row = format!("| {name} | {key} |");
        assert!(key.is_empty() || EDITOR.contains(&row), "the manual does not have the row {row}");
    }
}
