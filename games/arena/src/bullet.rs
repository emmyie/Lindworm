use lindworm::prelude::*;

use crate::{World, chaser, spark};

const COLOR: Color = Color::hex(0xFFE08A);

/// Flies on until it hits something, or until its lifetime is over. The player adds
/// these while the game runs.
#[derive(Component)]
pub struct Bullet {
    /// Units per second.
    #[default(22)]
    #[range(1..=60)]
    pub speed: Fx,
}

pub fn fire(world: &mut World, position: Vec2, angle: Angle) {
    let id = world.add_scene("parts/bullet", position);
    world.body[id].velocity = angle.direction() * world.bullet[id].speed;
    // Never quite the same, because it is heard so often.
    world.sounds.play(Sound { volume: fx!(0.35), vary: fx!(0.06), ..Sound::of("shoot.wav") });
}

pub fn update(world: &mut World) {
    for id in world.bullet.ids() {
        // It flies over what does not stop anything, such as the portal.
        let is_target = |other: &EntityId| {
            !world.player.has(*other) && world.collider.get(*other).is_none_or(|it| it.solid)
        };
        let hit = world.touches.of(id).map(|touch| touch.other).find(is_target);
        if let Some(other) = hit.filter(|other| world.chaser.has(*other)) {
            let direction = world.body[id].velocity.normalized_or(Vec2::ZERO);
            chaser::hit(world, other, direction);
        }
        if hit.is_some() {
            let position = world.place[id].position;
            spark::burst(world, position, COLOR, 3, fx!(6));
            world.objects.remove(id);
        }
    }
}
