use lindworm_sim::{Fx, Vec2, hash_fields};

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

/// What the player does during one tick: the buttons that are down, and where
/// the mouse is.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Pad {
    buttons: u32,
    /// From the middle of the view, where [`Pad::MOUSE_UNIT`] is half its height.
    mouse: [i16; 2],
}

impl Pad {
    /// How many steps of the mouse make half the height of the view. It can point
    /// up to 8 such half heights away from the middle.
    pub const MOUSE_UNIT: i16 = 4096;

    /// `mouse` is measured from the middle of the view in units of
    /// 1/[`Pad::MOUSE_UNIT`] of half its height. Positive `y` is up.
    pub fn new(held: impl Iterator<Item = Button>, mouse: [i16; 2]) -> Pad {
        Pad { buttons: held.fold(0, |bits, button| bits | button.bit()), mouse }
    }

    /// Where the mouse is, as in [`Pad::new`].
    pub fn mouse(self) -> [i16; 2] {
        self.mouse
    }

    /// The pad in 64 bits, to send it to another program.
    pub fn to_bits(self) -> u64 {
        let [x, y] = self.mouse.map(|value| u64::from(value.cast_unsigned()));
        x << 48 | y << 32 | u64::from(self.buttons)
    }

    /// The reverse of [`Pad::to_bits`]. It accepts any value.
    pub fn from_bits(bits: u64) -> Pad {
        let mouse = [bits >> 48, bits >> 32].map(|part| (part as u16).cast_signed());
        Pad { buttons: bits as u32, mouse }
    }
}

/// What the player holds down and has just pressed.
#[derive(Clone, Default)]
pub struct Keys {
    now: u32,
    before: u32,
    mouse: Vec2,
}
hash_fields!(Keys { now, before, mouse });

impl Keys {
    pub(crate) fn update(&mut self, pad: Pad) {
        self.before = self.now;
        self.now = pad.buttons;
        let [x, y] = pad.mouse.map(|value| Fx::ratio(value.into(), Pad::MOUSE_UNIT.into()));
        self.mouse = Vec2::new(x, y);
    }

    /// Whether the button is down.
    pub fn held(&self, button: Button) -> bool {
        self.now & button.bit() != 0
    }

    /// Whether the button went down in this tick.
    pub fn pressed(&self, button: Button) -> bool {
        self.held(button) && self.before & button.bit() == 0
    }

    /// Whether the button was let go in this tick.
    pub fn released(&self, button: Button) -> bool {
        !self.held(button) && self.before & button.bit() != 0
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
}
