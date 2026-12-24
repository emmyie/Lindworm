//! Controllers. Each system has its own way to read them, and all of them are read
//! once per frame, like the keys.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_family = "wasm", path = "web.rs")]
mod system;

pub(crate) use system::Gamepads;

/// How far a trigger has to be pulled to count as pressed.
#[cfg(not(target_family = "wasm"))]
const TRIGGER: f32 = 0.4;

/// The buttons of a controller, named as on those for Xbox. Browsers count them in
/// this order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PadButton {
    A,
    B,
    X,
    Y,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    Back,
    Start,
    /// Pressing the stick itself.
    LeftStick,
    RightStick,
    Up,
    Down,
    Left,
    Right,
}

/// What a controller does right now.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Gamepad {
    pub name: String,
    /// One bit for each [`PadButton`].
    buttons: u32,
    /// The left and the right one, each from -1 to 1. Positive `y` is up.
    pub sticks: [[f32; 2]; 2],
}

impl Gamepad {
    pub fn holds(&self, button: PadButton) -> bool {
        self.buttons & 1 << button as u32 != 0
    }

    /// As if nobody touched it.
    pub(crate) fn let_go(&mut self) {
        self.buttons = 0;
        self.sticks = [[0.0; 2]; 2];
    }

    #[cfg(not(target_family = "wasm"))]
    fn set(&mut self, button: PadButton, is_held: bool) {
        self.buttons |= u32::from(is_held) << button as u32;
    }
}
