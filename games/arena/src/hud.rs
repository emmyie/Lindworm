use lindworm::prelude::*;

use crate::World;

/// Health, waves and kills at the upper edge of the screen.
#[derive(Component)]
pub struct Hud;

/// It is there as long as an arena is open.
pub fn update(world: &mut World) {
    let is_needed = !world.waves.ids().is_empty();
    if is_needed {
        if world.hud.ids().is_empty() {
            world.add_scene("parts/hud", Vec2::ZERO);
        }
    } else {
        for id in world.hud.ids() {
            world.objects.remove(id);
        }
    }
}
