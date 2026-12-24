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
        let color = Color::hex(if is_lit { 0x5AD1FF } else { 0x2F3441 });
        world.shape[id].color = color;
    }
}
