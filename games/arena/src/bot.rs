use lindworm_sim::{Angle, Fx, Vec2};

use crate::{Arena, ArenaInput};

/// A simple player for tests and demos: backs away from enemies, circles, and
/// shoots at the nearest one.
pub fn bot_input(arena: &Arena) -> ArenaInput {
    let position = arena.player.position;
    let to_middle = -position * Fx::ratio(1, 8);
    let nearest = arena
        .enemies
        .iter()
        .map(|(_, enemy)| enemy.position - position)
        .min_by_key(|offset| offset.length_squared());
    let Some(target) = nearest else {
        return moving(to_middle, arena.player.aim, false);
    };

    let direction = target.normalized_or(Vec2::ZERO);
    let sideways = Vec2::new(-direction.y, direction.x) * Fx::ratio(1, 2);
    let away = arena
        .enemies
        .iter()
        .map(|(_, enemy)| position - enemy.position)
        .filter(|offset| offset.is_within(Fx::int(5), Vec2::ZERO))
        .fold(Vec2::ZERO, |sum, offset| sum + offset.normalized_or(Vec2::ZERO));
    let in_range = target.is_within(Fx::int(11), Vec2::ZERO);
    moving(to_middle + sideways + away, closest_angle(direction), in_range)
}

fn moving(wanted: Vec2, aim: Angle, shoot: bool) -> ArenaInput {
    let wanted = wanted.clamp_length(Fx::ONE);
    let part = |value: Fx| (value.raw() * 127 / Fx::ONE.raw()) as i8;
    ArenaInput { move_x: part(wanted.x), move_y: part(wanted.y), aim, shoot }
}

/// Tries 256 angles and keeps the one that points most nearly along `direction`.
fn closest_angle(direction: Vec2) -> Angle {
    let agreement = |angle: &Angle| {
        let candidate = angle.direction();
        i64::from(candidate.x.raw()) * i64::from(direction.x.raw())
            + i64::from(candidate.y.raw()) * i64::from(direction.y.raw())
    };
    (0..=255_u16).map(|step| Angle::from_raw(step * 256)).max_by_key(agreement).unwrap_or_default()
}
