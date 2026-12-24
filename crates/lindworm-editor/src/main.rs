use std::path::{Path, PathBuf};
use std::process::ExitCode;

use lindworm_editor::{Editor, export, print_licenses, serve_ai};

/// Opens the project in the folder given as an argument, or the start screen.
/// `export <project> <platform>...` makes finished games without a window,
/// `mcp [project]` lets an AI use the engine, and `--licenses` prints those of
/// the editor.
fn main() -> ExitCode {
    let arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match arguments.as_slice() {
        [command, project, platforms @ ..]
            if command == Path::new("export") && !platforms.is_empty() =>
        {
            let platforms = platforms.iter().map(|name| name.to_string_lossy().into_owned());
            export(project, &platforms.collect::<Vec<_>>())
        }
        [command] if command == Path::new("mcp") => serve_ai(None),
        [command, project] if command == Path::new("mcp") => serve_ai(Some(project)),
        [option] if option == Path::new("--licenses") => print_licenses(),
        _ => {
            let project = arguments.first().map(PathBuf::as_path);
            let result = Editor::new(project).and_then(lindworm_app::open_window);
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
