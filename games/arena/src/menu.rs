//! The menus are the scenes `title`, `pause` and `settings`, and their buttons do most of it
//! by themselves. This is what they cannot know.

use lindworm::prelude::*;

use crate::World;

/// Goes on while the game is paused, so that the keys to go back are not for a new menu.
pub fn update(world: &mut World) {
    if is_open(world) || world.player.ids().is_empty() {
        return;
    }
    let is_missed = wait_for_lost_controllers(world);
    if is_missed || world.keys.pressed("pause") {
        world.add_scene("pause", Vec2::ZERO);
    }
}

/// Returns whether a controller was just unplugged. If the other player goes on without it,
/// whoever had it leaves.
fn wait_for_lost_controllers(world: &mut World) -> bool {
    let mut is_missed = false;
    for (_, player) in world.player.iter_mut() {
        let is_lost = world.keys.is_lost(player.number);
        if is_lost && player.is_missed {
            world.keys.send_away(player.number);
        }
        is_missed |= is_lost && !player.is_missed;
        player.is_missed = is_lost;
    }
    is_missed
}

/// Whether there is something to choose.
fn is_open(world: &World) -> bool {
    world.overlay.iter().any(|(_, overlay)| overlay.chosen.is_some())
}

/// A fight has a crosshair, unless it is played with a controller. Menus have the arrow
/// that every program has.
pub fn show_pointer(world: &mut World) {
    let has_mouse = world.player.iter().any(|(_, player)| !player.uses_stick);
    let pointer = if is_open(world) || world.player.ids().is_empty() {
        Pointer::Arrow
    } else if has_mouse {
        Pointer::Crosshair
    } else {
        Pointer::Hidden
    };
    world.keys.show_pointer(pointer);
}
