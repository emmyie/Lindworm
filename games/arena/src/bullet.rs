use lindworm::prelude::*;

use crate::{World, chaser, spark};

/// Flies on until it hits something. The player adds these while the game runs.
#[derive(Component)]
pub struct Bullet {
    /// Units per second.
    #[default(22)]
    #[range(1..=60)]
    pub speed: Fx,
    /// Seconds until it is gone.
    #[default(1)]
    pub time_left: Fx,
}

pub fn fire(world: &mut World, position: Vec2, angle: Angle) {
    let id = world.add_scene("parts/bullet", position);
    world.body[id].velocity = angle.direction() * world.bullet[id].speed;
}

pub fn update(world: &mut World) {
    for id in world.bullet.ids() {
        world.bullet[id].time_left -= STEP;
        // It flies over what does not stop anything, such as the portal.
        let is_target =
            |other: &EntityId| !world.player.has(*other) && world.collider[*other].solid;
        let hit = world.touches.of(id).map(|touch| touch.other).find(is_target);
        if let Some(other) = hit.filter(|other| world.chaser.has(*other)) {
            let direction = world.body[id].velocity.normalized_or(Vec2::ZERO);
            chaser::hit(world, other, direction);
        }
        if hit.is_some() || world.bullet[id].time_left <= Fx::ZERO {
            let position = world.place[id].position;
            let color = world.shape[id].color;
            spark::burst(world, position, color, 3, fx!(6));
            world.objects.remove(id);
        }
    }
}
