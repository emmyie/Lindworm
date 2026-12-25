//! The settings that only this game has. The scene `settings` changes them.

use lindworm::prelude::*;

use crate::World;

/// How much the camera shakes, from 0 to 1.
pub fn shake(world: &World) -> Fx {
    world.settings.get("shake").unwrap_or(Fx::ONE)
}

/// How quickly the player turns to where the stick points. With 1, at once.
pub fn stick_speed(world: &World) -> Fx {
    world.settings.get("stick_speed").unwrap_or(Fx::ONE)
}
