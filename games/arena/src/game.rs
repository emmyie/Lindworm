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
    /// Draws where every chaser wants to go. Exported games never show it.
    pub shows_ways: bool,
    #[hidden]
    pub kills: i32,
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

pub fn health(world: &World) -> i32 {
    world.game.iter().next().map_or(0, |(_, game)| game.health)
}

pub fn kills(world: &World) -> i32 {
    world.game.iter().next().map_or(0, |(_, game)| game.kills)
}
