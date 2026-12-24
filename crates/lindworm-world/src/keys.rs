use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2};

use crate::actions::Source;
use crate::{ActionKind, Actions, Translation};

macro_rules! buttons {
    ($($name:ident),+ $(,)?) => {
        /// A key or a mouse button that rules can use.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Button {
            $($name),+
        }

        impl Button {
            /// Every button, in the order of their bits in a recording.
            pub const ALL: &'static [Button] = &[$(Button::$name),+];

            pub(crate) fn name(self) -> &'static str {
                match self { $(Button::$name => stringify!($name)),+ }
            }
        }
    };
}

buttons!(
    Left,
    Right,
    Up,
    Down,
    W,
    A,
    S,
    D,
    Q,
    E,
    R,
    F,
    G,
    T,
    Z,
    X,
    C,
    V,
    Space,
    Enter,
    Shift,
    Control,
    Tab,
    Escape,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    MouseLeft,
    MouseRight,
    MouseMiddle,
);

// Every button needs a bit of its own in a `Pad`. A 33rd one would need a new
// layout of the inputs.
const _: () = assert!(Button::ALL.len() <= 32);

impl Button {
    const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// What the player does during one tick: the buttons that are down, where the mouse
/// is, and the [`Actions`] that the keys, the mouse and a controller stand for.
///
/// Rules see both. A game that asks for its actions by name never sees which keys
/// they are on, so a run stays the same when somebody plays with others.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Pad {
    buttons: u32,
    /// From the middle of the view, where [`Pad::MOUSE_UNIT`] is half its height.
    mouse: [i16; 2],
    /// One bit for each action that is a button.
    actions: u32,
    /// For each action that is a direction, in units of 1/[`Pad::WAY_UNIT`].
    ways: [[i8; 2]; 2],
}

impl Pad {
    /// How many steps of the mouse make half the height of the view. It can point
    /// up to 8 such half heights away from the middle.
    pub const MOUSE_UNIT: i16 = 4096;

    /// How many steps of a stick are between its middle and its edge.
    pub const WAY_UNIT: i8 = 127;

    /// `mouse` is measured from the middle of the view in units of
    /// 1/[`Pad::MOUSE_UNIT`] of half its height. Positive `y` is up.
    pub fn new(held: impl Iterator<Item = Button>, mouse: [i16; 2]) -> Pad {
        let buttons = held.fold(0, |bits, button| bits | button.bit());
        Pad { buttons, mouse, ..Pad::default() }
    }

    /// The same with actions. They are named by their [place](Actions::place), and
    /// a way is measured in units of 1/[`Pad::WAY_UNIT`]. One that is longer than
    /// that counts as if it was not.
    pub fn with_actions(self, held: impl Iterator<Item = u32>, ways: [[i8; 2]; 2]) -> Pad {
        let held = held.filter(|place| *place < Actions::most(ActionKind::Button));
        Pad { actions: held.fold(0, |bits, place| bits | 1 << place), ways, ..self }
    }

    /// The same, but the mouse points somewhere else.
    pub fn with_mouse(self, mouse: [i16; 2]) -> Pad {
        Pad { mouse, ..self }
    }

    /// Where the mouse is, as in [`Pad::new`].
    pub fn mouse(self) -> [i16; 2] {
        self.mouse
    }

    /// The pad in 128 bits, to send it to another program. The lower half is all
    /// there was before there were actions.
    pub fn to_bits(self) -> u128 {
        let [x, y] = self.mouse.map(|value| u128::from(value.cast_unsigned()));
        let ways = self.ways.as_flattened().iter().rev();
        let ways = ways.fold(0, |bits, part| bits << 8 | u128::from(part.cast_unsigned()));
        ways << 96 | u128::from(self.actions) << 64 | x << 48 | y << 32 | u128::from(self.buttons)
    }

    /// The reverse of [`Pad::to_bits`]. It accepts any value.
    pub fn from_bits(bits: u128) -> Pad {
        let mouse = [bits >> 48, bits >> 32].map(|part| (part as u16).cast_signed());
        let way = |start: u32| [start, start + 8].map(|at| ((bits >> at) as u8).cast_signed());
        Pad { buttons: bits as u32, mouse, actions: (bits >> 64) as u32, ways: [way(96), way(112)] }
    }

    fn holds(self, button: Option<Button>) -> bool {
        button.is_some_and(|button| self.buttons & button.bit() != 0)
    }

    /// The same input for a game that has other actions by now.
    pub fn translated(self, translation: &Translation) -> Pad {
        if translation.is_same {
            return self;
        }
        let is_held = |source: &Source| match source {
            Source::Action(place) => self.actions >> place & 1 != 0,
            Source::Buttons(all) => all.iter().flatten().any(|button| self.holds(*button)),
        };
        let way = |source: &Source| match source {
            Source::Action(place) => way_at(self.ways, *place),
            Source::Buttons(all) => way_of_keys(all.iter().map(|keys| {
                let mut held = keys.iter().map(|key| self.holds(*key));
                core::array::from_fn(|_| held.next().unwrap_or(false))
            })),
        };
        let buttons = (0..).zip(&translation.buttons);
        let held = buttons.filter(|(_, source)| is_held(source)).map(|(place, _)| place);
        let mut ways = [[0; 2]; 2];
        for (new, source) in ways.iter_mut().zip(&translation.directions) {
            *new = way(source);
        }
        self.with_actions(held, ways)
    }
}

/// The way of the first or of the second direction. There are no others.
fn way_at<T: Copy>(ways: [T; 2], place: u32) -> T {
    let [first, second] = ways;
    if place == 0 { first } else { second }
}

/// Where keys for up, left, down and right point together, as in a [`Pad`]. There
/// can be more than one key for each.
pub fn way_of_keys(held: impl Iterator<Item = [bool; 4]>) -> [i8; 2] {
    let all =
        held.fold([false; 4], |all, some| core::array::from_fn(|place| all[place] || some[place]));
    let [up, left, down, right] = all.map(i8::from);
    [right - left, up - down].map(|part| part * Pad::WAY_UNIT)
}

/// What to ask [`Keys`] for: a button, or the name of an action.
#[derive(Clone, Copy, Debug)]
pub enum Asked<'a> {
    Button(Button),
    Action(&'a str),
}

impl From<Button> for Asked<'_> {
    fn from(button: Button) -> Self {
        Asked::Button(button)
    }
}

impl<'a> From<&'a str> for Asked<'a> {
    fn from(name: &'a str) -> Self {
        Asked::Action(name)
    }
}

impl<'a> From<&'a String> for Asked<'a> {
    fn from(name: &'a String) -> Self {
        Asked::Action(name)
    }
}

/// What rules want to happen to the keys of the player. It is done outside of the
/// rules, which never see what comes out of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Wish {
    /// The next key that the player presses is the new one for this action.
    NewKey(String),
    /// All actions get the keys that the game came with.
    FirstKeys,
}

/// What the player holds down and has just pressed.
#[derive(Clone, Default)]
pub struct Keys {
    now: Held,
    before: Held,
    mouse: Vec2,
    has_mouse_moved: bool,
    ways: [Vec2; 2],
    wish: Option<Wish>,
    /// The same during a whole run.
    actions: Arc<Actions>,
}

#[derive(Clone, Copy, Default)]
struct Held {
    buttons: u32,
    actions: u32,
}

impl StateHash for Keys {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Keys { now, before, mouse, has_mouse_moved, ways, wish, actions } = self;
        now.buttons.hash_into(hasher);
        before.buttons.hash_into(hasher);
        mouse.hash_into(hasher);
        // All of this stays empty in a game without actions, whose runs keep the
        // hashes that they had before there were any.
        if actions.0.is_empty() {
            return;
        }
        now.actions.hash_into(hasher);
        before.actions.hash_into(hasher);
        has_mouse_moved.hash_into(hasher);
        ways.hash_into(hasher);
        let wish = wish.as_ref().map(|wish| match wish {
            Wish::NewKey(name) => name.clone(),
            Wish::FirstKeys => String::new(),
        });
        wish.hash_into(hasher);
    }
}

impl Keys {
    pub(crate) fn know(&mut self, actions: &Actions) {
        self.actions = Arc::new(actions.clone());
    }

    pub(crate) fn update(&mut self, pad: Pad) {
        self.before = self.now;
        self.now = Held { buttons: pad.buttons, actions: pad.actions };
        let [x, y] = pad.mouse.map(|value| Fx::ratio(value.into(), Pad::MOUSE_UNIT.into()));
        let mouse = Vec2::new(x, y);
        self.has_mouse_moved = mouse != self.mouse;
        self.mouse = mouse;
        self.ways = pad.ways.map(|way| {
            let [x, y] = way.map(|part| Fx::ratio(part.into(), Pad::WAY_UNIT.into()));
            let way = Vec2::new(x, y);
            let is_short = way.is_within(Fx::ONE, Vec2::ZERO);
            if is_short { way } else { way.normalized_or(Vec2::ZERO) }
        });
        self.wish = None;
    }

    /// Whether a button is down, or an action is done: `held(Button::Space)`, or
    /// `held("jump")`.
    ///
    /// # Panics
    ///
    /// If there is no such action, or if it is a direction.
    #[track_caller]
    pub fn held<'a>(&self, what: impl Into<Asked<'a>>) -> bool {
        self.is_held(self.now, what.into())
    }

    /// Whether it went down in this tick.
    ///
    /// # Panics
    ///
    /// Like [`Keys::held`].
    #[track_caller]
    pub fn pressed<'a>(&self, what: impl Into<Asked<'a>>) -> bool {
        let what = what.into();
        self.is_held(self.now, what) && !self.is_held(self.before, what)
    }

    /// Whether it was let go in this tick.
    ///
    /// # Panics
    ///
    /// Like [`Keys::held`].
    #[track_caller]
    pub fn released<'a>(&self, what: impl Into<Asked<'a>>) -> bool {
        let what = what.into();
        !self.is_held(self.now, what) && self.is_held(self.before, what)
    }

    #[track_caller]
    fn is_held(&self, held: Held, what: Asked) -> bool {
        match what {
            Asked::Button(button) => held.buttons & button.bit() != 0,
            Asked::Action(name) => held.actions >> self.place(name, ActionKind::Button) & 1 != 0,
        }
    }

    /// Where an action such as `move` points. The length is from 0 to 1, because a
    /// stick can be tilted a little.
    ///
    /// # Panics
    ///
    /// If there is no such action, or if it is a button.
    #[track_caller]
    pub fn direction_of(&self, action: &str) -> Vec2 {
        way_at(self.ways, self.place(action, ActionKind::Direction))
    }

    #[track_caller]
    fn place(&self, name: &str, kind: ActionKind) -> u32 {
        if let Some(place) = self.actions.place(name, kind) {
            return place;
        }
        if self.actions.get(name).is_some() {
            match kind {
                ActionKind::Button => panic!("`{name}` is a direction, so ask with direction_of"),
                ActionKind::Direction => {
                    panic!("`{name}` is a button, so ask with held or pressed")
                }
            }
        }
        let known: Vec<&str> = self.actions.0.iter().map(|action| action.name.as_str()).collect();
        let known = if known.is_empty() { "none yet" } else { &known.join(", ") };
        panic!("there is no action called `{name}`. The page Input has: {known}")
    }

    /// Lets the player choose another key for an action. The next key that they
    /// press is the new one, and until then the game notices no keys at all. A text
    /// with the name of the action, such as `Jump: {jump}`, shows what it is on.
    ///
    /// The game remembers it. Rules never learn which key it is, because a run must
    /// not depend on that.
    ///
    /// # Panics
    ///
    /// If there is no such action.
    #[track_caller]
    pub fn ask_for_key(&mut self, action: &str) {
        if self.actions.get(action).is_none() {
            self.place(action, ActionKind::Button);
        }
        self.wish = Some(Wish::NewKey(action.into()));
    }

    /// Gives all actions the keys that the game came with.
    pub fn use_first_keys(&mut self) {
        self.wish = Some(Wish::FirstKeys);
    }

    /// What the rules asked for in this tick.
    pub fn wish(&self) -> Option<&Wish> {
        self.wish.as_ref()
    }

    /// A pad that does these actions, for a bot.
    #[track_caller]
    pub(crate) fn act(&self, pad: Pad, held: &[&str], ways: &[(&str, Vec2)]) -> Pad {
        let held = held.iter().map(|name| self.place(name, ActionKind::Button));
        let mut all = [[0; 2]; 2];
        for (name, way) in ways {
            let unit = Fx::int(Pad::WAY_UNIT.into());
            let part = |part: Fx| (part.clamp(-Fx::ONE, Fx::ONE) * unit + Fx::ratio(1, 2)).floor();
            let way = [part(way.x) as i8, part(way.y) as i8];
            match self.place(name, ActionKind::Direction) {
                0 => all[0] = way,
                _ => all[1] = way,
            }
        }
        pad.with_actions(held, all)
    }

    /// Where the arrow keys or W, A, S and D point, with a length of 0 or 1.
    pub fn direction(&self) -> Vec2 {
        let axis = |plus: [Button; 2], minus: [Button; 2]| {
            let is_held = |buttons: [Button; 2]| buttons.iter().any(|button| self.held(*button));
            Fx::int(i32::from(is_held(plus)) - i32::from(is_held(minus)))
        };
        let x = axis([Button::Right, Button::D], [Button::Left, Button::A]);
        let y = axis([Button::Up, Button::W], [Button::Down, Button::S]);
        Vec2::new(x, y).normalized_or(Vec2::ZERO)
    }

    /// Where the mouse is, from the middle of the view in half heights. See
    /// [`Project::mouse`](crate::Project::mouse) for its place in the world.
    pub fn mouse_in_view(&self) -> Vec2 {
        self.mouse
    }

    /// Whether the mouse was moved in this tick. This tells apart who aims with it and
    /// who aims with a stick.
    pub fn has_mouse_moved(&self) -> bool {
        self.has_mouse_moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(text: &str) -> Actions {
        Actions::parse(&alloc::format!("lindworm-actions 1\n{text}")).unwrap()
    }

    fn pad(held: &[u32], ways: [[i8; 2]; 2]) -> Pad {
        Pad::new([Button::A].into_iter(), [-7, 300]).with_actions(held.iter().copied(), ways)
    }

    #[test]
    fn a_pad_fits_into_a_number_and_older_ones_still_do() {
        let full = pad(&[0, 31], [[127, -127], [-1, 1]]);
        assert_eq!(Pad::from_bits(full.to_bits()), full);
        let old = Pad::new([Button::A, Button::MouseMiddle].into_iter(), [-7, 300]);
        assert!(old.to_bits() <= u64::MAX.into(), "the upper half is new");
    }

    /// A run was played, and then the list of actions was changed.
    #[test]
    fn inputs_can_be_read_with_a_newer_list() {
        let old = actions("button shoot\n  Space\nbutton jump\n  W\ndirection move\n  W A S D\n");
        let played = pad(&[1], [[50, 0], [0, 0]]);
        let read = |new: &str| played.translated(&actions(new).since(&old));

        let moved = "button jump\nbutton shoot\ndirection aim\n  RightStick\ndirection move\n";
        let expected = pad(&[0], [[0, 0], [50, 0]]);
        assert_eq!(read(moved), expected);
        // It is still the second one in the list.
        let renamed = "button shoot\nbutton hop\ndirection move\n";
        assert_eq!(read(renamed), played);
        // There was nothing like it, so the keys tell. `A` was held.
        let new = "button duck\n  A\nbutton shoot\nbutton jump\nbutton look\n  D\n";
        assert_eq!(read(new), pad(&[0, 2], [[0; 2]; 2]));
        let walk = "button jump\ndirection walk\n  Up Left Down Right\n  W A S D\n";
        let before = Actions::default();
        let read = played.translated(&actions(walk).since(&before));
        assert_eq!(read, pad(&[], [[-127, 0], [0; 2]]));
    }

    #[test]
    fn rules_ask_for_actions_by_name() {
        let mut keys = Keys::default();
        keys.know(&actions("button jump\ndirection move\ndirection aim\n"));
        keys.update(pad(&[0], [[127, 127], [0, -64]]));
        assert!(keys.pressed("jump") && keys.held("jump") && keys.held(Button::A));
        let length = keys.direction_of("move").length();
        assert!((length - Fx::ONE).abs() < Fx::ratio(1, 100), "no faster at an angle: {length}");
        assert!(keys.direction_of("aim").y > Fx::ratio(-51, 100), "half of the way");
        keys.update(Pad::default());
        assert!(keys.released("jump") && !keys.held("jump"));
        assert!(keys.has_mouse_moved());
        keys.update(Pad::default());
        assert!(!keys.has_mouse_moved());

        keys.ask_for_key("jump");
        assert_eq!(keys.wish(), Some(&Wish::NewKey("jump".into())));
        keys.update(Pad::default());
        assert_eq!(keys.wish(), None, "once is enough");
    }

    #[test]
    #[should_panic = "The page Input has: jump"]
    fn an_unknown_action_says_which_there_are() {
        let mut keys = Keys::default();
        keys.know(&actions("button jump\n"));
        keys.held("jmup");
    }
}
