//! Shows a game, plays its sounds and lets people play it. The editor and exported games share
//! this, so that a game looks and feels the same in both.

mod charts;
// A development export measures and shows what the game takes, and no other one does.
#[cfg_attr(feature = "dev", path = "dev.rs")]
#[cfg_attr(not(feature = "dev"), path = "no_dev.rs")]
mod dev;
mod fonts;
mod hands;
mod icon;
mod input;
mod paint;
mod pictures;
mod play;
mod pointer;
mod seats;
mod sounds;

pub use fonts::{Fonts, Media};
pub use icon::{icon_file, icon_of};
pub use input::{Choosing, KeyReader};
pub use paint::{Fit, NORMAL_RATIO, between, layers, paint};
pub use pictures::{LARGEST_SIDE, Pictures, Seen, TileLook};
pub use play::{LONGEST_CATCH_UP, new_seed, play};
pub use pointer::{hold_mouse, paint_crosshair};
pub use sounds::SoundPlayer;
