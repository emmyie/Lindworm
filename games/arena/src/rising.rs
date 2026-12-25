use lindworm::prelude::*;

use crate::World;

/// A text that moves up and fades, such as the damage of a hit.
#[derive(Component)]
pub struct Rising {
    /// Units per second. It slows down until it is gone.
    #[default(3)]
    #[range(0..=20)]
    pub speed: Fx,
    /// Seconds until it is gone.
    #[default(0.6)]
    #[range(0.1..=5)]
    pub seconds: Fx,
    /// Seconds since it was added.
    #[hidden]
    pub age: Fx,
}

/// Shows how much damage was done, at the place where it was.
pub fn show_damage(world: &mut World, position: Vec2, damage: i32, is_lucky: bool) {
    let id = world.add_scene("parts/damage", position);
    let text = &mut world.text[id];
    text.text = damage.to_string();
    if is_lucky {
        text.text.push('!');
        text.color = Color::hex(0xFFE08A);
        text.size = text.size * fx!(1.6);
    }
}

/// Shows big words above the middle of the screen for a moment.
pub fn announce(world: &mut World, words: String) {
    let id = world.add_scene("parts/announcement", vec2!(0, 3));
    world.text[id].text = words;
    // Inside of the hud, it stays at its place on the screen when the camera moves.
    let hud = world.hud.ids().first().copied();
    if let Some(object) = world.objects.get_mut(id) {
        object.parent = hud;
    }
}

pub fn update(world: &mut World) {
    for (id, rising) in world.rising.iter_mut() {
        rising.age += STEP;
        let left = Fx::ONE - rising.age / rising.seconds;
        if left <= Fx::ZERO {
            world.objects.remove(id);
            continue;
        }
        world.place[id].position.y += rising.speed * left * STEP;
        // The first half of the time, it can be read well.
        let opacity = (left * fx!(2)).min(Fx::ONE);
        let text = &mut world.text[id];
        for color in [&mut text.color, &mut text.outline_color, &mut text.shadow_color] {
            *color = color.with_opacity(opacity);
        }
    }
}
