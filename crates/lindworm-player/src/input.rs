use std::collections::VecDeque;

use lindworm_app::{Controls, Gamepad, KeyCode, MouseButton, PadButton};
use lindworm_link::{DrawnLook, KeyInfo, Scenery, SettingsInfo, WishInfo};
use lindworm_world::{
    Action, ActionKind, Actions, Binding, Button, Entry, Key, Pad, Pads, Piece, Ways, pieces,
    way_of_keys,
};

use crate::hands::{DEAD_ZONE, Hands, Seen, length};
use crate::seats::{Device, Seat, Seats};

/// A stick does not always reach its edge. This is a part of the way from the middle to it.
const EDGE: f32 = 0.95;
/// A wheel that turns while no tick runs is not remembered further than this.
const MOST_WHEEL: f32 = 4.0;

/// Turns keys, mouse and controllers into what each player does, and remembers which keys
/// they chose for it.
pub struct KeyReader {
    /// What the game came with.
    first: Actions,
    now: Actions,
    /// The keys that a player chose. They no longer are for a second person.
    taken: Vec<Key>,
    /// Those on the keyboard, and then those on each controller.
    hands: Vec<Hands>,
    controllers: Vec<Gamepad>,
    asked: Option<Asked>,
    /// What was used last. Texts name its keys.
    last: Device,
    seats: Seats,
    /// Whether the player writes, so that the game needs letters.
    is_writing: bool,
    /// What was typed and is not in a pad yet. There is one letter in each.
    letters: VecDeque<char>,
    /// How far the wheel turned that is not in a pad yet.
    wheel: f32,
}

fn keys_of(binding: &Binding) -> &[Key] {
    match binding {
        Binding::Key(key) => std::slice::from_ref(key),
        Binding::Keys(keys) => keys,
        Binding::Stick(_) => &[],
    }
}

/// Whether one of these is done with this key.
fn has(bindings: &[Binding], key: Key) -> bool {
    bindings.iter().any(|binding| keys_of(binding).iter().any(|known| known.covers(key)))
}

/// Whether this key is among those that are no longer for what the game came with.
fn is_among(taken: &[Key], key: Key) -> bool {
    taken.iter().any(|known| known.covers(key))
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
        let mut new = reader.hands.iter().flat_map(|hands| &hands.new);
        if self.kind == ActionKind::Button {
            return new.next().map(|key| Binding::Key(*key));
        }
        if let Some(stick) = reader.hands.iter().find_map(|hands| hands.new_push) {
            return Some(Binding::Stick(stick));
        }
        for key in new {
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
        KeyReader {
            first: actions.clone(),
            now: actions.clone(),
            taken: Vec::new(),
            hands: vec![Hands::default()],
            controllers: Vec::new(),
            asked: None,
            last: Device::Keyboard,
            seats: Seats::default(),
            is_writing: false,
            letters: VecDeque::new(),
            wheel: 0.0,
        }
    }

    /// The keys that the game came with.
    pub fn first(&self) -> &Actions {
        &self.first
    }

    pub fn controllers(&self) -> &[Gamepad] {
        &self.controllers
    }

    /// Whether this key or stick is used right now, by anybody.
    pub fn is_used(&self, binding: Binding) -> bool {
        self.hands.iter().any(|hands| hands.is_used(binding))
    }

    /// Notices what is down. Call it once per frame, before anything else.
    pub fn read(&mut self, controls: &Controls) {
        // Of Shift, Control and Alt, only the sides are read. Each of the three is down
        // when one of its sides is.
        let is_read = |key: &Key| !key.is_on_controller() && key.sides().is_empty();
        let keys = || Key::ALL.iter().copied().filter(is_read);
        let keyboard = Seen {
            held: keys().filter(|key| is_held(controls, *key)).collect(),
            tapped: keys().filter(|key| went_down(controls, *key)).collect(),
            ..Seen::default()
        };
        let controllers = controls.gamepads.iter().map(seen_on);
        self.notice(std::iter::once(keyboard).chain(controllers).collect());
        self.wheel = (self.wheel + controls.scrolled).clamp(-MOST_WHEEL, MOST_WHEEL);
        if self.is_writing {
            self.letters.extend(controls.text.chars());
            self.letters.extend(controls.typed(KeyCode::Backspace).then_some(Entry::DELETE));
        }
        self.controllers.clone_from(&controls.gamepads);
    }

    /// The first one is the keyboard.
    fn notice(&mut self, all: Vec<Seen>) {
        for hands in &self.hands {
            let is_gone = |id: &u32| all.iter().all(|seen| seen.controller != Some(*id));
            if let Some(id) = hands.controller.filter(is_gone) {
                self.seats.lose(Device::Controller(id));
            }
        }
        let mut before = std::mem::take(&mut self.hands);
        for seen in all {
            let place = before.iter().position(|hands| hands.controller == seen.controller);
            let mut hands = place.map(|place| before.swap_remove(place)).unwrap_or_default();
            hands.notice(seen);
            self.hands.push(hands);
        }
        for used in self.newly_used() {
            self.last = used.device;
            if used.is_joining && self.asked.is_none() {
                self.seats.sit(used.device);
            }
        }
        self.choose();
    }

    /// Every device on which something was pressed in this frame.
    fn newly_used(&self) -> Vec<Used> {
        let actions = &self.now.0;
        let on_keyboard = |key: &Key| {
            let is_second = !is_among(&self.taken, *key);
            if is_second && actions.iter().any(|action| has(&action.second, *key)) {
                return Used { device: Device::SecondKeys, is_joining: true };
            }
            // Nobody joins by accident, with a key that does nothing.
            let is_joining =
                actions.is_empty() || actions.iter().any(|action| has(&action.bindings, *key));
            Used { device: Device::Keyboard, is_joining }
        };
        let mut used = Vec::new();
        for hands in &self.hands {
            match hands.controller {
                None => used.extend(hands.new.iter().map(on_keyboard)),
                Some(id) if !hands.new.is_empty() || hands.new_push.is_some() => {
                    // A stick that nobody touches can move by itself.
                    let is_joining = !hands.new.is_empty();
                    used.push(Used { device: Device::Controller(id), is_joining });
                }
                Some(_) => {}
            }
        }
        used
    }

    /// Follows what the game wants. Call it after every tick.
    pub fn follow(&mut self, settings: &SettingsInfo) {
        self.is_writing = settings.is_writing;
        if !self.is_writing {
            self.letters.clear();
        }
        settings.sent_away.iter().for_each(|player| self.seats.send_away(*player));
        self.seats.set_places(settings.places as usize, self.last);
    }

    /// The next letter can follow, because a tick has got the last [`pads`](KeyReader::pads).
    pub fn next_tick(&mut self) {
        self.hands.iter_mut().for_each(Hands::next_tick);
        self.letters.pop_front();
        self.wheel -= self.wheel.trunc();
    }

    /// No tick is coming that could need a quick tap, for example because the game is paused.
    pub fn forget_taps(&mut self) {
        self.hands.iter_mut().for_each(Hands::forget_taps);
    }

    /// What everybody does. `mouse` is where it points, as in [`Pad::new`].
    pub fn pads(&self, mouse: [i16; 2]) -> Pads {
        let all: Vec<Device> = self.devices().collect();
        let uses_controller = matches!(self.last, Device::Controller(_));
        let whole = |pad: Pad| {
            let pad = pad.with_mouse(mouse).with_wheel(self.wheel as i8);
            pad.with_controller(uses_controller).with_letter(self.letters.front().copied())
        };
        if self.seats.is_alone() {
            return whole(self.pad_on(&all)).into();
        }
        let is_free = |device: &Device| self.owner_of(*device).is_none();
        let free: Vec<Device> = all.iter().copied().filter(is_free).collect();
        let pads = Pads::from(whole(self.pad_on(&free)));
        self.seats.taken().fold(pads, |pads, (player, seat)| {
            let Seat::Device(device) = seat else { return pads.with_player(player, Pad::lost()) };
            let is_theirs = |device: &Device| self.owner_of(*device) == Some(player);
            let theirs: Vec<Device> = all.iter().copied().filter(is_theirs).collect();
            let pad = self.pad_on(&theirs);
            pads.with_player(
                player,
                match device {
                    Device::Keyboard => pad.with_mouse(mouse).with_wheel(self.wheel as i8),
                    Device::SecondKeys => pad,
                    Device::Controller(_) => pad.with_controller(true),
                },
            )
        })
    }

    /// The same as [`pads`](KeyReader::pads) while nobody touches anything. They are still there.
    pub fn idle(&self) -> Pads {
        if self.seats.is_alone() {
            return Pads::default();
        }
        self.seats.taken().fold(Pads::default(), |pads, (player, seat)| {
            let has_controller = matches!(seat, Seat::Device(Device::Controller(_)));
            let pad = Pad::default().with_controller(has_controller);
            pads.with_player(player, if seat == Seat::Lost { Pad::lost() } else { pad })
        })
    }

    fn devices(&self) -> impl Iterator<Item = Device> {
        let controllers = self.hands.iter().filter_map(|hands| hands.controller);
        [Device::Keyboard, Device::SecondKeys]
            .into_iter()
            .chain(controllers.map(Device::Controller))
    }

    /// The player who has a device. While nobody has the second keys of the keyboard, they
    /// belong to whoever has the others.
    fn owner_of(&self, device: Device) -> Option<i32> {
        let owner = self.seats.player_with(device);
        match device {
            Device::SecondKeys => owner.or_else(|| self.seats.player_with(Device::Keyboard)),
            _ => owner,
        }
    }

    /// What is done on these devices together. While the player is asked for a key, nothing is.
    fn pad_on(&self, devices: &[Device]) -> Pad {
        if self.asked.is_some() {
            return Pad::default();
        }
        let buttons = Button::ALL.iter().copied();
        let has_keyboard = devices.contains(&Device::Keyboard);
        let buttons = buttons.filter(|button| {
            has_keyboard && self.hands.iter().any(|hands| hands.is_down(Key::from(*button)))
        });
        let does = |action: &Action| {
            self.ways_to(action, devices).any(|(grip, binding)| match binding {
                Binding::Stick(_) => grip.hands.is_used(binding),
                _ => keys_of(&binding).iter().any(|key| grip.is_down(*key)),
            })
        };
        let actions = (0..).zip(self.now.of_kind(ActionKind::Button));
        let actions = actions.filter(|(_, action)| does(action)).map(|(place, _)| place);
        let mut ways = Ways::default();
        for (way, action) in ways.iter_mut().zip(self.now.of_kind(ActionKind::Direction)) {
            *way = self.way(action, devices);
        }
        Pad::new(buttons, [0, 0]).with_actions(actions, ways)
    }

    /// Everything on these devices that does an action.
    fn ways_to<'a>(
        &'a self,
        action: &'a Action,
        devices: &'a [Device],
    ) -> impl Iterator<Item = (Grip<'a>, Binding)> {
        // With somebody at the second keys, a side of Shift, Ctrl or Alt that is bound for one
        // of the two is not a part of what the other one has for both sides.
        let is_shared = self.seats.player_with(Device::SecondKeys).is_some();
        devices.iter().flat_map(move |device| {
            let (controller, bindings, taken) = match device {
                Device::Keyboard => (None, &action.bindings, &[][..]),
                Device::SecondKeys => (None, &action.second, &self.taken[..]),
                Device::Controller(id) => (Some(*id), &action.bindings, &[][..]),
            };
            let theirs: Option<KeysOf> = match device {
                Device::Keyboard if is_shared => Some(|action| &action.second),
                Device::SecondKeys if is_shared => Some(|action| &action.bindings),
                _ => None,
            };
            let others = theirs.map(|list| (&self.now, list));
            let hands = self.hands.iter().filter(move |hands| hands.controller == controller);
            let fits = move |binding: &&Binding| binding.is_on_controller() == controller.is_some();
            hands.flat_map(move |hands| {
                let grip = Grip { hands, taken, others };
                bindings.iter().filter(fits).map(move |binding| (grip, *binding))
            })
        })
    }

    /// Keys are stronger than sticks, and the stick that is pushed further is
    /// stronger than the other one.
    fn way(&self, action: &Action, devices: &[Device]) -> [i8; 2] {
        let keys = self.ways_to(action, devices).filter_map(|(grip, binding)| match binding {
            Binding::Keys(keys) => Some(keys.map(|key| grip.is_down(key))),
            _ => None,
        });
        let way = way_of_keys(keys);
        if way != [0, 0] {
            return way;
        }
        let sticks = self.ways_to(action, devices).filter_map(|(grip, binding)| match binding {
            Binding::Stick(stick) => Some(grip.hands.sticks[stick as usize]),
            _ => None,
        });
        let furthest = sticks.max_by(|one, other| length(*one).total_cmp(&length(*other)));
        way_of_stick(furthest.unwrap_or_default())
    }

    /// How strongly each controller shakes, for [`Controls::rumble`].
    pub fn rumble(&self, settings: &SettingsInfo) -> Vec<(u32, [f32; 2])> {
        let controllers = self.hands.iter().filter_map(|hands| hands.controller);
        let strength = controllers.filter_map(|id| {
            let player = match self.seats.is_alone() {
                true => 1,
                false => self.seats.player_with(Device::Controller(id))?,
            };
            Some((id, *settings.rumble.get(player as usize)?))
        });
        strength.filter(|(_, strength)| *strength != [0.0; 2]).collect()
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
            WishInfo::FirstKeys => {
                self.now = self.first.clone();
                self.taken.clear();
            }
            // This is for whoever shows the game.
            WishInfo::Quit => {}
        }
    }

    /// Gives the action that the rules asked about the key that was pressed for it.
    fn choose(&mut self) {
        let Some(mut asked) = self.asked.take() else { return };
        // What is pressed now is meant for the question, and not for the game.
        self.forget_taps();
        if asked.is_done {
            let is_idle = self.hands.iter().all(Hands::is_idle);
            self.asked = (!is_idle).then_some(asked);
            return;
        }
        if self.hands.iter().any(|hands| hands.new.contains(&Key::Escape)) {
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
            self.find_taken();
        }
        self.asked = Some(asked);
    }

    /// Looks for all keys that are not those of the game.
    fn find_taken(&mut self) {
        let is_first = |action: &Action, key: Key| {
            self.first.get(&action.name).is_some_and(|first| has(&first.bindings, key))
        };
        let chosen = self.now.0.iter().flat_map(|action| {
            let keys = action.bindings.iter().flat_map(keys_of);
            keys.copied().filter(|key| !is_first(action, *key))
        });
        self.taken = chosen.collect();
    }

    /// What the player chose, to be saved. Actions with the keys that the game came
    /// with are left out, so that a later version of it can still change them.
    pub fn chosen(&self) -> Actions {
        let is_new = |action: &&Action| {
            self.first.get(&action.name).is_none_or(|first| first.bindings != action.bindings)
        };
        let new = self.now.0.iter().filter(is_new);
        Actions(new.map(|action| Action { second: Vec::new(), ..action.clone() }).collect())
    }

    /// Brings back what was saved. Actions that the game no longer has are left out.
    pub fn take_over(&mut self, chosen: &Actions) {
        for action in &mut self.now.0 {
            let saved = chosen.get(&action.name).filter(|saved| saved.kind == action.kind);
            if let Some(saved) = saved {
                action.bindings.clone_from(&saved.bindings);
            }
        }
        self.find_taken();
    }

    // The keys in texts

    /// Puts the keys into texts that name an action, such as `Press {jump}`. What only one
    /// player sees names what this player holds.
    pub fn fill_in(&self, scenery: &mut Scenery) {
        let device = self.seats.device_of(scenery.player).unwrap_or(self.last);
        for item in &mut scenery.items {
            if let DrawnLook::Text(words) = &mut item.look
                && words.text.contains('{')
            {
                words.keys = self.keys_in(&words.text, device);
            }
        }
    }

    fn keys_in(&self, text: &str, device: Device) -> Vec<KeyInfo> {
        let key = |piece| match piece {
            Piece::Action(written) => self.key_written(written, device),
            _ => None,
        };
        pieces(text).into_iter().filter_map(key).collect()
    }

    /// The key for what stands between braces: an action, maybe with the number of a player.
    fn key_written(&self, written: &str, device: Device) -> Option<KeyInfo> {
        let (name, device) = match written.split_once(' ') {
            Some((name, player)) => (name, self.device_of_player(player.parse().ok()?)),
            None => (written, device),
        };
        let key = self.key_for(self.now.get(name)?, device);
        Some(KeyInfo { action: written.to_owned(), ..key })
    }

    /// What a player has. As long as nobody is player 2, their keys are the second ones.
    fn device_of_player(&self, player: i32) -> Device {
        let otherwise = if player == 2 { Device::SecondKeys } else { self.last };
        self.seats.device_of(player).unwrap_or(otherwise)
    }

    fn key_for(&self, action: &Action, device: Device) -> KeyInfo {
        let (name, label) = self.label(action, device);
        KeyInfo { action: action.name.clone(), name, label }
    }

    /// The name of the key, and what people call it.
    fn label(&self, action: &Action, device: Device) -> (String, String) {
        let asked = self.asked.as_ref().filter(|asked| asked.action == action.name);
        if let Some(asked) = asked.filter(|asked| !asked.is_done) {
            let keys = asked.choosing.keys.iter().map(|key| key.label());
            let label = keys.chain(["(press a key)"]).collect::<Vec<_>>().join(" ");
            return (String::new(), label);
        }
        let is_controller = matches!(device, Device::Controller(_));
        let is_taken = |binding: &&Binding| {
            let keys = keys_of(binding);
            !keys.is_empty() && keys.iter().all(|key| is_among(&self.taken, *key))
        };
        let second = action.second.iter().filter(|binding| !is_taken(binding));
        let mut on_device: Vec<Binding> = action.bindings.iter().chain(second).copied().collect();
        if device == Device::SecondKeys {
            on_device.rotate_left(action.bindings.len());
        }
        let fits = |binding: &&Binding| binding.is_on_controller() == is_controller;
        let binding = on_device.iter().find(fits).or(on_device.first());
        let of = |binding: &Binding| (binding.write(), binding.label());
        binding.map_or_else(|| (String::new(), "-".to_owned()), of)
    }
}

/// Hands that do an action, without the keys that are no longer for that.
#[derive(Clone, Copy)]
struct Grip<'a> {
    hands: &'a Hands,
    taken: &'a [Key],
    /// What the other one at the keyboard has: the actions, and which of their keys.
    others: Option<(&'a Actions, KeysOf)>,
}

/// The first or the second keys of an action.
type KeysOf = fn(&Action) -> &[Binding];

impl Grip<'_> {
    fn is_down(&self, key: Key) -> bool {
        match key.sides() {
            [] => self.hands.is_down(key) && !is_among(self.taken, key),
            sides => sides.iter().any(|side| !self.is_others(*side) && self.is_down(*side)),
        }
    }

    /// Whether the other one has this side of Shift, Ctrl or Alt as a key of its own.
    fn is_others(&self, side: Key) -> bool {
        self.others.is_some_and(|(actions, list)| {
            let mut bound = actions.0.iter().flat_map(|action| list(action).iter());
            bound.any(|binding| keys_of(binding).contains(&side))
        })
    }
}

/// A device on which something was pressed.
struct Used {
    device: Device,
    /// Whether somebody can join with that.
    is_joining: bool,
}

fn seen_on(gamepad: &Gamepad) -> Seen {
    let is_held = |key: &Key| match place_of(*key) {
        On::Controller(button) => gamepad.holds(button),
        On::Keyboard(_) | On::Mouse(_) => false,
    };
    Seen {
        controller: Some(gamepad.id),
        held: Key::ALL.iter().copied().filter(is_held).collect(),
        tapped: Vec::new(),
        sticks: gamepad.sticks,
    }
}

/// Where a stick points, in the units of a [`Pad`].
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
        On::Controller(_) => false,
    }
}

/// Whether the key went down since the last frame.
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
        Key::LeftShift => Keyboard(&[Code::ShiftLeft]),
        Key::RightShift => Keyboard(&[Code::ShiftRight]),
        Key::LeftControl => Keyboard(&[Code::ControlLeft]),
        Key::RightControl => Keyboard(&[Code::ControlRight]),
        Key::LeftAlt => Keyboard(&[Code::AltLeft]),
        Key::RightAlt => Keyboard(&[Code::AltRight]),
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

    /// The keyboard and one controller, together.
    fn push(reader: &mut KeyReader, keys: &[Key], left: [f32; 2]) -> Pad {
        reader.notice(seen(keys, &[], left));
        all(reader).with_controller(false)
    }

    fn seen(held: &[Key], tapped: &[Key], left: [f32; 2]) -> Vec<Seen> {
        let of = |keys: &[Key], is_controller: bool| {
            let fits = |key: &&Key| key.is_on_controller() == is_controller;
            keys.iter().filter(fits).copied().collect()
        };
        let on = |controller: Option<u32>| Seen {
            controller,
            held: of(held, controller.is_some()),
            tapped: of(tapped, controller.is_some()),
            sticks: if controller.is_some() { [left, [0.0; 2]] } else { [[0.0; 2]; 2] },
        };
        vec![on(None), on(Some(3))]
    }

    /// What the only player does.
    fn all(reader: &KeyReader) -> Pad {
        reader.pads([0, 0]).first()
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
        let keys = reader.keys_in("{move}, {shoot}, {other}", reader.last);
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
        assert_eq!(all(&reader), Pad::default(), "nobody writes");
        reader.follow(&SettingsInfo { is_writing: true, ..SettingsInfo::default() });
        type_and_scroll(&mut reader, "Hi", 1.5);
        let typed = |letter| Pad::default().with_letter(letter);
        assert_eq!(all(&reader), typed(Some('H')).with_wheel(1));
        type_and_scroll(&mut reader, "", 0.0);
        assert_eq!(all(&reader), typed(Some('H')).with_wheel(1), "no tick has got it");
        reader.next_tick();
        type_and_scroll(&mut reader, "", 0.5);
        assert_eq!(all(&reader), typed(Some('i')).with_wheel(1), "two halves");
        reader.next_tick();
        assert_eq!(all(&reader), Pad::default());

        reader.notice(seen(&[Key::PadRightTrigger], &[], [0.0; 2]));
        assert_eq!(all(&reader), doing(true, [0, 0]).with_controller(true));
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
            reader.notice(seen(held, tapped, [0.0; 2]));
            let pads = (0..ticks).map(|_| {
                let pad = all(&reader).with_controller(false);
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
        assert_eq!(all(&reader), Pad::new([Button::Space].into_iter(), [0, 0]));
        reader.next_tick();
        assert_eq!(all(&reader), Pad::default());
    }

    #[test]
    fn a_quick_tap_can_be_the_new_key_and_does_nothing_else() {
        let mut reader = reader();
        reader.grant(&WishInfo::NewKey("shoot".to_owned()));
        reader.notice(seen(&[], &[Key::K], [0.0; 2]));
        assert_eq!(text(&reader), "W A S D, K");
        reader.notice(seen(&[], &[], [0.0; 2]));
        assert_eq!(all(&reader), Pad::default(), "it was the answer");
        reader.notice(seen(&[], &[Key::K], [0.0; 2]));
        assert!(all(&reader) != Pad::default());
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

    /// Two controllers and a keyboard for two.
    fn for_many(places: u32) -> KeyReader {
        let actions = ACTIONS.replace("  LeftStick", "  LeftStick\n  second Up Left Down Right");
        let mut reader = KeyReader::new(&Actions::parse(&actions).unwrap());
        reader.follow(&SettingsInfo { places, ..SettingsInfo::default() });
        reader
    }

    /// What is held on the keyboard, and on two controllers.
    fn use_all(reader: &mut KeyReader, keys: &[Key], pads: [Option<&[Key]>; 2]) -> Pads {
        let on =
            |controller, held: &[Key]| Seen { controller, held: held.to_vec(), ..Seen::default() };
        let pads = [3, 8].into_iter().zip(pads);
        let pads = pads.filter_map(|(id, held)| Some(on(Some(id), held?)));
        let seen: Vec<Seen> = [on(None, keys)].into_iter().chain(pads).collect();
        reader.notice(seen);
        let pads = reader.pads([5, 6]);
        reader.next_tick();
        pads
    }

    /// What a player does with the keyboard.
    fn on_keys(held: &[Button], way: [i8; 2]) -> Pad {
        let pad = Pad::new(held.iter().copied(), [5, 6]);
        pad.with_actions([].into_iter(), first(way)).of_player()
    }

    fn on_pad(shoots: bool, way: [i8; 2]) -> Pad {
        doing(shoots, way).with_controller(true).of_player()
    }

    const NONE: &[Key] = &[];
    const TRIGGER: &[Key] = &[Key::PadRightTrigger];

    #[test]
    fn everybody_plays_with_a_device_of_their_own() {
        let mut reader = for_many(1);
        let pads = use_all(&mut reader, &[Key::D], [Some(TRIGGER), Some(NONE)]);
        let right = Pad::new([Button::D].into_iter(), [5, 6]);
        let all = right.with_actions([0].into_iter(), first([127, 0])).with_controller(true);
        assert_eq!(pads, all.into(), "all of it is for the only player");

        let mut reader = for_many(3);
        // The arrows are for a second person, but until then they are for whoever is there.
        let arrow = use_all(&mut reader, &[Key::Right], [Some(NONE); 2]);
        assert_eq!(arrow.len(), 3, "somebody took them");
        reader = for_many(3);
        let nobody = use_all(&mut reader, &[Key::K], [Some(NONE); 2]);
        assert_eq!(nobody.len(), 1, "a key that does nothing lets nobody join");
        let two = use_all(&mut reader, &[Key::D], [Some(NONE), Some(TRIGGER)]);
        assert_eq!(two[1..], [on_keys(&[Button::D], [127, 0]), on_pad(true, [0, 0])]);
        assert_eq!(two.first().mouse(), [5, 6]);
        let three = use_all(&mut reader, NONE, [Some(TRIGGER), Some(NONE)]);
        assert_eq!(three[2..], [on_pad(false, [0, 0]), on_pad(true, [0, 0])]);
        let more = use_all(&mut reader, &[Key::Left], [Some(NONE); 2]);
        assert_eq!(more.len(), 4, "there is no place for the arrows");
        assert_eq!(more[1], on_keys(&[Button::Left], [-127, 0]), "so they are for player 1");
    }

    #[test]
    fn two_people_share_a_keyboard() {
        let mut reader = for_many(2);
        use_all(&mut reader, &[Key::A], [None; 2]);
        let two = use_all(&mut reader, &[Key::A, Key::Right], [None; 2]);
        assert_eq!(two[1], on_keys(&[Button::A, Button::Right], [-127, 0]));
        assert_eq!(two[2], doing(false, [127, 0]).of_player());
    }

    #[test]
    fn two_people_have_a_shift_each() {
        let actions = "lindworm-actions 1

button dash
  LeftShift
  second RightShift

button duck
  Control
";
        let mut reader = KeyReader::new(&Actions::parse(actions).unwrap());
        reader.follow(&SettingsInfo { places: 2, ..SettingsInfo::default() });
        let does = |held: &[Button], actions: &[u32]| {
            let pad = Pad::new(held.iter().copied(), [5, 6]);
            pad.with_actions(actions.iter().copied(), Ways::default()).of_player()
        };
        use_all(&mut reader, &[Key::LeftShift], [None; 2]);
        let one = use_all(&mut reader, &[Key::RightShift], [None; 2]);
        // Rules that ask for the button hear of either side.
        assert_eq!(one[1], does(&[Button::Shift], &[]), "not what player 1 dashes with");
        assert_eq!(
            one[2],
            Pad::default().with_actions([0].into_iter(), Ways::default()).of_player()
        );
        // What says Control takes both.
        for side in [Key::LeftControl, Key::RightControl] {
            let ducks = use_all(&mut reader, &[side], [None; 2]);
            assert_eq!(ducks[1], does(&[Button::Control], &[1]), "{side:?}");
        }
        use_all(&mut reader, NONE, [None; 2]);
        reader.grant(&WishInfo::NewKey("duck".to_owned()));
        for keys in [&[Key::RightAlt], NONE] {
            use_all(&mut reader, keys, [None; 2]);
        }
        let chosen = &reader.now.get("duck").unwrap().bindings;
        assert_eq!(chosen, &[Binding::Key(Key::RightAlt)], "the side that was pressed");
    }

    #[test]
    fn a_shift_that_is_player_2s_is_not_player_1s_as_well() {
        let actions = "lindworm-actions 1

button dash
  Shift
  second RightShift
";
        let mut reader = KeyReader::new(&Actions::parse(actions).unwrap());
        reader.follow(&SettingsInfo { places: 2, ..SettingsInfo::default() });
        let one = |dashes: &[u32]| {
            let pad = Pad::new([Button::Shift].into_iter(), [5, 6]);
            pad.with_actions(dashes.iter().copied(), Ways::default()).of_player()
        };
        let two = |dashes: &[u32]| {
            Pad::default().with_actions(dashes.iter().copied(), Ways::default()).of_player()
        };
        use_all(&mut reader, &[Key::LeftShift], [None; 2]);
        use_all(&mut reader, &[Key::RightShift], [None; 2]);
        let right = use_all(&mut reader, &[Key::RightShift], [None; 2]);
        assert_eq!(right[1..], [one(&[]), two(&[0])]);
        let left = use_all(&mut reader, &[Key::LeftShift], [None; 2]);
        assert_eq!(left[1..], [one(&[0]), two(&[])]);
    }

    #[test]
    fn a_text_can_name_the_keys_of_a_player() {
        let actions = "lindworm-actions 1

button use
  E
  second Slash
  PadA
";
        let mut reader = KeyReader::new(&Actions::parse(actions).unwrap());
        reader.follow(&SettingsInfo { places: 2, ..SettingsInfo::default() });
        let said = |reader: &KeyReader| {
            let keys = reader.keys_in("{use} {use 1} {use 2}", reader.last);
            keys.into_iter().map(|key| (key.action, key.name)).collect::<Vec<_>>()
        };
        let key = |written: &str, name: &str| (written.to_owned(), name.to_owned());
        use_all(&mut reader, &[Key::E], [None; 2]);
        // Nobody is player 2 yet.
        assert_eq!(said(&reader), [key("use", "E"), key("use 1", "E"), key("use 2", "Slash")]);
        // Now player 2 has a controller.
        use_all(&mut reader, NONE, [Some(&[Key::PadA]), None]);
        assert_eq!(said(&reader)[1..], [key("use 1", "E"), key("use 2", "PadA")]);
    }

    #[test]
    fn a_controller_that_was_unplugged_is_missed() {
        let mut reader = for_many(4);
        use_all(&mut reader, NONE, [Some(NONE), Some(TRIGGER)]);
        let gone = use_all(&mut reader, NONE, [Some(NONE), None]);
        assert_eq!(gone[1..], [on_keys(&[], [0, 0]), Pad::lost()]);
        assert_eq!(reader.idle()[1..], [Pad::default().of_player(), Pad::lost()]);
        // It has another number when it is plugged in again, and so has any other one.
        let back = use_all(&mut reader, NONE, [Some(TRIGGER), None]);
        assert_eq!(back[1..], [on_keys(&[], [0, 0]), on_pad(true, [0, 0])]);

        let shaking = SettingsInfo {
            places: 4,
            rumble: vec![[0.9; 2], [0.8; 2], [0.5, 0.25]],
            ..SettingsInfo::default()
        };
        assert_eq!(reader.rumble(&shaking), [(3, [0.5, 0.25])], "as player 2 feels it");
        reader.follow(&SettingsInfo { sent_away: vec![2], ..shaking.clone() });
        assert_eq!(use_all(&mut reader, NONE, [Some(NONE), None]).len(), 1);
        assert_eq!(reader.rumble(&shaking), [(3, [0.8; 2])], "as player 1 feels it");
    }

    #[test]
    fn a_key_that_a_player_chose_is_not_for_a_second_person() {
        let mut reader = for_many(2);
        let first = reader.now.clone();
        use_all(&mut reader, &[Key::D], [None; 2]);
        reader.grant(&WishInfo::NewKey("shoot".to_owned()));
        for keys in [&[Key::Up], NONE] {
            use_all(&mut reader, keys, [None; 2]);
        }
        assert_eq!(use_all(&mut reader, &[Key::Up], [None; 2]).len(), 1, "nobody else joined");
        // The same after the next start, also if the game has got the second keys since then.
        let saved = Actions::parse(&reader.chosen().write()).unwrap();
        assert_eq!(saved.0.len(), 1, "nothing else was chosen");
        let mut next = for_many(2);
        next.take_over(&saved);
        assert!((&next.now, &next.taken) == (&reader.now, &reader.taken));
        // The second person can still use all the others.
        use_all(&mut next, &[Key::D], [None; 2]);
        let two = use_all(&mut next, &[Key::Up, Key::Right], [None; 2]);
        let first_up = Pad::new([Button::Up, Button::Right].into_iter(), [5, 6]);
        let shoots = first_up.with_actions([0].into_iter(), Ways::default()).of_player();
        assert_eq!(two[1..], [shoots, doing(false, [127, 0]).of_player()]);
        next.grant(&WishInfo::FirstKeys);
        assert!(next.now == first && next.taken.is_empty());
    }

    #[test]
    fn keys_for_a_second_person_are_those_of_the_newest_version() {
        let mut old = reader();
        old.grant(&WishInfo::NewKey("move".to_owned()));
        for key in [Key::I, Key::J, Key::K, Key::L] {
            hold(&mut old, &[key]);
            hold(&mut old, &[]);
        }
        let mut new = for_many(2);
        let second = new.now.0.iter().map(|action| action.second.clone()).collect::<Vec<_>>();
        new.take_over(&Actions::parse(&old.chosen().write()).unwrap());
        assert!(text(&new).starts_with("I J K L,"), "{}", text(&new));
        assert_eq!(
            new.now.0.iter().map(|action| action.second.clone()).collect::<Vec<_>>(),
            second
        );
    }

    #[test]
    fn a_text_names_the_keys_of_the_player_who_reads_it() {
        let mut reader = for_many(3);
        use_all(&mut reader, NONE, [Some(NONE), Some(TRIGGER)]);
        use_all(&mut reader, &[Key::Up], [Some(NONE), Some(NONE)]);
        let label = |player: i32| {
            let device = reader.seats.device_of(player).expect("somebody is there");
            reader.keys_in("{move}", device).remove(0).label
        };
        assert_eq!([label(1), label(2), label(3)], ["W A S D", "Left stick", "Arrow keys"]);
    }
}
