use lindworm::prelude::*;

use crate::{World, effects};

const COLOR: Color = Color::hex(0xFF5D5D);
const KNOCKBACK: Fx = fx!(9);
/// Seconds that it cannot steer after a hit.
const STUN: Fx = fx!(0.1);

/// Runs after the player, and around walls. The waves add these while the game
/// runs.
#[derive(Component)]
pub struct Chaser {
    /// Units per second.
    #[default(5)]
    #[range(0..=20)]
    pub speed: Fx,
    /// How quickly it reaches that speed. Low values make wide turns.
    #[default(5)]
    #[range(1..=60)]
    pub grip: Fx,
    /// How many hits it can take.
    #[default(2)]
    pub health: i32,
    /// Seconds until it can steer again.
    #[hidden]
    pub stunned: Fx,
    /// Which way around a wall it goes: 1 is left, -1 is right, and 0 is for when
    /// no wall is in the way.
    #[hidden]
    pub detour: i32,
}

pub fn appear(world: &mut World, position: Vec2, speed: Fx) {
    let id = world.objects.add("Chaser");
    let size = vec2!(0.9, 0.9);
    world.chaser.set(id, Chaser { speed, ..Chaser::default() });
    world.place.set(id, Place::at(position));
    world.shape.set(
        id,
        Shape {
            form: Form::Round,
            size,
            color: Color::hex(0x1B2030),
            border: fx!(0.24),
            border_color: COLOR,
            order: 2,
            ..Shape::default()
        },
    );
    let collider = Collider { form: Form::Round, size, friction: Fx::ZERO, ..Collider::default() };
    world.collider.set(id, collider);
    let body = Body { weight: fx!(0.5), gravity: Fx::ZERO, upright: true, ..Body::default() };
    world.body.set(id, body);
}

pub fn update(world: &mut World) {
    let target = world.player.ids().first().map(|player| world.place[*player].position);
    for (id, chaser) in world.chaser.iter_mut() {
        chaser.stunned -= if chaser.stunned > Fx::ZERO { STEP } else { Fx::ZERO };
        let is_stunned = chaser.stunned > Fx::ZERO;
        let color = if is_stunned { Color::WHITE } else { COLOR };
        world.shape[id].border_color = color;

        let way = match target {
            Some(target) if !is_stunned => target - world.place[id].position,
            _ => Vec2::ZERO,
        };
        let mut way = way.normalized_or(Vec2::ZERO);
        let mut touches = world.touches.of(id);
        let wall =
            touches.find(|touch| !world.body.has(touch.other) && touch.away.dot(way) < Fx::ZERO);
        if let Some(wall) = wall {
            let left = wall.away.turned_by(Angle::degrees(-90));
            if chaser.detour == 0 {
                chaser.detour = if left.dot(way) < Fx::ZERO { -1 } else { 1 };
            }
            // It leans on the wall, to notice where the wall ends.
            way = left * Fx::int(chaser.detour) - wall.away * fx!(0.2);
        } else {
            chaser.detour = 0;
        }
        let wanted = way * chaser.speed;
        let velocity = &mut world.body[id].velocity;
        *velocity += (wanted - *velocity) * (chaser.grip * STEP);
    }
}

/// Something hit it, coming from the other side of `direction`.
pub fn hit(world: &mut World, id: EntityId, direction: Vec2) {
    let chaser = &mut world.chaser[id];
    if chaser.health <= 0 {
        // Two bullets hit it in the same tick.
        return;
    }
    chaser.health -= 1;
    chaser.stunned = STUN;
    let is_gone = chaser.health == 0;
    world.body[id].velocity += direction * KNOCKBACK;
    if is_gone {
        for (_, waves) in world.waves.iter_mut() {
            waves.kills += 1;
        }
        let position = world.place[id].position;
        effects::burst(world, position, COLOR, 14, fx!(13));
        world.objects.remove(id);
    }
}
