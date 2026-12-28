//! Runs games without a window: recordings, going back in time, crash reports,
//! determinism checks and random play. Nothing in here is part of the game rules.
//!
//! `games/arena/src/tests.rs` shows the checks in use.

mod checks;
mod crash;
mod explore;
mod failure;
mod history;
mod parts;
pub mod peers;
mod recording;
mod run_file;
mod shorten;
mod stored;

pub use checks::{RunError, check_independent, check_rebuild, check_rollback, compare, play};
pub use crash::{Crash, message_of, step_and_watch, step_or_crash};
pub use explore::{Explored, explore};
pub use failure::Failure;
pub use history::History;
pub use parts::{PartLists, part_hashes};
pub use recording::Recording;
pub use run_file::{ENGINE_VERSION, RunFile};
pub use shorten::{shorten, shorten_while};
pub use stored::{check_stored_hashes, hashes_to_store};
