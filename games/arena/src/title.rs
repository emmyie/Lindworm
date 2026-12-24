use lindworm::prelude::*;

use crate::World;

/// The title screen. Enter starts the game.
#[derive(Component)]
pub struct Title {
    /// The level that Enter opens.
    pub leads_to: SceneFile,
}

pub fn update(world: &mut World) {
    if !world.keys.pressed(Button::Enter) {
        return;
    }
    for id in world.title.ids() {
        world.open_level(world.title[id].leads_to.clone());
    }
}
