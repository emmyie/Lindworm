//! Reads controllers with `XInput`, which is a part of Windows. It only knows those
//! for Xbox and others that work like them.

use std::time::{Duration, Instant};

use super::{Gamepad, PadButton, Rumble, Rumbles, TRIGGER, strength_for, whole};

/// `XInput` has places for this many.
const PLACES: usize = 4;
/// How often to look for a controller in an empty place. This takes a while.
const LOOK_EVERY: Duration = Duration::from_secs(2);

const BUTTONS: [(u16, PadButton); 14] = [
    (0x0001, PadButton::Up),
    (0x0002, PadButton::Down),
    (0x0004, PadButton::Left),
    (0x0008, PadButton::Right),
    (0x0010, PadButton::Start),
    (0x0020, PadButton::Back),
    (0x0040, PadButton::LeftStick),
    (0x0080, PadButton::RightStick),
    (0x0100, PadButton::LeftBumper),
    (0x0200, PadButton::RightBumper),
    (0x1000, PadButton::A),
    (0x2000, PadButton::B),
    (0x4000, PadButton::X),
    (0x8000, PadButton::Y),
];

/// `XINPUT_STATE`, with the `XINPUT_GAMEPAD` in it.
#[repr(C)]
#[derive(Default)]
struct State {
    _packet: u32,
    buttons: u16,
    triggers: [u8; 2],
    sticks: [[i16; 2]; 2],
}

#[link(name = "xinput1_4", kind = "raw-dylib")]
unsafe extern "system" {
    fn XInputGetState(place: u32, state: *mut State) -> u32;
    /// The strong and the weak motor.
    fn XInputSetState(place: u32, motors: *mut [u16; 2]) -> u32;
}

#[derive(Default)]
pub struct Gamepads {
    looked: Option<Instant>,
    is_there: [bool; PLACES],
    rumble: [Rumble; PLACES],
}

impl Drop for Gamepads {
    /// They would shake on without the program.
    fn drop(&mut self) {
        self.rumble(&[]);
    }
}

impl Gamepads {
    /// Call it once per frame.
    pub fn rumble(&mut self, all: &Rumbles) {
        for (place, rumble) in self.rumble.iter_mut().enumerate() {
            let strength = strength_for(place as u32, all);
            if !self.is_there[place] || !rumble.has_to_tell(strength, Instant::now()) {
                continue;
            }
            let mut motors = strength.map(whole);
            // SAFETY: `motors` has the layout that the function reads, and lives longer than the
            // call. If it fails, the controller is gone.
            unsafe { XInputSetState(place as u32, &raw mut motors) };
        }
    }

    pub fn read(&mut self) -> Vec<Gamepad> {
        let must_look = self.looked.is_none_or(|looked| looked.elapsed() > LOOK_EVERY);
        if must_look {
            self.looked = Some(Instant::now());
        }
        let mut all = Vec::new();
        for (place, is_there) in self.is_there.iter_mut().enumerate() {
            if *is_there || must_look {
                let state = state(place as u32);
                *is_there = state.is_some();
                all.extend(state.map(|state| gamepad(place as u32, &state)));
            }
        }
        all
    }
}

fn state(place: u32) -> Option<State> {
    let mut state = State::default();
    // SAFETY: `state` has the layout that the function writes, and lives longer than
    // the call.
    let error = unsafe { XInputGetState(place, &raw mut state) };
    (error == 0).then_some(state)
}

fn gamepad(id: u32, state: &State) -> Gamepad {
    // Windows tells nothing about those that cannot shake.
    let name = "Xbox controller".to_owned();
    let mut gamepad = Gamepad { id, name, can_shake: true, ..Gamepad::default() };
    for (bit, button) in BUTTONS {
        gamepad.set(button, state.buttons & bit != 0);
    }
    let [left, right] = state.triggers.map(|pulled| f32::from(pulled) / 255.0 > TRIGGER);
    gamepad.set(PadButton::LeftTrigger, left);
    gamepad.set(PadButton::RightTrigger, right);
    // Positive is up here, too.
    gamepad.sticks = state.sticks.map(|stick| stick.map(|part| f32::from(part) / 32768.0));
    gamepad
}
