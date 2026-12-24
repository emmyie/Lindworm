//! WAV files: plain samples with a small header.

const DAMAGED: &str = "the WAV file is damaged";

pub struct Wav {
    pub rate: u32,
    pub channels: usize,
    /// The samples of all channels after each other, for one moment after the next.
    pub samples: Vec<i16>,
}

/// How the samples are written.
#[derive(Clone, Copy, PartialEq)]
enum Format {
    Whole,
    Float,
}

pub fn read(file: &[u8]) -> Result<Wav, String> {
    let mut rest = file.get(12..).ok_or(DAMAGED)?;
    let mut header = None;
    // Other parts, such as the name of the author, are skipped.
    while let Some((name, size)) = rest.get(..8).map(|start| start.split_at(4)) {
        let size = number(size) as usize;
        let after = &rest[8..];
        // Programs that did not know the length in advance write one that is too long.
        let part = &after[..size.min(after.len())];
        match (name, header) {
            (b"fmt ", _) => header = Some(read_header(part)?),
            (b"data", Some(header)) => return read_samples(part, header),
            _ => {}
        }
        // Each part starts at an even place.
        rest = after.get(size.saturating_add(size % 2)..).unwrap_or_default();
    }
    Err(DAMAGED.to_owned())
}

type Header = (Format, usize, u32, usize);

fn read_header(part: &[u8]) -> Result<Header, String> {
    /// The real format comes later in the header then.
    const EXTENDED: u32 = 0xFFFE;
    let short = |at: usize| part.get(at..at + 2).map(number).ok_or(DAMAGED);
    let format = match short(0)? {
        EXTENDED => short(24)?,
        format => format,
    };
    let format = match format {
        1 => Format::Whole,
        3 => Format::Float,
        _ => return Err("it is compressed in a way that only some programs know".to_owned()),
    };
    let rate = part.get(4..8).map(number).ok_or(DAMAGED)?;
    let bits = short(14)? as usize;
    let is_known = match format {
        Format::Whole => [8, 16, 24, 32].contains(&bits),
        Format::Float => bits == 32,
    };
    if !is_known {
        return Err(format!("samples of {bits} bits cannot be read"));
    }
    Ok((format, short(2)? as usize, rate, bits / 8))
}

fn read_samples(data: &[u8], (format, channels, rate, bytes): Header) -> Result<Wav, String> {
    let sample = |bytes: &[u8]| match (format, bytes) {
        (Format::Float, &[a, b, c, d]) => (f32::from_le_bytes([a, b, c, d]) * 32767.0) as i16,
        // Only these are written without a sign.
        (Format::Whole, &[byte]) => (i16::from(byte) - 128) * 256,
        // The last two bytes are the largest part of the number.
        (_, bytes) => i16::from_le_bytes([bytes[bytes.len() - 2], bytes[bytes.len() - 1]]),
    };
    let samples = data.chunks_exact(bytes).map(sample).collect();
    Ok(Wav { rate, channels, samples })
}

/// A number whose smallest part comes first.
fn number(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |number, byte| number << 8 | u32::from(*byte))
}
