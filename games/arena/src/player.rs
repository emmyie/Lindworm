use lindworm::prelude::*;

use crate::{World, bullet, ending, game, settings};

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
    /// Runs until the next shot.
    #[hidden]
    pub loading: Timer,
    /// Runs until it can be hurt again.
    #[hidden]
    pub safe: Timer,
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
    let stick_speed = settings::stick_speed(world);
    let mouse = world.mouse();
    let has_mouse_moved = world.keys.has_mouse_moved();
    for (id, player) in world.player.iter_mut() {
        if stick != Vec2::ZERO {
            player.uses_stick = true;
            let angle = &mut world.place[id].angle;
            // The shorter way around, as a part of a whole turn.
            let way = Fx::from_raw((stick.angle() - *angle).raw().cast_signed().into());
            *angle = angle.turned_by((way * stick_speed * stick_speed).raw() as i16);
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
        player.loading.run();
        if is_shooting && !player.loading.is_running() {
            player.loading.start(player.reload);
            let place = world.objects.place(&world.place, id);
            // From the end of the gun in the picture.
            bullet::fire(world, place.point(vec2!(0.75, -0.19)), place.angle);
            // Only the weak motor, because this is felt all the time.
            world.keys.rumble(Fx::ZERO, fx!(0.25), fx!(0.06));
        }
    }
}

pub fn get_hurt(world: &mut World) {
    const KNOCKBACK: Fx = fx!(9);

    for id in world.player.ids() {
        let hit = world.touches.of(id).find(|touch| world.chaser.has(touch.other)).copied();
        let player = &mut world.player[id];
        player.safe.run();
        if let Some(touch) = hit.filter(|_| !player.safe.is_running()) {
            player.safe.start(player.safe_time);
            for (_, game) in world.game.iter_mut() {
                game.health -= 1;
            }
            let health = game::health(world);
            world.log.write(format!("The player is hit, health {health}"));
            world.body[id].velocity += touch.away * KNOCKBACK;
            let position = world.objects.place(&world.place, id).position;
            world.add_scene("parts/hurt", position);
            world.shake_camera(fx!(0.35) * settings::shake(world));
            world.rumble(fx!(0.8), fx!(0.25));
            world.sounds.play("hurt.wav");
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
    let is_faint = (world.player[player].safe.left() * fx!(12)).floor() % 2 == 1;
    let opacity = if is_faint { fx!(0.35) } else { Fx::ONE };
    let sprite = &mut world.sprite[player];
    sprite.color = sprite.color.with_opacity(opacity);
}
