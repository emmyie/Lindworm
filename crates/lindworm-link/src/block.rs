//! The tiles of a chunk, which go over the pipe as one block of bytes. postcard
//! would write and read each tile by itself, which took most of a tick of a large
//! map. A block has one byte for each tile if all of them are below 256, two if all
//! are below 65536, and else four, the lowest one first.

use lindworm_world::{Cells, Tile};
use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serializer};

/// How many cells a chunk has.
const TILES: usize = (Cells::CHUNK_SIDE * Cells::CHUNK_SIDE) as usize;

pub fn serialize<S: Serializer>(tiles: &[u32], serializer: S) -> Result<S::Ok, S::Error> {
    if tiles.len() != TILES {
        return Err(S::Error::custom("a chunk of a map has another size"));
    }
    // Most maps have no tile after the 254th, and none that is mirrored or turned.
    let highest = tiles.iter().copied().max().unwrap_or(0);
    let wide = match highest {
        0..0x100 => 1,
        0x100..0x1_0000 => 2,
        _ => 4,
    };
    let mut bytes = [0; 4 * TILES];
    for (bytes, tile) in bytes.chunks_exact_mut(wide).zip(tiles) {
        bytes.copy_from_slice(&tile.to_le_bytes()[..wide]);
    }
    serializer.serialize_bytes(&bytes[..wide * TILES])
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    // Borrowed from the message, so that a wrong length costs nothing.
    let bytes = <&[u8]>::deserialize(deserializer)?;
    let wide = bytes.len() / TILES;
    if !bytes.len().is_multiple_of(TILES) || ![1, 2, 4].contains(&wide) {
        return Err(D::Error::custom("a chunk of a map has another size"));
    }
    let read = |bytes: &[u8]| {
        let mut tile = [0; 4];
        tile[..wide].copy_from_slice(bytes);
        u32::from_le_bytes(tile)
    };
    let tiles: Vec<u32> = bytes.chunks_exact(wide).map(read).collect();
    if !tiles.iter().all(|bits| is_tile(*bits)) {
        return Err(D::Error::custom("a chunk of a map has something that is no tile"));
    }
    Ok(tiles)
}

/// Whether a world has these bits in a cell, with or without a tile.
fn is_tile(bits: u32) -> bool {
    Tile::from_bits(bits).map_or(0, Tile::to_bits) == bits
}
