use lindworm::prelude::*;

use crate::World;

/// What goes on from level to level. It is in the main scene, which stays for the
/// whole game.
#[derive(Component)]
pub struct Game {
    /// The level that the game starts with.
    pub first_level: SceneFile,
    /// How many hits the player can take.
    #[default(5)]
    pub health: i32,
    /// How many can play. The title changes it.
    #[default(1)]
    #[range(1..=2)]
    pub players: i32,
    /// Draws the way that every chaser takes. Exported games never show it.
    pub shows_ways: bool,
    #[hidden]
    pub kills: i32,
    /// Ticks spent in the arenas so far. A pause does not count.
    #[hidden]
    pub time: i32,
}

/// Opens the first level, unless one is open already, as with "Play this scene".
pub fn open_first_level(world: &mut World) {
    if world.level().is_some() {
        return;
    }
    for id in world.game.ids() {
        world.open_level(world.game[id].first_level.clone());
    }
}

/// Whoever presses something on a free controller or keyboard joins, if there is a place.
pub fn let_others_join(world: &mut World) {
    let places = places(world);
    world.keys.join_up_to(places);
}

/// The clock runs while the player is in an arena.
pub fn count_time(world: &mut World) {
    if world.player.ids().is_empty() {
        return;
    }
    for (_, game) in world.game.iter_mut() {
        game.time += 1;
    }
}

pub fn health(world: &World) -> i32 {
    world.game.iter().next().map_or(0, |(_, game)| game.health)
}

/// How many can play, whether they are there or not.
pub fn places(world: &World) -> i32 {
    world.game.iter().next().map_or(1, |(_, game)| game.players)
}

pub fn kills(world: &World) -> i32 {
    world.game.iter().next().map_or(0, |(_, game)| game.kills)
}

/// In ticks.
pub fn time(world: &World) -> i32 {
    world.game.iter().next().map_or(0, |(_, game)| game.time)
}
