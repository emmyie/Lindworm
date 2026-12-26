use lindworm::prelude::*;

use crate::World;

/// The title screen. The game starts from here.
#[derive(Component)]
pub struct Title {
    /// The level that the game starts with.
    pub leads_to: SceneFile,
}

/// Both of its first buttons open the first level. One of them is for two.
pub fn count_players(world: &mut World) {
    if world.pressed_button() == Some("Two players") {
        for (_, game) in world.game.iter_mut() {
            game.players = 2;
        }
    }
}
