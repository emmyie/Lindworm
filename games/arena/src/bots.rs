use lindworm::prelude::*;

use crate::{World, waves};

/// Plays well enough to win most games. Stops when the game is over.
pub fn careful(world: &World) -> Option<Pads> {
    world.ending.ids().is_empty().then(|| steer(world))
}

/// The same for two players.
pub fn together(world: &World) -> Option<Pads> {
    world.ending.ids().is_empty().then(|| steer_both(world))
}

/// Leaves the title screen, fights the waves, and then walks into the portal.
pub fn steer(world: &World) -> Pads {
    if !world.title.ids().is_empty() {
        return world.act(&["menu_press"], &[], Vec2::ZERO).into();
    }
    play(world, 1).into()
}

pub fn steer_both(world: &World) -> Pads {
    if !world.title.ids().is_empty() {
        return world.click("Two players").unwrap_or_default().into();
    }
    Pads::of_players([1, 2].map(|number| play(world, number)))
}

fn play(world: &World, number: i32) -> Pad {
    let own = world.player.iter().find(|(_, player)| player.number == number);
    match own {
        None => Pad::default(),
        Some((player, _)) if waves::are_survived(world) => leave(world, player),
        Some((player, _)) => fight(world, player),
    }
}

/// Keeps away from the chasers, stays near the middle, and shoots at the closest one if no
/// wall is in between.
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
    let aim = chasers.first().map_or(Vec2::ZERO, |way| *way);
    let is_close = chasers.first().is_some_and(|way| {
        way.is_within(fx!(11), Vec2::ZERO) && is_free_between(world, position, position + *way)
    });
    let held: &[&str] = if is_close { &["shoot"] } else { &[] };
    world.act(held, &[("move", wanted)], position + aim)
}

fn leave(world: &World, player: EntityId) -> Pad {
    let Some(&portal) = world.portal.ids().first() else {
        return Pad::default();
    };
    let goal = position_of(world, portal);
    let way = (goal - position_of(world, player)).normalized_or(Vec2::ZERO);
    let way = way_around(world, player, way).unwrap_or(way);
    world.act(&[], &[("move", way)], goal)
}

/// The layer of everything that stops others: the walls of an arena, and the rocks,
/// crystals and pillars in it.
const WALL: &str = "wall";

/// Whether nothing is in the way of a shot.
fn is_free_between(world: &World, from: Vec2, to: Vec2) -> bool {
    !world.on_line(from, to).iter().any(|hit| world.is_in_layer(hit.object, WALL))
}

/// Where to go if a wall or a rock is in the way, and nothing if the way is free. That is
/// along it, with the wall on the right.
fn way_around(world: &World, id: EntityId, way: Vec2) -> Option<Vec2> {
    let walls = world.touches.of(id).filter(|touch| world.is_in_layer(touch.other, WALL));
    let walls: Vec<Vec2> = walls.map(|touch| touch.away).collect();
    if walls.iter().all(|away| away.dot(way) >= Fx::ZERO) {
        return None;
    }
    let side = Angle::degrees(90);
    // In a corner, only one of the walls leads out of it.
    let leads_out = |along: Vec2| walls.iter().all(|away| away.dot(along) > fx!(-0.1));
    let away = walls.iter().find(|away| leads_out(away.turned_by(side)))?;
    // Leaning on it notices where it ends.
    Some(away.turned_by(side) - *away * fx!(0.2))
}

fn position_of(world: &World, id: EntityId) -> Vec2 {
    world.objects.place(&world.place, id).position
}
