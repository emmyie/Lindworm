use lindworm::prelude::*;

use crate::{World, waves};

/// Lights up once the waves are survived. Then it takes the player to another level.
#[derive(Component)]
pub struct Portal {
    /// The level behind it. Every arena sets its own.
    pub leads_to: SceneFile,
}

pub fn update(world: &mut World) {
    if !waves::are_survived(world) {
        return;
    }
    for id in world.portal.ids() {
        world.animation[id].play("open");
        if world.touches.of(id).any(|touch| world.player.has(touch.other)) {
            world.open_level(world.portal[id].leads_to.clone());
        }
    }
}
