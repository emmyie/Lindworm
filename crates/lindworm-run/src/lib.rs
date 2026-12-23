//! Runs games without a window: recordings, crash reports and determinism
//! checks. Nothing in here is part of the game rules.
//!
//! `games/arena/tests/determinism.rs` shows the checks in use.

mod checks;
mod crash;
mod history;
mod replay;

pub use checks::{RunError, check_independent, check_rollback, compare, play};
pub use crash::{Crash, running_system, step_or_crash};
pub use history::History;
pub use replay::{ParseError, Replay};
