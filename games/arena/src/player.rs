use lindworm::prelude::*;

use crate::{World, bullet, ending, game, settings};

/// What the second player is tinted with.
const SECOND: Color = Color::hex(0xFFB05A);

/// Walks, aims with the mouse or a stick, and shoots. All players share their hearts.
#[derive(Component)]
pub struct Player {
    /// Who plays it.
    #[default(1)]
    #[range(1..=2)]
    pub number: i32,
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
    /// Whether the game was paused because the controller is gone.
    #[hidden]
    pub is_missed: bool,
}

/// The first one stands in every arena. A second one comes and goes with whoever plays it.
pub fn come_and_go(world: &mut World) {
    let players = world.player.ids();
    let Some(&first) = players.first() else { return };
    let position = world.objects.place(&world.place, first).position;
    for number in world.keys.players() {
        if !world.player.iter().any(|(_, player)| player.number == number) {
            let id = world.add_scene("parts/player", position);
            world.player[id].number = number;
            if number > 1 {
                world.sprite[id].color = SECOND;
            }
            world.add_scene("parts/puff", position);
        }
    }
    for id in players {
        if !world.keys.is_here(world.player[id].number) {
            world.objects.remove(id);
        }
    }
}

/// The player who is the closest to a place.
pub fn closest(world: &World, place: Vec2) -> Option<EntityId> {
    let players = world.player.iter().map(|(id, _)| id);
    players.min_by_key(|id| {
        let player = world.objects.place(&world.place, *id).position;
        (player - place).length_squared()
    })
}

pub fn walk(world: &mut World) {
    for (id, player) in world.player.iter() {
        let direction = world.keys.of(player.number).direction_of("move");
        let velocity = &mut world.body[id].velocity;
        *velocity += (direction * player.speed - *velocity) * (player.grip * STEP);
        let is_walking = direction != Vec2::ZERO;
        world.animation[id].play(if is_walking { "walk" } else { "stand" });
    }
}

pub fn aim(world: &mut World) {
    let stick_speed = settings::stick_speed(world);
    let is_shared = world.keys.players().len() > 1;
    for id in world.player.ids() {
        let number = world.player[id].number;
        let (keys, mouse) = (world.keys.of(number), world.mouse_of(number));
        let (stick, has_mouse_moved) = (keys.direction_of("aim"), keys.has_mouse_moved());
        let player = &mut world.player[id];
        if is_shared && keys.uses_controller() {
            // The mouse is for the other one.
            player.uses_stick = true;
        }
        if stick != Vec2::ZERO {
            player.uses_stick = true;
            let angle = &mut world.place[id].angle;
            // The shorter way around, as a part of a whole turn.
            let way = Fx::from_raw((stick.angle() - *angle).raw().cast_signed().into());
            // A stick_speed from the settings can be large. The step then stops at
            // the ends of what `turned_by` takes, instead of wrapping around.
            let turn = (way * stick_speed * stick_speed).raw();
            let step = i16::try_from(turn).unwrap_or(if turn < 0 { i16::MIN } else { i16::MAX });
            *angle = angle.turned_by(step);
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
    for id in world.player.ids() {
        let player = &mut world.player[id];
        let is_shooting = world.keys.of(player.number).held("shoot");
        player.loading.run();
        if is_shooting && !player.loading.is_running() {
            player.loading.start(player.reload);
            let number = player.number;
            let place = world.objects.place(&world.place, id);
            // From the end of the gun in the picture.
            bullet::fire(world, place.point(vec2!(0.75, -0.19)), place.angle);
            // Only the weak motor, because this is felt all the time.
            world.keys.rumble_for(number, [Fx::ZERO, fx!(0.25)], fx!(0.06));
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
            let number = player.number;
            for (_, game) in world.game.iter_mut() {
                game.health -= 1;
            }
            let health = game::health(world);
            world.log.write(format!("Player {number} is hit, health {health}"));
            world.body[id].velocity += touch.away * KNOCKBACK;
            let position = world.objects.place(&world.place, id).position;
            world.add_scene("parts/hurt", position);
            world.shake_camera(fx!(0.35));
            world.keys.rumble_for(number, [fx!(0.8); 2], fx!(0.25));
            world.sounds.play("hurt.wav");
            if health <= 0 {
                world.player.ids().into_iter().for_each(|id| world.objects.remove(id));
                ending::lose(world);
                return;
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
