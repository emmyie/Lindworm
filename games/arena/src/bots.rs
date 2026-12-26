use lindworm::prelude::*;

use crate::{World, wall, waves};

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
        way.is_within(fx!(11), Vec2::ZERO)
            && wall::is_free_between(world, position, position + *way)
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
    let way = wall::way_around(world, player, way, false).unwrap_or(way);
    world.act(&[], &[("move", way)], goal)
}

fn position_of(world: &World, id: EntityId) -> Vec2 {
    world.objects.place(&world.place, id).position
}
