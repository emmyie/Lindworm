use lindworm::prelude::*;

use crate::{World, best, game};

#[derive(Choice, Default)]
pub enum Count {
    #[default]
    Wave,
    Kills,
    /// How long the game takes so far.
    Time,
    /// Both of them, for the end.
    Result,
    /// The best results of all games.
    Best,
    /// What a second player has to do.
    Join,
}

/// Writes numbers into its text.
#[derive(Component)]
pub struct Counter {
    pub shows: Count,
}

pub fn update(world: &mut World) {
    let time = best::clock(game::time(world));
    let kills = format!("{{chaser.png}} {}", game::kills(world));
    let wave = world.waves.iter().next().map(|(_, waves)| (waves.number, waves.count));
    let (number, count) = wave.unwrap_or_default();
    let is_missing = game::places(world) > 1 && world.keys.players().len() < 2;
    let join = if is_missing { "Player 2: press a button on a controller or a key" } else { "" };
    for (id, counter) in world.counter.iter() {
        world.text[id].text = match counter.shows {
            Count::Wave => format!("Wave {number}/{count}"),
            Count::Kills => kills.clone(),
            Count::Time => time.clone(),
            Count::Result => format!("{time}    {kills}"),
            Count::Best => best::words(world),
            Count::Join => join.to_owned(),
        };
    }
}
