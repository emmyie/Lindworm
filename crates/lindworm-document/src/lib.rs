//! A scene while it is edited.
//!
//! Nothing changes the scene but [`Change`]s, and applying one gives the change
//! that undoes it. Undo, redo and the mark for unsaved work need nothing else.
//!
//! This crate knows neither the components of the game nor how anything looks.

mod change;
mod copying;
mod document;
mod file;

pub use change::Change;
pub use document::{Document, NextStep};
pub use file::{Damaged, SaveError, SceneFile, sheet_file};
