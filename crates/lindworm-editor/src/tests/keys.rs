//! Actions of the player in a real game, whose names and keys change while it runs.

use lindworm_world::{
    Action as KeyAction, ActionKind, Actions, Binding, Key, Pads, Piece, Ways, pieces,
};

use super::*;
use crate::runs::Runs;

const RULE: &str = r#"use lindworm::prelude::*;

use crate::World;

pub fn update(world: &mut World) {
    if world.keys.pressed("swap") {
        world.keys.ask_for_key("go");
    }
    let step = if world.keys.held("go") { fx!(0.1) } else { Fx::ZERO };
    for (_, place) in world.place.iter_mut() {
        place.position.x += step;
    }
}
"#;
const KEYS: &str = "lindworm-actions 1\n\nbutton go\n  Space\n\nbutton swap\n  K\n";
const SCENE: &str =
    "lindworm-scene 1\n\nobject 00000001 Hint\n  place\n  text\n    text Press {go}\n";

fn walking() -> Bench {
    let root = env::temp_dir().join(format!("lindworm-editor-keys-{}", process::id()));
    let folder = Folder::create(&root, "Keys").unwrap();
    fs::write(folder.code_path("walk.rs"), RULE).unwrap();
    let main = fs::read_to_string(folder.code_path("main.rs")).unwrap();
    let main = main.replace("lindworm::physics,", "lindworm::physics,\n        walk::update,");
    fs::write(folder.code_path("main.rs"), format!("{main}\nmod walk;\n")).unwrap();
    fs::write(root.join("input.actions"), KEYS).unwrap();
    fs::write(root.join("scenes/main.scene"), SCENE).unwrap();
    let workspace = Workspace::open(folder.root()).unwrap();
    let mut bench = Bench { workspace, ui: Ui::new(Theme::default()), input: Inputs::default() };
    bench.wait_for("the build", |workspace| workspace.run.is_ready());
    bench
}

/// The action at this place of the list is held.
fn doing(place: u32) -> Inputs {
    Pads::from(Pad::default().with_actions([place].into_iter(), Ways::default())).to_bits()
}

fn shown_text(workspace: &Workspace) -> String {
    let mut scenery = workspace.run.views().expect("a run").remove(0);
    workspace.keys.fill_in(&mut scenery);
    let DrawnLook::Text(words) = &scenery.items[0].look else { panic!("it is a text") };
    let key = |action| words.keys.iter().find(|key| key.action == action);
    let shown = pieces(&words.text).into_iter().map(|piece| match piece {
        Piece::Letters(letters) => letters.into_owned(),
        Piece::Action(action) => key(action).map_or(action.to_owned(), |key| key.label.clone()),
        _ => panic!("nothing else is in it"),
    });
    shown.collect()
}

#[test]
fn actions_can_be_renamed_and_moved_while_a_game_runs() {
    let mut bench = walking();
    bench.input = doing(0);
    bench.perform(Action::PlayOrStop);
    bench.wait_for("half a second", |workspace| workspace.run.ticks().1 >= 30);
    assert_eq!(shown_text(&bench.workspace), "Press Space");

    // The program with the new name is not there yet, and the game goes on with the
    // old one.
    bench.workspace.rename_action("go", "walk").unwrap();
    let code = bench.workspace.folder.read("src/walk.rs").unwrap();
    assert!(code.contains("held(\"walk\")") && code.contains("ask_for_key(\"walk\")"));
    bench.wait_for("the new program", |workspace| {
        assert_eq!(workspace.run.phase(), Phase::Running);
        !workspace.builder.is_behind() && workspace.run.is_settled()
    });
    let tick = bench.workspace.run.ticks().1;
    bench.wait_for("some more ticks", |workspace| workspace.run.ticks().1 > tick + 10);
    assert_eq!(shown_text(&bench.workspace), "Press Space");

    // The rules ask for another key.
    bench.input = doing(1);
    bench.wait_for("the question", |workspace| shown_text(workspace) == "Press (press a key)");
    bench.input = Inputs::default();
    bench.perform(Action::FreezeOrPlayOn);
    bench.wait_for("the last tick", |workspace| workspace.run.is_settled());
    // One more tick has the shape of the window that the game is seen in, or what is
    // pinned to its edges would jump.
    bench.workspace.view.game_window = 1000;
    let last = bench.workspace.run.ticks().1;
    bench.perform(Action::StepForward);
    bench.wait_for("one more tick", |workspace| workspace.run.ticks().1 == last + 1);
    bench.wait_for("its state", |workspace| workspace.run.is_settled());
    let place = bench.position();
    let ticks = bench.workspace.run.ticks().1;
    bench.perform(Action::PlayOrStop);
    bench.wait_for("the saved run", |workspace| !workspace.runs.is_empty());

    // A run still knows what was held after the list changed.
    let jump = KeyAction {
        name: "jump".to_owned(),
        kind: ActionKind::Button,
        bindings: vec![Binding::Key(Key::J)],
        second: Vec::new(),
    };
    let mut actions = Actions(vec![jump]);
    actions.0.extend(bench.workspace.actions().0.clone());
    fs::write(bench.workspace.folder.root().join("input.actions"), actions.write()).unwrap();
    bench.wait_for("the other list", |workspace| workspace.actions().0.len() == 3);
    let name = bench.workspace.runs[0].listed.name.clone();
    let saved = Runs::of(&bench.workspace.folder).load(&name).unwrap();
    assert_eq!(saved.ticks(), ticks);
    let inputs = saved.inputs();
    assert_eq!(inputs.last().map(|input| Pads::from_bits(input).first().window()), Some(1000));
    bench.workspace.open_run(&name);
    bench.wait_for("its end", |workspace| {
        workspace.run.is_settled() && workspace.run.ticks().1 == ticks
    });
    bench.workspace.run.show(ticks);
    bench.wait_for("its last tick", |workspace| workspace.run.ticks().0 == ticks);
    assert!((bench.position() - place).abs() < 0.001, "{} is not {place}", bench.position());

    // An AI plays with the same names.
    let folder = bench.workspace.folder.root().to_owned();
    let home =
        Home { folder, recent: Vec::new, kept: Default::default(), calls: Default::default() };
    let ask = |tool: &str, arguments: Value| mcp::call(tool, &arguments, &home).expect(tool);
    let played = json!({ "inputs": [{ "ticks": 10, "held": ["walk"] }] });
    ask("play", played).unwrap();
    let shown = ask("look", json!({ "objects": ["Hint"] })).unwrap();
    assert!(shown.contains("position: 1.0"), "ten steps to the right: {shown}");
    let unknown = ask("play", json!({ "inputs": [{ "ticks": 1, "held": ["go"] }] })).unwrap_err();
    assert!(unknown.contains("`go`") && unknown.contains("jump, walk, swap"), "{unknown}");
    let keys = json!({ "changes": [
        { "op": "action", "action": "walk", "keys": ["D", "PadA", "second Right"] },
        { "op": "action", "action": "aim", "kind": "direction", "keys": ["RightStick"] },
        { "op": "remove_action", "action": "jump" },
    ] });
    ask("edit_scene", keys).unwrap();
    let written = fs::read_to_string(bench.workspace.folder.root().join("input.actions")).unwrap();
    let expected = "lindworm-actions 1\n\nbutton walk\n  D\n  PadA\n  second Right\n\nbutton swap\n  K\n\n\
                    direction aim\n  RightStick\n";
    assert_eq!(written, expected);
    assert!(ask("project", json!({})).unwrap().contains("walk (button): D, PadA, second Right"));
    repeat_with_an_added_action(&ask);

    // The user can watch such a run too. A change of the project while it is open would
    // repeat it with that change, so the run has to be opened after the last one.
    bench.wait_for("the shorter list", |workspace| workspace.actions().0.len() == 2);
    bench.frame(FRAME);
    bench.workspace.open_run("ai-2");
    bench.wait_for("its end", |workspace| {
        workspace.run.is_settled() && workspace.run.ticks().1 == 10
    });
    bench.workspace.run.show(10);
    bench.wait_for("its last tick", |workspace| workspace.run.ticks().0 == 10);
    assert!((bench.position() - 1.0).abs() < 0.001, "{}", bench.position());
    // Windows does not remove the folder that the kept game runs in.
    drop(home);
    bench.close();
}

/// Presses of an action that only `changes` add are still there when the run is
/// looked at again.
fn repeat_with_an_added_action(ask: &dyn Fn(&str, Value) -> Result<String, String>) {
    ask("edit_scene", json!({ "changes": [{ "op": "remove_action", "action": "walk" }] })).unwrap();
    let changes = json!([{ "op": "action", "action": "walk", "keys": ["D"] }]);
    let inputs = json!([{ "ticks": 10, "held": ["walk"] }]);
    ask("play", json!({ "inputs": inputs, "changes": changes })).unwrap();
    // Ten steps to the right.
    let shown = ask("look", json!({ "run": "ai-2", "objects": ["Hint"] })).unwrap();
    assert!(shown.contains("position: 1.0"), "{shown}");
    let values = json!([{ "object": "Hint", "component": "place", "field": "position" }]);
    let table = ask("history", json!({ "run": "ai-2", "values": values })).unwrap();
    assert!(table.lines().last().is_some_and(|row| row.starts_with("10 | 1.0")), "{table}");
    let again = json!({ "run": "ai-2", "changes": changes, "values": values });
    let played = ask("play", again).unwrap();
    assert!(played.contains("At the end: Hint.place.position: 1.0"), "{played}");
}
