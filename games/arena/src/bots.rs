use lindworm::prelude::*;

use crate::chaser::is_wall;
use crate::{World, waves};

/// Plays well enough to win most games. Stops when the game is over.
pub fn careful(world: &World) -> Option<Pad> {
    world.ending.ids().is_empty().then(|| steer(world))
}

/// Leaves the title screen, fights the waves, and then walks into the portal.
pub fn steer(world: &World) -> Pad {
    if !world.title.ids().is_empty() {
        return world.press(&[Button::Enter], Vec2::ZERO);
    }
    let Some(&player) = world.player.ids().first() else {
        return Pad::default();
    };
    if waves::are_survived(world) { leave(world, player) } else { fight(world, player) }
}

/// Keeps away from the chasers, stays near the middle, and shoots at the closest
/// one.
fn fight(world: &World, player: EntityId) -> Pad {
    let position = position_of(world, player);
    let chasers = world.chaser.ids().into_iter().map(|id| position_of(world, id) - position);
    let mut chasers: Vec<Vec2> = chasers.collect();
    chasers.sort_by_key(|way| way.length_squared());

    let mut wanted = position * fx!(-0.125);
    for way in chasers.iter().filter(|way| way.is_within(fx!(5), Vec2::ZERO)) {
        wanted += way.normalized_or(Vec2::ZERO) * fx!(-1);
    }
    if let Some(way) = chasers.first() {
        wanted += way.normalized_or(Vec2::ZERO).turned_by(Angle::degrees(90)) * fx!(0.5);
    }
    let mut held = walking(wanted);
    let aim = chasers.first().map_or(Vec2::ZERO, |way| *way);
    if chasers.first().is_some_and(|way| way.is_within(fx!(11), Vec2::ZERO)) {
        held.push(Button::MouseLeft);
    }
    world.press(&held, position + aim)
}

fn leave(world: &World, player: EntityId) -> Pad {
    let Some(&portal) = world.portal.ids().first() else {
        return Pad::default();
    };
    let goal = position_of(world, portal);
    let mut way = (goal - position_of(world, player)).normalized_or(Vec2::ZERO);
    // Around a wall that is in the way, like a chaser. Always in the same direction,
    // or it would go back and forth in the middle of a wall.
    let wall = world.touches.of(player).find(|touch| {
        is_wall(&world.collider, &world.body, touch.other) && touch.away.dot(way) < Fx::ZERO
    });
    if let Some(wall) = wall {
        way = wall.away.turned_by(Angle::degrees(90)) - wall.away * fx!(0.5);
    }
    world.press(&walking(way), goal)
}

/// The keys that walk roughly this way.
fn walking(way: Vec2) -> Vec<Button> {
    let keys = [(way.x, Button::D, Button::A), (way.y, Button::W, Button::S)];
    let far = keys.into_iter().filter(|(part, ..)| part.abs() > fx!(0.3));
    far.map(|(part, more, less)| if part > Fx::ZERO { more } else { less }).collect()
}

fn position_of(world: &World, id: EntityId) -> Vec2 {
    world.objects.place(&world.place, id).position
}
