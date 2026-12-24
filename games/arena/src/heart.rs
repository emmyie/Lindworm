use lindworm::prelude::*;

use crate::{World, game};

/// Lights up while the player has at least this much health.
#[derive(Component)]
pub struct Heart {
    #[default(1)]
    pub number: i32,
}

pub fn update(world: &mut World) {
    let health = game::health(world);
    for (id, heart) in world.heart.iter() {
        let is_lit = heart.number <= health;
        world.sprite[id].frame = if is_lit { 0 } else { 1 };
    }
}
