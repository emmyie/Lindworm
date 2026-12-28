use std::ops::Range;

/// One picture that holds many letters or pictures, so that they can be drawn
/// together.
pub struct Atlas {
    /// The width and height.
    size: u32,
    /// Bytes per pixel.
    depth: u32,
    /// Everything starts at a multiple of this.
    align: u32,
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
    /// Which of the [`PictureTextures`](crate::PictureTextures) a picture is in. Letters
    /// and all else are in one atlas of their own, with 0.
    pub page: u16,
}

impl Atlas {
    /// Letters need one byte per pixel for their opacity, and pictures four.
    pub fn new(size: u32, depth: u32) -> Atlas {
        let pixels = vec![0; (size * size * depth) as usize];
        Atlas { size, depth, align: 1, pixels, shelves: Vec::new(), changed: 0..size }
    }

    /// Makes what is added from now on start at multiples of `to`. In [`halved`] copies of the
    /// atlas, its pixels then do not reach into what is next to it.
    pub fn aligned(self, to: u32) -> Atlas {
        Atlas { align: to.max(1), ..self }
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
        let align = self.align;
        let fits = |shelf: &Shelf| {
            shelf.height >= full_height
                && shelf.height <= full_height * 3 / 2
                && shelf.left.next_multiple_of(align) + full_width <= self.size
        };
        let index = match self.shelves.iter().position(fits) {
            Some(index) => index,
            None => {
                let top = self.shelves.last().map_or(0, |shelf| shelf.top + shelf.height);
                let top = top.next_multiple_of(align);
                if top + full_height > self.size || full_width > self.size {
                    return None;
                }
                self.shelves.push(Shelf { top, height: full_height, left: 0 });
                self.shelves.len() - 1
            }
        };
        let shelf = &mut self.shelves[index];
        let left = shelf.left.next_multiple_of(align);
        let spot = Spot { left, top: shelf.top, width, height, page: 0 };
        shelf.left = left + full_width;
        self.write(spot, pixels);
        Some(spot)
    }

    /// Writes over a part that something was added to before, or that the one who asks keeps
    /// track of.
    ///
    /// # Panics
    ///
    /// If `pixels` does not have the right number of bytes.
    pub fn write(&mut self, spot: Spot, pixels: &[u8]) {
        let bytes = spot.width * spot.height * self.depth;
        assert_eq!(pixels.len(), bytes as usize, "{} bytes per pixel", self.depth);
        let line_length = (spot.width * self.depth).max(1) as usize;
        for (row, line) in (spot.top..).zip(pixels.chunks_exact(line_length)) {
            let start = ((row * self.size + spot.left) * self.depth) as usize;
            self.pixels[start..start + line.len()].copy_from_slice(line);
        }
        let bottom = spot.top + spot.height;
        self.changed = if self.changed.is_empty() {
            spot.top..bottom
        } else {
            self.changed.start.min(spot.top)..self.changed.end.max(bottom)
        };
    }

    /// One row of the pixels of a spot, counted from its top.
    pub fn row(&self, spot: Spot, row: u32) -> &[u8] {
        let start = (((spot.top + row) * self.size + spot.left) * self.depth) as usize;
        &self.pixels[start..start + (spot.width * self.depth) as usize]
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

    /// Counts all rows as changed, as for a new texture that has nothing yet.
    pub fn mark_all(&mut self) {
        self.changed = 0..self.size;
    }

    /// The rows that changed since the last call: the first row, and the pixels
    /// from there on.
    pub fn is_changed(&self) -> bool {
        !self.changed.is_empty()
    }

    pub fn take_changes(&mut self) -> Option<(u32, &[u8])> {
        self.take_changes_in(1)
    }

    /// The same, but whole groups of `step` rows, counted from the top. The size has to be a
    /// multiple of it.
    pub fn take_changes_in(&mut self, step: u32) -> Option<(u32, &[u8])> {
        let mut rows = std::mem::take(&mut self.changed);
        if !rows.is_empty() {
            rows = rows.start / step * step..rows.end.next_multiple_of(step).min(self.size);
        }
        let start = (rows.start * self.size * self.depth) as usize;
        let end = (rows.end * self.size * self.depth) as usize;
        (!rows.is_empty()).then(|| (rows.start, &self.pixels[start..end]))
    }
}

/// Pixels of red, green, blue and opacity, at half the width and height: each is the mean of
/// four. `width` is in pixels, and it and the number of rows are even. The colors have to be
/// multiplied with their opacity already, so that empty pixels add no color.
pub fn halved(pixels: &[u8], width: u32) -> Vec<u8> {
    let line = width as usize * 4;
    let mut found = Vec::with_capacity(pixels.len() / 4);
    for rows in pixels.chunks_exact(line * 2) {
        let (above, below) = rows.split_at(line);
        let twos = above.as_chunks::<8>().0.iter().zip(below.as_chunks::<8>().0);
        for (above, below) in twos {
            for channel in 0..4 {
                let four = [above[channel], above[channel + 4], below[channel], below[channel + 4]];
                let sum: u32 = four.into_iter().map(u32::from).sum();
                found.push(((sum + 2) / 4) as u8);
            }
        }
    }
    found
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
    fn aligned_things_start_at_multiples_and_changes_come_in_whole_steps() {
        let mut atlas = Atlas::new(128, 4).aligned(16);
        let spots: Vec<Spot> =
            [10, 20, 5, 30].iter().map(|side| add_square(&mut atlas, *side)).collect();
        for spot in &spots {
            assert_eq!((spot.left % 16, spot.top % 16), (0, 0), "{spot:?}");
        }
        atlas.take_changes();
        add_square(&mut atlas, 3);
        let (row, pixels) = atlas.take_changes_in(8).unwrap();
        assert_eq!((row % 8, pixels.len() % (8 * 128 * 4)), (0, 0));
    }

    fn add_square(atlas: &mut Atlas, side: u32) -> Spot {
        atlas.add(side, side, &vec![255; (side * side * 4) as usize]).unwrap()
    }

    #[test]
    fn a_half_as_large_copy_has_the_mean_of_every_four_pixels() {
        let (red, clear) = ([200, 0, 0, 255], [0; 4]);
        let pixels = [[red, red, red, clear], [red, red, clear, clear]].concat().concat();
        assert_eq!(halved(&pixels, 4), [200, 0, 0, 255, 50, 0, 0, 64]);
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
