use std::collections::HashSet;

use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

/// Which keys and buttons are held, and where the mouse points.
#[derive(Default)]
pub struct Controls {
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
    mouse_pixels: [f32; 2],
    /// The mouse position in world units.
    pub mouse: [f32; 2],
}

impl Controls {
    /// Keys are named by their place on a US keyboard, so WASD stays in the
    /// same spot on every layout.
    pub fn key(&self, key: KeyCode) -> bool {
        self.keys.contains(&key)
    }

    pub fn button(&self, button: MouseButton) -> bool {
        self.buttons.contains(&button)
    }

    /// -1, 0 or 1, depending on which of two groups of keys is held.
    pub fn axis(&self, negative: &[KeyCode], positive: &[KeyCode]) -> i8 {
        let held = |keys: &[KeyCode]| i8::from(keys.iter().any(|key| self.key(*key)));
        held(positive) - held(negative)
    }

    pub(crate) fn handle(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    set(&mut self.keys, key, event.state);
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                set(&mut self.buttons, *button, *state)
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_pixels = [position.x as f32, position.y as f32];
            }
            // Releases outside the window are never reported.
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.buttons.clear();
            }
            _ => {}
        }
    }

    /// Works out where the mouse is in the world. `viewport` is the drawn area
    /// in pixels: left, top, width and height.
    pub(crate) fn locate_mouse(&mut self, viewport: [f32; 4], view_half: [f32; 2]) {
        let [left, top, width, height] = viewport;
        let [x, y] = self.mouse_pixels;
        self.mouse = [
            ((x - left) / width * 2.0 - 1.0) * view_half[0],
            (1.0 - (y - top) / height * 2.0) * view_half[1],
        ];
    }
}

fn set<T: Eq + std::hash::Hash>(held: &mut HashSet<T>, item: T, state: ElementState) {
    match state {
        ElementState::Pressed => held.insert(item),
        ElementState::Released => held.remove(&item),
    };
}
