use lindworm_app::{Controls, KeyCode, MouseButton};

use crate::Key;

/// What the user did since the last frame. Places are in points.
#[derive(Clone, Default, Debug)]
pub struct Input {
    pub mouse: [f32; 2],
    /// The left button went down.
    pub clicked: bool,
    /// The second click of two in a row, at the same place.
    pub double_clicked: bool,
    pub right_clicked: bool,
    pub right_held: bool,
    /// The left button is down.
    pub held: bool,
    pub middle_clicked: bool,
    pub middle_held: bool,
    /// Lines scrolled. Positive is up.
    pub scrolled: f32,
    pub text: String,
    pub keys: Vec<Key>,
    pub escape: bool,
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    /// Letters, or a slash, pressed together with Ctrl.
    pub shortcuts: Vec<char>,
}

const KEYS: [(KeyCode, Key); 13] = [
    (KeyCode::ArrowLeft, Key::Left),
    (KeyCode::ArrowRight, Key::Right),
    (KeyCode::ArrowUp, Key::Up),
    (KeyCode::ArrowDown, Key::Down),
    (KeyCode::Home, Key::Home),
    (KeyCode::End, Key::End),
    (KeyCode::PageUp, Key::PageUp),
    (KeyCode::PageDown, Key::PageDown),
    (KeyCode::Backspace, Key::Backspace),
    (KeyCode::Delete, Key::Delete),
    (KeyCode::Enter, Key::Enter),
    (KeyCode::NumpadEnter, Key::Enter),
    (KeyCode::Tab, Key::Tab),
];

impl Input {
    pub(crate) fn new(controls: &Controls, scale: f32) -> Input {
        let command = controls.command();
        let is_key = |(code, key): &(KeyCode, Key)| controls.typed(*code).then_some(*key);
        let shortcuts = if command {
            ('a'..='z').chain(['/']).filter(|letter| controls.letter(*letter)).collect()
        } else {
            Vec::new()
        };
        let buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
        let is_click = buttons.iter().any(|button| controls.clicked(*button));
        let mouse = if is_click { controls.click_pixels } else { controls.mouse_pixels };
        Input {
            mouse: mouse.map(|pixels| pixels / scale),
            clicked: controls.clicked(MouseButton::Left),
            double_clicked: false,
            right_clicked: controls.clicked(MouseButton::Right),
            right_held: controls.button(MouseButton::Right),
            held: controls.button(MouseButton::Left),
            middle_clicked: controls.clicked(MouseButton::Middle),
            middle_held: controls.button(MouseButton::Middle),
            scrolled: controls.scrolled,
            text: if command { String::new() } else { controls.text.clone() },
            keys: KEYS.iter().filter_map(is_key).collect(),
            escape: controls.pressed(KeyCode::Escape),
            command,
            shift: controls.shift(),
            alt: controls.alt(),
            shortcuts,
        }
    }

    pub fn key(&self, key: Key) -> bool {
        self.keys.contains(&key)
    }

    /// Whether Ctrl and this letter were pressed.
    pub fn shortcut(&self, letter: char) -> bool {
        self.shortcuts.contains(&letter)
    }
}
