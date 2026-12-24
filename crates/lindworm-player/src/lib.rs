//! Shows a game and lets people play it. The editor and exported games share
//! this, so that a game looks and feels the same in both.

mod input;
mod paint;
mod play;

pub use input::held_buttons;
pub use paint::{Fit, NORMAL_RATIO, between, paint};
pub use play::{LONGEST_CATCH_UP, new_seed, play};
