//! Everything a game made with the Lindworm editor needs.
//!
//! Start with [`project!`], which explains how a game is put together, and with
//! [`Component`]. The rules of a game must follow `docs/DETERMINISM.md`, so that
//! every run can be repeated.

#[doc(hidden)]
pub use lindworm_derive::{
    actions, animations, fonts, game_settings, languages, pictures, scenes, sounds, tables,
};
pub use lindworm_link::{RegionFiles, serve};
#[cfg(feature = "window")]
pub use lindworm_player::play;
pub use lindworm_run::{ENGINE_VERSION, RunFile};
pub use lindworm_world::*;

/// Everything a game starts from, as a `Result<Scene, String>`: the main scene, all
/// others in the folder `scenes`, the animations of the pictures, the tables of data, the
/// other languages, the actions of the player, and the settings of the game. Give it the path
/// from this file to the main scene.
#[macro_export]
macro_rules! start_scene {
    ($scene:literal) => {
        $crate::Scene::gather(include_str!($scene), $crate::scenes!(), $crate::animations!())
            .and_then(|scene| scene.with_tables($crate::tables!()))
            .and_then(|scene| scene.with_languages($crate::languages!()))
            .and_then(|scene| scene.with_actions($crate::actions!()))
            .and_then(|scene| scene.with_game_settings($crate::game_settings!()))
            .and_then($crate::with_land)
    };
}

/// Gives a game the regions of its levels from the files of its project, where
/// [`start_scene!`] is used by the tests of a game, or by a game that `cargo run` started.
///
/// # Errors
///
/// If the folder `scenes` cannot be read.
#[doc(hidden)]
pub fn with_land(mut scene: Scene) -> Result<Scene, String> {
    // Cargo says where the project is while it runs a game or its tests.
    let project = std::env::var_os("CARGO_MANIFEST_DIR");
    if let Some(project) = project.filter(|_| scene.has_regions() && scene.land.is_none()) {
        let scenes = std::path::Path::new(&project).join("scenes");
        let land = RegionFiles::folder(&scenes).map_err(|error| format!("scenes: {error}"))?;
        land.give_to(&mut scene);
    }
    Ok(scene)
}

// The same for an export. It is documented below, which is what code hints show.
#[cfg(feature = "window")]
#[macro_export]
macro_rules! run {
    ($world:ty, $scene:literal) => {
        $crate::play::<$world>(
            env!("CARGO_PKG_NAME"),
            $crate::start_scene!($scene).inspect($crate::testing::warn_in_cargo::<$world>),
            $crate::pictures!(),
            $crate::sounds!(),
            $crate::fonts!(),
        )
    };
}

/// Runs a game. In the editor, the editor controls it and gives it the scenes. A
/// game that was exported plays them in a window of its own.
///
/// Give it the world, and the path from this file to the main scene.
// The scenes are left out here. Otherwise every change of them would build the game
// again.
#[cfg(not(feature = "window"))]
#[macro_export]
macro_rules! run {
    ($world:ty, $scene:literal) => {
        $crate::serve::<$world>()
    };
}

pub mod testing;

/// What the code of a component usually needs. Import all of it.
pub mod prelude {
    pub use lindworm_world::{
        Acoustics, Align, Angle, Animation, AtEnd, Backdrop, Bar, Body, Button, Camera, Cell,
        Choice, Collider, Color, Component, Drawing, Ease, Effects, EntityId, Entry, Far, Follower,
        FontFile, Form, Frames, Fx, Hinge, Hit, Layer, Layers, Lifetime, Line, NewLand, Others,
        Overlay, Pad, Pads, Pages, Paint, Particles, Patch, Path, Pathfinder, Picker, Pin, Place,
        Play, Plays, Pointer, Points, Project, PushButton, Rail, Rope, Route, RouteEnd, Row, RowOf,
        Rows, STEP, SceneFile, Seeded, Shape, Slider, Sound, SoundFile, Sprite, Stack,
        TICKS_PER_SECOND, Text, Tile, Tiles, Timer, Touch, Track, Trail, Transition, Tween, Vec2,
        Vertical, WhenFar, fx, vec2, with_values,
    };
}
