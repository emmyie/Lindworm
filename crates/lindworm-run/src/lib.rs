//! Runs games without a window: recordings, going back in time, crash reports,
//! determinism checks and random play. Nothing in here is part of the game rules.
//!
//! `games/arena/src/tests.rs` shows the checks in use.

mod checks;
mod crash;
mod explore;
mod failure;
mod history;
mod recording;
mod shorten;

pub use checks::{RunError, check_independent, check_rollback, compare, play};
pub use crash::{Crash, message_of, step_or_crash};
pub use explore::{Explored, explore};
pub use failure::Failure;
pub use history::History;
pub use recording::Recording;
pub use shorten::{shorten, shorten_while};
