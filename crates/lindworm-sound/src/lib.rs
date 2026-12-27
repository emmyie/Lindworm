//! Reads WAV and OGG files, and mixes them into what a loudspeaker plays. Nothing
//! here knows about games, or how a system is told to play something.

#![forbid(unsafe_code)]

mod clip;
mod effects;
mod mixer;
mod vorbis;
mod wav;

pub use clip::Clip;
pub use effects::{Effects, Hall};
pub use mixer::{Mixer, RATE, Start, Tone};
