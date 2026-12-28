use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use crate::clip::{Frame, Frames};
use crate::effects::Bus;
use crate::{Clip, Effects};

/// How many frames the mixer makes for one second.
pub const RATE: u32 = 48_000;

/// With more than this at once, nobody can tell them apart, and the oldest one goes. Those
/// that repeat do not count and never go, because nothing would start them again.
const MOST_ONCE: usize = 64;
/// How much of the way to a new loudness is done in one frame. Sudden steps would
/// click.
const EASE: f32 = 1.0 / (0.005 * RATE as f32);
/// A pitch outside of this cannot be heard, or takes too long to work out.
const PITCHES: [f32; 2] = [0.05, 16.0];
/// Up to here, the mix stays as it is. What is louder is pressed together, because
/// everything above 1 would be cut off.
const LOUD: f32 = 0.8;

/// How a sound is played. It can change at any time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tone {
    /// 1 is as loud as the file.
    pub volume: f32,
    /// From -1, which is left, to 1.
    pub pan: f32,
    /// 2 is an octave higher, and twice as fast.
    pub pitch: f32,
}

/// How a sound begins.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Start {
    /// Goes on again and again, until it is stopped.
    pub repeats: bool,
    /// How many seconds of the sound have already passed.
    pub age: f32,
    /// How many seconds it takes until it is as loud as it should be.
    pub fade: f32,
    /// Which group of sounds it belongs to, for the effects of [`Mixer::set_effects`].
    pub bus: u32,
}

/// Plays many sounds at once.
#[derive(Default)]
pub struct Mixer {
    /// The oldest one comes first.
    voices: Vec<Voice>,
    /// The groups of sounds that something happens to on their way out.
    buses: BTreeMap<u32, Bus>,
    /// Where the sounds of one of them come together.
    together: Vec<Frame>,
}

struct Voice {
    number: u64,
    frames: Frames,
    channels: usize,
    /// How many frames of the clip pass during one of the mixer, at a pitch of 1.
    speed: f64,
    pitch: f64,
    /// The mixer is somewhere between the second and the third of these.
    near: [Frame; 4],
    part: f64,
    /// How many frames of silence came after the end.
    silence: u32,
    loudness: Loudness,
    wanted: Loudness,
    /// From 0 to 1, and how it changes with each frame.
    fade: f32,
    fade_step: f32,
    repeats: bool,
    bus: u32,
}

/// How loud each channel of a clip is on the left and on the right side.
type Loudness = [[f32; 2]; 2];

impl Mixer {
    /// Starts a sound. `number` is what it is called afterwards.
    pub fn start(&mut self, number: u64, clip: &Arc<Clip>, tone: Tone, start: Start) {
        if !start.repeats {
            self.make_room();
        }
        let pitch = pitch(tone);
        let from = (f64::from(start.age) * f64::from(clip.rate()) * pitch) as u64;
        let mut frames = Frames::new(clip.clone(), from, start.repeats);
        let mut near = [Frame::default(); 4];
        near[2] = frames.next().unwrap_or_default();
        near[3] = frames.next().unwrap_or_default();
        let loudness = loudness(tone, clip.channels());
        let fade_step = 1.0 / (start.fade * RATE as f32).max(1.0);
        self.voices.push(Voice {
            number,
            frames,
            channels: clip.channels(),
            speed: f64::from(clip.rate()) / f64::from(RATE),
            pitch,
            near,
            part: 1.0,
            silence: 0,
            loudness,
            wanted: loudness,
            fade: if start.fade > 0.0 { 0.0 } else { 1.0 },
            fade_step,
            repeats: start.repeats,
            bus: start.bus,
        });
    }

    /// Ends the oldest sound that plays once, if there are too many of them.
    fn make_room(&mut self) {
        let once = || self.voices.iter().enumerate().filter(|(_, voice)| !voice.repeats);
        let oldest = once().next().filter(|_| once().count() >= MOST_ONCE);
        if let Some((oldest, _)) = oldest {
            self.voices.remove(oldest);
        }
    }

    pub fn change(&mut self, number: u64, tone: Tone) {
        for voice in self.voices.iter_mut().filter(|voice| voice.number == number) {
            voice.wanted = loudness(tone, voice.channels);
            voice.pitch = pitch(tone);
        }
    }

    /// Fades a sound out within `seconds`.
    pub fn stop(&mut self, number: u64, seconds: f32) {
        for voice in self.voices.iter_mut().filter(|voice| voice.number == number) {
            voice.fade_step = -1.0 / (seconds * RATE as f32).max(1.0);
        }
    }

    pub fn stop_all(&mut self, seconds: f32) {
        let numbers: Vec<u64> = self.voices.iter().map(|voice| voice.number).collect();
        numbers.into_iter().for_each(|number| self.stop(number, seconds));
    }

    pub fn is_playing(&self, number: u64) -> bool {
        self.voices.iter().any(|voice| voice.number == number)
    }

    /// Sets what happens to the sounds of a bus, from now on. A change takes a moment, so
    /// that nothing clicks.
    pub fn set_effects(&mut self, bus: u32, effects: Effects) {
        match self.buses.get_mut(&bus) {
            Some(known) => known.want(effects),
            None if !effects.is_plain() => {
                self.buses.insert(bus, Bus::new(effects));
            }
            None => {}
        }
    }

    /// Makes the next frames.
    pub fn fill(&mut self, frames: &mut [Frame]) {
        frames.fill(Frame::default());
        let Mixer { voices, buses, together } = self;
        // What nothing happens to goes straight into the mix.
        voices.retain_mut(|voice| {
            buses.contains_key(&voice.bus) || frames.iter_mut().all(|frame| voice.add(frame))
        });
        for (number, bus) in buses.iter_mut() {
            together.clear();
            together.resize(frames.len(), Frame::default());
            voices.retain_mut(|voice| {
                voice.bus != *number || together.iter_mut().all(|frame| voice.add(frame))
            });
            bus.process(together);
            for (mixed, frame) in frames.iter_mut().zip(together.iter()) {
                *mixed = [mixed[0] + frame[0], mixed[1] + frame[1]];
            }
        }
        buses.retain(|_, bus| !bus.is_done());
        for sample in frames.as_flattened_mut() {
            *sample = soften(*sample);
        }
    }
}

impl Voice {
    /// Adds its next frame. Returns whether it goes on.
    fn add(&mut self, frame: &mut Frame) -> bool {
        while self.part >= 1.0 {
            self.part -= 1.0;
            let next = self.frames.next();
            self.silence += u32::from(next.is_none());
            self.near = [self.near[1], self.near[2], self.near[3], next.unwrap_or_default()];
        }
        let part = self.part as f32;
        for channel in 0..self.channels {
            let sample = curve(self.near.map(|frame| frame[channel]), part) * self.fade;
            let sides = self.loudness[channel].iter_mut().zip(self.wanted[channel]);
            for (mixed, (loudness, wanted)) in frame.iter_mut().zip(sides) {
                *loudness += (wanted - *loudness) * EASE;
                *mixed += sample * *loudness;
            }
        }
        self.part += self.speed * self.pitch;
        self.fade = (self.fade + self.fade_step).min(1.0);
        let is_over = self.silence > 3;
        !is_over && self.fade > 0.0
    }
}

/// A smooth curve through four samples, between the second and the third.
fn curve([a, b, c, d]: [f32; 4], part: f32) -> f32 {
    let slope = (c - a) * 0.5;
    let bend = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let rest = (d - a) * 0.5 + (b - c) * 1.5;
    ((rest * part + bend) * part + slope) * part + b
}

fn pitch(tone: Tone) -> f64 {
    let [lowest, highest] = PITCHES;
    f64::from(tone.pitch.clamp(lowest, highest))
}

/// This is how browsers do it, so that a game sounds the same there. A sound with one
/// channel is as strong at the sides as in the middle. One with two channels moves the
/// farther one over.
fn loudness(tone: Tone, channels: usize) -> Loudness {
    let pan = tone.pan.clamp(-1.0, 1.0);
    let sides = |part: f32| [(part * FRAC_PI_2).cos(), (part * FRAC_PI_2).sin()];
    let loudness = if channels == 1 {
        [sides(f32::midpoint(pan, 1.0)), [0.0; 2]]
    } else if pan <= 0.0 {
        [[1.0, 0.0], sides(pan + 1.0)]
    } else {
        [sides(pan), [0.0, 1.0]]
    };
    loudness.map(|sides| sides.map(|side| side * tone.volume))
}

fn soften(sample: f32) -> f32 {
    let over = sample.abs() - LOUD;
    if over <= 0.0 {
        return sample;
    }
    let room = 1.0 - LOUD;
    sample.signum() * (LOUD + room * over / (over + room))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Tone = Tone { volume: 1.0, pan: 0.0, pitch: 1.0 };
    const ONCE: Start = Start { repeats: false, age: 0.0, fade: 0.0, bus: 0 };

    /// A sound with these samples, for one or two channels.
    fn clip(channels: u8, samples: &[i16]) -> Arc<Clip> {
        let mut file = b"RIFF....WAVEfmt \x10\0\0\0\x01\0".to_vec();
        file.extend([channels, 0]);
        file.extend(RATE.to_le_bytes());
        file.extend([0, 0, 0, 0, 0, 0, 16, 0]);
        file.extend(b"data");
        file.extend((samples.len() as u32 * 2).to_le_bytes());
        file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        Arc::new(Clip::read(&file).unwrap())
    }

    fn fill(mixer: &mut Mixer, count: usize) -> Vec<Frame> {
        let mut frames = vec![Frame::default(); count];
        mixer.fill(&mut frames);
        frames
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.002
    }

    #[test]
    fn a_sound_plays_as_it_is_and_ends() {
        let mut mixer = Mixer::default();
        mixer.start(1, &clip(2, &[8192, -8192, 16384, 0]), PLAIN, ONCE);
        let frames = fill(&mut mixer, 10);
        assert!(close(frames[0][0], 0.25) && close(frames[0][1], -0.25), "{frames:?}");
        assert!(close(frames[1][0], 0.5) && close(frames[1][1], 0.0), "{frames:?}");
        assert_eq!(frames[4..], [[0.0; 2]; 6]);
        assert!(!mixer.is_playing(1));
    }

    #[test]
    fn it_can_come_from_a_side() {
        let sides = |channels, pan| {
            let mut mixer = Mixer::default();
            mixer.start(1, &clip(channels, &[16384; 8]), Tone { pan, ..PLAIN }, ONCE);
            fill(&mut mixer, 1)[0]
        };
        let [left, right] = sides(1, 0.0);
        assert!(close(left, 0.3536) && close(right, 0.3536), "{left} {right}");
        let [left, right] = sides(1, -1.0);
        assert!(close(left, 0.5) && close(right, 0.0), "{left} {right}");
        let [left, right] = sides(2, 0.0);
        assert!(close(left, 0.5) && close(right, 0.5), "{left} {right}");
        let [left, right] = sides(2, 1.0);
        assert!(close(left, 0.0) && right > 0.8, "{left} {right}");
    }

    #[test]
    fn a_higher_pitch_is_faster() {
        let mut mixer = Mixer::default();
        let ramp: Vec<i16> = (0..100).map(|step| step * 100).collect();
        mixer.start(1, &clip(2, &ramp), Tone { pitch: 2.0, ..PLAIN }, ONCE);
        let frames = fill(&mut mixer, 40);
        // The sound has 50 frames, and every second one is played.
        assert!(close(frames[10][0], 4000.0 / 32768.0), "{}", frames[10][0]);
        assert_eq!(frames[30], [0.0; 2]);
    }

    #[test]
    fn a_loop_goes_on_until_it_fades_out() {
        let mut mixer = Mixer::default();
        let start = Start { repeats: true, age: 1.0, ..ONCE };
        mixer.start(1, &clip(2, &[16384; 14]), PLAIN, start);
        assert!(fill(&mut mixer, 1000).iter().all(|[left, _]| close(*left, 0.5)));
        mixer.stop(1, 0.1);
        let frames = fill(&mut mixer, 5000);
        assert!(close(frames[2400][0], 0.25), "{}", frames[2400][0]);
        assert_eq!(frames[4900], [0.0; 2]);
        assert!(!mixer.is_playing(1));
    }

    #[test]
    fn a_new_volume_does_not_click() {
        let mut mixer = Mixer::default();
        let start = Start { repeats: true, ..ONCE };
        mixer.start(1, &clip(2, &[16384; 14]), PLAIN, start);
        fill(&mut mixer, 10);
        mixer.change(1, Tone { volume: 0.0, ..PLAIN });
        let frames = fill(&mut mixer, 5000);
        let largest = frames.windows(2).map(|pair| (pair[0][0] - pair[1][0]).abs());
        assert!(largest.fold(0.0, f32::max) < 0.01);
        assert!(close(frames[4999][0], 0.0));
    }

    #[test]
    fn music_goes_on_however_much_else_is_played() {
        let mut mixer = Mixer::default();
        let start = Start { repeats: true, ..ONCE };
        let sound = clip(2, &[100; 200]);
        for number in 0..=200 {
            mixer.start(number, &sound, PLAIN, start);
        }
        for number in 1000..1200 {
            mixer.start(number, &sound, PLAIN, ONCE);
        }
        assert!((0..=200).all(|number| mixer.is_playing(number)), "all that repeat are there");
        let once = (1000..1200).filter(|number| mixer.is_playing(*number));
        assert!(once.eq(1200 - MOST_ONCE as u64..1200), "the newest of the others are there");
        fill(&mut mixer, 1000);
        assert_eq!(mixer.voices.len(), 201, "only what repeats goes on");
    }

    #[test]
    fn effects_change_only_the_sounds_of_their_bus() {
        let mut mixer = Mixer::default();
        let start = Start { repeats: true, ..ONCE };
        // As high as a tone can be.
        mixer.start(1, &clip(2, &[8192, 8192, -8192, -8192]), PLAIN, start);
        mixer.start(2, &clip(2, &[4096; 2]), PLAIN, Start { bus: 1, ..start });
        mixer.set_effects(0, Effects::default());
        mixer.set_effects(1, Effects { dull: 1.0, ..Effects::default() });
        fill(&mut mixer, 48_000);
        let frames = fill(&mut mixer, 1000);
        // The high tone is as before, and the low one comes through the filter.
        let [high, low] = [frames[500][0] - frames[501][0], frames[500][0] + frames[501][0]];
        assert!(close(high.abs(), 0.5) && close(low, 0.25), "{high} {low}");
        mixer.set_effects(0, Effects { dull: 1.0, ..Effects::default() });
        fill(&mut mixer, 48_000);
        let frames = fill(&mut mixer, 1000);
        assert!(close(frames[500][0], 0.125), "{}", frames[500][0]);
    }

    #[test]
    fn an_echo_is_heard_after_its_sound_has_ended() {
        let mut mixer = Mixer::default();
        mixer.set_effects(3, Effects { echo: 1.0, echo_after: 0.1, ..Effects::default() });
        fill(&mut mixer, 48_000);
        mixer.start(1, &clip(2, &[16384; 200]), PLAIN, Start { bus: 3, ..ONCE });
        let first = fill(&mut mixer, 2400);
        assert!(!mixer.is_playing(1));
        let later = fill(&mut mixer, 4800);
        assert!(close(first[2000][0], 0.0) && later[2400 + 50][0] > 0.2, "{}", later[2450][0]);
        // Without the effect, its bus goes away once nothing rings in it.
        mixer.set_effects(3, Effects::default());
        for _ in 0..30 {
            fill(&mut mixer, 48_000);
        }
        assert!(mixer.buses.is_empty());
    }

    #[test]
    fn many_sounds_at_once_are_not_too_loud() {
        let mut mixer = Mixer::default();
        let loud = clip(2, &[i16::MAX; 200]);
        for number in 0..200 {
            mixer.start(number, &loud, PLAIN, ONCE);
        }
        assert_eq!(mixer.voices.len(), MOST_ONCE);
        assert!(
            fill(&mut mixer, 50).as_flattened().iter().all(|sample| (0.9..1.0).contains(sample))
        );
    }
}
