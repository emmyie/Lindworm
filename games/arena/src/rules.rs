use lindworm_sim::{EntityId, Fx, System, Tick, Vec2};

use crate::walls::{hits_wall, keep_clear};
use crate::{
    Arena, ArenaInput, BULLET_RADIUS, Bullet, ENEMY_RADIUS, Enemy, Outcome, PLAYER_RADIUS,
    TICKS_PER_SECOND,
};

pub const WAVE_COUNT: u32 = 5;
/// How long the player is safe after being hurt.
pub const SAFE_TICKS: u8 = 60;

const PLAYER_SPEED: Fx = per_second(8);
const BULLET_SPEED: Fx = per_second(22);
const RELOAD_TICKS: u8 = 9;
const BULLET_TICKS: u8 = 60;
const ENEMY_HEALTH: u8 = 2;
const STUN_TICKS: u8 = 6;
/// Speed gained from being hit, for enemies and for the player.
const KNOCKBACK: Fx = per_second(9);
/// How much of the difference between the current and the wanted speed is made
/// up each tick. Lower values feel heavier.
const PLAYER_GRIP: Fx = Fx::ratio(1, 4);
const ENEMY_GRIP: Fx = Fx::ratio(1, 12);
const WAVE_PAUSE_TICKS: u32 = 75;
const SPAWN_PAUSE_TICKS: u32 = 16;
const SPAWN_CORNER: Vec2 = Vec2::new(Fx::int(14), Fx::int(7));

const fn per_second(units: i32) -> Fx {
    Fx::ratio(units, TICKS_PER_SECOND)
}

pub(crate) const SYSTEMS: &[System<Arena>] = &[
    System { name: "count_down", run: count_down },
    System { name: "move_player", run: move_player },
    System { name: "shoot", run: shoot },
    System { name: "spawn_enemies", run: spawn_enemies },
    System { name: "move_enemies", run: move_enemies },
    System { name: "separate_enemies", run: separate_enemies },
    System { name: "move_bullets", run: move_bullets },
    System { name: "hit_enemies", run: hit_enemies },
    System { name: "hurt_player", run: hurt_player },
    System { name: "apply_changes", run: apply_changes },
    System { name: "decide_outcome", run: decide_outcome },
];

type ArenaTick<'a> = Tick<'a, ArenaInput>;

fn count_down(arena: &mut Arena, _: &ArenaTick) {
    let player = &mut arena.player;
    player.reload = player.reload.saturating_sub(1);
    player.safe_for = player.safe_for.saturating_sub(1);
    arena.waves.countdown = arena.waves.countdown.saturating_sub(1);
    for (_, enemy) in arena.enemies.iter_mut() {
        enemy.stunned_for = enemy.stunned_for.saturating_sub(1);
    }
}

fn move_player(arena: &mut Arena, tick: &ArenaTick) {
    let player = &mut arena.player;
    if player.health == 0 {
        return;
    }
    let wanted = tick.inputs[0].movement() * PLAYER_SPEED;
    player.velocity += (wanted - player.velocity) * PLAYER_GRIP;
    player.position = keep_clear(player.position + player.velocity, PLAYER_RADIUS);
    player.aim = tick.inputs[0].aim;
}

fn shoot(arena: &mut Arena, tick: &ArenaTick) {
    let player = &mut arena.player;
    if player.health == 0 || player.reload > 0 || !tick.inputs[0].shoot {
        return;
    }
    player.reload = RELOAD_TICKS;
    let direction = player.aim.direction();
    arena.bullets.spawn_later(Bullet {
        position: player.position + direction * PLAYER_RADIUS,
        velocity: direction * BULLET_SPEED,
        ticks_left: BULLET_TICKS,
    });
}

fn spawn_enemies(arena: &mut Arena, _: &ArenaTick) {
    let waves = &mut arena.waves;
    if waves.countdown > 0 {
        return;
    }
    if waves.waiting == 0 {
        if arena.enemies.is_empty() && waves.number < WAVE_COUNT {
            waves.number += 1;
            waves.waiting = 2 + 4 * waves.number;
            waves.countdown = WAVE_PAUSE_TICKS;
        }
        return;
    }
    waves.waiting -= 1;
    waves.countdown = SPAWN_PAUSE_TICKS;

    let rng = &mut arena.spawn_rng;
    let corner = rng.below(4);
    let x = if corner & 1 == 0 { SPAWN_CORNER.x } else { -SPAWN_CORNER.x };
    let y = if corner & 2 == 0 { SPAWN_CORNER.y } else { -SPAWN_CORNER.y };
    let scatter = Vec2::new(rng.between(-Fx::ONE, Fx::ONE), rng.between(-Fx::ONE, Fx::ONE));
    arena.enemies.spawn_later(Enemy {
        position: Vec2::new(x, y) + scatter,
        velocity: Vec2::ZERO,
        speed: rng.between(per_second(4), per_second(6)) + Fx::ratio(waves.number as i32, 150),
        health: ENEMY_HEALTH,
        stunned_for: 0,
    });
}

fn move_enemies(arena: &mut Arena, _: &ArenaTick) {
    for (_, enemy) in arena.enemies.iter_mut() {
        let chase = (arena.player.position - enemy.position).normalized_or(Vec2::ZERO);
        let wanted = if enemy.stunned_for > 0 { Vec2::ZERO } else { chase * enemy.speed };
        enemy.velocity += (wanted - enemy.velocity) * ENEMY_GRIP;
        enemy.position = keep_clear(enemy.position + enemy.velocity, ENEMY_RADIUS);
    }
}

/// Pushes overlapping enemies apart, one pair at a time in ID order.
fn separate_enemies(arena: &mut Arena, _: &ArenaTick) {
    let ids = arena.enemies.ids();
    let mut rest = ids.as_slice();
    while let [first, others @ ..] = rest {
        for second in others {
            separate_pair(arena, *first, *second);
        }
        rest = others;
    }
}

fn separate_pair(arena: &mut Arena, first: EntityId, second: EntityId) {
    let (Some(one), Some(two)) = (arena.enemies.get(first), arena.enemies.get(second)) else {
        return;
    };
    let gap = two.position - one.position;
    let overlap = ENEMY_RADIUS + ENEMY_RADIUS - gap.length();
    if overlap <= Fx::ZERO {
        return;
    }
    let push = gap.normalized_or(Vec2::new(Fx::ONE, Fx::ZERO)) * overlap * Fx::ratio(1, 4);
    for (id, push) in [(first, -push), (second, push)] {
        if let Some(enemy) = arena.enemies.get_mut(id) {
            enemy.position = keep_clear(enemy.position + push, ENEMY_RADIUS);
        }
    }
}

fn move_bullets(arena: &mut Arena, _: &ArenaTick) {
    for id in arena.bullets.ids() {
        let Some(bullet) = arena.bullets.get_mut(id) else { continue };
        bullet.position += bullet.velocity;
        bullet.ticks_left = bullet.ticks_left.saturating_sub(1);
        if hits_wall(bullet.position, BULLET_RADIUS) {
            bullet.ticks_left = 0;
        }
        if bullet.ticks_left == 0 {
            arena.bullets.remove_later(id);
        }
    }
}

/// Each bullet hits at most one enemy: the first one it touches in ID order.
fn hit_enemies(arena: &mut Arena, _: &ArenaTick) {
    for bullet_id in arena.bullets.ids() {
        let Some(bullet) = arena.bullets.get(bullet_id).filter(|bullet| bullet.ticks_left > 0)
        else {
            continue;
        };
        let touching = |enemy: &Enemy| {
            enemy.health > 0
                && enemy.position.is_within(ENEMY_RADIUS + BULLET_RADIUS, bullet.position)
        };
        let Some((enemy_id, enemy)) = arena.enemies.iter_mut().find(|(_, enemy)| touching(enemy))
        else {
            continue;
        };
        enemy.health -= 1;
        enemy.stunned_for = STUN_TICKS;
        enemy.velocity += bullet.velocity.normalized_or(Vec2::ZERO) * KNOCKBACK;
        if enemy.health == 0 {
            arena.kills += 1;
            arena.enemies.remove_later(enemy_id);
        }
        arena.bullets.remove_later(bullet_id);
    }
}

fn hurt_player(arena: &mut Arena, _: &ArenaTick) {
    let player = &mut arena.player;
    if player.health == 0 || player.safe_for > 0 {
        return;
    }
    let reach = PLAYER_RADIUS + ENEMY_RADIUS;
    let touching =
        |enemy: &Enemy| enemy.health > 0 && enemy.position.is_within(reach, player.position);
    if let Some((_, enemy)) = arena.enemies.iter_mut().find(|(_, enemy)| touching(enemy)) {
        let away = (player.position - enemy.position).normalized_or(Vec2::new(Fx::ONE, Fx::ZERO));
        player.health -= 1;
        player.safe_for = SAFE_TICKS;
        player.velocity += away * KNOCKBACK;
        enemy.velocity -= away * KNOCKBACK;
        enemy.stunned_for = STUN_TICKS;
    }
}

/// The one point in a tick where entities appear and disappear.
fn apply_changes(arena: &mut Arena, _: &ArenaTick) {
    arena.enemies.apply_changes();
    arena.bullets.apply_changes();
}

fn decide_outcome(arena: &mut Arena, _: &ArenaTick) {
    if arena.outcome != Outcome::Playing {
        return;
    }
    let waves = &arena.waves;
    if arena.player.health == 0 {
        arena.outcome = Outcome::Lost;
    } else if waves.number == WAVE_COUNT && waves.waiting == 0 && arena.enemies.is_empty() {
        arena.outcome = Outcome::Won;
    }
}
