use lindworm::prelude::*;

use crate::World;

/// The title screen. The game starts from here, and the player can choose another key
/// to shoot with.
#[derive(Component)]
pub struct Title {
    /// The level that the game starts with.
    pub leads_to: SceneFile,
}

pub fn update(world: &mut World) {
    if world.title.ids().is_empty() {
        return;
    }
    if world.keys.pressed("change_shoot") {
        world.keys.ask_for_key("shoot");
    }
    if !world.keys.pressed("start") {
        return;
    }
    for id in world.title.ids() {
        world.open_level(world.title[id].leads_to.clone());
    }
}
