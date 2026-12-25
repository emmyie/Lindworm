//! What the program does with its arguments.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lindworm_plugin::Plugin;

use crate::app::Editor;
use crate::command::{export, print_licenses, set_up};
use crate::mcp::serve as serve_ai;

const USAGE: &str = "Usage:
  lindworm-editor [project]                        opens the editor
  lindworm-editor export <project> <platform>...   makes finished games
  lindworm-editor setup <project>                  lets cargo find the engine, to test
                                                   the game without the editor
  lindworm-editor mcp [project]                    lets an AI use the engine
  lindworm-editor --licenses                       prints the licenses in the editor
  lindworm-editor --help                           prints this
  lindworm-editor --version                        prints the version";

/// Runs the editor with these plugins: opens the project in the folder given as an
/// argument, or the start screen. With `--help`, it prints what else it does.
pub fn run(plugins: Vec<Box<dyn Plugin>>) -> ExitCode {
    let arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match arguments.as_slice() {
        [command, project, platforms @ ..]
            if command == Path::new("export") && !platforms.is_empty() =>
        {
            let platforms = platforms.iter().map(|name| name.to_string_lossy().into_owned());
            export(project, &platforms.collect::<Vec<_>>())
        }
        [command, ..] if command == Path::new("export") => Err(format!(
            "`export` needs a project and at least one of linux, windows and web.\n{USAGE}"
        )),
        [command, project] if command == Path::new("setup") => set_up(project),
        [command, ..] if command == Path::new("setup") => {
            Err(format!("`setup` needs a project.\n{USAGE}"))
        }
        [command] if command == Path::new("mcp") => serve_ai(None),
        [command, project] if command == Path::new("mcp") => serve_ai(Some(project)),
        [option] if option == Path::new("--licenses") => print_licenses(),
        [option] if option == Path::new("--help") || option == Path::new("-h") => {
            println!("{USAGE}");
            Ok(())
        }
        [option] if option == Path::new("--version") => {
            println!("Lindworm {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        // A mistyped option must not be taken for the folder of a project.
        [option, ..] if option.to_string_lossy().starts_with('-') => {
            Err(format!("Unknown option {}.\n{USAGE}", option.display()))
        }
        _ => {
            let project = arguments.first().map(PathBuf::as_path);
            let result = lindworm_app::open_window(Editor::new(project, plugins));
            result.inspect_err(|problem| show(problem))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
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
