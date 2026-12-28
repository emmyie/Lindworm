use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2, hash_fields};

use crate::actions::Source;
use crate::{Action, ActionKind, Actions, Binding, Key, STEP, Scene, Translation};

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

/// Where every action that is a direction points, by its [place](Actions::place). It
/// is measured in units of 1/[`Pad::WAY_UNIT`].
pub type Ways = [[i8; 2]; 8];

/// A [`Pad`] as numbers. See [`Pad::to_bits`].
pub type PadBits = [u128; 3];

// This is what `Pad` has space for.
const _: () = assert!(Actions::most(ActionKind::Button) == u128::BITS);
const _: () = assert!(Actions::most(ActionKind::Direction) == 8);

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
    actions: u128,
    ways: Ways,
    has_switched_window: bool,
    /// Width by height of the window, in units of 1/[`Pad::WINDOW_UNIT`]. 0 for 16 by 9.
    window: u16,
    /// Whether a controller was used last, and not the keyboard or the mouse.
    uses_controller: bool,
    letter: Option<char>,
    wheel: i8,
    /// Whether it belongs to a player who is there.
    is_here: bool,
    /// Whether that player has nothing to play with, because a controller was unplugged.
    is_lost: bool,
}

impl Pad {
    /// How many steps of the mouse make half the height of the view. It can point
    /// up to 8 such half heights away from the middle.
    pub const MOUSE_UNIT: i16 = 4096;

    /// How many steps of a stick are between its middle and its edge.
    pub const WAY_UNIT: i8 = 127;

    /// The shape of a window that is as high as it is wide.
    pub const WINDOW_UNIT: u16 = 1024;

    /// `mouse` is measured from the middle of the view in units of
    /// 1/[`Pad::MOUSE_UNIT`] of half its height. Positive `y` is up.
    pub fn new(held: impl Iterator<Item = Button>, mouse: [i16; 2]) -> Pad {
        let buttons = held.fold(0, |bits, button| bits | button.bit());
        Pad { buttons, mouse, ..Pad::default() }
    }

    /// The same with actions. They are named by their [place](Actions::place). A way
    /// that is longer than [`Pad::WAY_UNIT`] counts as if it was not.
    pub fn with_actions(self, held: impl Iterator<Item = u32>, ways: Ways) -> Pad {
        let held = held.filter(|place| *place < Actions::most(ActionKind::Button));
        Pad { actions: held.fold(0, |bits, place| bits | 1 << place), ways, ..self }
    }

    /// The same, but in this tick a key of the system or the browser switched between
    /// a window and a full screen. [`Settings::full_screen`](crate::Settings) follows.
    pub fn with_switched_window(self) -> Pad {
        Pad { has_switched_window: true, ..self }
    }

    /// The same, but the window has this width by height, in units of
    /// 1/[`Pad::WINDOW_UNIT`]. 0 stands for 16 by 9.
    pub fn with_window(self, window: u16) -> Pad {
        Pad { window, ..self }
    }

    /// The same, and the player uses a controller.
    pub fn with_controller(self, uses_controller: bool) -> Pad {
        Pad { uses_controller, ..self }
    }

    /// The same, and the player types this letter, or takes one out with
    /// [`Entry::DELETE`](crate::Entry::DELETE).
    pub fn with_letter(self, letter: Option<char>) -> Pad {
        Pad { letter, ..self }
    }

    /// The same, and the wheel of the mouse turns by so many steps. Positive is up.
    pub fn with_wheel(self, wheel: i8) -> Pad {
        Pad { wheel, ..self }
    }

    /// The same, and it belongs to a player who is there. See [`Pads`](crate::Pads).
    pub fn of_player(self) -> Pad {
        Pad { is_here: true, ..self }
    }

    /// Whether it belongs to a player who is there.
    pub fn is_here(self) -> bool {
        self.is_here
    }

    /// Whether it is that of a player whose controller is gone.
    pub fn is_lost(self) -> bool {
        self.is_lost
    }

    /// That of a player who is there, but whose controller is gone.
    pub fn lost() -> Pad {
        Pad { is_here: true, is_lost: true, ..Pad::default() }
    }

    /// What is still so in the tick after this one if the player does nothing new: a key
    /// stays down, but a letter is typed once.
    pub fn held_on(self) -> Pad {
        Pad { letter: None, wheel: 0, has_switched_window: false, ..self }
    }

    pub(crate) fn has_switched_window(self) -> bool {
        self.has_switched_window
    }

    /// The same, but the mouse points somewhere else.
    pub fn with_mouse(self, mouse: [i16; 2]) -> Pad {
        Pad { mouse, ..self }
    }

    /// Where the mouse is, as in [`Pad::new`].
    pub fn mouse(self) -> [i16; 2] {
        self.mouse
    }

    /// The letter that is typed, as in [`Pad::with_letter`].
    pub fn letter(self) -> Option<char> {
        self.letter
    }

    /// How far the wheel turns, as in [`Pad::with_wheel`].
    pub fn wheel(self) -> i8 {
        self.wheel
    }

    /// The shape of the window, as in [`Pad::with_window`].
    pub fn window(self) -> u16 {
        self.window
    }

    /// Whether the player uses a controller.
    pub fn uses_controller(self) -> bool {
        self.uses_controller
    }

    /// The pad as numbers, to send it to another program or to save it. The first one
    /// is all there was in older versions, whose runs can still be read: the buttons,
    /// the mouse, 32 actions and 2 ways. Everything else is in the other two.
    pub fn to_bits(self) -> PadBits {
        let [x, y] = self.mouse.map(|value| u128::from(value.cast_unsigned()));
        let [first, second, others @ ..] = self.ways;
        let some_actions = u128::from(self.actions as u32);
        let start = some_actions << 64 | x << 48 | y << 32 | u128::from(self.buttons);
        [
            pack(&[first, second]) << 96 | start,
            u128::from(self.uses_controller) << 113
                | u128::from(self.window) << 97
                | u128::from(self.has_switched_window) << 96
                | self.actions >> 32,
            u128::from(self.is_lost) << 126
                | u128::from(self.is_here) << 125
                | u128::from(self.wheel.cast_unsigned()) << 117
                | self.letter.map_or(0, |letter| u128::from(u32::from(letter))) << 96
                | pack(&others),
        ]
    }

    /// The reverse of [`Pad::to_bits`]. It accepts any value.
    pub fn from_bits([start, more, others]: PadBits) -> Pad {
        let way = |bits: u128| [bits, bits >> 8].map(|part| (part as u8).cast_signed());
        let other = |place: u32| way(others >> (16 * place));
        let [a, b, c, d, e, f] = [0, 1, 2, 3, 4, 5].map(other);
        Pad {
            buttons: start as u32,
            mouse: [start >> 48, start >> 32].map(|part| (part as u16).cast_signed()),
            actions: more << 32 | u128::from((start >> 64) as u32),
            ways: [way(start >> 96), way(start >> 112), a, b, c, d, e, f],
            has_switched_window: more >> 96 & 1 != 0,
            window: (more >> 97) as u16,
            uses_controller: more >> 113 & 1 != 0,
            letter: char::from_u32((others >> 96) as u32 & 0x1f_ffff).filter(|it| *it != '\0'),
            wheel: ((others >> 117) as u8).cast_signed(),
            is_here: others >> 125 & 1 != 0,
            is_lost: others >> 126 & 1 != 0,
        }
    }

    /// Only what no player does: where the mouse is, the window, and what is typed.
    pub(crate) fn of_nobody(self) -> Pad {
        Pad { buttons: 0, actions: 0, ways: Ways::default(), is_here: false, ..self }
    }

    /// What two people do together: everything that one of them holds, and the direction that
    /// is pushed further. All else is that of the first one.
    fn together(self, other: Pad) -> Pad {
        let length = |[x, y]: [i8; 2]| i32::from(x).pow(2) + i32::from(y).pow(2);
        let mut ways = self.ways;
        for (way, other) in ways.iter_mut().zip(other.ways) {
            if length(other) > length(*way) {
                *way = other;
            }
        }
        Pad {
            buttons: self.buttons | other.buttons,
            actions: self.actions | other.actions,
            ways,
            ..self
        }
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
        let mut ways = Ways::default();
        for (new, source) in ways.iter_mut().zip(&translation.directions) {
            *new = way(source);
        }
        self.with_actions(held, ways)
    }
}

/// The first way is in the lowest bits.
fn pack(ways: &[[i8; 2]]) -> u128 {
    let parts = ways.as_flattened().iter().rev();
    parts.fold(0, |bits, part| bits << 8 | u128::from(part.cast_unsigned()))
}

fn way_at<T: Copy + Default>(ways: [T; 8], place: u32) -> T {
    let mut all = (0..).zip(ways);
    all.find(|(at, _)| *at == place).map(|(_, way)| way).unwrap_or_default()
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
    /// The game is over for today.
    Quit,
}

/// What the mouse moves. Games with a crosshair have the mouse for themselves, so that
/// it cannot leave the window by accident.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Pointer {
    /// The arrow that every program has.
    #[default]
    Arrow,
    /// A crosshair that stays in the window. It moves as fast as the player wants, see
    /// [`Settings::mouse_speed`](crate::Settings::mouse_speed).
    Crosshair,
    /// The same without anything to see. The game shows something of its own at
    /// `world.mouse()`.
    Hidden,
}

/// What is held down and was just pressed, by anybody. [`Keys::of`] has the same for one of
/// several players.
#[derive(Clone, Default)]
pub struct Keys {
    now: Held,
    before: Held,
    mouse: Vec2,
    has_mouse_moved: bool,
    ways: [Vec2; 8],
    wish: Option<Wish>,
    pointer: Pointer,
    /// As in a [`Pad`].
    window: u16,
    uses_controller: bool,
    letter: Option<char>,
    wheel: i8,
    /// Whether the player writes into an [`Entry`](crate::Entry), so that rules notice no
    /// keys.
    is_writing: bool,
    /// What shakes the controllers now.
    rumbles: Vec<Rumble>,
    /// How many people can play besides player 1.
    more_places: u32,
    /// Those who have to leave after this tick.
    sent_away: Vec<i32>,
    /// Each player from player 1 on, unless player 1 is alone. Then, everything is theirs.
    players: Vec<Keys>,
    /// What is only told about one of those players.
    is_here: bool,
    is_lost: bool,
    has_joined: bool,
    /// The same during a whole run.
    actions: Arc<Actions>,
    /// Those of a player who is not there.
    nobody: Option<Arc<Keys>>,
}

#[derive(Clone, Copy)]
struct Rumble {
    /// Everybody with 0.
    player: i32,
    strong: Fx,
    weak: Fx,
    /// How many ticks are left.
    ticks: u32,
}
hash_fields!(Rumble { player, strong, weak, ticks });

#[derive(Clone, Copy, Default)]
struct Held {
    buttons: u32,
    actions: u128,
}

/// The keys with the actions taken from the scenes again, which they are a copy of.
pub fn rebuilt_keys(keys: &Keys, scenes: &Scene) -> Keys {
    let Keys {
        now,
        before,
        mouse,
        has_mouse_moved,
        ways,
        wish,
        pointer,
        window,
        uses_controller,
        letter,
        wheel,
        is_writing,
        rumbles,
        more_places,
        sent_away,
        players,
        is_here,
        is_lost,
        has_joined,
        actions: _,
        nobody: _,
    } = keys;
    let mut fresh = Keys::default();
    fresh.know(&scenes.actions);
    Keys {
        now: *now,
        before: *before,
        mouse: *mouse,
        has_mouse_moved: *has_mouse_moved,
        ways: *ways,
        wish: wish.clone(),
        pointer: *pointer,
        window: *window,
        uses_controller: *uses_controller,
        letter: *letter,
        wheel: *wheel,
        is_writing: *is_writing,
        rumbles: rumbles.clone(),
        more_places: *more_places,
        sent_away: sent_away.clone(),
        players: players.iter().map(|player| rebuilt_keys(player, scenes)).collect(),
        is_here: *is_here,
        is_lost: *is_lost,
        has_joined: *has_joined,
        ..fresh
    }
}

impl StateHash for Keys {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Keys {
            now,
            before,
            mouse,
            has_mouse_moved,
            ways,
            wish,
            pointer,
            window,
            uses_controller,
            letter,
            wheel,
            is_writing,
            rumbles,
            more_places,
            sent_away,
            players,
            is_here,
            is_lost,
            has_joined,
            actions,
            nobody: _,
        } = self;
        // These came with 0.1.9. The hashes that games have stored before stay the same.
        let letter = letter.map_or(0, u32::from);
        let new = [(*window).into(), letter, u32::from(wheel.cast_unsigned())];
        let is_new = [*uses_controller, *is_writing];
        if new != [0; 3] || is_new != [false; 2] {
            new.hash_into(hasher);
            is_new.hash_into(hasher);
        }
        // And these with 0.2.0.
        if !rumbles.is_empty() {
            rumbles.hash_into(hasher);
        }
        if *more_places != 0 || !players.is_empty() {
            more_places.hash_into(hasher);
            players.hash_into(hasher);
        }
        if !sent_away.is_empty() {
            sent_away.hash_into(hasher);
        }
        if *is_here {
            [*is_here, *is_lost, *has_joined].hash_into(hasher);
        }
        (*pointer as u8).hash_into(hasher);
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
            Wish::Quit => "\n".into(),
        });
        wish.hash_into(hasher);
    }
}

impl Keys {
    /// Everything that the player can do.
    pub fn actions(&self) -> &Actions {
        &self.actions
    }

    pub(crate) fn know(&mut self, actions: &Actions) {
        self.actions = Arc::new(actions.clone());
        let nobody = Keys { actions: self.actions.clone(), ..Keys::default() };
        self.nobody = Some(Arc::new(nobody));
    }

    /// Takes what everybody does in this tick, as in [`Pads`](crate::Pads).
    pub(crate) fn update(&mut self, pads: &[Pad]) {
        let first = pads.first().copied().unwrap_or_default();
        let players = (0..self.places()).zip(pads.get(1..).unwrap_or_default());
        let players = players.map(|(_, pad)| pad);
        let together = players.clone().fold(first, |all, player| all.together(*player));
        let is_alone = !players.clone().skip(1).any(|player| player.is_here);
        if is_alone && players.clone().next().is_none_or(|player| player.is_here) {
            self.players.clear();
        } else {
            self.update_players(first.window, players);
        }
        self.follow(together);
    }

    /// Some players are there, and not only the first one.
    fn update_players<'a>(&mut self, window: u16, pads: impl Iterator<Item = &'a Pad>) {
        let were_alone = self.players.is_empty();
        if were_alone {
            // Until now, everything was theirs. What they already hold is not pressed again.
            let (now, ways, mouse) = (self.now, self.ways, self.mouse);
            let actions = self.actions.clone();
            let first = Keys { now, ways, mouse, actions, is_here: true, ..Keys::default() };
            self.players.push(first);
        }
        let mut count = 0;
        for (place, pad) in pads.enumerate() {
            if place >= self.players.len() {
                self.players.push(Keys { actions: self.actions.clone(), ..Keys::default() });
            }
            let player = &mut self.players[place];
            player.has_joined = pad.is_here && !player.is_here;
            (player.is_here, player.is_lost) = (pad.is_here, pad.is_lost);
            // They all look at the same window.
            player.follow(if pad.is_here { *pad } else { Pad::default() }.with_window(window));
            // Whoever does not have the mouse any more did not move it to the middle.
            player.has_mouse_moved &= !were_alone && !player.has_joined;
            count = place + 1;
        }
        self.players.truncate(count);
    }

    fn follow(&mut self, pad: Pad) {
        self.before = self.now;
        self.now = Held { buttons: pad.buttons, actions: pad.actions };
        let [x, y] = pad.mouse.map(|value| Fx::ratio(value.into(), Pad::MOUSE_UNIT.into()));
        let mouse = Vec2::new(x, y);
        self.window = pad.window;
        self.uses_controller = pad.uses_controller;
        self.letter = pad.letter;
        self.wheel = pad.wheel;
        self.is_writing = false;
        self.has_mouse_moved = mouse != self.mouse;
        self.mouse = mouse;
        self.ways = pad.ways.map(|way| {
            let [x, y] = way.map(|part| Fx::ratio(part.into(), Pad::WAY_UNIT.into()));
            let way = Vec2::new(x, y);
            let is_short = way.is_within(Fx::ONE, Vec2::ZERO);
            if is_short { way } else { way.normalized_or(Vec2::ZERO) }
        });
        self.wish = None;
        self.sent_away.clear();
        self.rumbles.iter_mut().for_each(|rumble| rumble.ticks -= 1);
        self.rumbles.retain(|rumble| rumble.ticks > 0);
    }

    // Several players

    /// Lets people join until this many play. Whoever presses a button on a controller or a
    /// key that nobody plays with is the next one. At the start of a game it is 1, and player 1
    /// plays with everything that there is.
    ///
    /// With a lower number than before, those who have a higher one leave. With the number of
    /// those who are there, nobody can join any more.
    pub fn join_up_to(&mut self, players: i32) {
        self.more_places = players.max(1).cast_unsigned() - 1;
    }

    /// How many can play now. See [`Keys::join_up_to`].
    pub fn places(&self) -> i32 {
        self.more_places.saturating_add(1).try_into().unwrap_or(i32::MAX)
    }

    /// The same as `world.keys`, but only for what this player does. The first one has the
    /// number 1. With 0, it is anybody, so that something in the world can belong to a player
    /// or to all of them. A player who is not there holds nothing.
    ///
    /// ```
    /// # use lindworm_world::Keys;
    /// # fn jump(keys: &Keys, number: i32) {
    /// if keys.of(number).pressed("jump") {
    ///     // This one jumps.
    /// }
    /// # }
    /// ```
    pub fn of(&self, player: i32) -> &Keys {
        let is_everybody = player == 0 || player == 1 && self.players.is_empty();
        if is_everybody {
            return self;
        }
        let own = (1..).zip(&self.players).find(|(number, _)| *number == player);
        let own = own.map(|(_, keys)| keys).filter(|keys| keys.is_here);
        own.or(self.nobody.as_deref()).unwrap_or(self)
    }

    /// The numbers of all players who are there, from the lowest to the highest. This is only 1
    /// if somebody plays alone.
    pub fn players(&self) -> Vec<i32> {
        if self.players.is_empty() {
            return Vec::from([1]);
        }
        self.numbers(|player| player.is_here)
    }

    /// The numbers of those who joined in this tick.
    pub fn joined(&self) -> Vec<i32> {
        self.numbers(|player| player.has_joined)
    }

    fn numbers(&self, is_wanted: impl Fn(&Keys) -> bool) -> Vec<i32> {
        let players = (1..).zip(&self.players).filter(|(_, player)| is_wanted(player));
        players.map(|(number, _)| number).collect()
    }

    pub fn is_here(&self, player: i32) -> bool {
        self.players().contains(&player)
    }

    /// Whether the controller of a player was unplugged. They stay in the game and hold
    /// nothing, until somebody presses a button on it again or on another one that is free. A
    /// game can pause meanwhile. Somebody who plays alone is never lost, because everything else
    /// works for them as well.
    pub fn is_lost(&self, player: i32) -> bool {
        player != 0 && self.of(player).is_lost
    }

    /// Lets a player leave. Somebody else can have the place, if there still is one.
    pub fn send_away(&mut self, player: i32) {
        self.sent_away.push(player);
    }

    /// Those who were sent away in this tick.
    pub fn sent_away(&self) -> &[i32] {
        &self.sent_away
    }

    /// Shakes the controllers of everybody. Most have two motors: a strong one that is felt as a
    /// thud, and a weak one that buzzes. Both go from 0 to 1. `world.rumble` uses both of them
    /// alike.
    pub fn rumble(&mut self, strong: Fx, weak: Fx, seconds: Fx) {
        self.rumble_for(0, [strong, weak], seconds);
    }

    /// The same as [`Keys::rumble`] for one player, with the strong and the weak motor.
    pub fn rumble_for(&mut self, player: i32, [strong, weak]: [Fx; 2], seconds: Fx) {
        let ticks = seconds.max(Fx::ZERO).saturating_div(STEP).floor().max(0) as u32;
        let part = |strength: Fx| strength.clamp(Fx::ZERO, Fx::ONE);
        let (strong, weak) = (part(strong), part(weak));
        self.rumbles.push(Rumble { player, strong, weak, ticks: ticks + 1 });
    }

    /// How strongly the two motors of a player's controller shake now. They stand still if the
    /// player does not use it.
    pub fn rumbling(&self, player: i32) -> [Fx; 2] {
        let uses_controller = self.of(player).uses_controller;
        let is_for =
            |rumble: &&Rumble| rumble.player == 0 || rumble.player == player || player == 0;
        let now = self.rumbles.iter().filter(|_| uses_controller).filter(is_for);
        now.fold([Fx::ZERO; 2], |[strong, weak], rumble| {
            [strong.max(rumble.strong), weak.max(rumble.weak)]
        })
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
        let by_player = |player: &Keys| player.pressed(what);
        self.is_held(self.now, what) && !self.is_held(self.before, what)
            || self.players.iter().any(by_player)
    }

    /// Whether it was let go in this tick.
    ///
    /// # Panics
    ///
    /// Like [`Keys::held`].
    #[track_caller]
    pub fn released<'a>(&self, what: impl Into<Asked<'a>>) -> bool {
        let what = what.into();
        let by_player = |player: &Keys| player.released(what);
        !self.is_held(self.now, what) && self.is_held(self.before, what)
            || self.players.iter().any(by_player)
    }

    #[track_caller]
    fn is_held(&self, held: Held, what: Asked) -> bool {
        // An action that does not exist is a mistake at any time.
        let is_held = match what {
            Asked::Button(button) => held.buttons & button.bit() != 0,
            Asked::Action(name) => held.actions >> self.place(name, ActionKind::Button) & 1 != 0,
        };
        is_held && !self.is_writing
    }

    /// The same as [`Keys::held`], also while the player writes.
    pub(crate) fn is_down(&self, button: Button) -> bool {
        self.now.buttons & button.bit() != 0
    }

    pub(crate) fn set_window(&mut self, window: u16) {
        self.window = window;
    }

    pub(crate) fn set_writing(&mut self, is_writing: bool) {
        self.is_writing = is_writing;
        self.players.iter_mut().for_each(|player| player.is_writing = is_writing);
    }

    /// Whether the player writes into an [`Entry`](crate::Entry). Meanwhile, no key is held
    /// and no direction points anywhere, so that no rule takes a letter for something else.
    pub fn is_writing(&self) -> bool {
        self.is_writing
    }

    /// The letter that was typed in this tick, as long as the player writes into an
    /// [`Entry`](crate::Entry).
    pub fn letter(&self) -> Option<char> {
        self.letter
    }

    /// How far the wheel of the mouse turned in this tick. Positive is up.
    pub fn wheel(&self) -> i32 {
        self.wheel.into()
    }

    /// Whether the player used a controller last, and not the keyboard or the mouse.
    pub fn uses_controller(&self) -> bool {
        self.uses_controller
    }

    /// Where an action such as `move` points. The length is from 0 to 1, because a
    /// stick can be tilted a little.
    ///
    /// # Panics
    ///
    /// If there is no such action, or if it is a button.
    #[track_caller]
    pub fn direction_of(&self, action: &str) -> Vec2 {
        let way = way_at(self.ways, self.place(action, ActionKind::Direction));
        if self.is_writing { Vec2::ZERO } else { way }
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
        assert!(
            !known.is_empty(),
            "there is no action called `{name}`: the scene has no actions at all. A test gives \
             it those of the game with `scene.with_actions(lindworm::actions!())`"
        );
        panic!("there is no action called `{name}`. The page Input has: {}", known.join(", "))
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

    /// What `world.quit()` does.
    #[doc(hidden)]
    pub fn quit(&mut self) {
        self.wish = Some(Wish::Quit);
    }

    /// Chooses what the mouse moves from now on, until a rule chooses something else.
    pub fn show_pointer(&mut self, pointer: Pointer) {
        self.pointer = pointer;
    }

    pub fn pointer(&self) -> Pointer {
        self.pointer
    }

    /// What the rules asked for in this tick.
    pub fn wish(&self) -> Option<&Wish> {
        self.wish.as_ref()
    }

    /// A pad that does these actions, for a bot.
    #[track_caller]
    pub(crate) fn act(&self, pad: Pad, held: &[&str], ways: &[(&str, Vec2)]) -> Pad {
        let held = held.iter().map(|name| self.place(name, ActionKind::Button));
        let mut all = Ways::default();
        for (name, way) in ways {
            let unit = Fx::int(Pad::WAY_UNIT.into());
            let part = |part: Fx| (part.clamp(-Fx::ONE, Fx::ONE) * unit + Fx::ratio(1, 2)).floor();
            let place = self.place(name, ActionKind::Direction);
            for (_, new) in (0..).zip(&mut all).filter(|(at, _)| *at == place) {
                *new = [part(way.x) as i8, part(way.y) as i8];
            }
        }
        pad.with_actions(held, all)
    }

    /// A pad of someone who holds these keys, with every action that is on one of them, as
    /// the window makes it for a player.
    pub(crate) fn press_keys(&self, held: &[Key], mouse: [i16; 2]) -> Pad {
        // Shift, Ctrl and Alt are pressed as their left side, as a keyboard has no other key.
        let held: Vec<Key> =
            held.iter().map(|key| key.sides().first().copied().unwrap_or(*key)).collect();
        let is_down = |known: Key| held.iter().any(|key| known.covers(*key));
        let is_done = |action: &&Action| {
            let is_it = |binding| matches!(binding, Binding::Key(key) if is_down(key));
            action.everything().any(is_it)
        };
        let buttons = (0..).zip(self.actions.of_kind(ActionKind::Button));
        let done = buttons.filter(|(_, action)| is_done(action)).map(|(place, _)| place);
        let mut ways = Ways::default();
        for (action, way) in self.actions.of_kind(ActionKind::Direction).zip(&mut ways) {
            let pressed = action.everything().filter_map(|binding| match binding {
                Binding::Keys(keys) => Some(keys.map(is_down)),
                Binding::Key(_) | Binding::Stick(_) => None,
            });
            *way = way_of_keys(pressed);
        }
        let held = held.iter().filter_map(|key| key.button());
        Pad::new(held, mouse).with_actions(done, ways)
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

    /// Half the width and height of what the window shows, where 1 is half the height of
    /// the camera. A narrow window shows more above and below.
    pub fn window_half(&self) -> Vec2 {
        half_of(self.window_shape())
    }

    /// Width by height of the window.
    pub(crate) fn window_shape(&self) -> Fx {
        shape_of(self.window)
    }

    /// The same as in a [`Pad`].
    pub(crate) fn window(&self) -> u16 {
        self.window
    }

    /// Whether the mouse was moved in this tick. This tells apart who aims with it and
    /// who aims with a stick.
    pub fn has_mouse_moved(&self) -> bool {
        self.has_mouse_moved
    }
}

/// The shape of most windows.
const NORMAL: Fx = Fx::ratio(16, 9);

/// Width by height of a window, as in [`Pad::with_window`].
pub(crate) fn shape_of(window: u16) -> Fx {
    if window == 0 { NORMAL } else { Fx::ratio(window.into(), Pad::WINDOW_UNIT.into()) }
}

/// [`Keys::window_half`] of a window or a part of it with this shape.
pub(crate) fn half_of(shape: Fx) -> Vec2 {
    let normal = NORMAL;
    if shape >= normal {
        Vec2::new(shape, Fx::ONE)
    } else {
        Vec2::new(normal, normal.saturating_div(shape))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(text: &str) -> Actions {
        Actions::parse(&alloc::format!("lindworm-actions 1\n{text}")).unwrap()
    }

    /// The other directions point nowhere.
    fn pad(held: &[u32], [first, second]: [[i8; 2]; 2]) -> Pad {
        let ways = [first, second, [0; 2], [0; 2], [0; 2], [0; 2], [0; 2], [0; 2]];
        Pad::new([Button::A].into_iter(), [-7, 300]).with_actions(held.iter().copied(), ways)
    }

    #[test]
    fn a_pad_fits_into_numbers_and_older_ones_still_do() {
        let ways = [[127, -127], [-1, 1], [2, 3], [-4, 5], [6, -7], [8, 9], [-10, -11], [12, 127]];
        let held = [0, 31, 32, 95, 127];
        let old = Pad::new([Button::A, Button::MouseMiddle].into_iter(), [-7, 300]);
        let full = old.with_actions(held.into_iter(), ways);
        let new = full.with_window(u16::MAX).with_controller(true).with_letter(Some(char::MAX));
        for pad in [full, full.with_switched_window(), new, new.with_wheel(-128)] {
            assert_eq!(Pad::from_bits(pad.to_bits()), pad);
        }
        assert_eq!(full.actions.count_ones(), 5);

        // What version 0.1.4 wrote for the same keys and mouse.
        let written = 0xfff9_012c_8000_0020;
        assert_eq!((old.to_bits(), Pad::from_bits([written, 0, 0])), ([written, 0, 0], old));
        let few = pad(&[0, 31], [[127, -127], [-1, 1]]);
        assert_eq!(few.to_bits()[1..], [0, 0], "runs with few actions stay small");
    }

    #[test]
    fn a_game_can_have_128_buttons_and_8_directions() {
        let name = |kind: &str, number: u32| alloc::format!("{kind} {kind}{number}\n");
        let text: String = (0..128).map(|number| name("button", number)).collect();
        let text = text + &(0..8).map(|number| name("direction", number)).collect::<String>();
        let all = actions(&text);
        assert!(!all.has_space(ActionKind::Button) && !all.has_space(ActionKind::Direction));

        let mut keys = Keys::default();
        keys.know(&all);
        let ways = [("direction7", Vec2::new(Fx::ONE, Fx::ZERO))];
        let last = keys.act(Pad::default(), &["button127"], &ways);
        keys.update(&[last]);
        assert!(keys.pressed("button127") && !keys.held("button95"));
        let points = |name| keys.direction_of(name) != Vec2::ZERO;
        assert!(points("direction7") && !points("direction0") && !points("direction6"));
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
        // The same with the second direction, which was the first one before.
        let two = actions("direction move\ndirection aim\n");
        let turned = actions("direction aim\ndirection move\n").since(&two);
        let both = pad(&[], [[50, 0], [0, 70]]);
        assert_eq!(both.translated(&turned), pad(&[], [[0, 70], [50, 0]]));
        let switched = played.with_switched_window().translated(&actions(moved).since(&old));
        assert_eq!(switched, expected.with_switched_window());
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
        keys.update(&[pad(&[0], [[127, 127], [0, -64]])]);
        assert!(keys.pressed("jump") && keys.held("jump") && keys.held(Button::A));
        let length = keys.direction_of("move").length();
        assert!((length - Fx::ONE).abs() < Fx::ratio(1, 100), "no faster at an angle: {length}");
        assert!(keys.direction_of("aim").y > Fx::ratio(-51, 100), "half of the way");
        keys.update(&[]);
        assert!(keys.released("jump") && !keys.held("jump"));
        assert!(keys.has_mouse_moved());
        keys.update(&[]);
        assert!(!keys.has_mouse_moved());

        keys.ask_for_key("jump");
        assert_eq!(keys.wish(), Some(&Wish::NewKey("jump".into())));
        keys.update(&[]);
        assert_eq!(keys.wish(), None, "once is enough");
    }

    #[test]
    fn the_strongest_rumble_counts_and_ends_by_itself() {
        let mut keys = Keys::default();
        let played = |keys: &mut Keys, ticks: u32| {
            (0..ticks).for_each(|_| keys.update(&[Pad::default().with_controller(true)]));
            keys.rumbling(0)
        };
        let strong = Fx::ratio(3, 4);
        keys.rumble(strong, Fx::ZERO, Fx::ratio(1, 6));
        keys.rumble(Fx::ratio(1, 4), Fx::int(9), Fx::ratio(1, 2));
        assert_eq!(keys.rumbling(0), [Fx::ZERO; 2], "nobody holds a controller");
        assert_eq!(played(&mut keys, 9), [strong, Fx::ONE]);
        assert_eq!(played(&mut keys, 2), [Fx::ratio(1, 4), Fx::ONE]);
        assert_eq!(played(&mut keys, 20), [Fx::ZERO; 2]);
    }

    /// Two people, of whom the first one plays alone in the beginning.
    #[test]
    fn everybody_has_keys_of_their_own() {
        let mut keys = Keys::default();
        keys.know(&actions("button jump\ndirection move\n"));
        let jumps = pad(&[0], [[0; 2]; 2]);
        let walks = pad(&[], [[127, 0], [0; 2]]);
        let both = |one: Pad, two: Pad| [Pad::default(), one.of_player(), two.of_player()];
        keys.update(&both(jumps, jumps));
        assert_eq!((keys.places(), keys.players()), (1, [1].into()), "nobody can join yet");
        assert!(!keys.is_here(2) && !keys.of(2).held("jump") && keys.of(1).held("jump"));

        keys.join_up_to(2);
        keys.update(&[jumps.with_mouse([900, 0])]);
        keys.update(&both(jumps, jumps));
        assert!(!keys.of(1).has_mouse_moved(), "it is only somebody else's now");
        assert_eq!((keys.players(), keys.joined()), ([1, 2].into(), [2].into()));
        assert!(keys.of(2).pressed("jump"), "with what they joined with");
        assert!(!keys.of(1).pressed("jump"), "it was down before");
        assert!(keys.pressed("jump"), "somebody did");
        keys.update(&both(jumps, walks));
        assert!(keys.joined().is_empty() && keys.of(2).released("jump"));
        assert!(keys.held("jump") && keys.of(1).held("jump") && !keys.of(2).held("jump"));
        assert_eq!(keys.of(1).direction_of("move"), Vec2::ZERO);
        assert_eq!(keys.of(2).direction_of("move"), keys.direction_of("move"));
        // Nobody has these numbers.
        assert!([3, -1, i32::MIN, i32::MAX].iter().all(|player| !keys.of(*player).held("jump")));

        keys.update(&[Pad::default(), walks.of_player(), Pad::lost()]);
        assert!(keys.is_here(2) && keys.is_lost(2) && !keys.is_lost(1));
        assert_eq!(keys.of(2).direction_of("move"), Vec2::ZERO);
        keys.send_away(2);
        keys.send_away(5);
        assert_eq!(keys.sent_away(), [2, 5]);
        keys.update(&[Pad::default(), walks.of_player()]);
        assert_eq!((keys.players(), keys.sent_away()), ([1].into(), &[][..]));
        assert!(!keys.is_lost(2) && keys.of(1).direction_of("move") != Vec2::ZERO);
        // The first one can also be the one who leaves.
        keys.update(&[Pad::default(), Pad::default(), jumps.of_player()]);
        assert_eq!(keys.players(), [2]);
        assert!(!keys.of(1).held("jump") && keys.of(2).held("jump"));
    }

    #[test]
    fn only_the_controller_of_one_player_shakes() {
        let mut keys = Keys::default();
        let pad = Pad::default().with_controller(true).of_player();
        keys.join_up_to(3);
        keys.rumble_for(2, [Fx::ONE, Fx::ZERO], Fx::ONE);
        keys.update(&[Pad::default(), Pad::default().of_player(), pad, pad]);
        let shaking = [1, 2, 3].map(|player| keys.rumbling(player));
        assert_eq!(shaking, [[Fx::ZERO; 2], [Fx::ONE, Fx::ZERO], [Fx::ZERO; 2]]);
        keys.rumble(Fx::ZERO, Fx::ONE, Fx::ONE);
        let shaking = [1, 2, 3].map(|player| keys.rumbling(player));
        assert_eq!(shaking, [[Fx::ZERO; 2], [Fx::ONE; 2], [Fx::ZERO, Fx::ONE]]);
    }

    #[test]
    #[should_panic = "The page Input has: jump"]
    fn an_unknown_action_says_which_there_are() {
        let mut keys = Keys::default();
        keys.know(&actions("button jump\n"));
        keys.held("jmup");
    }
}
