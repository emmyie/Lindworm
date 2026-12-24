//! Lets an AI work on a project, over the Model Context Protocol.
//!
//! The tools know nothing about single components. The game tells which there
//! are, so that new ones need no new tool. See `tools`.

mod edits;
mod game;
mod look;
mod overview;
mod play;
mod protocol;
mod states;
mod tiles;
mod tools;
mod values;
mod when;

#[cfg(test)]
pub use tools::call;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use crate::settings::Settings;

/// Where to find the project if a tool is not given one.
pub struct Home {
    /// The project itself, or where the AI app started the server.
    pub folder: PathBuf,
    /// The projects that were opened in the editor, the last one first. One of
    /// them is used if there is no project in the folder.
    pub recent: fn() -> Vec<PathBuf>,
}

impl Home {
    fn new(project: Option<&Path>) -> Home {
        match project {
            // Whoever names a project does not want another one.
            Some(project) => Home { folder: project.to_owned(), recent: Vec::new },
            None => Home { folder: PathBuf::from("."), recent: || Settings::load().recent },
        }
    }
}

/// Answers an AI until it closes the connection.
///
/// # Errors
///
/// If the connection breaks.
pub fn serve(project: Option<&Path>) -> Result<(), String> {
    let home = Home::new(project);
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|error| error.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = protocol::answer(&line, &home) {
            // The text of JSON never contains a line break, which ends a message.
            writeln!(output, "{answer}")
                .and_then(|()| output.flush())
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
