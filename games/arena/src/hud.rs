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
            add_to_screen(world, "parts/hud");
        }
        Some(id) if !is_needed => world.objects.remove(*id),
        _ => {}
    }
}

/// Adds a scene inside of the camera. It then stays where it is on the screen, and also
/// when another level is opened.
pub fn add_to_screen(world: &mut World, scene: &str) -> EntityId {
    let camera = world.camera.ids().first().copied();
    let id = world.add_scene(scene, Vec2::ZERO);
    if let Some(object) = world.objects.get_mut(id) {
        object.parent = camera;
    }
    id
}
