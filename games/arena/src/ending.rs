use lindworm::prelude::*;

use crate::hud::add_to_screen;
use crate::{World, best};

/// The big words when the game is over. The key that starts the game starts it again.
///
/// The portal of the last arena opens its scene as a level. A lost game adds it
/// over the arena.
#[derive(Component)]
pub struct Ending {
    /// The text that says how it went. In the scene, it has the words for a win.
    pub title: Option<EntityId>,
    /// The text for a new record.
    pub record: Option<EntityId>,
    /// Whether the results were compared with the best ones.
    #[hidden]
    pub is_counted: bool,
}

pub fn lose(world: &mut World) {
    let id = add_to_screen(world, "ending", Vec2::ZERO);
    if let Some(text) = world.ending[id].title.and_then(|title| world.text.get_mut(title)) {
        text.text = "You died".to_owned();
        text.color = Color::hex(0xFF5D5D);
    }
    world.sound[id].file = "lose.wav".into();
}

pub fn update(world: &mut World) {
    for id in world.ending.ids() {
        let ending = &mut world.ending[id];
        if !std::mem::replace(&mut ending.is_counted, true) {
            let record = ending.record;
            let words = best::keep(world);
            if let Some(text) = record.and_then(|record| world.text.get_mut(record)) {
                text.text = words.to_owned();
            }
        }
    }
    if world.keys.pressed("start") && !world.ending.ids().is_empty() {
        world.restart();
    }
}
