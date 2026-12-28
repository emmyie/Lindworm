//! Shows a game, plays its sounds and lets people play it. The editor and exported games share
//! this, so that a game looks and feels the same in both.

mod charts;
mod clock;
// A development export measures and shows what the game takes, and no other one does.
#[cfg_attr(feature = "dev", path = "dev.rs")]
#[cfg_attr(not(feature = "dev"), path = "no_dev.rs")]
mod dev;
mod fields;
mod fonts;
mod hands;
mod helper;
mod icon;
mod input;
mod paint;
mod pictures;
mod play;
mod pointer;
mod seats;
mod sounds;
mod turn;

pub use clock::LONGEST_CATCH_UP;
pub use fonts::{Fonts, Media};
pub use icon::{icon_file, icon_of};
pub use input::{Choosing, KeyReader};
pub use paint::{Blend, Fit, NORMAL_RATIO, between, fill_layers, paint, paint_kept};
pub use pictures::{LARGEST_SIDE, Pictures, Seen, TileLook};
pub use play::{new_seed, play};
pub use pointer::{hold_mouse, paint_crosshair};
pub use sounds::SoundPlayer;
