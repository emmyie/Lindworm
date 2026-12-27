//! The tiles of Tiled can be packed: written in base64, and compressed before that.

use std::io::Read;

/// What the text of a layer holds: four bytes for each of `cells` tiles.
pub fn tiles(text: &str, compression: &str, cells: usize) -> Result<Vec<u32>, String> {
    let packed = base64(text).ok_or("the tiles of a layer are no base64")?;
    let length = cells.checked_mul(4).ok_or("a layer is too large")?;
    // The packed data is decompressed into this many bytes, and as many again are collected
    // into the tiles. It is better said than found out by running out of memory.
    let needed = u64::try_from(length).unwrap_or(u64::MAX).saturating_mul(2);
    if !crate::memory::holds(needed) {
        return Err("a layer is too large for this computer".to_owned());
    }
    let bytes = match compression {
        "" => packed,
        "zlib" => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, length)
            .map_err(|_| "the zlib data of a layer is damaged")?,
        "gzip" => gzip(&packed, length).ok_or("the gzip data of a layer is damaged")?,
        "zstd" => zstd(&packed, length).ok_or("the zstd data of a layer is damaged")?,
        other => return Err(format!("layers packed with `{other}` cannot be read")),
    };
    if bytes.len() != length {
        return Err("a layer has not as many tiles as it has cells".to_owned());
    }
    Ok(bytes.as_chunks().0.iter().map(|&four| u32::from_le_bytes(four)).collect())
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut held) = (0_u32, 0);
    for character in text.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        let value = match character {
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
        }
    }
    Some(bytes)
}

/// The header of gzip can hold a name and a comment. What follows it is plain deflate.
fn gzip(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    let (&[31, 139, 8], flags) = (packed.first_chunk()?, *packed.get(3)?) else { return None };
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = packed.get(at..at + 2)?;
        at += 2 + usize::from(u16::from_le_bytes([extra[0], extra[1]]));
    }
    for name_or_comment in [8, 16] {
        if flags & name_or_comment != 0 {
            at += packed.get(at..)?.iter().position(|byte| *byte == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    miniz_oxide::inflate::decompress_to_vec_with_limit(packed.get(at..)?, length).ok()
}

fn zstd(packed: &[u8], length: usize) -> Option<Vec<u8>> {
    let decoder = ruzstd::decoding::StreamingDecoder::new(packed).ok()?;
    let mut bytes = Vec::new();
    // One more than it may be, so that too much is noticed.
    decoder.take(length as u64 + 1).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers 1, 2, 3 and 0 as Tiled writes them in each of the ways that it has.
    /// The packed ones were made with the tools `zlib`, `gzip` and `zstd`.
    #[test]
    fn every_way_of_packing_is_read() {
        for (compression, text) in [
            ("", "AQAAAAIAAAADAAAAAAAAAA=="),
            ("zlib", "eJxjZGBgYAJiZgYIAAAAUAAH"),
            ("gzip", "H4sIAAAAAAAC/2NkYGBgAmJmBggAALhDZyAQAAAA"),
            ("zstd", "KLUv/QBYgQAAAQAAAAIAAAADAAAAAAAAAA=="),
        ] {
            assert_eq!(tiles(text, compression, 4), Ok(vec![1, 2, 3, 0]), "{compression}");
            assert!(tiles(text, compression, 3).is_err(), "{compression}: too many");
            assert!(tiles(text, compression, 5).is_err(), "{compression}: too few");
        }
    }

    #[test]
    fn a_layer_too_large_for_the_computer_is_refused() {
        // Four bytes for each of these cells are more than any computer holds.
        let error = tiles("AQAAAAIAAAADAAAAAAAAAA==", "", 1 << 40).unwrap_err();
        assert!(error.contains("too large for this computer"), "{error}");
    }
}
