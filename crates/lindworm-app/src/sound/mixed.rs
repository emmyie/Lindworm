//! A thread of its own mixes what the loudspeakers need next. It must not wait for a
//! game that is busy, because everybody hears a gap.

use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::Duration;

use lindworm_sound::{Clip, Effects, Mixer, RATE, Start, Tone};

#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(not(target_os = "windows"), path = "linux.rs")]
mod system;

/// How many frames are mixed at once: a hundredth of a second.
const PIECE: usize = RATE as usize / 100;
/// How often to look for loudspeakers when there are none.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// A sound that is ready to be played.
pub type Sound = Arc<Clip>;

/// Plays sounds until it is dropped. Without loudspeakers nothing happens.
pub struct Speakers {
    mixer: Arc<Mutex<Mixer>>,
}

impl Speakers {
    pub fn open() -> Speakers {
        let mixer = Arc::<Mutex<Mixer>>::default();
        let weak = Arc::downgrade(&mixer);
        // Without the thread it is silent, as without loudspeakers.
        let _ = thread::Builder::new().name("sound".to_owned()).spawn(move || run(&weak));
        Speakers { mixer }
    }

    /// Whether sounds can be started already. A browser waits for the first click.
    #[allow(clippy::unused_self, reason = "a browser has to look")]
    pub fn are_ready(&mut self) -> bool {
        true
    }

    /// Starts a sound. `number` is what it is called afterwards. Returns whether that
    /// was possible: a browser may still be decoding it.
    pub fn start(&mut self, number: u64, sound: &Sound, tone: Tone, start: Start) -> bool {
        lock(&self.mixer).start(number, sound, tone, start);
        true
    }

    /// Sets what happens to the sounds of a bus, from now on.
    pub fn set_effects(&mut self, bus: u32, effects: Effects) {
        lock(&self.mixer).set_effects(bus, effects);
    }

    pub fn change(&mut self, number: u64, tone: Tone) {
        lock(&self.mixer).change(number, tone);
    }

    /// Fades a sound out.
    pub fn stop(&mut self, number: u64, seconds: f32) {
        lock(&self.mixer).stop(number, seconds);
    }

    /// Fades everything out.
    pub fn stop_all(&mut self, seconds: f32) {
        lock(&self.mixer).stop_all(seconds);
    }

    pub fn is_playing(&self, number: u64) -> bool {
        lock(&self.mixer).is_playing(number)
    }
}

/// Reads a WAV or OGG file.
///
/// # Errors
///
/// If it is something else, or damaged.
pub fn read(file: &[u8]) -> Result<Sound, String> {
    Clip::read(file).map(Arc::new)
}

fn lock(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer.lock().unwrap_or_else(|poisoned| {
        eprintln!("A panic took the mixer of the sound with it; its state is used as it is.");
        poisoned.into_inner()
    })
}

/// Mixes until the [`Speakers`] are gone.
fn run(mixer: &Weak<Mutex<Mixer>>) {
    let mut fill = |frames: &mut [[f32; 2]]| match mixer.upgrade() {
        Some(mixer) => {
            lock(&mixer).fill(frames);
            true
        }
        None => false,
    };
    let mut was_told = false;
    while let Err(problem) = system::play(&mut fill) {
        if !was_told {
            eprintln!("There is no sound: {problem}");
            was_told = true;
        }
        // Time goes on. Otherwise all that was missed would be played at once.
        for _ in 0..LOOK_EVERY.as_millis() / 10 {
            if !fill(&mut [[0.0; 2]; PIECE]) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
