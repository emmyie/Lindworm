//! Runs games without a window: recordings, going back in time, crash reports and
//! determinism checks. Nothing in here is part of the game rules.
//!
//! `games/arena/src/tests.rs` shows the checks in use.

mod checks;
mod crash;
mod history;
pub mod peers;
mod recording;

pub use checks::{RunError, check_independent, check_rollback, compare, play};
pub use crash::{Crash, message_of, step_or_crash};
pub use history::History;
pub use recording::Recording;
