use lindworm::prelude::*;

use crate::World;

/// The title screen. The game starts from here.
#[derive(Component)]
pub struct Title {
    /// The level that the game starts with.
    pub leads_to: SceneFile,
}

pub fn play(world: &mut World) {
    world.sounds.play("start.wav");
    for id in world.title.ids() {
        world.open_level(world.title[id].leads_to.clone());
    }
}
