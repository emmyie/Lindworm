use lindworm::prelude::*;

use crate::{World, bullet, ending, game, shake, spark};

/// Walks, aims with the mouse or a stick, and shoots.
#[derive(Component)]
pub struct Player {
    /// Units per second.
    #[default(8)]
    #[range(0..=20)]
    pub speed: Fx,
    /// How quickly it reaches that speed. Low values feel heavy.
    #[default(15)]
    #[range(1..=60)]
    pub grip: Fx,
    /// Seconds between two shots.
    #[default(0.15)]
    #[range(0.05..=1)]
    pub reload: Fx,
    /// Seconds after a hit during which nothing can hurt it.
    #[default(1)]
    #[range(0..=5)]
    pub safe_time: Fx,
    /// Seconds until the next shot.
    #[hidden]
    pub loading: Fx,
    /// Seconds until it can be hurt again.
    #[hidden]
    pub safe: Fx,
    /// Whether it was aimed with a stick last, and not with the mouse.
    #[hidden]
    pub uses_stick: bool,
}

pub fn walk(world: &mut World) {
    let direction = world.keys.direction_of("move");
    for (id, player) in world.player.iter() {
        let velocity = &mut world.body[id].velocity;
        *velocity += (direction * player.speed - *velocity) * (player.grip * STEP);
        let is_walking = direction != Vec2::ZERO;
        world.animation[id].play(if is_walking { "walk" } else { "stand" });
    }
}

pub fn aim(world: &mut World) {
    let stick = world.keys.direction_of("aim");
    let mouse = world.mouse();
    let has_mouse_moved = world.keys.has_mouse_moved();
    for (id, player) in world.player.iter_mut() {
        if stick != Vec2::ZERO {
            player.uses_stick = true;
            world.place[id].angle = stick.angle();
        } else if has_mouse_moved {
            player.uses_stick = false;
        }
        if !player.uses_stick {
            let position = world.objects.place(&world.place, id).position;
            world.place[id].angle = (mouse - position).angle();
        }
    }
}

pub fn shoot(world: &mut World) {
    let is_shooting = world.keys.held("shoot");
    for id in world.player.ids() {
        let player = &mut world.player[id];
        if player.loading > Fx::ZERO {
            player.loading -= STEP;
        } else if is_shooting {
            player.loading = player.reload;
            let place = world.objects.place(&world.place, id);
            // From the end of the gun in the picture.
            bullet::fire(world, place.point(vec2!(0.75, -0.19)), place.angle);
        }
    }
}

pub fn get_hurt(world: &mut World) {
    const KNOCKBACK: Fx = fx!(9);

    for id in world.player.ids() {
        let hit = world.touches.of(id).find(|touch| world.chaser.has(touch.other)).copied();
        let player = &mut world.player[id];
        if player.safe > Fx::ZERO {
            player.safe -= STEP;
        } else if let Some(touch) = hit {
            player.safe = player.safe_time;
            for (_, game) in world.game.iter_mut() {
                game.health -= 1;
            }
            let health = game::health(world);
            world.log.write(format!("The player is hit, health {health}"));
            world.body[id].velocity += touch.away * KNOCKBACK;
            let position = world.objects.place(&world.place, id).position;
            spark::burst(world, position, Color::hex(0x5AD1FF), 24, fx!(18));
            shake::start(world);
            if health <= 0 {
                world.objects.remove(id);
                ending::lose(world);
            }
        }
        flicker(world, id);
    }
}

/// Shows that nothing can hurt the player.
fn flicker(world: &mut World, player: EntityId) {
    let is_faint = (world.player[player].safe * fx!(12)).floor() % 2 == 1;
    let opacity = if is_faint { fx!(0.35) } else { Fx::ONE };
    let sprite = &mut world.sprite[player];
    sprite.color = sprite.color.with_opacity(opacity);
}
