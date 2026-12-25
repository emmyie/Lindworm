//! Checks for games whose players only send their inputs to each other, guess what is
//! missing, and go back when a guess was wrong. They ask whether everyone still ends
//! with the same state as a run that knew all inputs from the start.
//!
//! This is not networking: the connection is simulated, and no game runs any of it.
//! [`check_peers`] plays a run with one computer for each player, over a connection that
//! is as bad as [`Conditions`] say. [`check_wrong_guesses`] needs only one player, and
//! goes back again and again after guesses that are wrong on purpose.

use std::fmt;

mod link;
mod meeting;
mod peer;
mod rewind;
#[cfg(test)]
mod tests;

pub use link::Conditions;
pub use meeting::{Seen, check_peers};
pub use rewind::check_wrong_guesses;

/// Where a check with guesses found something wrong, and what. `{}` and `{:?}` both
/// give the whole sentence, so that `unwrap` in a test shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct GuessError {
    /// Which computer was wrong or noticed it. [`check_wrong_guesses`] has only one,
    /// and leaves this empty.
    pub peer: Option<usize>,
    /// How many ticks had been done in the first state that was wrong, or the tick in
    /// which the rules stopped.
    pub tick: u32,
    message: String,
}

impl fmt::Display for GuessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl fmt::Debug for GuessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GuessError {}
