use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;

use super::Folder;
use crate::{programs, upgrade};

const LOOK_FOR_CHANGES_EVERY: Duration = Duration::from_millis(300);

/// Something that the compiler complains about.
#[derive(Clone, PartialEq, Debug)]
pub struct Problem {
    pub is_error: bool,
    pub text: String,
    /// The file relative to `src`, and the first line and column, from 1.
    pub place: Option<(String, u32, u32)>,
    /// How many letters it is about, if they are in one line.
    pub length: u32,
    /// Hints and explanations.
    pub details: Vec<String>,
    /// The message as the compiler shows it in a terminal.
    pub full: String,
}

/// Runs cargo whenever the code changed.
pub struct Builder {
    folder: Folder,
    running: Option<(Receiver<Finished>, Instant)>,
    /// The code changed while cargo was already running.
    again: bool,
    seen: Vec<(PathBuf, SystemTime)>,
    looked: Instant,
    /// A step changed the code together with the scenes, and there is no program yet
    /// that fits both.
    is_behind: bool,
    /// Whether to look for changes in the next frame, and not later.
    must_look: bool,
    builds: u32,
    /// The copies of the game that are not deleted yet.
    copies: Vec<PathBuf>,
    pub problems: Vec<Problem>,
    /// How long the last build took.
    pub last: Option<Duration>,
}

/// What came out of a build.
pub struct Finished {
    pub problems: Vec<Problem>,
    /// Nothing if it failed.
    pub program: Option<PathBuf>,
}

impl Builder {
    /// Starts the first build right away.
    pub fn new(folder: Folder) -> Builder {
        let mut builder = Builder::idle(folder);
        // Programs from earlier sessions. Nothing uses them any more.
        let _ = fs::remove_dir_all(builder.programs());
        builder.build();
        builder
    }

    /// Waits for the first change of the code.
    pub fn idle(folder: Folder) -> Builder {
        let seen = stamps(&folder);
        Builder {
            folder,
            running: None,
            again: false,
            seen,
            looked: Instant::now(),
            is_behind: false,
            must_look: false,
            builds: 0,
            copies: Vec::new(),
            problems: Vec::new(),
            last: None,
        }
    }

    fn programs(&self) -> PathBuf {
        self.folder.working_folder().join("programs")
    }

    pub fn build(&mut self) {
        if self.running.is_some() {
            self.again = true;
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let folder = self.folder.clone();
        thread::spawn(move || {
            // The editor may be gone already.
            let _ = sender.send(build_now(&folder));
        });
        self.running = Some((receiver, Instant::now()));
    }

    /// How long the current build has been going on.
    pub fn building_for(&self) -> Option<Duration> {
        self.running.as_ref().map(|(_, start)| start.elapsed())
    }

    /// Notes that code and scenes were changed together. A game needs the new ones of
    /// both, or it asks for names that are gone.
    pub fn code_changed_with_scenes(&mut self) {
        self.is_behind = true;
        self.must_look = true;
    }

    /// How many builds there have been.
    pub fn builds(&self) -> u32 {
        self.builds
    }

    /// Whether the scenes need a program that is not there yet.
    pub fn is_behind(&self) -> bool {
        self.is_behind
    }

    /// Whether that program is on its way. If the code has errors, it is not.
    pub fn is_catching_up(&self) -> bool {
        self.is_behind && (self.must_look || self.running.is_some())
    }

    pub fn has_errors(&self) -> bool {
        self.problems.iter().any(|problem| problem.is_error)
    }

    /// Call it every frame. Returns a new program as soon as there is one.
    pub fn update(&mut self) -> Option<PathBuf> {
        if std::mem::take(&mut self.must_look) || self.looked.elapsed() > LOOK_FOR_CHANGES_EVERY {
            self.looked = Instant::now();
            let now = stamps(&self.folder);
            if now != self.seen {
                self.seen = now;
                self.build();
            } else if self.running.is_none() && !self.has_errors() {
                self.is_behind = false;
            }
        }
        let (receiver, start) = self.running.as_ref()?;
        let finished = match receiver.try_recv() {
            Ok(finished) => finished,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Finished { problems: vec![plain("The build stopped unexpectedly.")], program: None }
            }
        };
        self.last = Some(start.elapsed());
        self.running = None;
        self.problems = finished.problems;
        if std::mem::take(&mut self.again) {
            self.build();
            return None;
        }
        let program = finished.program?;
        self.is_behind = false;
        self.take_copy(&program)
    }

    /// Copies the program, because a running program cannot be replaced on
    /// Windows, and the next build must be able to.
    fn take_copy(&mut self, program: &Path) -> Option<PathBuf> {
        self.builds += 1;
        let name = format!("game-{}{}", self.builds, std::env::consts::EXE_SUFFIX);
        let copy = self.programs().join(name);
        let copied = fs::create_dir_all(self.programs()).and_then(|()| fs::copy(program, &copy));
        if let Err(error) = copied {
            self.problems.push(plain(&format!("Cannot copy the game: {error}")));
            return None;
        }
        self.delete_old_copies();
        self.copies.push(copy.clone());
        Some(copy)
    }

    /// Every build leaves a whole program behind, and only the newest is started
    /// again. Windows keeps one that still runs, which is tried again next time.
    fn delete_old_copies(&mut self) {
        self.copies.retain(|old| fs::remove_file(old).is_err() && old.exists());
    }
}

/// Whether it is what other editors put next to a file while somebody types in it.
fn is_spare_copy(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.ends_with('~') || name.starts_with('#')
}

/// When every file that the game is built from was last changed.
fn stamps(folder: &Folder) -> Vec<(PathBuf, SystemTime)> {
    let sources = folder.source_files().into_iter().filter(|file| !is_spare_copy(file));
    let sources = sources.map(|file| folder.code_path(&file));
    let files = sources.chain(["Cargo.toml", "build.rs"].map(|file| folder.root().join(file)));
    let stamp = |path: PathBuf| {
        let changed = fs::metadata(&path).and_then(|data| data.modified()).ok()?;
        Some((path, changed))
    };
    files.filter_map(stamp).collect()
}

/// Where the build goes: in the project, unless this is a test. Every test
/// builds a project of its own, and a shared cache keeps them from compiling
/// the libraries again for each one. Cargo tells the builds apart by what is
/// in them, so sharing the cache cannot mix two projects up.
pub(crate) fn build_folder_in(root: &Path) -> PathBuf {
    if cfg!(test) {
        env::temp_dir().join("lindworm-editor-test-build")
    } else {
        Folder::working_folder_in(root).join("build")
    }
}

/// Builds a project, and returns when that is done.
pub fn build_now(folder: &Folder) -> Finished {
    let result = programs::command("cargo")
        .args(["build", "--message-format=json", "--color=never"])
        .current_dir(folder.root())
        .env("CARGO_TARGET_DIR", build_folder_in(folder.root()))
        .stdin(Stdio::null())
        .output();
    match result {
        Ok(output) => read_output(&output),
        Err(error) => {
            let text = format!("Cannot run cargo: {error}. Rust can be installed from rustup.rs.");
            Finished { problems: vec![plain(&text)], program: None }
        }
    }
}

/// Understands what cargo prints with `--message-format=json`.
pub fn read_output(output: &Output) -> Finished {
    let (mut problems, program) = read_messages(&String::from_utf8_lossy(&output.stdout));
    let has_errors = problems.iter().any(|problem| problem.is_error);
    if !output.status.success() && !has_errors {
        // Cargo itself failed, for example because of a mistake in Cargo.toml.
        let text = String::from_utf8_lossy(&output.stderr);
        let mut offset = 0;
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            if line.starts_with("error") {
                start = offset;
                break;
            }
            offset += line.len();
        }
        problems.push(plain(text[start..].trim()));
    }
    Finished { problems, program: program.filter(|_| output.status.success()) }
}

fn plain(text: &str) -> Problem {
    let mut lines = text.lines().map(|line| line.trim().to_owned());
    let text = lines.next().unwrap_or_default();
    let details = lines.filter(|line| !line.is_empty()).collect();
    Problem { is_error: true, text, place: None, length: 0, details, full: String::new() }
}

// The parts of cargo's messages that matter here.

#[derive(Deserialize)]
struct CargoMessage {
    reason: String,
    executable: Option<PathBuf>,
    message: Option<Diagnostic>,
}

#[derive(Deserialize)]
struct Diagnostic {
    level: String,
    message: String,
    rendered: Option<String>,
    #[serde(default)]
    spans: Vec<Span>,
    #[serde(default)]
    children: Vec<Diagnostic>,
}

#[derive(Deserialize)]
struct Span {
    file_name: String,
    line_start: u32,
    line_end: u32,
    column_start: u32,
    column_end: u32,
    is_primary: bool,
    label: Option<String>,
    suggested_replacement: Option<String>,
    /// Where a macro was used, if the code comes from one.
    expansion: Option<Box<Expansion>>,
}

#[derive(Deserialize)]
struct Expansion {
    span: Span,
}

fn read_messages(output: &str) -> (Vec<Problem>, Option<PathBuf>) {
    let mut problems = Vec::new();
    let mut program = None;
    // The library and the tests of a package can report the same problem.
    let mut seen = BTreeSet::new();
    for line in output.lines() {
        let Ok(message) = serde_json::from_str::<CargoMessage>(line) else { continue };
        if message.reason == "compiler-artifact" {
            program = message.executable.or(program);
        }
        if let Some(problem) = message.message.and_then(to_problem)
            && seen.insert((problem.text.clone(), problem.place.clone()))
        {
            problems.push(problem);
        }
    }
    problems.sort_by_key(|problem| !problem.is_error);
    (problems, program)
}

fn to_problem(message: Diagnostic) -> Option<Problem> {
    let is_error = message.level.starts_with("error");
    // Summaries such as "2 warnings emitted" have no place.
    if !is_error && (message.level != "warning" || message.spans.is_empty()) {
        return None;
    }
    if message.message.starts_with("aborting due to") {
        return None;
    }
    let mut details = Vec::new();
    for span in &message.spans {
        details.extend(span.label.clone().filter(|label| !label.is_empty()));
    }
    for child in &message.children {
        let replacement = child.spans.iter().find_map(|span| span.suggested_replacement.as_ref());
        let replacement = replacement.map(|new| new.trim()).filter(|new| !new.is_empty());
        // A note about where a lint is switched on helps nobody here.
        if !child.message.contains("on by default") && !child.message.is_empty() {
            details.push(match replacement {
                Some(new) => format!("{}: {new}", child.message),
                None => child.message.clone(),
            });
        }
    }
    details.extend(upgrade::explanation(&message.message).map(str::to_owned));
    let primary = message.spans.into_iter().find(|span| span.is_primary);
    let span = primary.map(in_the_project);
    let length = span.as_ref().filter(|span| span.line_start == span.line_end);
    let length = length.map_or(0, |span| span.column_end.saturating_sub(span.column_start));
    let place = span.map(|span| {
        let file = span.file_name.replace('\\', "/");
        let file = file.strip_prefix("src/").unwrap_or(&file).to_owned();
        (file, span.line_start, span.column_start)
    });
    // Warnings about the engine are not for whoever uses it.
    if !is_error && place.as_ref().is_some_and(|(file, ..)| Path::new(file).is_absolute()) {
        return None;
    }
    let full = message.rendered.unwrap_or_default();
    Some(Problem { is_error, text: message.message, place, length, details, full })
}

/// The code of the user that caused a problem inside of a macro.
fn in_the_project(mut span: Span) -> Span {
    while let Some(expansion) = span.expansion.take() {
        if !Path::new(&span.file_name).is_absolute() {
            break;
        }
        span = expansion.span;
    }
    span
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_that_the_code_includes_is_watched() {
        let root = std::env::temp_dir().join(format!("lindworm-stamps-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let folder = Folder::create(&root, "Moth").unwrap();
        folder.write("src/waves.txt", "three").unwrap();
        folder.write("build.rs", "fn main() {}").unwrap();
        // What other editors write while somebody types.
        folder.write("src/#main.rs#", "").unwrap();
        folder.write("src/main.rs~", "").unwrap();
        let watched: Vec<PathBuf> = stamps(&folder).into_iter().map(|(path, _)| path).collect();
        for file in ["src/main.rs", "src/waves.txt", "build.rs", "Cargo.toml"] {
            assert!(watched.contains(&folder.path(file)), "{file}: {watched:?}");
        }
        assert_eq!(watched.len(), 4, "{watched:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_the_newest_copy_of_the_game_stays() {
        let root = std::env::temp_dir().join(format!("lindworm-copies-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut builder = Builder::idle(Folder::create(&root, "Moth").unwrap());
        let program = root.join("built");
        fs::write(&program, "the game").unwrap();
        let first = builder.take_copy(&program).unwrap();
        let second = builder.take_copy(&program).unwrap();
        assert!(!first.exists() && second.exists());

        // A folder cannot be deleted like a file, as Windows cannot delete what runs.
        fs::remove_file(&second).unwrap();
        fs::create_dir(&second).unwrap();
        let third = builder.take_copy(&program).unwrap();
        assert!(second.exists() && third.exists());
        fs::remove_dir(&second).unwrap();
        fs::write(&second, "the game").unwrap();
        let fourth = builder.take_copy(&program).unwrap();
        assert!(!second.exists() && !third.exists() && fourth.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn compiler_messages_become_problems() {
        let output = r#"{"reason":"compiler-artifact","executable":null}
not json
{"reason":"compiler-message","message":{"level":"warning","message":"unused variable: `a`","spans":[{"file_name":"src/moth.rs","line_start":3,"line_end":3,"column_start":9,"column_end":10,"is_primary":true,"label":null,"suggested_replacement":null,"expansion":null}],"children":[{"level":"note","message":"`#[warn(unused_variables)]` on by default","spans":[]}]}}
{"reason":"compiler-message","message":{"level":"error","message":"mismatched types","spans":[{"file_name":"src\\moth.rs","line_start":23,"line_end":23,"column_start":5,"column_end":8,"is_primary":true,"label":"expected `Fx`, found integer","suggested_replacement":null,"expansion":null}],"children":[{"level":"help","message":"use a constant","spans":[{"file_name":"src/moth.rs","line_start":23,"line_end":23,"column_start":5,"column_end":8,"is_primary":true,"label":null,"suggested_replacement":"fx!(2)","expansion":null}]}]}}
{"reason":"compiler-message","message":{"level":"error","message":"aborting due to 1 previous error","spans":[],"children":[]}}
{"reason":"compiler-message","message":{"level":"warning","message":"about the engine","spans":[{"file_name":"ENGINE","line_start":1,"line_end":1,"column_start":1,"column_end":2,"is_primary":true,"label":null,"suggested_replacement":null,"expansion":null}],"children":[]}}
{"reason":"build-finished","success":false}"#;
        let engine = if cfg!(windows) { "C:/engine/lib.rs" } else { "/engine/lib.rs" };
        let (problems, program) = read_messages(&output.replace("ENGINE", engine));
        assert_eq!(program, None);
        let [error, warning] = problems.as_slice() else { panic!("{problems:?}") };
        assert_eq!((error.text.as_str(), error.length), ("mismatched types", 3));
        assert_eq!(error.place, Some(("moth.rs".to_owned(), 23, 5)));
        assert_eq!(error.details, ["expected `Fx`, found integer", "use a constant: fx!(2)"]);
        assert!(!warning.is_error && warning.details.is_empty());
    }
}
