//! Controllers. Each system has its own way to read them, and all of them are read
//! once per frame, like the keys.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_family = "wasm", path = "web.rs")]
mod system;

use web_time::{Duration, Instant};

pub(crate) use system::Gamepads;

/// How long a controller shakes at most without being told again. It would never stop if the
/// program does.
const LONGEST_RUMBLE: Duration = Duration::from_millis(1000);

/// How strongly the strong and the weak motor of each controller shake, from 0 to 1. Those that
/// are not in it stand still. The number is that of [`Gamepad::id`].
pub(crate) type Rumbles = [(u32, [f32; 2])];

/// From 0 to 1, whatever the game asks for. A browser does nothing at all with more.
fn strength_for(id: u32, all: &Rumbles) -> [f32; 2] {
    let found = all.iter().find(|(other, _)| *other == id);
    found.map_or([0.0; 2], |(_, strength)| strength.map(|part| part.clamp(0.0, 1.0)))
}

/// Knows what a controller was told last about shaking.
#[derive(Default)]
struct Rumble {
    last: [f32; 2],
    told: Option<Instant>,
}

impl Rumble {
    /// Whether it has to be told now that it shakes this strongly. `now` is the time.
    fn has_to_tell(&mut self, strength: [f32; 2], now: Instant) -> bool {
        let is_old = self.told.is_none_or(|told| now - told > LONGEST_RUMBLE / 2);
        if strength == self.last && (strength == [0.0; 2] || !is_old) {
            return false;
        }
        (self.last, self.told) = (strength, Some(now));
        true
    }
}

/// What is from 0 to 1, as controllers want to have it.
#[cfg(not(target_family = "wasm"))]
fn whole(strength: f32) -> u16 {
    (strength * f32::from(u16::MAX)) as u16
}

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
    /// No other one has this number for as long as it is plugged in.
    pub id: u32,
    pub name: String,
    /// One bit for each [`PadButton`].
    buttons: u32,
    /// The left and the right one, each from -1 to 1. Positive `y` is up.
    pub sticks: [[f32; 2]; 2],
    /// Whether the system says so. Many controllers only do in one of their modes.
    pub can_shake: bool,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controller_never_shakes_more_than_it_can() {
        let all = [(3, [1.2, -0.1]), (4, [0.5, 0.25])];
        assert_eq!([3, 4, 5].map(|id| strength_for(id, &all)), [[1.0, 0.0], [0.5, 0.25], [0.0; 2]]);
    }

    #[test]
    fn controllers_are_told_again_before_they_stop() {
        let mut rumble = Rumble::default();
        let start = Instant::now();
        let mut told = Vec::new();
        for frame in 0..180 {
            let strength = if frame < 100 { [0.5, 0.2] } else { [0.0; 2] };
            if rumble.has_to_tell(strength, start + Duration::from_millis(frame * 10)) {
                told.push(frame);
            }
        }
        assert_eq!(told, [0, 51, 100]);
    }
}
