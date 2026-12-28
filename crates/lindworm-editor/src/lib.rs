//! The editor: a scene, code and a running game in one window.
//!
//! `workspace` holds everything about the open project, `actions` lists
//! everything the user can do, and `view` draws it. The game runs in its own
//! process, see `run`.

mod actions;
mod advice;
mod app;
mod assets;
mod behind;
mod browse;
mod brush;
mod checks;
mod code;
mod command;
mod commands;
mod effects;
mod filing;
mod findings;
mod fonts;
mod game_settings;
mod import;
mod job;
mod keys;
mod languages;
mod layout;
mod lock;
mod marks;
mod mcp;
mod memory;
mod motions;
mod names;
mod outline;
mod own;
mod pictures;
mod plugins;
mod program;
mod programs;
mod progress;
mod project;
mod ready;
mod run;
mod runs;
mod safety;
mod scenes;
mod settings;
mod sheets;
mod sounds;
mod speed;
mod stage;
mod stats;
mod tables;
#[cfg(test)]
mod tests;
mod themes;
#[cfg(test)]
mod trial;
mod upgrade;
mod used;
mod values;
mod view;
mod workspace;

pub use program::{run, run_with};
