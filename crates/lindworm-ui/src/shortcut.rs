use lindworm_app::{Controls, KeyCode};

use crate::Input;

/// A key that does something in a tool, with the keys that are held for it.
///
/// ```
/// use lindworm_ui::Shortcut;
///
/// let save = Shortcut::command('s');
/// assert_eq!(save.text(), "Ctrl S");
/// assert_eq!(Shortcut::parse("Ctrl S"), Some(save));
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub cap: Cap,
}

/// The cap of a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cap {
    /// What is printed on it, as a small letter. It is wherever the layout of the
    /// user's keyboard has it.
    Printed(char),
    /// One with a name, which is at the same place on every keyboard.
    Named(KeyCode),
}

const NAMES: [(KeyCode, &str); 28] = [
    (KeyCode::F1, "F1"),
    (KeyCode::F2, "F2"),
    (KeyCode::F3, "F3"),
    (KeyCode::F4, "F4"),
    (KeyCode::F5, "F5"),
    (KeyCode::F6, "F6"),
    (KeyCode::F7, "F7"),
    (KeyCode::F8, "F8"),
    (KeyCode::F9, "F9"),
    (KeyCode::F10, "F10"),
    (KeyCode::F11, "F11"),
    (KeyCode::F12, "F12"),
    (KeyCode::ArrowUp, "Up"),
    (KeyCode::ArrowDown, "Down"),
    (KeyCode::ArrowLeft, "Left"),
    (KeyCode::ArrowRight, "Right"),
    (KeyCode::PageUp, "Page Up"),
    (KeyCode::PageDown, "Page Down"),
    (KeyCode::Home, "Home"),
    (KeyCode::End, "End"),
    (KeyCode::Insert, "Insert"),
    (KeyCode::Delete, "Delete"),
    (KeyCode::Backspace, "Backspace"),
    (KeyCode::Space, "Space"),
    (KeyCode::Escape, "Esc"),
    (KeyCode::Enter, "Enter"),
    (KeyCode::Tab, "Tab"),
    (KeyCode::Pause, "Pause"),
];

impl Shortcut {
    const fn plain(cap: Cap) -> Shortcut {
        Shortcut { ctrl: false, shift: false, alt: false, cap }
    }

    /// A letter by itself, which only works while nothing is typed.
    pub const fn letter(letter: char) -> Shortcut {
        Shortcut::plain(Cap::Printed(letter))
    }

    pub const fn key(code: KeyCode) -> Shortcut {
        Shortcut::plain(Cap::Named(code))
    }

    /// Ctrl and a letter.
    pub const fn command(letter: char) -> Shortcut {
        Shortcut { ctrl: true, ..Shortcut::letter(letter) }
    }

    /// Ctrl, Shift and a letter.
    pub const fn command_shift(letter: char) -> Shortcut {
        Shortcut { shift: true, ..Shortcut::command(letter) }
    }

    pub const fn with_alt(self) -> Shortcut {
        Shortcut { alt: true, ..self }
    }

    /// Such as `Ctrl Shift Z`.
    pub fn text(self) -> String {
        let mut text = String::new();
        for (is_held, name) in [(self.ctrl, "Ctrl "), (self.shift, "Shift "), (self.alt, "Alt ")] {
            if is_held {
                text.push_str(name);
            }
        }
        match self.cap {
            Cap::Named(code) => {
                let name = NAMES.iter().find(|(named, _)| *named == code);
                text.push_str(name.map_or("?", |(_, name)| name));
            }
            Cap::Printed(letter) => text.extend(large(letter)),
        }
        text
    }

    /// Reads what [`Shortcut::text`] writes.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut rest = text;
        let mut takes = |name: &str| {
            let shorter = rest.strip_prefix(name);
            rest = shorter.unwrap_or(rest);
            shorter.is_some()
        };
        let [ctrl, shift, alt] = ["Ctrl ", "Shift ", "Alt "].map(&mut takes);
        let named = NAMES.iter().find(|(_, name)| *name == rest);
        let mut letters = rest.chars();
        let cap = match (named, letters.next(), letters.next()) {
            (Some((code, _)), ..) => Cap::Named(*code),
            (None, Some(letter), None) => Cap::Printed(small(letter)),
            _ => return None,
        };
        Some(Shortcut { ctrl, shift, alt, cap })
    }

    /// Whether it was pressed in this frame, exactly like this. `went_down` tells it for
    /// the keys with names.
    pub fn is_pressed(self, input: &Input, went_down: impl Fn(KeyCode) -> bool) -> bool {
        if (input.command, input.alt) != (self.ctrl, self.alt) {
            return false;
        }
        match self.cap {
            Cap::Named(code) => input.shift == self.shift && went_down(code),
            Cap::Printed(letter) => {
                // Many keyboards need Shift for signs such as a slash.
                let fits_shift = !letter.is_alphabetic() || input.shift == self.shift;
                fits_shift && printed(input).any(|typed| typed == letter)
            }
        }
    }

    /// What the user pressed in this frame.
    pub fn pressed(input: &Input, controls: &Controls) -> Option<Shortcut> {
        let named = NAMES.iter().find(|(code, _)| controls.pressed(*code));
        let named = named.map(|(code, _)| Cap::Named(*code));
        let cap = named.or_else(|| {
            let mut letters = printed(input).filter(|letter| !letter.is_whitespace());
            letters.next().map(Cap::Printed)
        })?;
        let counts_shift = !matches!(cap, Cap::Printed(letter) if !letter.is_alphabetic());
        Some(Shortcut {
            ctrl: input.command,
            shift: input.shift && counts_shift,
            alt: input.alt,
            cap,
        })
    }

    /// Whether it means something in a text, so that it does nothing else while the user
    /// types.
    pub fn is_for_text(self) -> bool {
        use KeyCode::{
            ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, End, Enter, Escape, Home,
            PageDown, PageUp, Space, Tab,
        };
        match self.cap {
            // With Shift, only undoing has a counterpart: doing it again.
            Cap::Printed(letter) if self.ctrl && self.shift => letter == 'z',
            Cap::Printed(letter) if self.ctrl => "zxcvad".contains(letter),
            // On many keyboards, Alt writes signs such as brackets.
            Cap::Printed(_) => true,
            Cap::Named(code) if self.ctrl => {
                matches!(code, ArrowLeft | ArrowRight | Home | End | Backspace | Delete)
            }
            Cap::Named(_) if self.alt => false,
            Cap::Named(code) => matches!(
                code,
                ArrowDown
                    | ArrowLeft
                    | ArrowRight
                    | ArrowUp
                    | Backspace
                    | Delete
                    | End
                    | Enter
                    | Escape
                    | Home
                    | PageDown
                    | PageUp
                    | Space
                    | Tab
            ),
        }
    }
}

/// The signs of the keys that went down in this frame, as small letters.
fn printed(input: &Input) -> impl Iterator<Item = char> {
    // Together with Ctrl or Alt, some systems do not call it text.
    let is_typed = !(input.command || input.alt);
    let typed = input.text.chars().filter(move |_| is_typed).map(small);
    typed.chain(input.letters.iter().copied().filter(move |_| !is_typed))
}

/// The small letter, if there is a single one.
fn small(letter: char) -> char {
    single(letter, letter.to_lowercase())
}

fn large(letter: char) -> Option<char> {
    Some(single(letter, letter.to_uppercase()))
}

fn single(letter: char, mut other: impl Iterator<Item = char>) -> char {
    match (other.next(), other.next()) {
        (Some(other), None) => other,
        _ => letter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: fn(KeyCode) -> bool = |_| false;

    fn typed(text: &str) -> Input {
        Input { text: text.to_owned(), ..Input::default() }
    }

    fn command(letter: char) -> Input {
        Input { command: true, letters: vec![letter], ..Input::default() }
    }

    #[test]
    fn a_shortcut_comes_back_from_its_text() {
        let mut shortcuts: Vec<Shortcut> =
            NAMES.iter().map(|(code, _)| Shortcut::key(*code)).collect();
        shortcuts.extend(['a', '\u{e5}', '\u{df}', ',', '='].map(Shortcut::letter));
        for shortcut in shortcuts {
            for held in 0..8 {
                let [ctrl, shift, alt] = [1, 2, 4].map(|bit| held & bit != 0);
                let shortcut = Shortcut { ctrl, shift, alt, ..shortcut };
                assert_eq!(Shortcut::parse(&shortcut.text()), Some(shortcut));
            }
        }
        for text in ["", "Ctrl ", "Ctrl Save", "none", "F13"] {
            assert_eq!(Shortcut::parse(text), None, "{text}");
        }
    }

    #[test]
    fn it_only_answers_to_the_keys_that_it_names() {
        let is_pressed = |shortcut: Shortcut, input: &Input| shortcut.is_pressed(input, NOTHING);
        assert!(is_pressed(Shortcut::letter('g'), &typed("g")));
        assert!(is_pressed(Shortcut::letter('g'), &typed("G")), "Caps Lock is on");
        assert!(!is_pressed(Shortcut::letter('g'), &Input { shift: true, ..typed("G") }));
        assert!(!is_pressed(Shortcut::letter('g'), &command('g')));
        assert!(is_pressed(Shortcut::command('g'), &command('g')));
        assert!(!is_pressed(Shortcut::command_shift('g'), &command('g')));
        assert!(!is_pressed(Shortcut::command('g'), &Input { shift: true, ..command('g') }));

        let f5 = Shortcut::key(KeyCode::F5);
        let is_down = |code| code == KeyCode::F5;
        assert!(f5.is_pressed(&Input::default(), is_down));
        assert!(!f5.is_pressed(&Input { shift: true, ..Input::default() }, is_down));
        let shifted = Shortcut { shift: true, ..f5 };
        assert!(shifted.is_pressed(&Input { shift: true, ..Input::default() }, is_down));
    }

    /// A slash is on the 7 of a Swedish keyboard, and needs Shift there.
    #[test]
    fn signs_do_not_care_about_shift() {
        let slash = Shortcut::command('/');
        for shift in [false, true] {
            assert!(slash.is_pressed(&Input { shift, ..command('/') }, NOTHING));
            let pressed = Shortcut::pressed(&Input { shift, ..command('/') }, &Controls::default());
            assert_eq!(pressed, Some(slash));
        }
    }

    #[test]
    fn what_was_pressed_is_a_shortcut_that_answers_to_it() {
        let inputs = [
            typed("g"),
            typed(";"),
            Input { shift: true, ..typed("G") },
            command('k'),
            Input { shift: true, ..command('k') },
            Input { alt: true, letters: vec!['l'], ..typed("l") },
        ];
        for input in inputs {
            let pressed = Shortcut::pressed(&input, &Controls::default());
            let pressed = pressed.unwrap_or_else(|| panic!("{input:?}"));
            assert!(pressed.is_pressed(&input, NOTHING), "{input:?} gave {}", pressed.text());
        }
        assert_eq!(Shortcut::pressed(&Input::default(), &Controls::default()), None);
    }

    #[test]
    fn what_writes_text_stays_with_the_text() {
        let is_for_text = |text: &str| Shortcut::parse(text).unwrap().is_for_text();
        for text in ["G", ",", "Shift G", "Alt 8", "Ctrl C", "Ctrl Shift Z", "Space", "Ctrl Left"] {
            assert!(is_for_text(text), "{text}");
        }
        for text in ["F5", "Shift F5", "Ctrl S", "Ctrl Shift A", "Alt Up", "Ctrl ,"] {
            assert!(!is_for_text(text), "{text}");
        }
    }
}
