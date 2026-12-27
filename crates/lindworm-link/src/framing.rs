use std::io::{self, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Starts every message. The game may also print text to the same place, and no
/// text contains these bytes, because they are not valid UTF-8.
const MARK: [u8; 4] = [0xFF, b'L', b'W', 0xFE];
/// A large map can be more than 4 GB in one message.
const LENGTH_BYTES: usize = 8;

/// Writes one message at once, so that text cannot end up inside of it.
/// Returns how many bytes they were.
pub fn write<T: Serialize>(to: &mut impl Write, message: &T) -> io::Result<u64> {
    let mut bytes = MARK.to_vec();
    bytes.extend([0; LENGTH_BYTES]);
    let mut bytes = postcard::to_extend(message, bytes).map_err(io::Error::other)?;
    let start = MARK.len() + LENGTH_BYTES;
    let length = (bytes.len() - start) as u64;
    bytes[MARK.len()..start].copy_from_slice(&length.to_le_bytes());
    to.write_all(&bytes)?;
    to.flush()?;
    Ok(length)
}

/// Takes messages and printed text apart.
#[derive(Default)]
pub struct Splitter {
    waiting: Vec<u8>,
}

#[derive(PartialEq, Debug)]
pub enum Piece<T> {
    Message(T),
    /// Something else that was printed.
    Text(String),
    /// A message that this version cannot read.
    Unreadable,
}

impl Splitter {
    pub fn push<T: DeserializeOwned>(&mut self, bytes: &[u8]) -> Vec<Piece<T>> {
        self.waiting.extend(bytes);
        let mut pieces = Vec::new();
        let mut done = 0;
        loop {
            let rest = &self.waiting[done..];
            let mark = rest.windows(MARK.len()).position(|window| window == MARK);
            // The end could be the start of a mark that is not complete yet.
            let is_partial = |length: &usize| rest.ends_with(&MARK[..*length]);
            let partial = (1..MARK.len()).rev().find(is_partial).unwrap_or(0);
            let text = &rest[..mark.unwrap_or(rest.len() - partial)];
            if !text.is_empty() {
                pieces.push(Piece::Text(String::from_utf8_lossy(text).into_owned()));
                done += text.len();
            }
            let message = &self.waiting[done..];
            let start = MARK.len() + LENGTH_BYTES;
            let Some(length) = message.get(MARK.len()..start).filter(|_| mark.is_some()) else {
                break;
            };
            let Ok(length) = length.try_into() else { break };
            let length = u64::from_le_bytes(length) as usize;
            let Some(content) = message.get(start..start.saturating_add(length)) else { break };
            let read = postcard::from_bytes(content);
            pieces.push(read.map_or(Piece::Unreadable, Piece::Message));
            done += start + length;
        }
        self.waiting.drain(..done);
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_and_text_come_apart_wherever_the_bytes_are_cut() {
        let mut bytes = b"hello\n".to_vec();
        write(&mut bytes, &(7_u32, "seven")).unwrap();
        bytes.extend("w\u{f6}rm ".as_bytes());
        write(&mut bytes, &(8_u32, "")).unwrap();
        write(&mut bytes, &(9_u32, "nine")).unwrap();
        for size in 1..bytes.len() {
            let mut splitter = Splitter::default();
            let (mut text, mut messages) = (String::new(), Vec::new());
            // A cut inside a letter would give two broken letters, which is only
            // a matter of looks. Whole messages must always survive.
            for part in bytes.chunks(size) {
                for piece in splitter.push::<(u32, String)>(part) {
                    match piece {
                        Piece::Message((number, _)) => messages.push(number),
                        Piece::Text(more) => text.push_str(&more),
                        Piece::Unreadable => panic!("unreadable at size {size}"),
                    }
                }
            }
            assert_eq!(messages, [7, 8, 9], "size {size}");
            assert!(text.starts_with("hello\nw") && text.ends_with("rm "), "{text:?}");
        }
    }
}
