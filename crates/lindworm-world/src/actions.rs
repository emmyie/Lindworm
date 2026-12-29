use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{Button, SceneError};

const HEADER: &str = "lindworm-actions 1";

macro_rules! keys {
    ($($name:ident $label:literal),+ $(,)?) => {
        /// A key, a mouse button, or a button of a controller. Keys are named by
        /// their place on a US keyboard, and the buttons of a controller as on
        /// those for Xbox.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Key {
            $($name),+
        }

        impl Key {
            pub const ALL: &'static [Key] = &[$(Key::$name),+];

            /// The name in files, such as `PadLeftTrigger`.
            pub fn name(self) -> &'static str {
                match self { $(Key::$name => stringify!($name)),+ }
            }

            /// The name for people, such as `LT`.
            pub fn label(self) -> &'static str {
                match self { $(Key::$name => $label),+ }
            }
        }
    };
}

#[rustfmt::skip]
keys!(
    A "A", B "B", C "C", D "D", E "E", F "F", G "G", H "H", I "I", J "J", K "K", L "L",
    M "M", N "N", O "O", P "P", Q "Q", R "R", S "S", T "T", U "U", V "V", W "W", X "X",
    Y "Y", Z "Z",
    Digit0 "0", Digit1 "1", Digit2 "2", Digit3 "3", Digit4 "4", Digit5 "5", Digit6 "6",
    Digit7 "7", Digit8 "8", Digit9 "9",
    Left "Left", Right "Right", Up "Up", Down "Down",
    Space "Space", Enter "Enter", Shift "Shift", Control "Ctrl", Alt "Alt", Tab "Tab",
    // One of the two of them, so that two people at one keyboard have their own.
    LeftShift "Left Shift", RightShift "Right Shift", LeftControl "Left Ctrl",
    RightControl "Right Ctrl", LeftAlt "Left Alt", RightAlt "Right Alt",
    Escape "Esc", Backspace "Backspace", Insert "Insert", Delete "Delete", Home "Home",
    End "End", PageUp "Page Up", PageDown "Page Down",
    Minus "-", Equal "=", BracketLeft "[", BracketRight "]", Backslash "\\",
    Semicolon ";", Quote "'", Backquote "`", Comma ",", Period ".", Slash "/",
    F1 "F1", F2 "F2", F3 "F3", F4 "F4", F5 "F5", F6 "F6", F7 "F7", F8 "F8", F9 "F9",
    F10 "F10", F12 "F12",
    Numpad0 "Num 0", Numpad1 "Num 1", Numpad2 "Num 2", Numpad3 "Num 3", Numpad4 "Num 4",
    Numpad5 "Num 5", Numpad6 "Num 6", Numpad7 "Num 7", Numpad8 "Num 8", Numpad9 "Num 9",
    MouseLeft "Left click", MouseRight "Right click", MouseMiddle "Middle click",
    // Everything from here on is on a controller.
    PadA "A", PadB "B", PadX "X", PadY "Y",
    PadLeftBumper "LB", PadRightBumper "RB", PadLeftTrigger "LT", PadRightTrigger "RT",
    PadBack "Back", PadStart "Start", PadLeftStick "LS", PadRightStick "RS",
    PadUp "D-pad up", PadDown "D-pad down", PadLeft "D-pad left", PadRight "D-pad right",
);

impl Key {
    pub fn from_name(name: &str) -> Option<Key> {
        Key::ALL.iter().copied().find(|key| key.name() == name)
    }

    /// The two keys that `Shift`, `Control` and `Alt` stand for, or nothing for every
    /// other key.
    pub fn sides(self) -> &'static [Key] {
        match self {
            Key::Shift => &[Key::LeftShift, Key::RightShift],
            Key::Control => &[Key::LeftControl, Key::RightControl],
            Key::Alt => &[Key::LeftAlt, Key::RightAlt],
            _ => &[],
        }
    }

    /// Whether this one says that key, such as `Shift` for `LeftShift`.
    pub fn covers(self, key: Key) -> bool {
        self == key || self.sides().contains(&key)
    }

    pub fn is_on_controller(self) -> bool {
        self as u8 >= Key::PadA as u8
    }

    /// The same as a [`Button`], which not every key is.
    pub(crate) fn button(self) -> Option<Button> {
        // Buttons do not tell the sides apart.
        let either = Key::ALL.iter().copied().find(|key| key.sides().contains(&self));
        let name = either.unwrap_or(self).name();
        Button::ALL.iter().copied().find(|button| button.name() == name)
    }
}

impl From<Button> for Key {
    fn from(button: Button) -> Key {
        Key::from_name(button.name()).expect("every button is a key, too")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stick {
    Left,
    Right,
}

/// One way to do an action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Binding {
    Key(Key),
    /// For up, left, down and right.
    Keys([Key; 4]),
    Stick(Stick),
}

impl Binding {
    pub const WASD: Binding = Binding::Keys([Key::W, Key::A, Key::S, Key::D]);
    pub const ARROWS: Binding = Binding::Keys([Key::Up, Key::Left, Key::Down, Key::Right]);
    pub const D_PAD: Binding =
        Binding::Keys([Key::PadUp, Key::PadLeft, Key::PadDown, Key::PadRight]);

    pub fn is_on_controller(self) -> bool {
        match self {
            Binding::Key(key) => key.is_on_controller(),
            Binding::Keys(keys) => keys.iter().all(|key| key.is_on_controller()),
            Binding::Stick(_) => true,
        }
    }

    pub fn fits(self, kind: ActionKind) -> bool {
        matches!(self, Binding::Key(_)) == (kind == ActionKind::Button)
    }

    /// The name for people, such as `W A S D`.
    pub fn label(self) -> String {
        match self {
            Binding::ARROWS => "Arrow keys".to_owned(),
            Binding::D_PAD => "D-pad".to_owned(),
            Binding::Key(key) => key.label().to_owned(),
            Binding::Keys(keys) => keys.map(Key::label).join(" "),
            Binding::Stick(Stick::Left) => "Left stick".to_owned(),
            Binding::Stick(Stick::Right) => "Right stick".to_owned(),
        }
    }

    /// The line in the file, such as `W A S D` or `PadA`.
    pub fn write(self) -> String {
        match self {
            Binding::Key(key) => key.name().to_owned(),
            Binding::Keys(keys) => keys.map(Key::name).join(" "),
            Binding::Stick(Stick::Left) => "LeftStick".to_owned(),
            Binding::Stick(Stick::Right) => "RightStick".to_owned(),
        }
    }

    pub fn parse(text: &str) -> Option<Binding> {
        match text {
            "LeftStick" => return Some(Binding::Stick(Stick::Left)),
            "RightStick" => return Some(Binding::Stick(Stick::Right)),
            _ => {}
        }
        let keys: Option<Vec<Key>> = text.split_whitespace().map(Key::from_name).collect();
        match keys?.as_slice() {
            [key] => Some(Binding::Key(*key)),
            [up, left, down, right] => Some(Binding::Keys([*up, *left, *down, *right])),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActionKind {
    /// Held or not, such as jumping.
    Button,
    /// A way to go or to look, such as walking.
    Direction,
}

/// Something that the player can do, and the keys for it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Action {
    pub name: String,
    pub kind: ActionKind,
    pub bindings: Vec<Binding>,
    /// Other keys for a second person at the same keyboard. Whoever plays alone can use them
    /// all the same.
    pub second: Vec<Binding>,
}

/// Stands before keys for a second person in the file.
const SECOND: &str = "second ";

impl Action {
    /// Whatever does it, also for a second person.
    pub fn everything(&self) -> impl Iterator<Item = Binding> {
        self.bindings.iter().chain(&self.second).copied()
    }

    /// Everything that does it, as its lines in the file.
    pub fn keys(&self) -> impl Iterator<Item = String> {
        let second = self.second.iter().map(|binding| format!("{SECOND}{}", binding.write()));
        self.bindings.iter().map(|binding| binding.write()).chain(second)
    }

    /// Adds what such a line says.
    ///
    /// # Errors
    ///
    /// If nothing like that can do this action.
    pub fn add_key(&mut self, line: &str) -> Result<(), &'static str> {
        let second = line.strip_prefix(SECOND);
        let binding = Binding::parse(second.unwrap_or(line)).filter(|it| it.fits(self.kind));
        let binding = binding.ok_or(match self.kind {
            ActionKind::Button => "expected the name of a key",
            ActionKind::Direction => "expected four keys for up, left, down and right, or a stick",
        })?;
        match second {
            Some(_) if binding.is_on_controller() => {
                return Err("only keys on the keyboard can be for a second person");
            }
            Some(_) => self.second.push(binding),
            None => self.bindings.push(binding),
        }
        Ok(())
    }
}

/// The actions of a game. Rules ask for them by name, with
/// [`Keys::held`](crate::Keys::held) and
/// [`Keys::direction_of`](crate::Keys::direction_of).
///
/// The editor keeps them in the file `input.actions`.
///
/// ```
/// use lindworm_world::Actions;
///
/// let text = "lindworm-actions 1
///
/// direction move
///   W A S D
///   second Up Left Down Right
///
/// button jump
///   Space
///   PadA
///   second Enter
/// ";
/// let actions = Actions::parse(text).unwrap();
/// assert_eq!(actions.get("move").unwrap().bindings[0].label(), "W A S D");
/// assert_eq!(actions.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Actions(pub Vec<Action>);

impl Actions {
    /// The most actions of each kind. A tick of a run has no space for more.
    pub const fn most(kind: ActionKind) -> u32 {
        match kind {
            ActionKind::Button => 128,
            ActionKind::Direction => 8,
        }
    }

    pub fn get(&self, name: &str) -> Option<&Action> {
        self.0.iter().find(|action| action.name == name)
    }

    pub fn of_kind(&self, kind: ActionKind) -> impl Iterator<Item = &Action> {
        self.0.iter().filter(move |action| action.kind == kind)
    }

    /// Where an action is among those of its kind. That is its place in a
    /// [`Pad`](crate::Pad).
    pub fn place(&self, name: &str, kind: ActionKind) -> Option<u32> {
        let mut all = (0..).zip(self.of_kind(kind));
        all.find(|(_, action)| action.name == name).map(|(place, _)| place)
    }

    /// Whether there is space for another one.
    pub fn has_space(&self, kind: ActionKind) -> bool {
        (self.of_kind(kind).count() as u32) < Actions::most(kind)
    }

    /// # Errors
    ///
    /// If the text is something else, with the first line that is wrong.
    pub fn parse(text: &str) -> Result<Actions, SceneError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(SceneError { line: 1, problem: "expected `lindworm-actions 1`" });
        }
        let mut actions = Actions::default();
        for (line, number) in lines.zip(2..) {
            if !line.trim().is_empty() {
                actions.read_line(line).map_err(|problem| SceneError { line: number, problem })?;
            }
        }
        Ok(actions)
    }

    pub fn write(&self) -> String {
        format!("{HEADER}\n{}", self.write_all())
    }

    /// Everything after the first line, which is the same inside of a scene.
    pub(crate) fn write_all(&self) -> String {
        let mut text = String::new();
        for action in &self.0 {
            let kind = match action.kind {
                ActionKind::Button => "button",
                ActionKind::Direction => "direction",
            };
            text.push_str(&format!("\n{kind} {}\n", action.name));
            action.keys().for_each(|key| text.push_str(&format!("  {key}\n")));
        }
        text
    }

    /// Whether a line starts an action.
    pub(crate) fn is_start(line: &str) -> bool {
        line.starts_with("button ") || line.starts_with("direction ")
    }

    pub(crate) fn read_line(&mut self, line: &str) -> Result<(), &'static str> {
        if let Some(key) = line.strip_prefix("  ") {
            let action = self.0.last_mut().ok_or("expected a `button` or `direction` first")?;
            return action.add_key(key);
        }
        let (kind, name) = match line.split_once(' ') {
            Some(("button", name)) => (ActionKind::Button, name),
            Some(("direction", name)) => (ActionKind::Direction, name),
            _ => return Err("expected `button` or `direction`, and a name"),
        };
        if !is_action_name(name) {
            return Err("expected a name of letters, digits and _");
        }
        if self.get(name).is_some() {
            return Err("there already is an action with this name");
        }
        if !self.has_space(kind) {
            return Err("there can be at most 128 buttons and 8 directions");
        }
        self.0.push(Action {
            name: name.to_owned(),
            kind,
            bindings: Vec::new(),
            second: Vec::new(),
        });
        Ok(())
    }

    /// Whether an input means the same with both lists. The keys can be others.
    pub fn reads_like(&self, other: &Actions) -> bool {
        [ActionKind::Button, ActionKind::Direction].into_iter().all(|kind| {
            let names = self.of_kind(kind).map(|action| &action.name);
            names.eq(other.of_kind(kind).map(|action| &action.name))
        })
    }

    /// Where an action was in an older list. One that has another name by now is
    /// known by its place.
    fn place_before(&self, action: &Action, old: &Actions) -> Option<u32> {
        if let Some(place) = old.place(&action.name, action.kind) {
            return Some(place);
        }
        let place = self.0.iter().position(|other| other.name == action.name)?;
        let before = old.0.get(place).filter(|before| before.kind == action.kind)?;
        let is_gone = self.get(&before.name).is_none();
        old.place(&before.name, before.kind).filter(|_| is_gone)
    }

    /// Where each action finds its value in a run that was played with an older
    /// list.
    pub fn since(&self, old: &Actions) -> Translation {
        let sources = |kind| {
            let source = |action: &Action| match self.place_before(action, old) {
                Some(place) => Source::Action(place),
                None => Source::Buttons(buttons_of(action)),
            };
            self.of_kind(kind).map(source).collect()
        };
        Translation {
            is_same: self.reads_like(old),
            buttons: sources(ActionKind::Button),
            directions: sources(ActionKind::Direction),
        }
    }
}

/// Whether an action can have this name. It is also written into texts, as in
/// `Press {jump}`.
pub fn is_action_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_')
}

/// How to read a run that was played with other actions. See [`Actions::since`].
pub struct Translation {
    pub(crate) is_same: bool,
    pub(crate) buttons: Vec<Source>,
    pub(crate) directions: Vec<Source>,
}

/// Where the value of an action comes from.
pub(crate) enum Source {
    /// The place of the action in the older list.
    Action(u32),
    /// There was no such action, so the keys tell. Each of these is one button, or
    /// four for up, left, down and right.
    Buttons(Vec<Vec<Option<Button>>>),
}

fn buttons_of(action: &Action) -> Vec<Vec<Option<Button>>> {
    let buttons = action.everything().filter_map(|binding| match binding {
        Binding::Key(key) => Some(Vec::from([key.button()])),
        Binding::Keys(keys) => Some(keys.iter().map(|key| key.button()).collect()),
        Binding::Stick(_) => None,
    });
    buttons.collect()
}
