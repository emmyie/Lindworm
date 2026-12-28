//! The game that `look` or `history` asked last is kept. An AI mostly asks several times
//! about the same run, and repeating it takes far longer than any answer.

use lindworm_link::Inputs;

use super::game::{Build, Game, Repeated};
use crate::project::Folder;

/// A game that has repeated a run to its end.
pub struct Repeat {
    pub game: Game,
    pub repeated: Repeated,
    seed: u64,
    scene: String,
    inputs: Vec<Inputs>,
}

impl Repeat {
    fn new(
        folder: &Folder,
        build: Build,
        seed: u64,
        scene: &str,
        inputs: Vec<Inputs>,
    ) -> Result<Repeat, String> {
        let mut game = Game::start(folder, build)?;
        let repeated = game.run(seed, scene, inputs.clone(), &mut |_| true)?;
        Ok(Repeat { game, repeated, seed, scene: scene.to_owned(), inputs })
    }

    /// Whether a new game would come out as this one did: the program, which also tells
    /// the project, and everything that is sent to it are the same, and it still does
    /// what it did.
    fn still_holds(&mut self, build: &Build, seed: u64, scene: &str, inputs: &[Inputs]) -> bool {
        self.game.is_of(build)
            && self.seed == seed
            && self.scene == scene
            && self.inputs == inputs
            && self.game.still_repeats(self.repeated.moment.end)
    }
}

/// Never holds more than one game.
#[derive(Default)]
pub struct Kept {
    repeat: Option<Repeat>,
    /// To see in tests whether a game was used again.
    #[cfg(test)]
    started: u32,
}

impl Kept {
    /// A game that has repeated this run: the one from before if nothing that decides
    /// its answers has changed, or else a new one.
    ///
    /// # Errors
    ///
    /// If the code does not build, or if the game is lost while it repeats the run.
    pub fn repeat(
        &mut self,
        folder: &Folder,
        seed: u64,
        scene: &str,
        inputs: Vec<Inputs>,
    ) -> Result<&mut Repeat, String> {
        // Cargo is always asked, so that changed code is noticed.
        let build = Build::now(folder)?;
        let mut old = self.repeat.take();
        let holds = old.as_mut().is_some_and(|old| old.still_holds(&build, seed, scene, &inputs));
        // One that does not hold ends here, before the next one takes its memory.
        let repeat = match old.filter(|_| holds) {
            Some(old) => old,
            None => {
                #[cfg(test)]
                {
                    self.started += 1;
                }
                Repeat::new(folder, build, seed, scene, inputs)?
            }
        };
        Ok(self.repeat.insert(repeat))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime};
    use std::{fs, process, thread};

    use serde_json::{Value, json};

    use super::super::{Home, answer_all, protocol, tools};
    use crate::project::Folder;
    use crate::runs::{Player, Runs, SavedRun};

    /// Every object with a place walks right. Space makes the rules panic, and with E
    /// they use something outside of the game.
    const RULES: &str = r#"
fn walk(world: &mut World) {
    static OUTSIDE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    if world.tick == 1 {
        // For the test to end or to stop the process of the game.
        let _ = std::fs::write("pid", std::process::id().to_string());
    }
    assert!(!world.keys.held(Button::Space), "it jumped");
    let mut step = STEP;
    if world.keys.held(Button::E) {
        step += Fx::from_raw(OUTSIDE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 5000);
    }
    for id in world.place.ids() {
        world.place[id].position.x += step;
    }
    if world.tick % 90 == 0 {
        world.log.write(format!("Tick {} is over", world.tick));
    }
}
"#;

    pub(in crate::mcp) fn server(root: &Path) -> Home {
        let (kept, calls) = Default::default();
        Home { folder: root.to_owned(), recent: Vec::new, kept, calls }
    }

    pub(in crate::mcp) fn ask(
        home: &Home,
        tool: &str,
        arguments: &Value,
    ) -> Result<String, String> {
        tools::call(tool, arguments, home).expect(tool)
    }

    /// Expects the same answer as from a server that was just started, and tells how
    /// many games the old one has started by now.
    fn same(home: &Home, tool: &str, arguments: Value) -> (Result<String, String>, u32) {
        let told = ask(home, tool, &arguments);
        let fresh = ask(&server(&home.folder), tool, &arguments);
        assert_eq!(told, fresh, "{tool} {arguments}");
        (told, home.kept.borrow().started)
    }

    /// Many questions about one run, also some that cannot be answered. Returns the
    /// answers, and how many games had been started after each.
    fn question(home: &Home, run: &str) -> Vec<(Result<String, String>, u32)> {
        let place = |object: &str| json!([{ "object": object, "component": "place" }]);
        let ball = ask(home, "look", &json!({ "run": run, "tick": 0 })).unwrap();
        let id = ball.split("Ball (").nth(1).and_then(|rest| rest.split(')').next()).unwrap();
        let looks = [
            json!({ "run": run }),
            json!({ "run": run, "tick": 3 }),
            json!({ "run": run, "tick": 75, "objects": ["Ball"] }),
            json!({ "run": run, "tick": 75, "components": ["place"] }),
            json!({ "run": run, "tick": 2, "objects": [id] }),
            json!({ "run": run, "objects": ["Nobody"] }),
            json!({ "run": run, "tick": 100_000 }),
        ];
        let histories = [
            json!({ "run": run, "values": place("Ball") }),
            json!({ "run": run, "values": place(id), "first": 30, "last": 80 }),
            json!({ "run": run, "values": [{ "component": "place", "when": "= 1" }] }),
            json!({ "run": run, "values": place("Nobody") }),
        ];
        let looks = looks.into_iter().map(|arguments| same(home, "look", arguments));
        let mut answers: Vec<_> = looks.collect();
        answers.extend(histories.into_iter().map(|arguments| same(home, "history", arguments)));
        answers
    }

    fn started_by(answers: &[(Result<String, String>, u32)]) -> u32 {
        answers.last().expect("an answer").1
    }

    pub(in crate::mcp) fn change_code(root: &Path, old: &str, new: &str) {
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        assert!(main.contains(old), "{old}");
        fs::write(root.join("src/main.rs"), main.replacen(old, new, 1)).unwrap();
    }

    fn play(home: &Home, ticks: u32, held: &[&str]) {
        let inputs = json!([{ "ticks": ticks, "held": held }]);
        ask(home, "play", &json!({ "inputs": inputs })).unwrap();
    }

    #[test]
    fn a_long_play_says_how_far_it_is_and_ends_once_it_is_given_up() {
        let root = std::env::temp_dir().join(format!("lindworm-long-ai-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        Folder::create(&root, "Long").unwrap();
        let mut home = server(&root);
        let given_up = home.calls.given_up.clone();
        home.calls.tell = Box::new(move |message| {
            assert_eq!(message["method"], "notifications/progress");
            let cancel = json!({ "requestId": 5 });
            given_up.notice(
                &json!({ "method": "notifications/cancelled", "params": cancel }).to_string(),
            );
        });
        // Far too long to be waited for.
        let arguments = json!({ "inputs": [{ "ticks": 100_000_000 }] });
        let meta = json!({ "progressToken": "p" });
        let params = json!({ "name": "play", "arguments": arguments, "_meta": meta });
        let call = json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": params });
        assert_eq!(protocol::answer(&call.to_string(), &home), None);
        let runs = Runs::of(&Folder::open(&root).unwrap());
        assert!(runs.load("ai-1").is_err(), "nothing was kept");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_kept_game_answers_as_a_new_one_does() {
        let root = std::env::temp_dir().join(format!("lindworm-kept-ai-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        Folder::create(&root, "Kept").unwrap();
        change_code(&root, "systems {", "systems {\n        walk,");
        change_code(
            &root,
            "lindworm::project!",
            "use lindworm::prelude::*;\n\nconst STEP: Fx = fx!(1);\n\nlindworm::project!",
        );
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        fs::write(root.join("src/main.rs"), main + RULES).unwrap();
        let home = server(&root);
        let ball = json!([{ "op": "add", "name": "Ball", "components": { "place": {} } }]);
        ask(&home, "edit_scene", &json!({ "changes": ball })).unwrap();
        play(&home, 200, &[]);

        let answers = question(&home, "ai-1");
        assert_eq!(started_by(&answers), 1, "one run, one game");
        let end = answers[0].0.clone().unwrap();
        assert!(end.starts_with("ai-1 at tick 200 of 200."), "{end}");
        // A look at the start of a scene does not cost the game of the run.
        assert_eq!(same(&home, "look", json!({ "scene": "main" })).1, 1);
        assert_eq!(same(&home, "look", json!({})).1, 1, "the newest run is the same");
        // Nothing stays behind, even if the server is killed now.
        #[cfg(unix)]
        assert_eq!(fs::read_dir(root.join(".lindworm/ai")).unwrap().count(), 0);

        another_run_and_one_of_the_same_name(&home, &root);
        changed_project(&home, &root, &end);
        crashed_and_straying_runs(&home);
        #[cfg(unix)]
        killed_and_stopped_games(&home, &root);
        an_idle_game_ends(&home);

        // Windows does not remove the folder that the kept game runs in.
        drop(home);
        fs::remove_dir_all(root).unwrap();
    }

    fn another_run_and_one_of_the_same_name(home: &Home, root: &Path) {
        play(home, 100, &[]);
        let (newest, started) = same(home, "look", json!({}));
        assert!(newest.unwrap().starts_with("ai-2 at tick 100 of 100."));
        assert_eq!(started, 2, "another run");

        let runs = Runs::of(&Folder::open(root).unwrap());
        let old = runs.load("ai-2").unwrap();
        let longer = SavedRun::new(Player::Ai, old.seed, &old.scene, &vec![vec![[0; 3]]; 150]);
        runs.write("ai-2", &longer).unwrap();
        let (seen, started) = same(home, "look", json!({ "run": "ai-2" }));
        assert!(seen.unwrap().starts_with("ai-2 at tick 150 of 150."));
        assert_eq!(started, 3, "other inputs under the same name");

        // Only what was written down differs, which the game has no part in.
        let mut other_log = longer.clone();
        other_log.log.push((1, "never written".to_owned()));
        runs.write("ai-2", &other_log).unwrap();
        let (seen, started) = same(home, "look", json!({ "run": "ai-2" }));
        assert!(seen.unwrap().contains("another log from tick 1 on"));
        assert_eq!(started, 3);
        let mut other_seed = longer;
        other_seed.seed += 1;
        runs.write("ai-2", &other_seed).unwrap();
        assert_eq!(same(home, "look", json!({ "run": "ai-2" })).1, 4, "another seed");

        fs::remove_file(root.join(".lindworm/runs/ai-2.json")).unwrap();
        let (gone, _) = same(home, "look", json!({ "run": "ai-2" }));
        assert!(gone.unwrap_err().contains("ai-2"));
        let (seen, started) = same(home, "look", json!({}));
        assert!(seen.unwrap().starts_with("ai-1 at tick 200 of 200."));
        assert_eq!(started, 5);
    }

    /// `end` is what a look at the end of ai-1 told at first.
    fn changed_project(home: &Home, root: &Path, end: &str) {
        let look = || same(home, "look", json!({ "run": "ai-1" }));
        change_code(root, "const STEP: Fx = fx!(1);", "const STEP: Fx = fx!(2);");
        let answers = question(home, "ai-1");
        assert_eq!(started_by(&answers), 6, "the changed rule is noticed");
        let changed = answers[0].0.clone().unwrap();
        assert!(changed.contains("The code changed"), "{changed}");
        assert_ne!(changed, end);

        change_code(root, "const STEP: Fx = fx!(2);", "const STEP: Fx = two;");
        let (broken, started) = look();
        assert!(broken.unwrap_err().starts_with("The code does not build:"));
        assert_eq!(started, 6);
        change_code(root, "const STEP: Fx = two;", "const STEP: Fx = fx!(1);");
        let (fixed, started) = look();
        assert_eq!((fixed.unwrap(), started), (end.to_owned(), 7));

        // Cargo can copy a program again that did not change, which gives it a new time.
        let name = format!("kept{}", std::env::consts::EXE_SUFFIX);
        let built = crate::project::builder::build_folder_in(root).join("debug").join(name);
        let file = fs::File::options().write(true).open(built).unwrap();
        file.set_modified(SystemTime::now()).unwrap();
        drop(file);
        assert_eq!(look().1, 7, "the same program with a new time");

        // The run has its own scene and pictures, so these two change nothing.
        let post = json!([{ "op": "add", "name": "Post", "components": { "place": {} } }]);
        ask(home, "edit_scene", &json!({ "changes": post })).unwrap();
        assert_eq!(look().1, 7, "another scene");
        crate::pictures::tests::write(&Folder::open(root).unwrap(), "lamp.png", 32, 16);
        let sheet = json!([{ "op": "picture", "picture": "lamp.png", "columns": 2 }]);
        ask(home, "edit_scene", &json!({ "changes": sheet })).unwrap();
        assert_eq!(look().1, 7, "another picture and sheet");
        // It also has its own settings of the game.
        let settings =
            json!([{ "op": "settings", "settings": { "gravity": 0, "title": "Later" } }]);
        ask(home, "edit_scene", &json!({ "changes": settings })).unwrap();
        assert_eq!(look().1, 7, "other settings of the game");
        // The actions of now are those that the run is repeated with.
        let jump = json!([{ "op": "action", "action": "jump", "keys": ["J"] }]);
        ask(home, "edit_scene", &json!({ "changes": jump })).unwrap();
        assert_eq!(look().1, 8, "another list of actions");
    }

    fn crashed_and_straying_runs(home: &Home) {
        let inputs = json!([{ "ticks": 80 }, { "ticks": 1, "held": ["Space"] }]);
        ask(home, "play", &json!({ "inputs": inputs })).unwrap();
        let before = home.kept.borrow().started;
        let answers = question(home, "ai-2");
        let end = answers[0].0.clone().unwrap();
        assert!(end.contains("it jumped"), "{end}");
        assert_eq!(started_by(&answers), before + 1, "a crash is kept like any other end");

        play(home, 200, &["E"]);
        let before = home.kept.borrow().started;
        let answers = question(home, "ai-3");
        let table = answers[7].0.clone().unwrap();
        assert!(table.contains("This run does not repeat."), "{table}");
        let asked = answers.len() as u32;
        assert!(started_by(&answers) >= before + asked, "it is never used again");
    }

    #[cfg(unix)]
    fn killed_and_stopped_games(home: &Home, root: &Path) {
        for signal in ["-KILL", "-STOP"] {
            drop(home.kept.take());
            ask(home, "look", &json!({ "run": "ai-1" })).unwrap();
            let pid = fs::read_to_string(root.join("pid")).unwrap();
            let sent = process::Command::new("kill").args([signal, &pid]).status().unwrap();
            assert!(sent.success(), "{signal}");
            thread::sleep(Duration::from_millis(100));
            let (seen, started) = same(home, "look", json!({ "run": "ai-1", "tick": 3 }));
            assert!(seen.unwrap().starts_with("ai-1 at tick 3 of 200."));
            assert_eq!(started, 2, "a new one after {signal}");
        }
    }

    fn an_idle_game_ends(home: &Home) {
        let wait = |longest_idle: Duration| {
            ask(home, "look", &json!({ "run": "ai-1" })).unwrap();
            let (sender, lines) = mpsc::channel();
            let silent = thread::spawn(move || {
                thread::sleep(Duration::from_millis(300));
                drop(sender);
            });
            answer_all(home, &lines, Vec::new(), longest_idle).unwrap();
            silent.join().unwrap();
            home.kept.borrow().repeat.is_some()
        };
        assert!(wait(Duration::from_secs(60)));
        assert!(!wait(Duration::from_millis(20)));
    }
}
