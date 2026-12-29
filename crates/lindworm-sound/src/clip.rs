use std::sync::Arc;

use crate::vorbis::{Rest, Vorbis};
use crate::wav::{self, Wav};

/// One moment: the left and the right channel. With a single channel, the second one
/// is silent.
pub type Frame = [f32; 2];

/// A sound file that can be played.
pub struct Clip {
    kind: Kind,
    /// How many frames there are.
    length: u64,
}

enum Kind {
    Wav(Wav),
    /// Decoded while it plays. Minutes of music would take too much memory.
    Vorbis(Box<Vorbis>),
}

impl Clip {
    /// # Errors
    ///
    /// If it is neither a WAV nor an OGG file, or a damaged one.
    pub fn read(file: &[u8]) -> Result<Clip, String> {
        let (kind, length) = if file.starts_with(b"RIFF") {
            let wav = wav::read(file)?;
            let length = wav.samples.len() / wav.channels.max(1);
            (Kind::Wav(wav), length as u64)
        } else if file.starts_with(b"OggS") {
            let vorbis = Box::new(Vorbis::read(file)?);
            let length = vorbis.length;
            (Kind::Vorbis(vorbis), length)
        } else {
            return Err("it is neither a WAV nor an OGG file".to_owned());
        };
        let clip = Clip { kind, length };
        if ![1, 2].contains(&clip.channels()) {
            let count = clip.channels();
            return Err(format!("it has {count} channels, and only one or two can be played"));
        }
        if !(1000..=384_000).contains(&clip.rate()) {
            return Err(format!("{} samples in a second cannot be played", clip.rate()));
        }
        if length == 0 {
            return Err("there is nothing in it".to_owned());
        }
        Ok(clip)
    }

    pub fn channels(&self) -> usize {
        match &self.kind {
            Kind::Wav(wav) => wav.channels,
            Kind::Vorbis(vorbis) => vorbis.channels,
        }
    }

    /// How many frames one second has.
    pub fn rate(&self) -> u32 {
        match &self.kind {
            Kind::Wav(wav) => wav.rate,
            Kind::Vorbis(vorbis) => vorbis.rate,
        }
    }

    pub fn seconds(&self) -> f32 {
        self.length as f32 / self.rate() as f32
    }

    /// The loudest sample in each of `count` equal parts, from 0 to 1.
    pub fn peaks(self: &Arc<Clip>, count: usize) -> Vec<f32> {
        if count == 0 {
            return Vec::new();
        }
        let mut peaks = vec![0f32; count];
        let mut frames = Frames::new(self.clone(), 0, false);
        for place in 0..self.length {
            let Some([left, right]) = frames.next() else { break };
            let peak = &mut peaks[(place * count as u64 / self.length) as usize];
            *peak = peak.max(left.abs()).max(right.abs()).min(1.0);
        }
        peaks
    }
}

/// Goes through a clip, once or again and again.
pub struct Frames {
    clip: Arc<Clip>,
    place: u64,
    repeats: bool,
    /// What is decoded, for each channel, and the place where it starts.
    block: Vec<Vec<f32>>,
    block_start: u64,
    /// The packet that comes after the block.
    packet: usize,
    rest: Rest,
}

impl Frames {
    /// `from` is the first frame. A clip that repeats goes through as often as it has
    /// to, to get there.
    pub fn new(clip: Arc<Clip>, from: u64, repeats: bool) -> Frames {
        let place = if repeats { from % clip.length } else { from };
        let mut frames = Frames {
            clip,
            place,
            repeats,
            block: Vec::new(),
            block_start: 0,
            packet: 0,
            rest: Rest::new(),
        };
        frames.go_to_place();
        frames
    }

    /// Starts to decode where the next frame is.
    fn go_to_place(&mut self) {
        let Kind::Vorbis(vorbis) = &self.clip.kind else { return };
        self.block.clear();
        self.rest.clear();
        let (packet, start) = vorbis.packet_at(self.place);
        self.block_start = start;
        self.packet = packet;
        // A block is only complete together with the one before it.
        if let Some(before) = packet.checked_sub(1).filter(|_| packet < vorbis.packets()) {
            vorbis.decode(before, &mut self.rest);
        }
    }

    fn decoded(&mut self) -> Option<Frame> {
        let Kind::Vorbis(vorbis) = &self.clip.kind else { return None };
        loop {
            let place = (self.place - self.block_start) as usize;
            if let Some(&left) = self.block.first().and_then(|channel| channel.get(place)) {
                let right = self.block.get(1).map_or(0.0, |channel| channel[place]);
                return Some([left, right].map(bearable));
            }
            if self.packet >= vorbis.packets() {
                return None;
            }
            self.block_start += self.block.first().map_or(0, Vec::len) as u64;
            self.block = vorbis.decode(self.packet, &mut self.rest);
            self.packet += 1;
        }
    }
}

impl Iterator for Frames {
    type Item = Frame;

    fn next(&mut self) -> Option<Frame> {
        if self.place >= self.clip.length {
            if !self.repeats {
                return None;
            }
            self.place = 0;
            self.go_to_place();
        }
        let frame = match &self.clip.kind {
            Kind::Wav(wav) => {
                let first = self.place as usize * wav.channels;
                let sample = |place: usize| f32::from(wav.samples[first + place]) / 32768.0;
                [sample(0), if wav.channels > 1 { sample(1) } else { 0.0 }]
            }
            // A damaged packet is silent, and must not end the music.
            Kind::Vorbis(_) => self.decoded().unwrap_or_default(),
        };
        self.place += 1;
        Some(frame)
    }
}

/// A damaged file can hold any number, and nobody should have to hear that.
fn bearable(sample: f32) -> f32 {
    const MOST: f32 = 4.0;
    if sample.abs() < MOST { sample } else { 0.0 }
}
