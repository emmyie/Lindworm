//! What pictures are drawn from.

use crate::{Atlas, Spot};

/// A [`Spot`] with a page from here on is in a picture with a texture of its own.
pub const OWN_TEXTURE: u16 = 256;

/// A side of a texture of its own is a multiple of this, so that all its smaller copies
/// have whole pixels.
const WHOLE_COPIES: u32 = 64;

/// Small pictures share atlases, which are drawn from in one go. A picture that is too
/// large for an atlas has a texture of its own.
pub struct PictureTextures {
    /// Atlases of one size, which are the layers of one texture. The page of a spot in
    /// them is their place in this list.
    pub pages: Vec<Atlas>,
    /// The page of a spot in these is [`OWN_TEXTURE`] and their place in this list.
    pub own: Vec<OwnPicture>,
}

/// A picture with a texture of its own.
pub struct OwnPicture {
    /// Of the texture, which may be a little larger than the picture.
    pub size: [u32; 2],
    /// Red, green, blue and opacity.
    pub pixels: Vec<u8>,
    pub is_changed: bool,
}

impl OwnPicture {
    /// # Panics
    ///
    /// If `pixels` does not have four bytes for each pixel of the picture.
    pub fn new([width, height]: [u32; 2], pixels: &[u8]) -> OwnPicture {
        assert_eq!(pixels.len(), width as usize * height as usize * 4);
        let size = [width, height].map(|side| side.next_multiple_of(WHOLE_COPIES));
        let line = size[0] as usize * 4;
        let mut padded = vec![0; line * size[1] as usize];
        for (from, to) in pixels.chunks_exact(width as usize * 4).zip(padded.chunks_exact_mut(line))
        {
            to[..from.len()].copy_from_slice(from);
        }
        OwnPicture { size, pixels: padded, is_changed: true }
    }
}

impl PictureTextures {
    /// Puts a picture into a texture of its own, and returns where it is.
    pub fn add_own(&mut self, [width, height]: [u32; 2], pixels: &[u8]) -> Spot {
        let page = OWN_TEXTURE + self.own.len() as u16;
        self.own.push(OwnPicture::new([width, height], pixels));
        Spot { left: 0, top: 0, width, height, page }
    }

    /// One row of the pixels of a picture that was put here, counted from its top.
    pub fn row(&self, spot: Spot, row: u32) -> &[u8] {
        let Some(own) = spot.page.checked_sub(OWN_TEXTURE) else {
            return self.pages[usize::from(spot.page)].row(spot, row);
        };
        let own = &self.own[usize::from(own)];
        let start = ((spot.top + row) * own.size[0] + spot.left) as usize * 4;
        &own.pixels[start..start + spot.width as usize * 4]
    }

    /// Whether something is to be loaded into the textures.
    pub fn is_changed(&self) -> bool {
        self.pages.iter().any(Atlas::is_changed) || self.own.iter().any(|own| own.is_changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_its_own_is_padded_to_whole_smaller_copies() {
        let mut textures = PictureTextures { pages: Vec::new(), own: Vec::new() };
        let spot = textures.add_own([65, 2], &[7; 65 * 2 * 4]);
        assert_eq!((spot.page, spot.width, spot.height), (OWN_TEXTURE, 65, 2));
        let own = &textures.own[0];
        assert_eq!((own.size, own.pixels.len()), ([128, 64], 128 * 64 * 4));
        assert_eq!(own.pixels[64 * 4..66 * 4], [7, 7, 7, 7, 0, 0, 0, 0]);
        assert_eq!(own.pixels[128 * 4..129 * 4], [7; 4], "the second row");
        assert!(textures.is_changed());
    }
}
