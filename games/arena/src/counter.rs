use lindworm::prelude::*;

use crate::{World, game};

#[derive(Choice, Default)]
pub enum Count {
    #[default]
    Wave,
    Kills,
}

/// Writes a number into its text.
#[derive(Component)]
pub struct Counter {
    pub shows: Count,
}

pub fn update(world: &mut World) {
    let kills = game::kills(world);
    let wave = world.waves.iter().next().map(|(_, waves)| (waves.number, waves.count));
    let (number, count) = wave.unwrap_or_default();
    for (id, counter) in world.counter.iter() {
        world.text[id].text = match counter.shows {
            Count::Wave => format!("Wave {number}/{count}"),
            Count::Kills => format!("Kills {kills}"),
        };
    }
}
