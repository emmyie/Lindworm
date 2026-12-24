use lindworm::Table;
use lindworm::prelude::*;

use crate::{World, spark};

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
    /// Runs until it can steer again.
    #[hidden]
    pub stunned: Timer,
}

pub fn update(world: &mut World) {
    let shows_ways = world.game.iter().any(|(_, game)| game.shows_ways);
    let target = world.player.ids().first().map(|id| world.objects.place(&world.place, *id));
    for (id, chaser) in world.chaser.iter_mut() {
        chaser.stunned.run();
        let is_stunned = chaser.stunned.is_running();
        world.animation[id].play(if is_stunned { "hurt" } else { "hop" });
        // The picture looks to the right.
        let across = world.body[id].velocity.x;
        if across.abs() > fx!(0.5) {
            world.sprite[id].flip = across < Fx::ZERO;
        }

        let way = match &target {
            Some(target) if !is_stunned => target.position - world.place[id].position,
            _ => Vec2::ZERO,
        };
        let mut way = way.normalized_or(Vec2::ZERO);
        let mut touches = world.touches.of(id);
        let wall = touches.find(|touch| {
            is_wall(&world.collider, &world.body, touch.other) && touch.away.dot(way) < Fx::ZERO
        });
        if let Some(wall) = wall {
            // All of them go around in the same direction, so that two never meet
            // head-on and block each other. They lean on the wall, to notice where
            // it ends.
            way = wall.away.turned_by(Angle::degrees(90)) - wall.away * fx!(0.2);
        }
        if shows_ways {
            let position = world.place[id].position;
            world.debug.line(position, position + way * fx!(2), COLOR);
        }
        let wanted = way * chaser.speed;
        let velocity = &mut world.body[id].velocity;
        *velocity += (wanted - *velocity) * (chaser.grip * STEP);
    }
}

/// Whether it stops things and never moves. What touched something may be gone by
/// now, and is no wall then.
pub fn is_wall(colliders: &Table<Collider>, bodies: &Table<Body>, id: EntityId) -> bool {
    colliders.get(id).is_some_and(|collider| collider.solid) && !bodies.has(id)
}

/// A bullet hit it, flying in `direction`.
pub fn hit(world: &mut World, id: EntityId, direction: Vec2) {
    let chaser = &mut world.chaser[id];
    if chaser.health <= 0 {
        // Two bullets hit it in the same tick.
        return;
    }
    chaser.health -= 1;
    chaser.stunned.start(STUN);
    let is_gone = chaser.health == 0;
    world.body[id].velocity += direction * KNOCKBACK;
    let position = world.place[id].position;
    if is_gone {
        for (_, game) in world.game.iter_mut() {
            game.kills += 1;
        }
        spark::burst(world, position, COLOR, 14, fx!(13));
        // The cloud has a sound of its own.
        world.add_scene("parts/puff", position);
        world.objects.remove(id);
    } else {
        let sound = Sound { volume: fx!(0.6), vary: fx!(0.1), ..Sound::of("hit.wav") };
        world.sounds.play_at(sound, position);
    }
}
