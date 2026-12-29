//! What the program does with its arguments.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::app::Editor;
use crate::command::{export, print_licenses, set_up};
use crate::mcp::serve as serve_ai;
use crate::own::{
    Ended, NOTE, Note, OwnPlugins, Places, Running, plain_editor, run_again, run_built,
};
use crate::plugins::Named;

const USAGE: &str = "Usage:
  lindworm-editor [project]                        opens the editor
  lindworm-editor --no-plugins [project]           opens it without your own plugins
  lindworm-editor export <project> <platform>...   makes finished games
  lindworm-editor export <project> --dev <platform>...
                                                   makes games for yourself, in which F3
                                                   shows how long they take
  lindworm-editor setup <project>                  lets cargo find the engine, to test
                                                   the game without the editor
  lindworm-editor mcp [project]                    lets an AI use the engine
  lindworm-editor --licenses                       prints the licenses in the editor
  lindworm-editor --help                           prints this
  lindworm-editor --version                        prints the version";

/// The plugins that come with the editor.
const SHIPPED: &[Named] = &[("theme-editor", theme_editor::plugin)];

/// Runs the editor: opens the project in the folder given as an argument, or the start
/// screen. If the user built it with own plugins, that one runs. With `--help`, it prints
/// what else it does.
pub fn run() -> ExitCode {
    let arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let done = |result: Result<(), String>| result.map(|()| ExitCode::SUCCESS);
    let result = match arguments.as_slice() {
        [command, project, platforms @ ..]
            if command == Path::new("export") && !platforms.is_empty() =>
        {
            let platforms = platforms.iter().map(|name| name.to_string_lossy().into_owned());
            done(export(project, &platforms.collect::<Vec<_>>()))
        }
        [command, ..] if command == Path::new("export") => Err(format!(
            "`export` needs a project and at least one of linux, windows and web.\n{USAGE}"
        )),
        [command, project] if command == Path::new("setup") => done(set_up(project)),
        [command, ..] if command == Path::new("setup") => {
            Err(format!("`setup` needs a project.\n{USAGE}"))
        }
        [command] if command == Path::new("mcp") => done(serve_ai(None)),
        [command, project] if command == Path::new("mcp") => done(serve_ai(Some(project))),
        [option] if option == Path::new("--licenses") => done(print_licenses()),
        [option] if option == Path::new("--help") || option == Path::new("-h") => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        [option] if option == Path::new("--version") => {
            println!("Lindworm {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        [option, project @ ..] if option == Path::new("--no-plugins") && project.len() < 2 => {
            open_plain(project.first().map(PathBuf::as_path), None)
        }
        // A mistyped option must not be taken for the folder of a project.
        [option, ..] if option.to_string_lossy().starts_with('-') => {
            Err(format!("Unknown option {}.\n{USAGE}", option.display()))
        }
        _ => open(arguments.first().map(PathBuf::as_path)),
    };
    end(result)
}

/// Runs the editor with the plugins of the user too. Only the program that the editor makes
/// out of them calls this. `mark` tells which version of them it has.
pub fn run_with(mark: &str, own: &[Named]) -> ExitCode {
    let mut arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // The program that waits for this one names the file for it first.
    let is_told = arguments.len() > 1 && arguments[0] == Path::new(NOTE);
    let note = is_told.then(|| {
        Note::at(&arguments.drain(..2).nth(1).expect("the note names its file"))
    });
    let places = Places::find();
    let editor = plain_editor(places.as_ref());
    let running = Running { editor, mark: Some(mark.to_owned()), note };
    let own_plugins = OwnPlugins::new(places, running, None);
    let plugins = [SHIPPED, own].concat();
    let project = arguments.first().map(PathBuf::as_path);
    let result = lindworm_app::open_window(Editor::new(project, &plugins, own_plugins));
    end(result.map(|()| ExitCode::SUCCESS).inspect_err(|problem| show(problem)))
}

/// Opens the editor with the plugins of the user if there is one that works, or else this
/// one.
fn open(project: Option<&Path>) -> Result<ExitCode, String> {
    let editor = std::env::current_exe().unwrap_or_default();
    let ended = Places::find().map(|places| run_built(&places, &editor, project));
    match ended {
        Some(Ended::Usually(code)) => Ok(code),
        Some(Ended::CannotRun { project, problem }) => open_plain(project.as_deref(), problem),
        None => open_plain(project, None),
    }
}

/// Opens this editor, without the plugins of the user.
fn open_plain(project: Option<&Path>, problem: Option<String>) -> Result<ExitCode, String> {
    let editor = std::env::current_exe().unwrap_or_default();
    let places = Places::find();
    let note = places.as_ref().map(Note::new);
    let running = Running { editor: editor.clone(), mark: None, note: note.clone() };
    let own_plugins = OwnPlugins::new(places, running, problem);
    let result = lindworm_app::open_window(Editor::new(project, SHIPPED, own_plugins));
    result.inspect_err(|problem| show(problem))?;
    match note.and_then(|note| note.wants_restart()) {
        Some(project) => run_again(&editor, project.as_deref()),
        None => Ok(ExitCode::SUCCESS),
    }
}

fn end(result: Result<ExitCode, String>) -> ExitCode {
    result.unwrap_or_else(|problem| {
        eprintln!("{problem}");
        ExitCode::FAILURE
    })
}

/// Windows shows no terminal, so that nobody would see why the editor ends.
fn show(problem: &str) {
    if cfg!(windows) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Lindworm cannot start")
            .set_description(problem)
            .show();
    }
}
