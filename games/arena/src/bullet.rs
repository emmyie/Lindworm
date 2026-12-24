use lindworm::prelude::*;

use crate::{World, chaser, effects};

const SPEED: Fx = fx!(22);
const COLOR: Color = Color::hex(0xFFE08A);

/// Flies on until it hits something. The player adds these while the game runs.
#[derive(Component)]
pub struct Bullet {
    /// Seconds until it is gone.
    #[default(1)]
    pub time_left: Fx,
}

pub fn fire(world: &mut World, position: Vec2, angle: Angle) {
    let id = world.objects.add("Bullet");
    let size = vec2!(0.3, 0.3);
    world.bullet.set(id, Bullet::default());
    world.place.set(id, Place::at(position));
    world
        .shape
        .set(id, Shape { form: Form::Round, size, color: COLOR, order: 4, ..Shape::default() });
    // It notices what it hits, but does not push it.
    world
        .collider
        .set(id, Collider { form: Form::Round, size, solid: false, ..Collider::default() });
    let velocity = angle.direction() * SPEED;
    world.body.set(id, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
}

pub fn update(world: &mut World) {
    for id in world.bullet.ids() {
        world.bullet[id].time_left -= STEP;
        let is_target = |other: &EntityId| !world.player.has(*other) && !world.bullet.has(*other);
        let hit = world.touches.of(id).map(|touch| touch.other).find(is_target);
        if let Some(other) = hit.filter(|other| world.chaser.has(*other)) {
            let direction = world.body[id].velocity.normalized_or(Vec2::ZERO);
            chaser::hit(world, other, direction);
        }
        if hit.is_some() || world.bullet[id].time_left <= Fx::ZERO {
            let position = world.place[id].position;
            effects::burst(world, position, COLOR, 3, fx!(6));
            world.objects.remove(id);
        }
    }
}
