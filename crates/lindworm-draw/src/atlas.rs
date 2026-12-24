use std::ops::Range;

/// One picture that holds many letters or pictures, so that they can be drawn
/// together.
pub struct Atlas {
    /// The width and height.
    size: u32,
    /// Bytes per pixel.
    depth: u32,
    pixels: Vec<u8>,
    /// Rows of similar height.
    shelves: Vec<Shelf>,
    changed: Range<u32>,
}

struct Shelf {
    top: u32,
    height: u32,
    /// Where the next one goes.
    left: u32,
}

/// Where something is in the atlas, in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Spot {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Atlas {
    /// Letters need one byte per pixel for their opacity, and pictures four.
    pub fn new(size: u32, depth: u32) -> Atlas {
        let pixels = vec![0; (size * size * depth) as usize];
        Atlas { size, depth, pixels, shelves: Vec::new(), changed: 0..size }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// Copies a small picture in. Returns `None` if there is no space left.
    ///
    /// # Panics
    ///
    /// If `pixels` does not have the right number of bytes.
    pub fn add(&mut self, width: u32, height: u32, pixels: &[u8]) -> Option<Spot> {
        let bytes = width * height * self.depth;
        assert_eq!(pixels.len(), bytes as usize, "{} bytes per pixel", self.depth);
        // One empty pixel between neighbors keeps them from bleeding together.
        let (full_width, full_height) = (width + 1, height + 1);
        let fits = |shelf: &Shelf| {
            shelf.height >= full_height
                && shelf.height <= full_height * 3 / 2
                && shelf.left + full_width <= self.size
        };
        let index = match self.shelves.iter().position(fits) {
            Some(index) => index,
            None => {
                let top = self.shelves.last().map_or(0, |shelf| shelf.top + shelf.height);
                if top + full_height > self.size || full_width > self.size {
                    return None;
                }
                self.shelves.push(Shelf { top, height: full_height, left: 0 });
                self.shelves.len() - 1
            }
        };
        let shelf = &mut self.shelves[index];
        let spot = Spot { left: shelf.left, top: shelf.top, width, height };
        shelf.left += full_width;
        let line_length = (width * self.depth).max(1) as usize;
        for (row, line) in (spot.top..).zip(pixels.chunks_exact(line_length)) {
            let start = ((row * self.size + spot.left) * self.depth) as usize;
            self.pixels[start..start + line.len()].copy_from_slice(line);
        }
        let bottom = spot.top + height;
        self.changed = if self.changed.is_empty() {
            spot.top..bottom
        } else {
            self.changed.start.min(spot.top)..self.changed.end.max(bottom)
        };
        Some(spot)
    }

    /// Makes it twice as wide and high. Everything stays in its place.
    pub fn grow(&mut self) {
        let old = std::mem::take(&mut self.pixels);
        let size = self.size * 2;
        self.pixels = vec![0; (size * size * self.depth) as usize];
        let line = (self.size * self.depth) as usize;
        for (from, to) in old.chunks_exact(line).zip(self.pixels.chunks_exact_mut(line * 2)) {
            to[..line].copy_from_slice(from);
        }
        self.size = size;
        self.changed = 0..size;
    }

    /// The rows that changed since the last call: the first row, and the pixels
    /// from there on.
    pub fn take_changes(&mut self) -> Option<(u32, &[u8])> {
        let rows = std::mem::take(&mut self.changed);
        let start = (rows.start * self.size * self.depth) as usize;
        let end = (rows.end * self.size * self.depth) as usize;
        (!rows.is_empty()).then(|| (rows.start, &self.pixels[start..end]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_never_overlap_and_a_full_atlas_says_so() {
        let mut atlas = Atlas::new(64, 1);
        atlas.take_changes();
        let mut spots = Vec::new();
        for number in 1u8.. {
            let (width, height) = (5 + u32::from(number) % 7, 6 + u32::from(number) % 5);
            let pixels = vec![number; (width * height) as usize];
            match atlas.add(width, height, &pixels) {
                Some(spot) => spots.push((number, spot)),
                None => break,
            }
        }
        assert!(spots.len() > 25, "only {} fit", spots.len());
        for (number, spot) in spots {
            for row in spot.top..spot.top + spot.height {
                let start = (row * 64 + spot.left) as usize;
                let pixels = &atlas.pixels[start..start + spot.width as usize];
                assert!(pixels.iter().all(|pixel| *pixel == number));
            }
        }
        assert!(atlas.take_changes().is_some());
        assert!(atlas.take_changes().is_none());
    }

    #[test]
    fn an_atlas_grows_around_what_it_has() {
        let mut atlas = Atlas::new(4, 1);
        let first = atlas.add(2, 2, &[1, 2, 3, 4]).unwrap();
        assert_eq!(atlas.add(3, 2, &[5; 6]), None);
        atlas.take_changes();
        atlas.grow();
        let second = atlas.add(3, 2, &[5; 6]).unwrap();
        assert_eq!((first.left, first.top, second.left, second.top), (0, 0, 3, 0));
        let (row, pixels) = atlas.take_changes().unwrap();
        assert_eq!((row, pixels.len()), (0, 64));
        assert_eq!(pixels[..16], [1, 2, 0, 5, 5, 5, 0, 0, 3, 4, 0, 5, 5, 5, 0, 0]);
    }
}
