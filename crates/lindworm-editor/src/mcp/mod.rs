//! Lets an AI work on a project, over the Model Context Protocol.
//!
//! The tools know nothing about single components. The game tells which there
//! are, so that new ones need no new tool. See `tools`.

mod edits;
mod game;
mod kept;
mod languages;
mod look;
pub(crate) mod overview;
mod play;
mod protocol;
mod states;
mod tiles;
mod tools;
mod values;
mod when;

#[cfg(test)]
pub use tools::call;

use std::cell::RefCell;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::settings::Settings;
use kept::Kept;

/// After this long without a message, the kept game ends. It can take some hundred MB,
/// and on Windows the folder of the project cannot be moved while it runs.
const LONGEST_IDLE: Duration = Duration::from_secs(10 * 60);

/// Where to find the project if a tool is not given one.
pub struct Home {
    /// The project itself, or where the AI app started the server.
    pub folder: PathBuf,
    /// The projects that were opened in the editor, the last one first. One of
    /// them is used if there is no project in the folder.
    pub recent: fn() -> Vec<PathBuf>,
    /// The game of the last question about a run.
    pub kept: RefCell<Kept>,
}

impl Home {
    fn new(project: Option<&Path>) -> Home {
        let kept = RefCell::default();
        match project {
            // Whoever names a project does not want another one.
            Some(project) => Home { folder: project.to_owned(), recent: Vec::new, kept },
            None => Home { folder: PathBuf::from("."), recent: || Settings::load().recent, kept },
        }
    }
}

/// Answers an AI until it closes the connection.
///
/// # Errors
///
/// If the connection breaks.
pub fn serve(project: Option<&Path>) -> Result<(), String> {
    // On its own thread, so that waiting for the AI can end.
    let (sender, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    answer_all(&Home::new(project), &lines, io::stdout().lock(), LONGEST_IDLE)
}

/// Answers each line until there are no more.
fn answer_all(
    home: &Home,
    lines: &Receiver<io::Result<String>>,
    mut output: impl Write,
    longest_idle: Duration,
) -> Result<(), String> {
    loop {
        let line = match lines.recv_timeout(longest_idle) {
            Ok(line) => line.map_err(|error| error.to_string())?,
            Err(RecvTimeoutError::Timeout) => {
                drop(home.kept.take());
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = protocol::answer(&line, home) {
            // The text of JSON never contains a line break, which ends a message.
            writeln!(output, "{answer}")
                .and_then(|()| output.flush())
                .map_err(|error| error.to_string())?;
        }
    }
}
