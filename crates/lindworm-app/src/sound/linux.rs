//! Plays through ALSA, which `PipeWire` and `PulseAudio` provide as well. The library
//! is looked for while the program runs. Building a game then needs no package for it,
//! and a computer without it can still play the game.

use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use std::ptr;

use lindworm_sound::RATE;

use super::PIECE;

/// How much is mixed in advance. With less, a busy computer makes gaps. With more,
/// sounds come late.
const AHEAD: c_uint = 40_000;

const PLAYBACK: c_int = 0;
const FLOAT_LE: c_int = 14;
const INTERLEAVED: c_int = 3;

type Device = *mut c_void;

/// The functions that this needs, as described in `alsa/pcm.h`.
struct Alsa {
    open: unsafe extern "C" fn(*mut Device, *const c_char, c_int, c_int) -> c_int,
    set_params: unsafe extern "C" fn(Device, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    write: unsafe extern "C" fn(Device, *const c_void, usize) -> c_long,
    recover: unsafe extern "C" fn(Device, c_int, c_int) -> c_int,
    close: unsafe extern "C" fn(Device) -> c_int,
    explain: unsafe extern "C" fn(c_int) -> *const c_char,
}

impl Alsa {
    fn load() -> Result<Alsa, String> {
        // SAFETY: the name ends with a zero. The library is never closed again, so its
        // functions stay where they are.
        let library = unsafe { libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_NOW) };
        if library.is_null() {
            return Err("the library libasound.so.2 is not installed".to_owned());
        }
        // SAFETY: the types of the fields are those of the functions with these names.
        unsafe {
            Ok(Alsa {
                open: find(library, c"snd_pcm_open")?,
                set_params: find(library, c"snd_pcm_set_params")?,
                write: find(library, c"snd_pcm_writei")?,
                recover: find(library, c"snd_pcm_recover")?,
                close: find(library, c"snd_pcm_close")?,
                explain: find(library, c"snd_strerror")?,
            })
        }
    }

    fn check(&self, result: c_int) -> Result<(), String> {
        if result >= 0 {
            return Ok(());
        }
        // SAFETY: it returns a text for every number.
        let text = unsafe { CStr::from_ptr((self.explain)(result)) };
        Err(text.to_string_lossy().into_owned())
    }
}

/// # Safety
///
/// `T` must be the type of the function with this name.
unsafe fn find<T: Copy>(library: *mut c_void, name: &CStr) -> Result<T, String> {
    // SAFETY: the library is open, and the name ends with a zero.
    let place = unsafe { libc::dlsym(library, name.as_ptr()) };
    if place.is_null() {
        return Err(format!("ALSA has no {}", name.to_string_lossy()));
    }
    // SAFETY: the caller knows the type, and pointers to functions are as large as
    // others.
    Ok(unsafe { std::mem::transmute_copy(&place) })
}

/// Closes the device in the end.
struct Output {
    alsa: Alsa,
    device: Device,
}

impl Output {
    fn open() -> Result<Output, String> {
        let alsa = Alsa::load()?;
        let mut device = ptr::null_mut();
        // SAFETY: the name ends with a zero, and `device` lives longer than the call.
        let result = unsafe { (alsa.open)(&raw mut device, c"default".as_ptr(), PLAYBACK, 0) };
        alsa.check(result)?;
        let output = Output { alsa, device };
        // SAFETY: the device is open. ALSA converts what the hardware cannot play.
        let result =
            unsafe { (output.alsa.set_params)(device, FLOAT_LE, INTERLEAVED, 2, RATE, 1, AHEAD) };
        output.alsa.check(result)?;
        Ok(output)
    }

    /// Waits until there is space for these frames.
    fn write(&self, mut frames: &[[f32; 2]]) -> Result<(), String> {
        while !frames.is_empty() {
            // SAFETY: the device is open, and reads as many frames as there are, each
            // with two floats.
            let written =
                unsafe { (self.alsa.write)(self.device, frames.as_ptr().cast(), frames.len()) };
            if let Ok(written) = usize::try_from(written) {
                frames = &frames[written..];
                continue;
            }
            // There was a gap, or the computer slept.
            // SAFETY: the device is open.
            let result = unsafe { (self.alsa.recover)(self.device, written as c_int, 1) };
            self.alsa.check(result)?;
        }
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: the device is open, and nobody uses it afterwards.
        unsafe { (self.alsa.close)(self.device) };
    }
}

/// Plays what `fill` makes, until it says that it is over.
pub fn play(fill: &mut impl FnMut(&mut [[f32; 2]]) -> bool) -> Result<(), String> {
    let output = Output::open()?;
    let mut frames = [[0.0; 2]; PIECE];
    while fill(&mut frames) {
        output.write(&frames)?;
    }
    Ok(())
}
