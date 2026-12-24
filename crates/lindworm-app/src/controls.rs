use std::collections::HashSet;
use std::path::PathBuf;

use crate::gamepads::Gamepads;
use crate::{Gamepad, PadButton};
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
    /// Every controller that is connected.
    pub gamepads: Vec<Gamepad>,
    readable: Gamepads,
    /// Another window has the focus.
    is_away: bool,
    /// The characters typed since the last frame.
    pub text: String,
    /// The keys typed since the last frame, by what is printed on them.
    letters: Vec<char>,
    /// Files that were dragged into the window since the last frame.
    pub dropped_files: Vec<PathBuf>,
    /// Lines scrolled since the last frame. Positive is up.
    pub scrolled: f32,
    /// The mouse position in pixels, from the top left of the window.
    pub mouse_pixels: [f32; 2],
    /// Where the mouse was when a button last went down. It can have moved on
    /// since then, before the next frame.
    pub click_pixels: [f32; 2],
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

    /// Whether Ctrl is held.
    pub fn command(&self) -> bool {
        self.key(KeyCode::ControlLeft) || self.key(KeyCode::ControlRight)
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

    /// Whether the button is down on any controller.
    pub fn pad_button(&self, button: PadButton) -> bool {
        self.gamepads.iter().any(|gamepad| gamepad.holds(button))
    }

    /// Reads the controllers. Systems also tell about them while another window has
    /// the focus, which is not meant for this one then.
    pub(crate) fn begin_frame(&mut self) {
        self.gamepads = self.readable.read();
        if self.is_away {
            self.gamepads.iter_mut().for_each(Gamepad::let_go);
        }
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
                    self.click_pixels = self.mouse_pixels;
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
            // A key that is let go while another window has the focus is not reported.
            WindowEvent::Focused(false) => {
                self.is_away = true;
                self.keys.clear();
                self.buttons.clear();
            }
            WindowEvent::Focused(true) => self.is_away = false,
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
