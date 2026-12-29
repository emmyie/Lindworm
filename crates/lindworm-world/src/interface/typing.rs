//! Writes what the player types.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx};

use super::steer::{BACK, PRESS, is_pressed, play_move};
use super::{Entry, Interface};
use crate::{Button, Does, Keys};

/// The label of a button that writes a space.
const SPACE: &str = "Space";

/// The entry that the player writes into.
pub fn written(interface: &Interface) -> Option<EntityId> {
    interface.entry.iter().find(|(_, entry)| entry.is_writing).map(|(id, _)| id)
}

/// What whoever can write into an entry does.
fn keys_of<'a>(interface: &'a Interface, id: EntityId) -> &'a Keys {
    interface.overlay_of(id).map_or(&*interface.keys, |overlay| interface.keys_for(overlay))
}

/// Lets the player begin to write.
pub fn begin(interface: &mut Interface, id: EntityId) {
    let has_controller = keys_of(interface, id).uses_controller();
    let entry = &mut interface.entry[id];
    entry.is_writing = true;
    entry.has_keyboard = has_controller && !entry.keyboard.0.is_empty();
    entry.before.clone_from(&entry.text);
}

fn end(entry: &mut Entry) {
    entry.is_writing = false;
    entry.has_keyboard = false;
    entry.is_done = true;
}

/// Writes one letter, or ends it. Returns whether the keys were for this and nothing else.
pub fn write(interface: &mut Interface) -> bool {
    // Every player writes into their own entry with their own keys, so loop over all of
    // them, and not only over the first.
    let writing: Vec<EntityId> =
        interface.entry.iter().filter(|(_, entry)| entry.is_writing).map(|(id, _)| id).collect();
    let mut is_only_writing = false;
    for id in writing {
        is_only_writing |= write_into(interface, id);
    }
    is_only_writing
}

/// Writes into the entry of `id`, or ends it. Returns whether the keys of whoever writes
/// into it were for this and nothing else.
fn write_into(interface: &mut Interface, id: EntityId) -> bool {
    let letter = keys_of(interface, id).letter();
    if let Some(letter) = letter {
        interface.entry[id].write(letter);
        if let Some(overlay) = interface.overlay_of(id) {
            play_move(interface, overlay);
        }
    }
    if interface.entry[id].has_keyboard {
        let is_open = interface.overlay.iter().any(|(_, overlay)| overlay.writes == Some(id));
        if !is_open {
            end(&mut interface.entry[id]);
        }
        return letter.is_some();
    }

    // On a keyboard, the actions are on keys that also write, such as Space.
    let keys = keys_of(interface, id);
    let does = |action: &str| keys.uses_controller() && is_pressed(keys, action, &[]);
    let is_done = keys.pressed(Button::Enter) || does(PRESS);
    let is_given_up = keys.pressed(Button::Escape) || does(BACK);
    let is_elsewhere = keys.pressed(Button::MouseLeft) && !interface.is_mouse_over(id, Fx::ZERO);
    let is_covered = !interface.is_on_top(interface.overlay_of(id));
    let entry = &mut interface.entry[id];
    if is_given_up {
        entry.text = core::mem::take(&mut entry.before);
        entry.is_writing = false;
    } else if is_done || is_elsewhere || is_covered {
        end(entry);
    }
    // The click can press something else.
    !is_elsewhere && !is_covered
}

/// What a button with a letter does.
pub fn press_letter(interface: &mut Interface, button: EntityId) {
    let Some(overlay) = interface.overlay_of(button) else { return };
    let in_same = |id: &EntityId| interface.overlay_of(*id) == Some(overlay);
    let near = || interface.entry.iter().map(|(id, _)| id).find(in_same);
    let Some(id) = interface.overlay[overlay].writes.or_else(near) else { return };
    let (Some(button), Some(entry)) = (interface.button.get(button), interface.entry.get_mut(id))
    else {
        return;
    };
    match button.does {
        Does::Delete => entry.write(Entry::DELETE),
        _ if button.label == SPACE => entry.write(' '),
        _ => button.label.chars().for_each(|letter| entry.write(letter)),
    }
}
