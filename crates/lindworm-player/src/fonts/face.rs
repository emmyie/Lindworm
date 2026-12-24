//! One font, and pictures of its letters.

use std::borrow::Cow;

use lindworm_draw::pixel_font;
use swash::scale::{Render, ScaleContext, Scaler, Source};
use swash::text::Codepoint;
use swash::zeno::Verb;
use swash::{CacheKey, FontRef};

use super::field::field;

/// How large the letters of a smooth font are drawn, from where they are made larger or
/// smaller, in pixels per em.
const SMOOTH_SIZE: f32 = 64.0;
/// The letters of a font made of squares are not higher than this many of them. With more,
/// it only happens to have no round letters.
const MOST_PIXELS: f32 = 48.0;

/// A font. All its lengths are in pixels of the pictures of its letters.
pub struct Face {
    /// Never the same for two fonts, and not for a file that was replaced either.
    pub id: u32,
    /// The height of a capital letter.
    pub capital: f32,
    /// From one line to the next.
    pub line: f32,
    kind: Kind,
}

enum Kind {
    /// The font that is a part of the program.
    Capitals,
    /// Made of squares, which stay sharp.
    Pixels(File),
    Smooth(File),
}

pub struct File {
    data: Cow<'static, [u8]>,
    offset: u32,
    key: CacheKey,
    /// How large the letters are drawn, in pixels per em.
    pub size: f32,
}

/// A picture with one byte per pixel.
pub struct Image {
    /// From the start of the letter on the line to the left end of the picture, and up to
    /// its top.
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl File {
    pub fn font(&self) -> FontRef<'_> {
        FontRef { data: &self.data, offset: self.offset, key: self.key }
    }
}

impl Face {
    pub fn capitals(id: u32) -> Face {
        Face { id, capital: pixel_font::HEIGHT as f32, line: 8.0, kind: Kind::Capitals }
    }

    /// Reads a TTF or OTF file.
    pub fn read(
        id: u32,
        data: Cow<'static, [u8]>,
        scaling: &mut ScaleContext,
    ) -> Result<Face, String> {
        let font = FontRef::from_index(&data, 0).ok_or("it is no TTF or OTF file")?;
        let (offset, key) = (font.offset, font.key);
        // The parts that are there would be read, and letters come from another font.
        if is_cut_off(&data, offset as usize) {
            return Err("a part of it is missing".to_owned());
        }
        let metrics = font.metrics(&[]);
        let em = f32::from(metrics.units_per_em);
        if em <= 0.0 || metrics.glyph_count == 0 {
            return Err("it has no letters".to_owned());
        }
        let mut scaler = scaling.builder(font).size(em).build();
        let capital = scaler.scale_outline(font.charmap().map('H')).map(|h| h.bounds().max.y);
        let capital = capital.filter(|height| *height > 0.0).unwrap_or(metrics.ascent * 0.7);
        if capital <= 0.0 {
            return Err("it does not say how high its letters are".to_owned());
        }
        let line = metrics.ascent + metrics.descent.abs() + metrics.leading.max(0.0);
        let pixel = pixel_of(font, &mut scaler).filter(|pixel| em / pixel <= MOST_PIXELS);
        let size = pixel.map_or(SMOOTH_SIZE, |pixel| em / pixel);
        let file = File { data, offset, key, size };
        let kind = if pixel.is_some() { Kind::Pixels(file) } else { Kind::Smooth(file) };
        let scale = size / em;
        Ok(Face { id, capital: capital * scale, line: line.max(capital) * scale, kind })
    }

    /// Nothing for the font that is a part of the program.
    pub fn file(&self) -> Option<&File> {
        match &self.kind {
            Kind::Capitals => None,
            Kind::Pixels(file) | Kind::Smooth(file) => Some(file),
        }
    }

    pub fn is_smooth(&self) -> bool {
        matches!(self.kind, Kind::Smooth(_))
    }

    pub fn has(&self, letter: char) -> bool {
        match self.file() {
            Some(file) => file.font().charmap().map(letter) != 0,
            None => with_accent(letter).is_some(),
        }
    }

    /// What a letter needs on the line without a file, together with the gap after it.
    pub fn plain_width(letter: char) -> usize {
        with_accent(letter).map_or(0, |(plain, _)| pixel_font::width(plain) + 1)
    }

    /// The picture of a letter, which is a number in the file, or the letter itself without
    /// one. Nothing if there is nothing to see. Squares get `growth` more squares on all
    /// sides, and if it is `hollow`, only those.
    pub fn draw(
        &self,
        letter: u32,
        (growth, is_hollow): (u32, bool),
        scaling: &mut ScaleContext,
    ) -> Option<Image> {
        let image = match &self.kind {
            Kind::Capitals => plain(char::from_u32(letter)?),
            Kind::Pixels(file) | Kind::Smooth(file) => {
                let mut scaler = scaling.builder(file.font()).size(file.size).build();
                let letter = u16::try_from(letter).ok()?;
                let image = Render::new(&[Source::Outline]).render(&mut scaler, letter)?;
                let place = image.placement;
                let (width, height) = (place.width, place.height);
                Image { left: place.left, top: place.top, width, height, pixels: image.data }
            }
        };
        if image.pixels.iter().all(|ink| *ink == 0) {
            return None;
        }
        Some(if self.is_smooth() { field(&image) } else { grown(&image, growth, is_hollow) })
    }
}

/// Whether a table of the font would be after the end of the file. A list at `start`
/// says where each one is.
fn is_cut_off(data: &[u8], start: usize) -> bool {
    // Numbers have their highest byte first.
    let number = |at: usize, length: usize| {
        let bytes = data.get(at..at + length)?;
        Some(bytes.iter().fold(0_u64, |number, byte| number << 8 | u64::from(*byte)))
    };
    let Some(tables) = number(start + 4, 2) else { return true };
    (0..tables as usize).any(|table| {
        let entry = start + 12 + table * 16;
        let end = number(entry + 8, 4).zip(number(entry + 12, 4));
        end.is_none_or(|(offset, length)| offset + length > data.len() as u64)
    })
}

/// How large the squares are that all letters are made of. Nothing if some are not.
fn pixel_of(font: FontRef, scaler: &mut Scaler) -> Option<f32> {
    let letters = ('A'..='Z').chain('a'..='z').chain('0'..='9');
    let glyphs = letters.map(|letter| font.charmap().map(letter)).filter(|glyph| *glyph != 0);
    let mut pixel = 0;
    for glyph in glyphs {
        let outline = scaler.scale_outline(glyph)?;
        let is_round = |verb: &Verb| matches!(verb, Verb::CurveTo | Verb::QuadTo);
        if outline.verbs().iter().any(is_round) {
            return None;
        }
        let mut points = outline.points().iter().map(|point| [point.x, point.y]);
        let mut last = [0.0; 2];
        for verb in outline.verbs().iter().filter(|verb| **verb != Verb::Close) {
            let point = points.next()?;
            let is_slanted = point[0] != last[0] && point[1] != last[1];
            if *verb == Verb::LineTo && is_slanted {
                return None;
            }
            pixel = point.iter().fold(pixel, |pixel, side| common(pixel, side.abs() as u32));
            last = point;
        }
    }
    (pixel > 0).then_some(pixel as f32)
}

/// The largest number that divides both.
fn common(one: u32, other: u32) -> u32 {
    if other == 0 { one } else { common(other, one % other) }
}

/// A letter that is a part of the program, with its accent.
fn plain(letter: char) -> Image {
    let (plain, accent) = with_accent(letter).unwrap_or((' ', &[]));
    let width = pixel_font::width(plain).max(3);
    let height = pixel_font::HEIGHT + accent.len();
    let mut pixels = vec![0; width * height];
    for (column, row) in pixel_font::pixels(plain) {
        pixels[(row + accent.len()) * width + column] = 255;
    }
    // Accents are three squares wide, and in the middle.
    let start = (pixel_font::width(plain).max(3) - 3) / 2;
    for (row, bits) in accent.iter().enumerate() {
        for column in (0..3).filter(|column| bits >> (2 - column) & 1 == 1) {
            pixels[row * width + start + column] = 255;
        }
    }
    Image { left: 0, top: height as i32, width: width as u32, height: height as u32, pixels }
}

/// The letter without its accent, and the rows of squares above it. Nothing if there is no
/// drawing for one of them.
fn with_accent(letter: char) -> Option<(char, &'static [u8])> {
    if pixel_font::has(letter) {
        return Some((letter, &[]));
    }
    let parts = letter.decompose();
    let &[plain, accent] = parts.chars() else { return None };
    let rows: &[u8] = match accent {
        '\u{300}' => &[0b100, 0b010, 0],
        '\u{301}' => &[0b001, 0b010, 0],
        '\u{302}' => &[0b010, 0b101, 0],
        '\u{303}' => &[0b011, 0b110, 0],
        '\u{304}' => &[0b111, 0],
        '\u{306}' => &[0b101, 0b010, 0],
        '\u{307}' => &[0b010, 0],
        '\u{308}' => &[0b101, 0],
        '\u{30A}' => &[0b010, 0b101, 0b010],
        '\u{30B}' => &[0b101, 0b101, 0],
        '\u{30C}' => &[0b101, 0b010, 0],
        _ => return None,
    };
    pixel_font::has(plain).then_some((plain, rows))
}

/// Adds squares on all sides, with round corners.
fn grown(image: &Image, growth: u32, is_hollow: bool) -> Image {
    let (columns, rows) = (image.width as i32, image.height as i32);
    let is_filled = |x: i32, y: i32| {
        (0..columns).contains(&x)
            && (0..rows).contains(&y)
            && image.pixels[(y * columns + x) as usize] >= 128
    };
    let growth = growth as i32;
    let near = || (-growth..=growth).flat_map(|x| (-growth..=growth).map(move |y| (x, y)));
    let near: Vec<(i32, i32)> =
        near().filter(|(x, y)| x * x + y * y <= growth * growth + growth).collect();
    let places =
        (-growth..rows + growth).flat_map(|y| (-growth..columns + growth).map(move |x| (x, y)));
    let pixels = places.map(|(x, y)| {
        let is_seen = near.iter().any(|(right, down)| is_filled(x + right, y + down));
        if is_seen && !(is_hollow && is_filled(x, y)) { 255 } else { 0 }
    });
    Image {
        left: image.left - growth,
        top: image.top + growth,
        width: (columns + 2 * growth) as u32,
        height: (rows + 2 * growth) as u32,
        pixels: pixels.collect(),
    }
}
