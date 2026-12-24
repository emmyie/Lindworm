use lindworm::prelude::*;

use crate::{World, waves};

const LIGHT: Color = Color::hex(0xA78BFA);
const RIM: Color = Color::hex(0xEDE7FF);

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
        world.shape[id].color = LIGHT;
        world.shape[id].border_color = RIM;
        if world.touches.of(id).any(|touch| world.player.has(touch.other)) {
            world.open_level(world.portal[id].leads_to.clone());
        }
    }
}
