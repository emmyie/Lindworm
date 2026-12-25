//! Runs games without a window: recordings, going back in time, crash reports and
//! determinism checks. Nothing in here is part of the game rules.
//!
//! `games/arena/src/tests.rs` shows the checks in use.

mod checks;
mod crash;
mod history;
pub mod peers;
mod recording;
mod stored;

pub use checks::{
    RunError, check_independent, check_rebuild, check_rollback, compare, part_hashes, play,
};
pub use crash::{Crash, message_of, step_or_crash};
pub use history::History;
pub use recording::Recording;
pub use stored::{check_stored_hashes, hashes_to_store};
