//! The scenes of a game while they are edited.
//!
//! Nothing changes a scene but [`Change`]s, and applying one gives the change
//! that undoes it. Undo, redo and the mark for unsaved work need nothing else.
//!
//! This crate knows neither the components of the game nor how anything looks.

mod cache;
mod change;
mod copying;
mod document;
mod file;
mod patch;
mod piece;
mod places;
mod regions;
mod words;

pub use change::Change;
pub use document::{Document, NextStep};
pub use file::{
    Damaged, Files, Paths, SaveError, language_file, scene_file, sheet_file, table_file, write_file,
};
