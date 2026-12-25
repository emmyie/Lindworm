//! The menus are the scenes `title`, `pause` and `settings`, and their buttons do most of it
//! by themselves. This is what they cannot know.

use lindworm::prelude::*;

use crate::World;

/// Goes on while the game is paused, so that the keys to go back are not for a new menu.
pub fn update(world: &mut World) {
    if world.keys.pressed("pause") && !is_open(world) && !world.player.ids().is_empty() {
        world.add_scene("pause", Vec2::ZERO);
    }
}

/// Whether there is something to choose.
fn is_open(world: &World) -> bool {
    world.overlay.iter().any(|(_, overlay)| overlay.chosen.is_some())
}

/// A fight has a crosshair, unless it is played with a controller. Menus have the arrow
/// that every program has.
pub fn show_pointer(world: &mut World) {
    let player = world.player.iter().next().map(|(_, player)| player);
    let pointer = match player.filter(|_| !is_open(world)) {
        None => Pointer::Arrow,
        Some(player) if player.uses_stick => Pointer::Hidden,
        Some(_) => Pointer::Crosshair,
    };
    world.keys.show_pointer(pointer);
}
