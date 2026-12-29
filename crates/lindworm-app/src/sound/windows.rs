//! Plays through WASAPI, which is a part of Windows.

use std::slice;

use lindworm_sound::RATE;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient,
    IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    WaitForSingleObject,
};
use windows::core::Result;

/// How much is mixed in advance, in ten millionths of a second. With less, a busy
/// computer makes gaps. With more, sounds come late.
const AHEAD: i64 = 500_000;
/// A device that needs nothing for this many milliseconds is gone.
const LONGEST_WAIT: u32 = 1000;
/// How often to look whether the user chose other loudspeakers, in pieces of what is
/// mixed.
const LOOK_EVERY: u32 = 100;

/// Plays what `fill` makes, until it says that it is over.
pub fn play(fill: &mut impl FnMut(&mut [[f32; 2]]) -> bool) -> std::result::Result<(), String> {
    loop {
        match play_on_default(fill) {
            Ok(End::Over) => return Ok(()),
            Ok(End::OtherDevice) => {}
            Err(error) => return Err(error.message()),
        }
    }
}

enum End {
    Over,
    OtherDevice,
}

/// Says when the device needs more.
struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: it is open, and nobody uses it afterwards.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn play_on_default(fill: &mut impl FnMut(&mut [[f32; 2]]) -> bool) -> Result<End> {
    const FLOAT: u16 = 3;
    const FRAME: u16 = 8;
    let format = WAVEFORMATEX {
        wFormatTag: FLOAT,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * u32::from(FRAME),
        nBlockAlign: FRAME,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    // Windows converts what the device cannot play.
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: all of these are called as Windows describes it. The thread belongs to
    // the sound alone, the format and the event live longer than the device uses them,
    // and between `GetBuffer` and `ReleaseBuffer` the frames belong to this function.
    unsafe {
        // It is no problem if this was done before: that is S_FALSE, not an error.
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED);
        if initialized.is_err() {
            eprintln!("CoInitializeEx failed: {initialized}");
        }
        // It has little to do, but that cannot wait. Without the right to this, a busy
        // computer makes gaps.
        if let Err(error) = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) {
            eprintln!("SetThreadPriority failed: {error}");
        }
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, AHEAD, 0, &raw const format, None)?;
        let event = Event(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(event.0)?;
        let size = client.GetBufferSize()?;
        let output: IAudioRenderClient = client.GetService()?;
        let name = default_name(&devices)?;
        client.Start()?;
        for round in 1u32.. {
            let free = size - client.GetCurrentPadding()?;
            if free > 0 {
                let place = output.GetBuffer(free)?.cast::<[f32; 2]>();
                let frames = slice::from_raw_parts_mut(place, free as usize);
                let goes_on = fill(frames);
                output.ReleaseBuffer(free, 0)?;
                if !goes_on {
                    break;
                }
            }
            if round % LOOK_EVERY == 0 && default_name(&devices)? != name {
                return Ok(End::OtherDevice);
            }
            WaitForSingleObject(event.0, LONGEST_WAIT);
        }
    }
    Ok(End::Over)
}

/// What Windows calls the loudspeakers that the user chose.
fn default_name(devices: &IMMDeviceEnumerator) -> Result<Vec<u16>> {
    // SAFETY: the text ends with a zero, and belongs to this function until it is
    // freed.
    unsafe {
        let name = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?;
        let copy = name.as_wide().to_vec();
        CoTaskMemFree(Some(name.0.cast()));
        Ok(copy)
    }
}
