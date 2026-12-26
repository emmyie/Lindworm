//! Reads controllers from `/dev/input`. Linux lets whoever sits at the computer do
//! that, and gives every controller the same names for its buttons.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::mem::{size_of, size_of_val, zeroed};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use super::{Gamepad, LONGEST_RUMBLE, PadButton, Rumble, Rumbles, TRIGGER, strength_for, whole};

const FOLDER: &str = "/dev/input";
/// How often to look for new controllers.
const LOOK_EVERY: Duration = Duration::from_secs(2);

// Everything below has these numbers in `linux/input.h`.
const GET_ID: u8 = 0x02;
const GET_NAME: u8 = 0x06;
const GET_HELD_KEYS: u8 = 0x18;
const GET_KEYS: u8 = 0x21;
const GET_AXES: u8 = 0x23;
const GET_FORCES: u8 = 0x35;
const GET_AXIS: u8 = 0x40;

const SET_FORCE: u8 = 0x80;
/// The kind of force that two motors make. It is also its place in the list of forces.
const RUMBLE: u16 = 0x50;
const FORCE_EVENT: u16 = 0x15;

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
    /// How many there have been so far.
    count: u32,
}

struct Device {
    id: u32,
    file: File,
    /// Such as `event20`.
    file_name: String,
    name: String,
    /// Whether the button at the top is called north, and not the one on the left.
    /// The drivers for Xbox controllers have them the wrong way round.
    has_north_on_top: bool,
    axes: [u8; 8],
    /// The number of its force, once it has one. Nothing if it cannot shake.
    force: Option<i16>,
    rumble: Rumble,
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

    /// Call it once per frame.
    pub fn rumble(&mut self, all: &Rumbles) {
        for device in &mut self.open {
            let strength = strength_for(device.id, all);
            if device.rumble.has_to_tell(strength, Instant::now()) {
                // One that cannot shake is no reason to stop anything.
                drop(device.shake(strength));
            }
        }
    }

    fn look(&mut self) {
        let files = fs::read_dir(FOLDER).into_iter().flatten().flatten();
        let names = files.map(|file| file.file_name().to_string_lossy().into_owned());
        let names: HashSet<String> = names.filter(|name| name.starts_with("event")).collect();
        self.known.retain(|name| names.contains(name));
        // The one that was plugged in first is the first one, and not any of them.
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort_by_key(|name| number_of(name));
        for name in names {
            if self.known.contains(&name) {
                continue;
            }
            // Closing a device takes the system some 20 ms, so one that says it has not
            // got the button is not opened. Nothing is remembered about it: asking again
            // is quick, and another device can have taken its name by then.
            if has_south(&name) == Some(false) {
                continue;
            }
            // Right after it was plugged in, it may not be allowed yet.
            // Without the right to write, it cannot shake.
            let path = format!("{FOLDER}/{name}");
            let writable = File::options().read(true).write(true).open(&path);
            let can_write = writable.is_ok();
            let Ok(file) = writable.or_else(|_| File::open(&path)) else { continue };
            if let Some(mut device) = Device::new(file, &name, self.count) {
                device.force = device.force.filter(|_| can_write);
                self.open.push(device);
                self.count += 1;
            }
            self.known.insert(name);
        }
    }
}

impl Device {
    /// Nothing if this is no controller.
    fn new(file: File, file_name: &str, id: u32) -> Option<Device> {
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
        let mut kind = [0_u16; 4];
        ask(&file, GET_ID, &mut kind).ok()?;
        let mut forces = [0; 16];
        let can_shake = ask(&file, GET_FORCES, &mut forces).is_ok() && has(&forces, RUMBLE.into());
        Some(Device {
            id,
            file,
            file_name: file_name.to_owned(),
            name: String::from_utf8_lossy(&name[..end]).into_owned(),
            has_north_on_top: [SONY, NINTENDO].contains(&kind[1]),
            axes,
            // With -1, the system chooses a number.
            force: can_shake.then_some(-1),
            rumble: Rumble::default(),
        })
    }

    /// Tells the motors how strongly they turn from now on, but not for longer than
    /// [`LONGEST_RUMBLE`].
    fn shake(&mut self, strength: [f32; 2]) -> io::Result<()> {
        let Some(number) = self.force else { return Ok(()) };
        // SAFETY: all of its parts are numbers, for which 0 is fine.
        let mut force: libc::ff_effect = unsafe { zeroed() };
        (force.type_, force.id) = (RUMBLE, number);
        force.replay.length = LONGEST_RUMBLE.as_millis() as u16;
        let strength: [u16; 2] = strength.map(whole);
        // In the form for motors, the strong and the weak one come first.
        // SAFETY: this part is much larger than two numbers, and they fit in anywhere.
        unsafe { (&raw mut force.u).cast::<[u16; 2]>().write_unaligned(strength) };
        self.force = Some(set_force(&self.file, &mut force)?);
        let is_on = strength != [0; 2];
        // SAFETY: as above.
        let mut event: libc::input_event = unsafe { zeroed() };
        (event.type_, event.code, event.value) = (FORCE_EVENT, force.id as u16, is_on.into());
        // SAFETY: the system wants the bytes of the event, whatever is in its gaps.
        let bytes = unsafe {
            std::slice::from_raw_parts((&raw const event).cast(), size_of::<libc::input_event>())
        };
        (&self.file).write_all(bytes)
    }

    fn read(&self) -> io::Result<Gamepad> {
        let mut held = [0; 96];
        ask(&self.file, GET_HELD_KEYS, &mut held)?;
        let (name, can_shake) = (self.name.clone(), self.force.is_some());
        let mut gamepad = Gamepad { id: self.id, name, can_shake, ..Gamepad::default() };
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

/// The number of a file such as `event20`. The system counts them up as they are plugged in.
fn number_of(file_name: &str) -> Option<u32> {
    file_name.strip_prefix("event")?.parse().ok()
}

/// Asks `/sys` whether a device has the button that every controller has, which
/// does not open it. Nothing if it cannot be asked.
fn has_south(name: &str) -> Option<bool> {
    let path = format!("/sys/class/input/{name}/device/capabilities/key");
    lists(&fs::read_to_string(path).ok()?, SOUTH, usize::BITS as usize)
}

/// Whether a list of buttons from `/sys` has the one at `place`. Nothing if the text
/// is no such list. It is made of hexadecimal numbers of `bits` bits, as many as a
/// pointer of this program has. The highest one comes first, and those above the
/// last button are left out.
fn lists(text: &str, place: usize, bits: usize) -> Option<bool> {
    let words = text.split_whitespace().rev().map(|word| u64::from_str_radix(word, 16).ok());
    let words = words.collect::<Option<Vec<u64>>>().filter(|words| !words.is_empty())?;
    Some(words.get(place / bits).is_some_and(|word| word >> (place % bits) & 1 != 0))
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

/// Gives a force to a device, or changes it. Returns its number.
fn set_force(file: &File, force: &mut libc::ff_effect) -> io::Result<i16> {
    const WRITE: u32 = 1 << 30;
    let size = size_of::<libc::ff_effect>() as u32;
    let request = WRITE | size << 16 | u32::from(b'E') << 8 | u32::from(SET_FORCE);
    // SAFETY: the request says how large `force` is. The system reads it, and writes only the
    // number into it.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request as _, &raw mut *force) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(force.id) }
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

    #[test]
    fn controllers_are_told_apart_by_their_list_of_buttons() {
        // An Xbox 360 and a DualSense controller, and the first one for 32 bits.
        for (text, bits) in [
            ("7cdb000000000000 0 0 0 0\n", 64),
            ("7fdb000000000000 0 0 0 0\n", 64),
            ("7cdb0000 0 0 0 0 0 0 0 0 0\n", 32),
        ] {
            assert_eq!(lists(text, SOUTH, bits), Some(true), "{text}");
        }
        // Mice, keyboards, a power button and devices without any button.
        for (text, bits) in [
            ("1f0000 0 0 0 0\n", 64),
            ("1f0000 0 0 0 0 0 0 0 0\n", 32),
            ("1000000000007 ff800000000007ff febeffdff3cfffff fffffffffffffffe\n", 64),
            (
                "73ffff 0 0 4c3ffff17aff32d bfd4445600000000 1 1130ffb8b17c007 \
                 ffe77bfad951dfff 81beffcd01cfffff febffbffdffffffe\n",
                64,
            ),
            ("e080ffdf 1cfffff ffffffff fffffffe\n", 32),
            ("10000000000000 0\n", 64),
            ("0\n", 64),
            ("0\n", 32),
        ] {
            assert_eq!(lists(text, SOUTH, bits), Some(false), "{text}");
        }
        for text in ["", "\n", "nothing", "7cdb000000000000 x 0 0 0", "10000000000000000 0 0 0 0"] {
            assert_eq!(lists(text, SOUTH, 64), None, "{text}");
        }
        assert_eq!(has_south("event-that-is-not-there"), None);
    }

    /// The list in `/sys` has to say the same as the answer of the device itself.
    #[test]
    fn a_list_of_buttons_says_what_the_device_answers() {
        let mut seed = 1_u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for round in 0..500 {
            let mut keys = [0_u8; 96];
            for _ in 0..random() % 40 {
                // Half of them near the button that matters.
                let place = match random() % 2 {
                    0 => SOUTH - 40 + random() as usize % 80,
                    _ => random() as usize % (keys.len() * 8),
                };
                keys[place / 8] |= 1 << (place % 8);
            }
            for bits in [32, 64] {
                let text = as_in_sys(&keys, bits);
                for place in [0, 31, 32, 63, 64, SOUTH - 1, SOUTH, SOUTH + 1, 767] {
                    let listed = lists(&text, place, bits);
                    assert_eq!(listed, Some(has(&keys, place)), "{round} {place} {text}");
                }
            }
        }
    }

    /// Writes the buttons of a device the way Linux does.
    fn as_in_sys(keys: &[u8], bits: usize) -> String {
        let words = keys
            .chunks(bits / 8)
            .map(|bytes| bytes.iter().rev().fold(0_u64, |word, byte| word << 8 | u64::from(*byte)));
        let mut words: Vec<u64> = words.collect();
        while words.len() > 1 && words.last() == Some(&0) {
            words.pop();
        }
        let words: Vec<String> = words.iter().rev().map(|word| format!("{word:x}")).collect();
        words.join(" ") + "\n"
    }
}
