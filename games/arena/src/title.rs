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
    let players = match world.pressed_button() {
        Some("Play") => 1,
        Some("Two players") => 2,
        _ => return,
    };
    for (_, game) in world.game.iter_mut() {
        game.players = players;
    }
}
