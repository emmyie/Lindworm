//! The tiles of a chunk, which go over the pipe as one block of bytes. postcard
//! would write and read each tile by itself, which took most of a tick of a large
//! map. A block has one byte for each tile if all of them are below 256, so that
//! it is never longer than that way, and else two, the lower one first.

use lindworm_world::{Cells, Tile};
use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serializer};

/// How many cells a chunk has.
const TILES: usize = (Cells::CHUNK_SIDE * Cells::CHUNK_SIDE) as usize;

pub fn serialize<S: Serializer>(tiles: &[u16], serializer: S) -> Result<S::Ok, S::Error> {
    if tiles.len() != TILES {
        return Err(S::Error::custom("a chunk of a map has another size"));
    }
    // Most maps have no tile after the 254th, and none that is mirrored or turned.
    if tiles.iter().all(|bits| *bits < 256) {
        let mut bytes = [0; TILES];
        for (byte, tile) in bytes.iter_mut().zip(tiles) {
            *byte = *tile as u8;
        }
        return serializer.serialize_bytes(&bytes);
    }
    let mut bytes = [0; 2 * TILES];
    for (pair, tile) in bytes.chunks_exact_mut(2).zip(tiles) {
        pair.copy_from_slice(&tile.to_le_bytes());
    }
    serializer.serialize_bytes(&bytes)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u16>, D::Error> {
    // Borrowed from the message, so that a wrong length costs nothing.
    let bytes = <&[u8]>::deserialize(deserializer)?;
    if bytes.len() == TILES {
        // Any byte is a tile or an empty cell.
        return Ok(bytes.iter().map(|&byte| u16::from(byte)).collect());
    }
    if bytes.len() != 2 * TILES {
        return Err(D::Error::custom("a chunk of a map has another size"));
    }
    let pairs = bytes.chunks_exact(2);
    let tiles: Vec<u16> = pairs.map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    if !tiles.iter().all(|bits| is_tile(*bits)) {
        return Err(D::Error::custom("a chunk of a map has something that is no tile"));
    }
    Ok(tiles)
}

/// Whether a world has these bits in a cell, with or without a tile.
fn is_tile(bits: u16) -> bool {
    Tile::from_bits(bits).map_or(0, Tile::to_bits) == bits
}
