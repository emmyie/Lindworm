use std::collections::VecDeque;

use lindworm_app::{Controls, KeyCode, MouseButton, PadButton};
use lindworm_link::{DrawnLook, KeyInfo, Scenery, WishInfo};
use lindworm_world::{
    Action, ActionKind, Actions, Binding, Button, Entry, Key, Pad, Piece, Stick, Ways, pieces,
    way_of_keys,
};

/// A stick that nobody touches is rarely exactly in its middle, and does not always
/// reach its edge. Both are parts of the way from the middle to the edge.
const DEAD_ZONE: f32 = 0.2;
const EDGE: f32 = 0.95;
/// A wheel that turns while no tick runs is not remembered further than this.
const MOST_WHEEL: f32 = 4.0;
/// How far to push a stick to choose it, or to show that the controller is used.
const PUSHED: f32 = 0.6;

/// Turns keys, mouse and controllers into what the player does, and remembers which
/// keys they chose for it.
#[derive(Default)]
pub struct KeyReader {
    /// What the game came with.
    first: Actions,
    now: Actions,
    /// Every key that is down, and those that were not in the frame before.
    held: Vec<Key>,
    new: Vec<Key>,
    /// What went down since the last tick, also if it is up again. Otherwise the game would
    /// miss a quick tap between two frames.
    tapped: Vec<Key>,
    /// What was down in the last tick.
    told: Vec<Key>,
    /// Where the left and the right stick point.
    sticks: [[f32; 2]; 2],
    /// A stick that is pushed far, and whether it was not in the frame before.
    pushed: Option<Stick>,
    is_new_push: bool,
    /// The names of all controllers.
    controllers: Vec<String>,
    asked: Option<Asked>,
    /// Texts name the keys of whatever was used last.
    uses_controller: bool,
    /// Whether the player writes, so that the game needs letters.
    is_writing: bool,
    /// What was typed and is not in a pad yet. There is one letter in each.
    letters: VecDeque<char>,
    /// How far the wheel turned that is not in a pad yet.
    wheel: f32,
}

/// The player is asked for another key.
struct Asked {
    action: String,
    choosing: Choosing,
    /// It is done, but the new key must be let go before the game may notice it.
    is_done: bool,
}

/// Waits until everything was pressed that an action needs.
pub struct Choosing {
    kind: ActionKind,
    /// The first keys of a direction, which needs four.
    keys: Vec<Key>,
}

impl Choosing {
    pub fn new(kind: ActionKind) -> Choosing {
        Choosing { kind, keys: Vec::new() }
    }

    /// What was pressed so far for a direction: up, left, down and right.
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// Looks at what is new in this frame, and returns what was chosen.
    pub fn look(&mut self, reader: &KeyReader) -> Option<Binding> {
        if self.kind == ActionKind::Button {
            return reader.new.first().map(|key| Binding::Key(*key));
        }
        if let Some(stick) = reader.pushed.filter(|_| reader.is_new_push) {
            return Some(Binding::Stick(stick));
        }
        for key in &reader.new {
            // Half of them on a controller would fit nobody's hands.
            let is_other = |first: &Key| first.is_on_controller() != key.is_on_controller();
            if self.keys.first().is_some_and(is_other) {
                self.keys.clear();
            }
            self.keys.push(*key);
        }
        self.keys.first_chunk::<4>().map(|keys| Binding::Keys(*keys))
    }
}

impl KeyReader {
    pub fn new(actions: &Actions) -> KeyReader {
        KeyReader { first: actions.clone(), now: actions.clone(), ..KeyReader::default() }
    }

    /// The keys that the game came with.
    pub fn first(&self) -> &Actions {
        &self.first
    }

    /// Every key that is down.
    pub fn held(&self) -> &[Key] {
        &self.held
    }

    pub fn controllers(&self) -> &[String] {
        &self.controllers
    }

    /// Whether this key or stick is used right now.
    pub fn is_used(&self, binding: Binding) -> bool {
        match binding {
            Binding::Key(key) => self.is_down(key),
            Binding::Keys(keys) => keys.iter().any(|key| self.is_down(*key)),
            Binding::Stick(stick) => length(self.sticks[stick as usize]) > DEAD_ZONE,
        }
    }

    /// Whether the next tick finds this key down.
    fn is_down(&self, key: Key) -> bool {
        (self.held.contains(&key) || self.tapped.contains(&key)) && !self.is_again(key)
    }

    /// Whether the key was let go and pressed again since the last tick. A tick has to find it
    /// up in between, or the rules would think that it was held all the time.
    fn is_again(&self, key: Key) -> bool {
        self.told.contains(&key) && self.tapped.contains(&key)
    }

    /// Notices what is down. Call it once per frame, before anything else.
    pub fn read(&mut self, controls: &Controls) {
        let all = || Key::ALL.iter().copied();
        let held = all().filter(|key| is_held(controls, *key)).collect();
        let tapped = all().filter(|key| went_down(controls, *key)).collect();
        let sticks = [Stick::Left, Stick::Right].map(|stick| stick_of(controls, stick));
        self.notice(held, tapped, sticks);
        self.wheel = (self.wheel + controls.scrolled).clamp(-MOST_WHEEL, MOST_WHEEL);
        if self.is_writing {
            self.letters.extend(controls.text.chars());
            self.letters.extend(controls.typed(KeyCode::Backspace).then_some(Entry::DELETE));
        }
        self.controllers = controls.gamepads.iter().map(|gamepad| gamepad.name.clone()).collect();
    }

    /// `tapped` are the keys that went down since the last frame.
    fn notice(&mut self, held: Vec<Key>, tapped: Vec<Key>, sticks: [[f32; 2]; 2]) {
        let is_new = |key: &Key| !self.held.contains(key) || tapped.contains(key);
        let is_up = |key: &Key| !held.contains(key);
        let new = held.iter().copied().filter(is_new);
        self.new = new.chain(tapped.iter().copied().filter(is_up)).collect();
        self.held = held;
        self.tapped.retain(|key| !tapped.contains(key));
        self.tapped.extend(tapped);
        self.sticks = sticks;
        let is_pushed = |stick: &Stick| length(sticks[*stick as usize]) > PUSHED;
        let pushed = [Stick::Left, Stick::Right].into_iter().find(is_pushed);
        self.is_new_push = pushed.is_some() && pushed != self.pushed;
        self.pushed = pushed;
        if let Some(key) = self.new.last() {
            self.uses_controller = key.is_on_controller();
        }
        self.uses_controller |= self.is_new_push;
        self.choose();
    }

    /// Whether the player writes into an [`Entry`]. Otherwise, letters do not become a part
    /// of the run.
    pub fn set_writing(&mut self, is_writing: bool) {
        self.is_writing = is_writing;
        if !is_writing {
            self.letters.clear();
        }
    }

    /// A tick has got the last [`pad`](KeyReader::pad), so the next letter can follow.
    pub fn next_tick(&mut self) {
        let (told, again) = Key::ALL
            .iter()
            .filter(|key| self.is_down(**key) || self.is_again(**key))
            .partition(|key| !self.is_again(**key));
        // These follow in the next one.
        (self.told, self.tapped) = (told, again);
        self.letters.pop_front();
        self.wheel -= self.wheel.trunc();
    }

    /// No tick is coming that could need a quick tap, for example because the game is paused.
    pub fn forget_taps(&mut self) {
        self.tapped.clear();
    }

    /// What the player does. `mouse` is where it points, as in [`Pad::new`].
    pub fn pad(&self, mouse: [i16; 2]) -> Pad {
        if self.asked.is_some() {
            return Pad::new(std::iter::empty(), mouse);
        }
        let buttons = Button::ALL.iter().copied();
        let buttons = buttons.filter(|button| self.is_down(Key::from(*button)));
        let does = |action: &Action| action.bindings.iter().any(|binding| self.is_used(*binding));
        let actions = (0..).zip(self.now.of_kind(ActionKind::Button));
        let actions = actions.filter(|(_, action)| does(action)).map(|(place, _)| place);
        let mut ways = Ways::default();
        for (way, action) in ways.iter_mut().zip(self.now.of_kind(ActionKind::Direction)) {
            *way = self.way(action);
        }
        let pad = Pad::new(buttons, mouse).with_actions(actions, ways);
        let pad = pad.with_controller(self.uses_controller).with_wheel(self.wheel as i8);
        pad.with_letter(self.letters.front().copied())
    }

    /// Keys are stronger than sticks, and the stick that is pushed further is
    /// stronger than the other one.
    fn way(&self, action: &Action) -> [i8; 2] {
        let keys = action.bindings.iter().filter_map(|binding| match binding {
            Binding::Keys(keys) => Some(keys.map(|key| self.is_down(key))),
            _ => None,
        });
        let way = way_of_keys(keys);
        if way != [0, 0] {
            return way;
        }
        let sticks = action.bindings.iter().filter_map(|binding| match binding {
            Binding::Stick(stick) => Some(self.sticks[*stick as usize]),
            _ => None,
        });
        let furthest = sticks.max_by(|one, other| length(*one).total_cmp(&length(*other)));
        way_of_stick(furthest.unwrap_or_default())
    }

    // Other keys

    /// Does what the rules asked for.
    pub fn grant(&mut self, wish: &WishInfo) {
        match wish {
            WishInfo::NewKey(name) => {
                self.asked = self.now.get(name).map(|action| Asked {
                    action: name.clone(),
                    choosing: Choosing::new(action.kind),
                    is_done: false,
                });
            }
            WishInfo::FirstKeys => self.now = self.first.clone(),
            // This is for whoever shows the game.
            WishInfo::Quit => {}
        }
    }

    /// Gives the action that the rules asked about the key that was pressed for it.
    fn choose(&mut self) {
        let Some(mut asked) = self.asked.take() else { return };
        // What is pressed now is meant for the question, and not for the game.
        self.tapped.clear();
        if asked.is_done {
            let is_idle = self.held.is_empty() && self.pushed.is_none();
            self.asked = (!is_idle).then_some(asked);
            return;
        }
        if self.new.contains(&Key::Escape) {
            asked.is_done = true;
        } else if let Some(binding) = asked.choosing.look(self) {
            asked.is_done = true;
            let action = self.now.0.iter_mut().find(|action| action.name == asked.action);
            if let Some(action) = action {
                // Those for the keyboard stay when one for the controller is chosen,
                // and the other way round.
                let is_controller = binding.is_on_controller();
                action.bindings.retain(|old| old.is_on_controller() != is_controller);
                action.bindings.push(binding);
            }
        }
        self.asked = Some(asked);
    }

    /// What the player chose, to be saved. Actions with the keys that the game came
    /// with are left out, so that a later version of it can still change them.
    pub fn chosen(&self) -> Actions {
        let is_new = |action: &&Action| self.first.get(&action.name) != Some(*action);
        Actions(self.now.0.iter().filter(is_new).cloned().collect())
    }

    /// Brings back what was saved. Actions that the game no longer has are left out.
    pub fn take_over(&mut self, chosen: &Actions) {
        for action in &mut self.now.0 {
            let saved = chosen.get(&action.name).filter(|saved| saved.kind == action.kind);
            if let Some(saved) = saved {
                action.bindings.clone_from(&saved.bindings);
            }
        }
    }

    // The keys in texts

    /// Puts the keys into texts that name an action, such as `Press {jump}`.
    pub fn fill_in(&self, scenery: &mut Scenery) {
        for item in &mut scenery.items {
            if let DrawnLook::Text(words) = &mut item.look
                && words.text.contains('{')
            {
                words.keys = self.keys_in(&words.text);
            }
        }
    }

    fn keys_in(&self, text: &str) -> Vec<KeyInfo> {
        let key = |piece| match piece {
            Piece::Action(name) => Some(self.key_for(self.now.get(name)?)),
            _ => None,
        };
        pieces(text).into_iter().filter_map(key).collect()
    }

    fn key_for(&self, action: &Action) -> KeyInfo {
        let (name, label) = self.label(action);
        KeyInfo { action: action.name.clone(), name, label }
    }

    /// The name of the key, and what people call it.
    fn label(&self, action: &Action) -> (String, String) {
        let asked = self.asked.as_ref().filter(|asked| asked.action == action.name);
        if let Some(asked) = asked.filter(|asked| !asked.is_done) {
            let keys = asked.choosing.keys.iter().map(|key| key.label());
            let label = keys.chain(["(press a key)"]).collect::<Vec<_>>().join(" ");
            return (String::new(), label);
        }
        let fits = |binding: &&Binding| binding.is_on_controller() == self.uses_controller;
        let binding = action.bindings.iter().find(fits).or(action.bindings.first());
        let of = |binding: &Binding| (binding.write(), binding.label());
        binding.map_or_else(|| (String::new(), "-".to_owned()), of)
    }
}

fn length([x, y]: [f32; 2]) -> f32 {
    x.hypot(y)
}

/// Where a stick points, on the controller where it is pushed the furthest.
fn stick_of(controls: &Controls, stick: Stick) -> [f32; 2] {
    let sticks = controls.gamepads.iter().map(|gamepad| gamepad.sticks[stick as usize]);
    let furthest = sticks.max_by(|one, other| length(*one).total_cmp(&length(*other)));
    furthest.unwrap_or_default()
}

/// The same in the units of a [`Pad`].
fn way_of_stick(stick: [f32; 2]) -> [i8; 2] {
    let length = length(stick);
    if length < DEAD_ZONE {
        return [0, 0];
    }
    let part = ((length - DEAD_ZONE) / (EDGE - DEAD_ZONE)).min(1.0);
    stick.map(|axis| (axis / length * part * f32::from(Pad::WAY_UNIT)).round() as i8)
}

fn is_held(controls: &Controls, key: Key) -> bool {
    match place_of(key) {
        On::Keyboard(codes) => codes.iter().any(|code| controls.key(*code)),
        On::Mouse(button) => controls.button(button),
        On::Controller(button) => controls.pad_button(button),
    }
}

/// Whether the key went down since the last frame. Controllers only tell what is down.
fn went_down(controls: &Controls, key: Key) -> bool {
    match place_of(key) {
        On::Keyboard(codes) => codes.iter().any(|code| controls.pressed(*code)),
        On::Mouse(button) => controls.clicked(button),
        On::Controller(_) => false,
    }
}

/// Where a key is found.
enum On {
    Keyboard(&'static [KeyCode]),
    Mouse(MouseButton),
    Controller(PadButton),
}

#[rustfmt::skip]
fn place_of(key: Key) -> On {
    use KeyCode as Code;
    use On::{Controller, Keyboard, Mouse};
    match key {
        Key::A => Keyboard(&[Code::KeyA]),
        Key::B => Keyboard(&[Code::KeyB]),
        Key::C => Keyboard(&[Code::KeyC]),
        Key::D => Keyboard(&[Code::KeyD]),
        Key::E => Keyboard(&[Code::KeyE]),
        Key::F => Keyboard(&[Code::KeyF]),
        Key::G => Keyboard(&[Code::KeyG]),
        Key::H => Keyboard(&[Code::KeyH]),
        Key::I => Keyboard(&[Code::KeyI]),
        Key::J => Keyboard(&[Code::KeyJ]),
        Key::K => Keyboard(&[Code::KeyK]),
        Key::L => Keyboard(&[Code::KeyL]),
        Key::M => Keyboard(&[Code::KeyM]),
        Key::N => Keyboard(&[Code::KeyN]),
        Key::O => Keyboard(&[Code::KeyO]),
        Key::P => Keyboard(&[Code::KeyP]),
        Key::Q => Keyboard(&[Code::KeyQ]),
        Key::R => Keyboard(&[Code::KeyR]),
        Key::S => Keyboard(&[Code::KeyS]),
        Key::T => Keyboard(&[Code::KeyT]),
        Key::U => Keyboard(&[Code::KeyU]),
        Key::V => Keyboard(&[Code::KeyV]),
        Key::W => Keyboard(&[Code::KeyW]),
        Key::X => Keyboard(&[Code::KeyX]),
        Key::Y => Keyboard(&[Code::KeyY]),
        Key::Z => Keyboard(&[Code::KeyZ]),
        Key::Digit0 => Keyboard(&[Code::Digit0]),
        Key::Digit1 => Keyboard(&[Code::Digit1]),
        Key::Digit2 => Keyboard(&[Code::Digit2]),
        Key::Digit3 => Keyboard(&[Code::Digit3]),
        Key::Digit4 => Keyboard(&[Code::Digit4]),
        Key::Digit5 => Keyboard(&[Code::Digit5]),
        Key::Digit6 => Keyboard(&[Code::Digit6]),
        Key::Digit7 => Keyboard(&[Code::Digit7]),
        Key::Digit8 => Keyboard(&[Code::Digit8]),
        Key::Digit9 => Keyboard(&[Code::Digit9]),
        Key::Left => Keyboard(&[Code::ArrowLeft]),
        Key::Right => Keyboard(&[Code::ArrowRight]),
        Key::Up => Keyboard(&[Code::ArrowUp]),
        Key::Down => Keyboard(&[Code::ArrowDown]),
        Key::Space => Keyboard(&[Code::Space]),
        Key::Enter => Keyboard(&[Code::Enter, Code::NumpadEnter]),
        Key::Shift => Keyboard(&[Code::ShiftLeft, Code::ShiftRight]),
        Key::Control => Keyboard(&[Code::ControlLeft, Code::ControlRight]),
        Key::Alt => Keyboard(&[Code::AltLeft, Code::AltRight]),
        Key::Tab => Keyboard(&[Code::Tab]),
        Key::Escape => Keyboard(&[Code::Escape]),
        Key::Backspace => Keyboard(&[Code::Backspace]),
        Key::Insert => Keyboard(&[Code::Insert]),
        Key::Delete => Keyboard(&[Code::Delete]),
        Key::Home => Keyboard(&[Code::Home]),
        Key::End => Keyboard(&[Code::End]),
        Key::PageUp => Keyboard(&[Code::PageUp]),
        Key::PageDown => Keyboard(&[Code::PageDown]),
        Key::Minus => Keyboard(&[Code::Minus]),
        Key::Equal => Keyboard(&[Code::Equal]),
        Key::BracketLeft => Keyboard(&[Code::BracketLeft]),
        Key::BracketRight => Keyboard(&[Code::BracketRight]),
        Key::Backslash => Keyboard(&[Code::Backslash]),
        Key::Semicolon => Keyboard(&[Code::Semicolon]),
        Key::Quote => Keyboard(&[Code::Quote]),
        Key::Backquote => Keyboard(&[Code::Backquote]),
        Key::Comma => Keyboard(&[Code::Comma]),
        Key::Period => Keyboard(&[Code::Period]),
        Key::Slash => Keyboard(&[Code::Slash]),
        Key::F1 => Keyboard(&[Code::F1]),
        Key::F2 => Keyboard(&[Code::F2]),
        Key::F3 => Keyboard(&[Code::F3]),
        Key::F4 => Keyboard(&[Code::F4]),
        Key::F5 => Keyboard(&[Code::F5]),
        Key::F6 => Keyboard(&[Code::F6]),
        Key::F7 => Keyboard(&[Code::F7]),
        Key::F8 => Keyboard(&[Code::F8]),
        Key::F9 => Keyboard(&[Code::F9]),
        Key::F10 => Keyboard(&[Code::F10]),
        Key::F12 => Keyboard(&[Code::F12]),
        Key::Numpad0 => Keyboard(&[Code::Numpad0]),
        Key::Numpad1 => Keyboard(&[Code::Numpad1]),
        Key::Numpad2 => Keyboard(&[Code::Numpad2]),
        Key::Numpad3 => Keyboard(&[Code::Numpad3]),
        Key::Numpad4 => Keyboard(&[Code::Numpad4]),
        Key::Numpad5 => Keyboard(&[Code::Numpad5]),
        Key::Numpad6 => Keyboard(&[Code::Numpad6]),
        Key::Numpad7 => Keyboard(&[Code::Numpad7]),
        Key::Numpad8 => Keyboard(&[Code::Numpad8]),
        Key::Numpad9 => Keyboard(&[Code::Numpad9]),
        Key::MouseLeft => Mouse(MouseButton::Left),
        Key::MouseRight => Mouse(MouseButton::Right),
        Key::MouseMiddle => Mouse(MouseButton::Middle),
        Key::PadA => Controller(PadButton::A),
        Key::PadB => Controller(PadButton::B),
        Key::PadX => Controller(PadButton::X),
        Key::PadY => Controller(PadButton::Y),
        Key::PadLeftBumper => Controller(PadButton::LeftBumper),
        Key::PadRightBumper => Controller(PadButton::RightBumper),
        Key::PadLeftTrigger => Controller(PadButton::LeftTrigger),
        Key::PadRightTrigger => Controller(PadButton::RightTrigger),
        Key::PadBack => Controller(PadButton::Back),
        Key::PadStart => Controller(PadButton::Start),
        Key::PadLeftStick => Controller(PadButton::LeftStick),
        Key::PadRightStick => Controller(PadButton::RightStick),
        Key::PadUp => Controller(PadButton::Up),
        Key::PadDown => Controller(PadButton::Down),
        Key::PadLeft => Controller(PadButton::Left),
        Key::PadRight => Controller(PadButton::Right),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIONS: &str = "lindworm-actions 1

direction move
  W A S D
  LeftStick

button shoot
  MouseLeft
  PadRightTrigger
";

    fn reader() -> KeyReader {
        KeyReader::new(&Actions::parse(ACTIONS).unwrap())
    }

    fn hold(reader: &mut KeyReader, keys: &[Key]) -> Pad {
        push(reader, keys, [0.0; 2])
    }

    fn push(reader: &mut KeyReader, keys: &[Key], left: [f32; 2]) -> Pad {
        reader.notice(keys.to_vec(), Vec::new(), [left, [0.0; 2]]);
        reader.pad([0, 0]).with_controller(false)
    }

    fn first(way: [i8; 2]) -> Ways {
        let mut ways = Ways::default();
        ways[0] = way;
        ways
    }

    /// The first button action, and where the first direction points.
    fn doing(shoots: bool, way: [i8; 2]) -> Pad {
        Pad::default().with_actions(shoots.then_some(0).into_iter(), first(way))
    }

    fn text(reader: &KeyReader) -> String {
        let keys = reader.keys_in("{move}, {shoot}, {other}");
        assert!(keys.iter().all(|key| key.action != "other"), "there is no such action");
        keys.into_iter().map(|key| key.label).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn each_letter_is_typed_in_one_tick() {
        let mut reader = reader();
        let type_and_scroll = |reader: &mut KeyReader, text: &str, scrolled: f32| {
            let mut controls = Controls::default();
            (controls.text, controls.scrolled) = (text.to_owned(), scrolled);
            reader.read(&controls);
        };
        type_and_scroll(&mut reader, "wasd", 0.0);
        assert_eq!(reader.pad([0, 0]), Pad::default(), "nobody writes");
        reader.set_writing(true);
        type_and_scroll(&mut reader, "Hi", 1.5);
        let typed = |letter| Pad::default().with_letter(letter);
        assert_eq!(reader.pad([0, 0]), typed(Some('H')).with_wheel(1));
        type_and_scroll(&mut reader, "", 0.0);
        assert_eq!(reader.pad([0, 0]), typed(Some('H')).with_wheel(1), "no tick has got it");
        reader.next_tick();
        type_and_scroll(&mut reader, "", 0.5);
        assert_eq!(reader.pad([0, 0]), typed(Some('i')).with_wheel(1), "two halves");
        reader.next_tick();
        assert_eq!(reader.pad([0, 0]), Pad::default());

        reader.notice(vec![Key::PadRightTrigger], Vec::new(), [[0.0; 2]; 2]);
        assert_eq!(reader.pad([0, 0]), doing(true, [0, 0]).with_controller(true));
    }

    #[test]
    fn keys_and_sticks_do_the_same() {
        let mut reader = reader();
        assert_eq!(hold(&mut reader, &[Key::PadRightTrigger]), doing(true, [0, 0]));
        assert_eq!(push(&mut reader, &[], [0.0, 1.0]), doing(false, [0, 127]));
        assert_eq!(push(&mut reader, &[], [0.1, -0.1]), doing(false, [0, 0]), "nobody touches it");
        let slow = push(&mut reader, &[], [-0.5, 0.0]);
        assert_eq!(slow, doing(false, [-51, 0]), "walks slowly");
        let both = push(&mut reader, &[Key::D], [-1.0, 0.0]);
        assert_eq!(both, hold(&mut reader, &[Key::D]), "keys are stronger");
        // The rules see to it that this is not faster.
        let pad = hold(&mut reader, &[Key::W, Key::D]);
        let buttons = Pad::new([Button::W, Button::D].into_iter(), [0, 0]);
        assert_eq!(pad, buttons.with_actions([].into_iter(), first([127, 127])));
    }

    #[test]
    fn a_quick_tap_between_two_frames_counts_for_one_tick() {
        let mut reader = reader();
        let mouse = [Key::MouseLeft];
        let shoots = Pad::new([Button::MouseLeft].into_iter(), [0, 0]);
        let shoots = shoots.with_actions([0].into_iter(), Ways::default());
        let nothing = Pad::default();
        let mut frame = |held: &[Key], tapped: &[Key], ticks: usize| {
            reader.notice(held.to_vec(), tapped.to_vec(), [[0.0; 2]; 2]);
            let pads = (0..ticks).map(|_| {
                let pad = reader.pad([0, 0]).with_controller(false);
                reader.next_tick();
                pad
            });
            pads.collect::<Vec<Pad>>()
        };
        assert_eq!(frame(&[], &mouse, 3), [shoots, nothing, nothing], "slow pictures");
        assert_eq!(frame(&[], &mouse, 1), [shoots]);
        assert_eq!(frame(&[], &mouse, 2), [nothing, shoots], "two taps, and not a long one");
        assert_eq!(frame(&[], &[], 1), [nothing]);
        // Quick pictures, most of which have no tick.
        frame(&mouse, &mouse, 0);
        frame(&[], &[], 0);
        assert_eq!(frame(&[], &[], 2), [shoots, nothing]);
        assert_eq!(frame(&mouse, &mouse, 2), [shoots, shoots], "it is held");
        // Let go and pressed again between two pictures, also with a tick only in later ones.
        assert_eq!(frame(&mouse, &mouse, 3), [nothing, shoots, shoots]);
        assert_eq!(frame(&mouse, &mouse, 1), [nothing]);
        assert_eq!(frame(&mouse, &[], 0), []);
        assert_eq!(frame(&mouse, &[], 1), [shoots]);
        assert_eq!(frame(&[], &[], 1), [nothing]);
    }

    #[test]
    fn a_key_that_is_up_again_before_the_next_picture_is_not_missed() {
        let mut reader = reader();
        let mut controls = Controls::default();
        controls.tap(KeyCode::Space);
        reader.read(&controls);
        assert_eq!(reader.pad([0, 0]), Pad::new([Button::Space].into_iter(), [0, 0]));
        reader.next_tick();
        assert_eq!(reader.pad([0, 0]), Pad::default());
    }

    #[test]
    fn a_quick_tap_can_be_the_new_key_and_does_nothing_else() {
        let mut reader = reader();
        reader.grant(&WishInfo::NewKey("shoot".to_owned()));
        reader.notice(Vec::new(), vec![Key::K], [[0.0; 2]; 2]);
        assert_eq!(text(&reader), "W A S D, K");
        reader.notice(Vec::new(), Vec::new(), [[0.0; 2]; 2]);
        assert_eq!(reader.pad([0, 0]), Pad::default(), "it was the answer");
        reader.notice(Vec::new(), vec![Key::K], [[0.0; 2]; 2]);
        assert!(reader.pad([0, 0]) != Pad::default());
    }

    #[test]
    fn a_player_can_choose_another_key() {
        let mut reader = reader();
        assert_eq!(text(&reader), "W A S D, Left click");
        // The key that opened the question does not answer it.
        hold(&mut reader, &[Key::K]);
        reader.grant(&WishInfo::NewKey("shoot".to_owned()));
        assert_eq!(hold(&mut reader, &[Key::K]), Pad::default());
        assert_eq!(text(&reader), "W A S D, (press a key)");
        // It must be let go before it does anything.
        assert_eq!(hold(&mut reader, &[Key::K, Key::F]), Pad::default());
        assert_eq!(hold(&mut reader, &[Key::F]), Pad::default());
        hold(&mut reader, &[]);
        assert_eq!(text(&reader), "W A S D, F");
        assert!(hold(&mut reader, &[Key::F]) != Pad::default());
        assert_eq!(hold(&mut reader, &[Key::PadRightTrigger]), doing(true, [0, 0]), "it stays");

        // What was chosen comes back in the next game, and only that.
        let saved = Actions::parse(&reader.chosen().write()).unwrap();
        assert_eq!(saved.0.len(), 1);
        let mut next = self::reader();
        next.take_over(&saved);
        assert_eq!(text(&next), "W A S D, F");
        next.grant(&WishInfo::FirstKeys);
        assert_eq!(text(&next), "W A S D, Left click");
    }

    #[test]
    fn a_direction_takes_four_keys_or_a_stick() {
        let mut reader = reader();
        reader.grant(&WishInfo::NewKey("move".to_owned()));
        for (key, shown) in [(Key::I, "I"), (Key::J, "I J"), (Key::K, "I J K")] {
            hold(&mut reader, &[key]);
            hold(&mut reader, &[]);
            let shown = format!("{shown} (press a key)");
            assert!(text(&reader).starts_with(&shown), "{}", text(&reader));
        }
        hold(&mut reader, &[Key::L]);
        hold(&mut reader, &[]);
        assert!(text(&reader).starts_with("I J K L,"), "{}", text(&reader));
        assert_eq!(hold(&mut reader, &[Key::L]), doing(false, [127, 0]));

        // Escape leaves everything as it was.
        hold(&mut reader, &[]);
        reader.grant(&WishInfo::NewKey("move".to_owned()));
        push(&mut reader, &[Key::Escape], [0.0; 2]);
        push(&mut reader, &[], [0.0; 2]);
        assert!(text(&reader).starts_with("I J K L,"), "{}", text(&reader));
        assert_eq!(push(&mut reader, &[], [1.0, 0.0]), doing(false, [127, 0]));
    }
}
