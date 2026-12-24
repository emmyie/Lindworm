//! Shows a game and lets people play it. The editor and exported games share
//! this, so that a game looks and feels the same in both.

mod input;
mod paint;
mod pictures;
mod play;

pub use input::{Choosing, KeyReader};
pub use paint::{Fit, NORMAL_RATIO, between, paint};
pub use pictures::{Pictures, TOO_MANY};
pub use play::{LONGEST_CATCH_UP, new_seed, play};
