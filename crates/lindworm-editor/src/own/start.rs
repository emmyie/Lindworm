//! Runs the editor that was built with the plugins of the user, in place of this one.
//!
//! This program waits until the other one ends. So it can start itself if that one does
//! not work, and start the next one after another build.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{fs, io, process};

use super::Places;
use super::package::{Built, list};

/// In front of the file for the [`Note`], when this program starts the other one.
pub const NOTE: &str = "--note";

const STARTING: &str = "starting";
const RESTART: &str = "restart";

/// A file in which a program leaves word for the one that waits for it.
#[derive(Clone, Debug)]
pub struct Note(PathBuf);

#[derive(PartialEq, Debug)]
enum Word {
    Nothing,
    /// It never got as far as to show its window.
    Starting,
    /// It ended because another one shall start, with this project.
    Restart(Option<PathBuf>),
}

impl Note {
    pub fn new(places: &Places) -> Note {
        Note(places.build.join(format!("note-{}", process::id())))
    }

    pub fn at(file: &Path) -> Note {
        Note(file.to_owned())
    }

    fn write(&self, text: &str) -> io::Result<()> {
        fs::create_dir_all(self.0.parent().unwrap_or(&self.0))?;
        fs::write(&self.0, text)
    }

    /// Says that the window is there and works.
    pub fn has_started(&self) {
        let _ = fs::remove_file(&self.0);
    }

    /// Asks for a new start after this program has ended.
    ///
    /// # Errors
    ///
    /// If the file cannot be written.
    pub fn ask_for_restart(&self, project: Option<&Path>) -> Result<(), String> {
        let project = project.map(|project| project.display().to_string()).unwrap_or_default();
        let written = self.write(&format!("{RESTART}\n{project}"));
        written.map_err(|error| format!("{}: {error}", self.0.display()))
    }

    fn take(&self) -> Word {
        let text = fs::read_to_string(&self.0).unwrap_or_default();
        let _ = fs::remove_file(&self.0);
        match text.split_once('\n') {
            Some((RESTART, project)) => {
                Word::Restart((!project.is_empty()).then(|| project.into()))
            }
            _ if text == STARTING => Word::Starting,
            _ => Word::Nothing,
        }
    }

    /// Whether the program that has just ended wants another start, and with what project.
    pub fn wants_restart(&self) -> Option<Option<PathBuf>> {
        match self.take() {
            Word::Restart(project) => Some(project),
            _ => None,
        }
    }
}

/// How the editor with plugins ended.
pub enum Ended {
    /// As any program ends.
    Usually(ExitCode),
    /// There is none for this editor, or it failed at its start. This one has to open the
    /// `project`, which is another one after a restart. The user should know the `problem`.
    CannotRun { project: Option<PathBuf>, problem: Option<String> },
}

/// Runs the editor with the plugins of the user until its window is closed. `editor` is
/// this program.
pub fn run_built(places: &Places, editor: &Path, project: Option<&Path>) -> Ended {
    let mut project = project.map(Path::to_owned);
    loop {
        // Without any plugins, this one can do the same.
        if list(&places.plugins).is_empty() {
            return Ended::CannotRun { project, problem: None };
        }
        let Some(built) = Built::find(places) else {
            return Ended::CannotRun { project, problem: None };
        };
        if !built.fits(editor) {
            let text = "The editor is another one now. Build your plugins again, on the page \
                        Plugins of the settings.";
            return Ended::CannotRun { project, problem: Some(text.to_owned()) };
        }
        let note = Note::new(places);
        let result = note.write(STARTING).and_then(|()| {
            Command::new(&built.program).arg(NOTE).arg(&note.0).args(&project).status()
        });
        match (result, note.take()) {
            (Ok(_), Word::Restart(next)) => project = next,
            (Ok(status), Word::Nothing) => {
                let code = status.code().and_then(|code| u8::try_from(code).ok());
                return Ended::Usually(code.map_or(ExitCode::FAILURE, ExitCode::from));
            }
            (Ok(_), _) => {
                Built::forget(places);
                let text = "The editor with your plugins stopped at its start, so this is the one \
                            without them. Look for the mistake, and build them again.";
                return Ended::CannotRun { project, problem: Some(text.to_owned()) };
            }
            (Err(error), _) => {
                Built::forget(places);
                let text = format!("The editor with your plugins does not start: {error}");
                return Ended::CannotRun { project, problem: Some(text) };
            }
        }
    }
}

/// Starts the editor again after its own window has closed, and waits for it. One program
/// cannot open two windows one after the other.
///
/// # Errors
///
/// If it does not start.
pub fn run_again(editor: &Path, project: Option<&Path>) -> Result<ExitCode, String> {
    let status = Command::new(editor).args(project).status();
    let status = status.map_err(|error| format!("{}: {error}", editor.display()))?;
    let code = status.code().and_then(|code| u8::try_from(code).ok());
    Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
}

#[cfg(test)]
mod tests {
    use super::super::tests::Bench;
    use super::*;

    #[test]
    fn a_note_is_read_once() {
        let bench = Bench::new("note");
        let note = Note::new(&bench.places);
        assert_eq!(note.take(), Word::Nothing);
        note.write(STARTING).unwrap();
        assert_eq!(note.take(), Word::Starting);
        note.write(STARTING).unwrap();
        note.has_started();
        assert_eq!(note.take(), Word::Nothing);
        for project in [None, Some(Path::new("/my games/moth"))] {
            note.ask_for_restart(project).unwrap();
            assert_eq!(note.wants_restart(), Some(project.map(Path::to_owned)));
            assert_eq!(note.wants_restart(), None);
        }
    }

    /// The program is a script here, which gets the note and the project.
    #[cfg(unix)]
    #[test]
    fn a_program_that_fails_at_its_start_is_not_started_again() {
        let mut bench = Bench::new("start");
        let run = |bench: &Bench| run_built(&bench.places, &bench.editor, Some("a b".as_ref()));
        assert!(matches!(run(&bench), Ended::CannotRun { problem: None, .. }), "no plugin");
        bench.add_plugin("One");
        assert!(matches!(run(&bench), Ended::CannotRun { problem: None, .. }), "never built");

        bench.pretend_to_build("rm \"$2\"; test \"$3\" = 'a b' && exit 7");
        let Ended::Usually(code) = run(&bench) else { panic!("it ended by itself") };
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(7)));
        // Exited at once without showing a window: it stopped at its start.
        bench.pretend_to_build("exit 0");
        assert!(matches!(run(&bench), Ended::CannotRun { problem: Some(_), .. }));

        bench.pretend_to_build("exit 1");
        assert!(matches!(run(&bench), Ended::CannotRun { problem: Some(_), .. }));
        assert!(matches!(run(&bench), Ended::CannotRun { problem: None, .. }), "forgotten");
    }

    /// Also if the editor without plugins has to open it.
    #[cfg(unix)]
    #[test]
    fn a_restart_that_fails_keeps_the_project() {
        let mut bench = Bench::new("restart-fails");
        bench.add_plugin("One");
        bench.pretend_to_build("[ \"$3\" = /new ] && exit 1; printf 'restart\\n/new' > \"$2\"");
        let Ended::CannotRun { project, problem: Some(_) } =
            run_built(&bench.places, &bench.editor, Some("/old".as_ref()))
        else {
            panic!("it fails with the second project")
        };
        assert_eq!(project, Some("/new".into()));
    }

    #[cfg(unix)]
    #[test]
    fn a_restart_takes_the_newest_program_and_the_last_project() {
        let mut bench = Bench::new("restart");
        bench.add_plugin("One");
        // It asks for another project first, and is content with that one.
        bench.pretend_to_build(
            "if [ \"$3\" = /new ]; then rm \"$2\"; exit 9; fi; printf 'restart\\n/new' > \"$2\"",
        );
        let Ended::Usually(code) = run_built(&bench.places, &bench.editor, None) else {
            panic!("it ended by itself")
        };
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::from(9)));
    }

    #[test]
    fn a_program_for_another_editor_is_not_started() {
        let mut bench = Bench::new("other-editor");
        bench.add_plugin("One");
        bench.pretend_to_build("exit 0");
        fs::write(&bench.editor, "a newer one").unwrap();
        let ended = run_built(&bench.places, &bench.editor, None);
        assert!(matches!(ended, Ended::CannotRun { problem: Some(_), .. }));
    }
}
