//! Connects the editor with a game that runs in its own process.
//!
//! The game calls [`serve`] and does nothing on its own. The editor starts it as
//! a [`GameProcess`], sends [`ToGame`] messages and gets [`FromGame`] messages
//! back. A game that crashes or hangs therefore never stops the editor.
//!
//! The game keeps the whole run, so that every tick can be shown again. The
//! editor keeps the scene and the inputs, which is enough to repeat the run
//! after the game was built anew.

mod block;
mod clock;
mod describe;
mod framing;
mod hashes;
mod land;
mod listed;
mod maps;
mod message;
mod process;
mod serve;

pub use describe::{
    describe, describe_tables, exact_point, number, picture, picture_from, point, radians,
    settings, soundscape, swarm, wish,
};
pub use hashes::{Hashes, TableHashes};
pub use land::{RegionFiles, file_of, pack, region_files};
pub use message::{
    BendInfo, BrokenCheck, ComponentInfo, CrashInfo, Dot, Drawn, DrawnLook, Effects, FieldInfo,
    FieldKind, FieldTrace, FrameInfo, FromGame, Going, Heard, Inputs, IssueInfo, KeyInfo, MapInfo,
    Mark, MarkForm, Moment, Named, ObjectInfo, PointerInfo, Rows, RuleTimes, Scenery, SettingsInfo,
    Soundscape, SwapInfo, Swarm, TileChunk, ToGame, Traces, Value, ValueName, Watched, Whose,
    WishInfo, Words, Work,
};
pub use process::{GameProcess, Received, hide_console};
pub use serve::serve;
