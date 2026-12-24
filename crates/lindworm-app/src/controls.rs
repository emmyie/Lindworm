use std::collections::HashSet;
use std::path::PathBuf;

use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, KeyCode, PhysicalKey};
use winit::window::CursorIcon;

/// Touchpads scroll by pixels instead of lines.
const PIXELS_PER_LINE: f32 = 20.0;

/// Which keys and buttons are held, and where the mouse points.
#[derive(Default)]
pub struct Controls {
    keys: HashSet<KeyCode>,
    buttons: HashSet<MouseButton>,
    pressed: HashSet<KeyCode>,
    typed: HashSet<KeyCode>,
    clicked: HashSet<MouseButton>,
    /// The characters typed since the last frame.
    pub text: String,
    /// The keys typed since the last frame, by what is printed on them.
    letters: Vec<char>,
    /// Files that were dragged into the window since the last frame. Some systems
    /// never report any, such as Linux with Wayland.
    pub dropped_files: Vec<PathBuf>,
    /// Lines scrolled since the last frame. Positive is up.
    pub scrolled: f32,
    /// The mouse position in pixels, from the top left of the window.
    pub mouse_pixels: [f32; 2],
    /// What the mouse pointer looks like. Resets every frame.
    pub cursor: CursorIcon,
    /// Set it to fill the whole screen.
    pub full_screen: bool,
    /// Set it to close the window after this frame.
    pub quit: bool,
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

    /// Whether the key went down since the last frame.
    pub fn pressed(&self, key: KeyCode) -> bool {
        self.pressed.contains(&key)
    }

    /// Like [`Controls::pressed`], but repeats while the key is held.
    pub fn typed(&self, key: KeyCode) -> bool {
        self.typed.contains(&key)
    }

    /// Like [`Controls::typed`], but for the letter that the user's keyboard
    /// layout has on the key. Use it for shortcuts such as Ctrl Z.
    pub fn letter(&self, letter: char) -> bool {
        self.letters.contains(&letter)
    }

    /// Whether Ctrl is held, or Command on a Mac.
    pub fn command(&self) -> bool {
        use KeyCode::{ControlLeft, ControlRight, SuperLeft, SuperRight};
        let keys = if cfg!(target_os = "macos") {
            [SuperLeft, SuperRight]
        } else {
            [ControlLeft, ControlRight]
        };
        keys.iter().any(|key| self.key(*key))
    }

    pub fn shift(&self) -> bool {
        self.key(KeyCode::ShiftLeft) || self.key(KeyCode::ShiftRight)
    }

    pub fn alt(&self) -> bool {
        self.key(KeyCode::AltLeft) || self.key(KeyCode::AltRight)
    }

    /// Whether the button went down since the last frame.
    pub fn clicked(&self, button: MouseButton) -> bool {
        self.clicked.contains(&button)
    }

    pub(crate) fn handle(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    set(&mut self.keys, key, event.state);
                    if event.state == ElementState::Pressed {
                        let text = event.text.as_deref().unwrap_or("");
                        self.text.extend(text.chars().filter(|letter| !letter.is_control()));
                        if let Key::Character(text) = &event.logical_key {
                            self.letters.extend(text.chars().flat_map(char::to_lowercase));
                        }
                        self.typed.insert(key);
                        if !event.repeat {
                            self.pressed.insert(key);
                        }
                    }
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                set(&mut self.buttons, *button, *state);
                if *state == ElementState::Pressed {
                    self.clicked.insert(*button);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.scrolled += match delta {
                    MouseScrollDelta::LineDelta(_, lines) => *lines,
                    MouseScrollDelta::PixelDelta(pixels) => pixels.y as f32 / PIXELS_PER_LINE,
                };
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_pixels = [position.x as f32, position.y as f32];
            }
            WindowEvent::DroppedFile(path) => self.dropped_files.push(path.clone()),
            // Releases outside the window are never reported.
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.buttons.clear();
            }
            _ => {}
        }
    }

    /// Forgets what only counts for one frame.
    pub(crate) fn end_frame(&mut self) {
        self.pressed.clear();
        self.typed.clear();
        self.clicked.clear();
        self.text.clear();
        self.letters.clear();
        self.dropped_files.clear();
        self.cursor = CursorIcon::Default;
        self.scrolled = 0.0;
    }
}

fn set<T: Eq + std::hash::Hash>(held: &mut HashSet<T>, item: T, state: ElementState) {
    match state {
        ElementState::Pressed => held.insert(item),
        ElementState::Released => held.remove(&item),
    };
}
