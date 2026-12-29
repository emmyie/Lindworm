//! Reads real files. `tone.ogg` was made by libvorbis from what [`tone`] describes.

use std::f32::consts::TAU;
use std::sync::Arc;

use lindworm_sound::{Clip, Mixer, RATE, Start, Tone};

const TONE: &[u8] = include_bytes!("tone.ogg");
const SECONDS: f32 = 0.5;

/// A tone on the left. On the right are short beats, for which the encoder has to
/// switch between long and short blocks.
fn tone(time: f32) -> [f32; 2] {
    let beat = (-(time * 8.0).fract() * 12.0).exp();
    [0.5 * (TAU * 440.0 * time).sin(), 0.6 * beat * (TAU * 1000.0 * time).sin()]
}

fn play(file: &[u8], start: Start, count: usize) -> Vec<[f32; 2]> {
    let mut mixer = Mixer::default();
    let clip = Arc::new(Clip::read(file).unwrap());
    mixer.start(1, &clip, Tone { volume: 1.0, pan: 0.0, pitch: 1.0 }, start);
    let mut frames = vec![[0.0; 2]; count];
    mixer.fill(&mut frames);
    frames
}

/// How strong the difference is, compared with the sound itself.
fn error(frames: &[[f32; 2]], first: usize) -> f32 {
    let mut sums = [0.0; 2];
    for (place, frame) in frames.iter().enumerate() {
        let wanted = tone((first + place) as f32 / RATE as f32);
        for (sample, wanted) in frame.iter().zip(wanted) {
            sums[0] += (sample - wanted).powi(2);
            sums[1] += wanted.powi(2);
        }
    }
    (sums[0] / sums[1]).sqrt()
}

#[test]
fn an_ogg_file_sounds_like_what_it_was_made_from() {
    let clip = Clip::read(TONE).unwrap();
    assert_eq!((clip.channels(), clip.rate(), clip.seconds()), (2, RATE, SECONDS));
    let frames = play(TONE, Start::default(), 24_000);
    assert!(error(&frames, 0) < 0.05, "{}", error(&frames, 0));
}

#[test]
fn asking_for_no_peaks_gives_none() {
    let clip = Arc::new(Clip::read(TONE).unwrap());
    assert!(clip.peaks(0).is_empty());
}

#[test]
fn it_can_start_anywhere_and_repeat() {
    for first in [1, 100, 5000, 11_111, 23_999] {
        // Half a sample, so that rounding does not matter.
        let age = (first as f32 + 0.5) / RATE as f32;
        let frames = play(TONE, Start { age, repeats: true, ..Start::default() }, 48_000);
        let end = 24_000 - first;
        assert!(end < 100 || error(&frames[..end], first) < 0.05, "{first}");
        assert!(error(&frames[end..end + 24_000], 0) < 0.05, "{first}: the second time");
    }
}

#[test]
fn a_damaged_file_never_stops_the_program() {
    // Enough for this, and the same in every run.
    let mut state = 1u32;
    let mut random = |end: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as usize % end
    };
    let mut readable = 0;
    for round in 0..3000 {
        let mut file = TONE.to_vec();
        // In every second round only the start, which describes everything after it.
        let end = if round % 2 == 0 { file.len() } else { 4000 };
        for _ in 0..=random(8) {
            file[random(end)] = random(256) as u8;
        }
        if random(4) == 0 {
            file.truncate(random(file.len()));
        }
        let Ok(clip) = Clip::read(&file) else { continue };
        readable += 1;
        let clip = Arc::new(clip);
        assert!(clip.peaks(10).iter().all(|peak| (0.0..=1.0).contains(peak)));
    }
    assert!(readable > 300, "most of the damage is in the sound itself: {readable}");
}

#[test]
fn other_files_are_named() {
    let problem = |file: &[u8]| Clip::read(file).err().unwrap();
    assert!(problem(b"ID3 is how MP3 files start").contains("neither"));
    assert!(problem(b"RIFF").contains("damaged"));
    assert!(problem(&TONE[..200]).contains("damaged"));
}
