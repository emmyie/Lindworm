//! Reads controllers from `/dev/input`. Linux lets whoever sits at the computer do
//! that, and gives every controller the same names for its buttons.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::mem::size_of_val;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use super::{Gamepad, PadButton, TRIGGER};

const FOLDER: &str = "/dev/input";
/// How often to look for new controllers.
const LOOK_EVERY: Duration = Duration::from_secs(2);

// Everything below has these numbers in `linux/input.h`.
const GET_ID: u8 = 0x02;
const GET_NAME: u8 = 0x06;
const GET_HELD_KEYS: u8 = 0x18;
const GET_KEYS: u8 = 0x21;
const GET_AXES: u8 = 0x23;
const GET_AXIS: u8 = 0x40;

/// Every controller has this button, and nothing else does.
const SOUTH: usize = 0x130;
const NORTH: usize = 0x133;
const WEST: usize = 0x134;
const BUTTONS: [(usize, PadButton); 14] = [
    (SOUTH, PadButton::A),
    (0x131, PadButton::B),
    (0x136, PadButton::LeftBumper),
    (0x137, PadButton::RightBumper),
    (0x138, PadButton::LeftTrigger),
    (0x139, PadButton::RightTrigger),
    (0x13a, PadButton::Back),
    (0x13b, PadButton::Start),
    (0x13d, PadButton::LeftStick),
    (0x13e, PadButton::RightStick),
    (0x220, PadButton::Up),
    (0x221, PadButton::Down),
    (0x222, PadButton::Left),
    (0x223, PadButton::Right),
];

const LEFT_X: usize = 0x00;
const LEFT_Y: usize = 0x01;
const Z: usize = 0x02;
const RIGHT_X: usize = 0x03;
const RIGHT_Y: usize = 0x04;
const RIGHT_Z: usize = 0x05;
const GAS: usize = 0x09;
const BRAKE: usize = 0x0a;
const PAD_X: usize = 0x10;
const PAD_Y: usize = 0x11;

const SONY: u16 = 0x054c;
const NINTENDO: u16 = 0x057e;

#[derive(Default)]
pub struct Gamepads {
    looked: Option<Instant>,
    /// The files that were looked into, so that each one is only opened once.
    known: HashSet<String>,
    open: Vec<Device>,
}

struct Device {
    file: File,
    /// Such as `event20`.
    file_name: String,
    name: String,
    /// Whether the button at the top is called north, and not the one on the left.
    /// The drivers for Xbox controllers have them the wrong way round.
    has_north_on_top: bool,
    axes: [u8; 8],
}

impl Gamepads {
    pub fn read(&mut self) -> Vec<Gamepad> {
        if self.looked.is_none_or(|looked| looked.elapsed() > LOOK_EVERY) {
            self.looked = Some(Instant::now());
            self.look();
        }
        let mut all = Vec::new();
        self.open.retain(|device| match device.read() {
            Ok(gamepad) => {
                all.push(gamepad);
                true
            }
            // It was unplugged. When it comes back, it can get the same name again.
            Err(_) => {
                self.known.remove(&device.file_name);
                false
            }
        });
        all
    }

    fn look(&mut self) {
        let files = fs::read_dir(FOLDER).into_iter().flatten().flatten();
        let names = files.map(|file| file.file_name().to_string_lossy().into_owned());
        let names: HashSet<String> = names.filter(|name| name.starts_with("event")).collect();
        self.known.retain(|name| names.contains(name));
        for name in names {
            if self.known.contains(&name) {
                continue;
            }
            // Right after it was plugged in, it may not be allowed yet.
            let Ok(file) = File::open(format!("{FOLDER}/{name}")) else { continue };
            self.open.extend(Device::new(file, &name));
            self.known.insert(name);
        }
    }
}

impl Device {
    /// Nothing if this is no controller.
    fn new(file: File, file_name: &str) -> Option<Device> {
        let mut keys = [0; 96];
        ask(&file, GET_KEYS, &mut keys).ok()?;
        if !has(&keys, SOUTH) {
            return None;
        }
        let mut axes = [0; 8];
        ask(&file, GET_AXES, &mut axes).ok()?;
        let mut name = [0; 128];
        ask(&file, GET_NAME, &mut name).ok()?;
        let end = name.iter().position(|byte| *byte == 0).unwrap_or(name.len());
        // The bus, the maker, the product and the version.
        let mut id = [0_u16; 4];
        ask(&file, GET_ID, &mut id).ok()?;
        Some(Device {
            file,
            file_name: file_name.to_owned(),
            name: String::from_utf8_lossy(&name[..end]).into_owned(),
            has_north_on_top: [SONY, NINTENDO].contains(&id[1]),
            axes,
        })
    }

    fn read(&self) -> io::Result<Gamepad> {
        let mut held = [0; 96];
        ask(&self.file, GET_HELD_KEYS, &mut held)?;
        let mut gamepad = Gamepad { name: self.name.clone(), ..Gamepad::default() };
        for (key, button) in BUTTONS {
            gamepad.set(button, has(&held, key));
        }
        let (top, left) = if self.has_north_on_top { (NORTH, WEST) } else { (WEST, NORTH) };
        gamepad.set(PadButton::Y, has(&held, top));
        gamepad.set(PadButton::X, has(&held, left));

        let (x, y) = (self.axis(PAD_X)?, self.axis(PAD_Y)?);
        gamepad.set(PadButton::Left, x < -0.5);
        gamepad.set(PadButton::Right, x > 0.5);
        gamepad.set(PadButton::Up, y < -0.5);
        gamepad.set(PadButton::Down, y > 0.5);

        // Over Bluetooth, some have their triggers where a car has its pedals, and
        // the right stick where others have the triggers.
        let has_pedals = has(&self.axes, GAS) && has(&self.axes, BRAKE);
        let (triggers, right) = if has_pedals {
            ([BRAKE, GAS], [Z, RIGHT_Z])
        } else {
            ([Z, RIGHT_Z], [RIGHT_X, RIGHT_Y])
        };
        for (axis, button) in
            triggers.into_iter().zip([PadButton::LeftTrigger, PadButton::RightTrigger])
        {
            // It goes from -1 to 1 like a stick, with -1 when nobody touches it.
            let pulled = f32::midpoint(self.axis(axis)?, 1.0);
            gamepad.set(button, has(&self.axes, axis) && pulled > TRIGGER);
        }
        gamepad.sticks = [
            [self.axis(LEFT_X)?, -self.axis(LEFT_Y)?],
            [self.axis(right[0])?, -self.axis(right[1])?],
        ];
        Ok(gamepad)
    }

    /// From -1 to 1, or 0 if there is no such axis.
    fn axis(&self, axis: usize) -> io::Result<f32> {
        if !has(&self.axes, axis) {
            return Ok(0.0);
        }
        // The value, the least, the most, and three that do not matter here.
        let mut info = [0_i32; 6];
        ask(&self.file, GET_AXIS + axis as u8, &mut info)?;
        let [value, least, most, ..] = info.map(|part| part as f32);
        let part = (value - least) / (most - least).max(1.0);
        Ok((part * 2.0 - 1.0).clamp(-1.0, 1.0))
    }
}

/// Whether one bit is set in what the system answered.
fn has(bits: &[u8], place: usize) -> bool {
    bits.get(place / 8).is_some_and(|byte| byte >> (place % 8) & 1 != 0)
}

/// Lets the system fill `answer`, which has to be made of plain numbers.
fn ask<T: bytemuck::Pod, const N: usize>(
    file: &File,
    number: u8,
    answer: &mut [T; N],
) -> io::Result<()> {
    const READ: u32 = 2 << 30;
    let size = size_of_val(answer) as u32;
    let request = READ | size << 16 | u32::from(b'E') << 8 | u32::from(number);
    // SAFETY: the request says how large `answer` is, and the system writes no more
    // than that. Every value is a valid number.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request as _, answer.as_mut_ptr()) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_are_counted_from_the_first_byte() {
        let bits = [0b0000_0001, 0b1000_0000];
        let set: Vec<usize> = (0..32).filter(|place| has(&bits, *place)).collect();
        assert_eq!(set, [0, 15]);
    }
}
