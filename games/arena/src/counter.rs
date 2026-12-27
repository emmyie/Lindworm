use std::fmt::Display;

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
    let wave = world.waves.iter().next().map(|(_, waves)| (waves.number, waves.count()));
    let (number, count) = wave.unwrap_or_default();
    let is_missing = game::places(world) > 1 && world.keys.players().len() < 2;
    let join = if is_missing { "Player 2: press a button on a controller or a key" } else { "" };
    for (id, counter) in world.counter.iter() {
        let text = &mut world.text[id];
        match counter.shows {
            Count::Wave => {
                let values: [(&str, &dyn Display); 2] = [("number", &number), ("count", &count)];
                text.say_with("Wave {number}/{count}", &values);
            }
            Count::Kills => text.say(&kills),
            Count::Time => text.say(&time),
            Count::Result => text.say(&format!("{time}    {kills}")),
            Count::Best => best::show(&world.saved, text),
            Count::Join => text.say(join),
        }
    }
}
