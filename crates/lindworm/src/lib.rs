//! Everything a game made with the Lindworm editor needs.
//!
//! Start with [`project!`], which explains how a game is put together, and with
//! [`Component`]. The rules of a game must follow `docs/DETERMINISM.md`, so that
//! every run can be repeated.

#[cfg(feature = "window")]
#[doc(hidden)]
pub use lindworm_derive::pictures;
pub use lindworm_link::serve;
#[cfg(feature = "window")]
pub use lindworm_player::play;
pub use lindworm_world::*;

/// Runs a game. In the editor, the editor controls it and gives it the scene. A
/// game that was exported plays the scene in a window of its own.
///
/// Give it the world, and the path from this file to the scene.
#[cfg(feature = "window")]
#[macro_export]
macro_rules! run {
    ($world:ty, $scene:literal) => {
        $crate::play::<$world>(env!("CARGO_PKG_NAME"), include_str!($scene), $crate::pictures!())
    };
}

/// Runs a game. In the editor, the editor controls it and gives it the scene. A
/// game that was exported plays the scene in a window of its own.
///
/// Give it the world, and the path from this file to the scene.
// The scene is left out here. Otherwise every change of it would build the game
// again.
#[cfg(not(feature = "window"))]
#[macro_export]
macro_rules! run {
    ($world:ty, $scene:literal) => {
        $crate::serve::<$world>()
    };
}

/// For tests of your own rules: record a run, repeat it, and check that it always
/// ends the same way.
pub mod testing {
    pub use lindworm_run::{
        Crash, Recording, RunError, check_independent, check_rollback, compare, play,
    };
}

/// What the code of a component usually needs. Import all of it.
pub mod prelude {
    pub use lindworm_world::{
        Angle, Animation, Body, Button, Camera, Choice, Collider, Color, Component, EntityId, Form,
        Fx, Hinge, Pad, Place, Project, STEP, Shape, Sprite, Text, Touch, Vec2, fx, vec2,
    };
}
