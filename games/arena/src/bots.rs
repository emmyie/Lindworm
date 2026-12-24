use lindworm::prelude::*;

use crate::{World, waves};

/// Plays well enough to win most games. Stops when the game is over.
pub fn careful(world: &World) -> Option<Pad> {
    let is_over = world.player.ids().is_empty() || waves::are_survived(world);
    (!is_over).then(|| steer(world))
}

/// Keeps away from the chasers, stays near the middle, and shoots at the closest
/// one.
pub fn steer(world: &World) -> Pad {
    let Some(player) = world.player.ids().first().map(|id| world.place[*id].position) else {
        return Pad::default();
    };
    let chasers = world.chaser.ids().into_iter().map(|id| world.place[id].position - player);
    let mut chasers: Vec<Vec2> = chasers.collect();
    chasers.sort_by_key(|way| way.length_squared());

    let mut wanted = player * fx!(-0.125);
    for way in chasers.iter().filter(|way| way.is_within(fx!(5), Vec2::ZERO)) {
        wanted += way.normalized_or(Vec2::ZERO) * fx!(-1);
    }
    if let Some(way) = chasers.first() {
        wanted += way.normalized_or(Vec2::ZERO).turned_by(Angle::degrees(90)) * fx!(0.5);
    }
    let mut held = Vec::new();
    for (part, more, less) in [(wanted.x, Button::D, Button::A), (wanted.y, Button::W, Button::S)] {
        if part.abs() > fx!(0.3) {
            held.push(if part > Fx::ZERO { more } else { less });
        }
    }
    let aim = chasers.first().map_or(Vec2::ZERO, |way| *way);
    if chasers.first().is_some_and(|way| way.is_within(fx!(11), Vec2::ZERO)) {
        held.push(Button::MouseLeft);
    }
    world.press(&held, player + aim)
}
