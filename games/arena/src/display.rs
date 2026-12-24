use lindworm::prelude::*;

use crate::{World, waves};

/// Lights up while the player has at least this much health.
#[derive(Component)]
pub struct Heart {
    #[default(1)]
    pub number: i32,
}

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

/// Comes to the middle of the screen when the game is over.
#[derive(Component)]
pub struct Ending {
    /// The text that says how it went.
    pub title: Option<EntityId>,
}

pub fn show_health(world: &mut World) {
    let health = world.player.iter().map(|(_, player)| player.health).max().unwrap_or(0);
    for (id, heart) in world.heart.iter() {
        let is_lit = heart.number <= health;
        let color = Color::hex(if is_lit { 0x5AD1FF } else { 0x2F3441 });
        world.shape[id].color = color;
    }
}

pub fn count(world: &mut World) {
    let Some((_, waves)) = world.waves.iter().next() else { return };
    for (id, counter) in world.counter.iter() {
        world.text[id].text = match counter.shows {
            Count::Wave => format!("Wave {}/{}", waves.number, waves.count),
            Count::Kills => format!("Kills {}", waves.kills),
        };
    }
}

pub fn end(world: &mut World) {
    let is_lost = world.player.ids().is_empty();
    let is_over = is_lost || waves::are_survived(world);
    for (id, ending) in world.ending.iter() {
        let place = &mut world.place[id];
        // Nothing can be seen of it until then.
        place.scale = if is_over { vec2!(1, 1) } else { Vec2::ZERO };
        if !is_over {
            continue;
        }
        place.position = Vec2::ZERO;
        if let Some(text) = ending.title.and_then(|title| world.text.get_mut(title)) {
            let (words, color) =
                if is_lost { ("You died", 0xFF5D5D) } else { ("You win", 0x9BE88F) };
            text.text = words.to_owned();
            text.color = Color::hex(color);
        }
    }
    let is_again = world.keys.pressed(Button::R) || world.keys.pressed(Button::Enter);
    if is_over && is_again {
        world.restart();
    }
}
