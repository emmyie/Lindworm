use lindworm::prelude::*;

use crate::hud::add_to_screen;
use crate::{World, waves};

/// What the little robot says in a level. Every arena has its own words.
#[derive(Component)]
pub struct Guide {
    /// When the level begins.
    pub hello: String,
    /// When all waves are survived.
    pub goodbye: String,
    /// How many of the two it has said.
    #[hidden]
    pub said: i32,
}

/// The robot at the lower edge of the screen. It leaves when it has said everything.
#[derive(Component)]
pub struct Speech {
    /// The text for its words. They appear letter by letter.
    pub words: Option<EntityId>,
    /// The sprite of the robot. It moves its mouth.
    pub face: Option<EntityId>,
    /// Seconds that the words can be read when all of them are there.
    #[default(3.5)]
    #[range(0..=20)]
    pub stays: Fx,
    /// Runs until it leaves.
    #[hidden]
    pub leaving: Timer,
    /// Runs until the next sound of its voice.
    #[hidden]
    pub breath: Timer,
}

pub fn update(world: &mut World) {
    let is_safe = waves::are_survived(world);
    for id in world.guide.ids() {
        let guide = &mut world.guide[id];
        let line = if is_safe { 2 } else { 1 };
        if guide.said < line {
            guide.said = line;
            let words = if is_safe { &guide.goodbye } else { &guide.hello };
            let words = words.clone();
            say(world, &words);
        }
    }
    let is_alone = world.guide.ids().is_empty();
    for id in world.speech.ids() {
        if is_alone || go_on(world, id) {
            world.objects.remove(id);
        }
    }
}

fn say(world: &mut World, words: &str) {
    let first = world.speech.ids().first().copied();
    let id = first.unwrap_or_else(|| add_to_screen(world, "parts/speech", vec2!(0, -7.9)));
    let speech = &mut world.speech[id];
    speech.leaving.start(speech.stays);
    if let Some(text) = speech.words.and_then(|text| world.text.get_mut(text)) {
        text.say(words);
    }
}

/// Returns whether it has said everything, and enough time to read it is over.
fn go_on(world: &mut World, id: EntityId) -> bool {
    let speech = &mut world.speech[id];
    let is_talking = speech.words.is_some_and(|text| !world.text[text].is_over());
    if let Some(face) = speech.face {
        world.animation[face].play(if is_talking { "talk" } else { "listen" });
    }
    if !is_talking {
        return speech.leaving.run();
    }
    if speech.breath.run_every(fx!(0.11)) {
        let voice = Sound { volume: fx!(0.25), vary: fx!(0.2), ..Sound::of("talk.wav") };
        world.sounds.play(voice);
    }
    false
}
