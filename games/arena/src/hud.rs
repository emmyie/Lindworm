use lindworm::prelude::*;

use crate::World;

/// Health, waves and kills at the upper edge of the screen.
#[derive(Component)]
pub struct Hud;

/// It is there as long as an arena is open.
pub fn update(world: &mut World) {
    let is_needed = !world.waves.ids().is_empty();
    match world.hud.ids().first() {
        None if is_needed => {
            world.add_scene("parts/hud", Vec2::ZERO);
        }
        Some(id) if !is_needed => world.objects.remove(*id),
        _ => {}
    }
}
