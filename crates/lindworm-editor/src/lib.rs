//! The editor: a scene, code and a running game in one window.
//!
//! `workspace` holds everything about the open project, `actions` lists
//! everything the user can do, and `view` draws it. The game runs in its own
//! process, see `run`.

mod actions;
mod app;
mod assets;
mod browse;
mod brush;
mod checks;
mod code;
mod command;
mod filing;
mod findings;
mod fonts;
mod keys;
mod layout;
mod lock;
mod marks;
mod mcp;
mod names;
mod outline;
mod pictures;
mod programs;
mod progress;
mod project;
mod run;
mod runs;
mod safety;
mod scenes;
mod settings;
mod sheets;
mod sounds;
mod stage;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trial;
mod upgrade;
mod used;
mod view;
mod workspace;

pub use app::Editor;
pub use command::{export, print_licenses, set_up};
pub use mcp::serve as serve_ai;
