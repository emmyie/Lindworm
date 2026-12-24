//! Decodes OGG Vorbis, as described at <https://xiph.org/vorbis/doc/Vorbis_I_spec.html>.
//!
//! A file is cut into packets that become blocks of samples. Every block overlaps with
//! the next one, so that nobody hears where they meet.

mod bits;
mod book;
mod floor;
mod ogg;
mod residue;
mod transform;

use std::f32::consts::FRAC_PI_2;

use bits::{Bits, width};
use book::{Book, Room};
use floor::Floor;
use residue::Residue;
use transform::Transform;

const DAMAGED: &str = "the OGG file is damaged";

/// A file that is ready to be decoded, one block after the other.
pub struct Vorbis {
    pub rate: u32,
    pub channels: usize,
    /// How many samples each channel has.
    pub length: u64,
    /// How many samples a short and a long block have.
    sizes: [usize; 2],
    transforms: [Transform; 2],
    /// The first half of the curve that blends two blocks, for both sizes.
    slopes: [Vec<f32>; 2],
    books: Vec<Book>,
    floors: Vec<Floor>,
    residues: Vec<Residue>,
    mappings: Vec<Mapping>,
    modes: Vec<Mode>,
    packets: Vec<Vec<u8>>,
    /// Where the samples start that each packet completes. The first one completes
    /// none.
    starts: Vec<u64>,
}

/// How the channels are put together.
struct Mapping {
    /// Pairs of channels of which the second one only says what is different.
    couples: Vec<[usize; 2]>,
    /// Which of the parts each channel belongs to.
    parts_of: Vec<usize>,
    /// The floor and the residue of each part.
    parts: Vec<[usize; 2]>,
}

struct Mode {
    is_long: bool,
    mapping: usize,
}

/// The second half of the last block, which is blended with the next one.
pub type Rest = Vec<Vec<f32>>;

impl Vorbis {
    pub fn read(file: &[u8]) -> Result<Vorbis, String> {
        let (mut packets, length) = ogg::read(file);
        let first = packets.first().ok_or(DAMAGED)?;
        if first.starts_with(b"OpusHead") {
            return Err("it is an Opus file. Save it as OGG Vorbis instead".to_owned());
        }
        if !first.starts_with(b"\x01vorbis") {
            return Err("there is no Vorbis in this OGG file".to_owned());
        }
        if packets.len() < 3 {
            return Err(DAMAGED.to_owned());
        }
        // The second one only has the title and the like.
        let sound = packets.split_off(3);
        let mut vorbis = Vorbis::read_headers(&packets[0][7..], &packets[2]).ok_or(DAMAGED)?;
        // Some encoders write packets with nothing in them.
        vorbis.packets = sound.into_iter().filter(|packet| !packet.is_empty()).collect();
        vorbis.find_starts();
        let end = vorbis.starts.last().copied().unwrap_or(0);
        vorbis.length = length.min(end);
        Ok(vorbis)
    }

    fn read_headers(first: &[u8], setup: &[u8]) -> Option<Vorbis> {
        let bits = &mut Bits::new(first);
        let _version = bits.number(32)?;
        let channels = bits.count(8)?;
        let rate = bits.number(32)?;
        let _bits_per_second = [bits.number(32)?, bits.number(32)?, bits.number(32)?];
        let powers = [bits.number(4)?, bits.number(4)?];
        let is_valid = channels > 0 && rate > 0 && 6 <= powers[0] && powers[0] <= powers[1];
        if !is_valid || powers[1] > 13 {
            return None;
        }
        let sizes = powers.map(|power| 1 << power);
        let setup = setup.strip_prefix(b"\x05vorbis")?;
        let bits = &mut Bits::new(setup);
        let mut room = Room::default();
        let books = read_list(bits, 8, |bits| Book::read(bits, &mut room))?;
        // Left over from an early version of the format.
        read_list(bits, 6, |bits| bits.number(16))?;
        let floors = read_list(bits, 6, |bits| {
            // The other kind was given up before the first release.
            let kind = bits.number(16)?;
            if kind == 1 { Floor::read(bits, books.len()) } else { None }
        })?;
        let residues = read_list(bits, 6, |bits| Residue::read(bits, &books))?;
        let mappings =
            read_list(bits, 6, |bits| Mapping::read(bits, channels, floors.len(), residues.len()))?;
        let modes = read_list(bits, 6, |bits| Mode::read(bits, mappings.len()))?;
        Some(Vorbis {
            rate,
            channels,
            length: 0,
            sizes,
            transforms: sizes.map(Transform::new),
            slopes: sizes.map(slope),
            books,
            floors,
            residues,
            mappings,
            modes,
            packets: Vec::new(),
            starts: Vec::new(),
        })
    }

    fn find_starts(&mut self) {
        let mut place = 0;
        let mut last = None;
        for packet in &self.packets {
            // A packet that cannot be read changes nothing.
            if let Some((mode, _)) = self.mode(packet) {
                let size = self.sizes[usize::from(mode.is_long)];
                place += last.map_or(0, |last| (last + size) as u64 / 4);
                last = Some(size);
            }
            self.starts.push(place);
        }
        // Until here, these were the ends.
        self.starts.insert(0, 0);
    }

    pub fn packets(&self) -> usize {
        self.packets.len()
    }

    /// The packet that completes this sample, and the first sample that it completes.
    pub fn packet_at(&self, sample: u64) -> (usize, u64) {
        let packet = self.starts.partition_point(|start| *start <= sample) - 1;
        (packet, self.starts[packet])
    }

    fn mode<'a>(&self, packet: &'a [u8]) -> Option<(&Mode, Bits<'a>)> {
        let mut bits = Bits::new(packet);
        let is_header = bits.bit()?;
        let mode = self.modes.get(bits.count(width(self.modes.len() - 1))?)?;
        (!is_header).then_some((mode, bits))
    }

    /// Decodes a packet. Returns the samples that are complete now, one list for each
    /// channel, and keeps the others in `rest`.
    pub fn decode(&self, packet: usize, rest: &mut Rest) -> Vec<Vec<f32>> {
        let Some((mode, mut bits)) = self.mode(&self.packets[packet]) else { return Vec::new() };
        let long = usize::from(mode.is_long);
        // A long block next to a short one is blended over a shorter time.
        let mut sides = [long; 2];
        if mode.is_long {
            sides = sides.map(|_| usize::from(bits.bit().unwrap_or(false)));
        }
        let half = self.sizes[long] / 2;
        let mut channels = self.pitches(&mut bits, &self.mappings[mode.mapping], half);
        let mut done = Vec::new();
        for channel in &mut channels {
            let mut wave = self.transforms[long].wave(channel);
            let (start, end) = wave.split_at_mut(half);
            blend(start.iter_mut(), &self.slopes[sides[0]]);
            blend(end.iter_mut().rev(), &self.slopes[sides[1]]);
            done.push(end.to_vec());
            *channel = wave;
            channel.truncate(half);
        }
        let last = std::mem::replace(rest, done);
        last.iter().zip(&channels).map(|(last, start)| overlap(last, start)).collect()
    }

    /// How loud each pitch is in every channel.
    fn pitches(&self, bits: &mut Bits, mapping: &Mapping, count: usize) -> Vec<Vec<f32>> {
        let floor_of = |channel: usize| {
            let [floor, _] = mapping.parts[mapping.parts_of[channel]];
            &self.floors[floor]
        };
        let outlines: Vec<_> = (0..self.channels)
            .map(|channel| floor_of(channel).outline(bits, &self.books))
            .collect();
        // If one of a couple can be heard, the details of both are needed.
        let mut is_wanted: Vec<bool> = outlines.iter().map(Option::is_some).collect();
        for &[first, second] in &mapping.couples {
            let either = is_wanted[first] || is_wanted[second];
            is_wanted[first] = either;
            is_wanted[second] = either;
        }
        let mut channels = vec![vec![0.0; count]; self.channels];
        for (part, [_, residue]) in mapping.parts.iter().enumerate() {
            let places = channels.iter_mut().zip(&is_wanted).zip(&mapping.parts_of);
            let mut inside: Vec<(&mut [f32], bool)> = places
                .filter(|(_, part_of)| **part_of == part)
                .map(|((channel, is_wanted), _)| (channel.as_mut_slice(), *is_wanted))
                .collect();
            if !inside.is_empty() {
                self.residues[*residue].decode(bits, &self.books, &mut inside);
            }
        }
        for &[first, second] in mapping.couples.iter().rev() {
            let [first, second] = channels.get_disjoint_mut([first, second]).expect("checked");
            first.iter_mut().zip(second).for_each(|(first, second)| separate(first, second));
        }
        for (channel, outline) in outlines.iter().enumerate() {
            match outline {
                Some(outline) => floor_of(channel).apply(outline, &mut channels[channel]),
                None => channels[channel].fill(0.0),
            }
        }
        channels
    }
}

/// Reads a list whose length comes first.
fn read_list<T>(
    bits: &mut Bits,
    length_bits: u32,
    mut read: impl FnMut(&mut Bits) -> Option<T>,
) -> Option<Vec<T>> {
    let length = bits.count(length_bits)? + 1;
    (0..length).map(|_| read(bits)).collect()
}

impl Mapping {
    fn read(bits: &mut Bits, channels: usize, floors: usize, residues: usize) -> Option<Mapping> {
        let _kind = bits.number(16)?;
        let part_count = if bits.bit()? { bits.count(4)? + 1 } else { 1 };
        let couple_count = if bits.bit()? { bits.count(8)? + 1 } else { 0 };
        let channel_bits = width(channels - 1);
        let mut couples = Vec::new();
        for _ in 0..couple_count {
            let couple = [bits.count(channel_bits)?, bits.count(channel_bits)?];
            if couple[0] == couple[1] || couple.iter().any(|channel| *channel >= channels) {
                return None;
            }
            couples.push(couple);
        }
        let _reserved = bits.number(2)?;
        let mut parts_of = vec![0; channels];
        if part_count > 1 {
            for part in &mut parts_of {
                *part = Some(bits.count(4)?).filter(|part| *part < part_count)?;
            }
        }
        let mut parts = Vec::new();
        for _ in 0..part_count {
            let _unused = bits.number(8)?;
            let [floor, residue] = [bits.count(8)?, bits.count(8)?];
            if floor >= floors || residue >= residues {
                return None;
            }
            parts.push([floor, residue]);
        }
        Some(Mapping { couples, parts_of, parts })
    }
}

impl Mode {
    fn read(bits: &mut Bits, mappings: usize) -> Option<Mode> {
        let is_long = bits.bit()?;
        let _kinds = bits.number(32)?;
        let mapping = Some(bits.count(8)?).filter(|mapping| *mapping < mappings)?;
        Some(Mode { is_long, mapping })
    }
}

/// The first half of the window of a block.
fn slope(size: usize) -> Vec<f32> {
    let half = size / 2;
    let part = |place: usize| (place as f32 + 0.5) / half as f32;
    (0..half).map(|place| ((part(place) * FRAC_PI_2).sin().powi(2) * FRAC_PI_2).sin()).collect()
}

/// Fades the half of a block in. The slope may be shorter: before it is silence, and
/// after it the block stays as it is.
fn blend<'a>(samples: impl ExactSizeIterator<Item = &'a mut f32>, slope: &[f32]) {
    let before = samples.len().saturating_sub(slope.len()) / 2;
    let loudness = std::iter::repeat_n(0.0, before).chain(slope.iter().copied());
    for (sample, loudness) in samples.zip(loudness) {
        *sample *= loudness;
    }
}

/// Adds the end of a block to the start of the next one. Their quarters lie on each
/// other, also if one block is longer.
fn overlap(last: &[f32], start: &[f32]) -> Vec<f32> {
    let length = usize::midpoint(last.len(), start.len());
    let mut samples = vec![0.0; length];
    for (sample, last) in samples.iter_mut().zip(last) {
        *sample = *last;
    }
    for (sample, start) in samples.iter_mut().rev().zip(start.iter().rev()) {
        *sample += start;
    }
    samples
}

/// Turns the larger one and the difference back into two channels.
fn separate(first: &mut f32, second: &mut f32) {
    let (large, difference) = (*first, *second);
    let other = if large > 0.0 { large - difference.abs() } else { large + difference.abs() };
    (*first, *second) = if difference > 0.0 { (large, other) } else { (other, large) };
}
