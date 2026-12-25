//! Words that show for a moment. Their tween moves them and takes them away again.

use lindworm::prelude::*;

use crate::World;

/// Shows how much damage was done, at the place where it was.
pub fn show_damage(world: &mut World, position: Vec2, damage: i32, is_lucky: bool) {
    let id = world.add_scene("parts/damage", position);
    let text = &mut world.text[id];
    text.text = damage.to_string();
    if is_lucky {
        text.text.push('!');
        text.color = Color::hex(0xFFE08A);
        text.size = text.size * fx!(1.6);
        text.glow = fx!(0.6);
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
