//! Plays sounds. A browser does that by itself. For all other systems,
//! `lindworm-sound` mixes them, and they only take over the result.

#[cfg(not(target_family = "wasm"))]
mod mixed;
#[cfg(target_family = "wasm")]
mod web;

pub use lindworm_sound::{Effects, Start, Tone};
#[cfg(not(target_family = "wasm"))]
pub use mixed::{Sound, Speakers, read};
#[cfg(target_family = "wasm")]
pub use web::{Sound, Speakers, read};
