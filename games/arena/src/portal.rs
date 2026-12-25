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
        world.sprite[id].glow = fx!(0.5);
        world.particles[id].on = true;
        if !world.sound.has(id) {
            // It hums from where it is, for as long as it is there.
            let (play, reach) = (Play::Loop, fx!(30));
            let hum = Sound { play, reach, volume: fx!(0.3), ..Sound::of("portal.ogg") };
            world.sound.set(id, hum);
        }
        if world.touches.of(id).any(|touch| world.player.has(touch.other)) {
            world.open_level_with(world.portal[id].leads_to.clone(), "parts/circle");
        }
    }
}
