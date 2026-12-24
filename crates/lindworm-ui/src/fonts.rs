use std::collections::HashMap;
use std::rc::Rc;

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, LayoutGlyph, Metrics, Shaping, SwashCache,
    SwashContent, Weight, Wrap, fontdb,
};
use lindworm_draw::{Atlas, Spot};
use zeno::{Cap, Fill, Join, Mask, Stroke, Transform};

use crate::Icon;
use crate::icons::SMALL_WORM;

const FONTS: [&[u8]; 2] =
    [include_bytes!("../fonts/Inter.ttf"), include_bytes!("../fonts/JetBrainsMono.ttf")];

const FIRST_ATLAS_SIZE: u32 = 1024;
/// More than this is not supported by every graphics card.
const LARGEST_ATLAS_SIZE: u32 = 2048;
/// Lines that were not drawn for this many frames are forgotten.
const KEEP_LINES_FOR: u32 = 120;
/// Both fonts have capitals of this height, relative to the font size.
const CAPITAL_HEIGHT: f32 = 0.728;

/// How text looks.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Style {
    Body,
    Strong,
    Small,
    Title,
    /// A large number or heading.
    Large,
    Code,
    SmallCode,
}

impl Style {
    /// In points.
    pub const fn size(self) -> f32 {
        match self {
            Style::Body | Style::Strong | Style::Code => 13.0,
            Style::Small | Style::SmallCode => 12.0,
            Style::Title => 15.0,
            Style::Large => 20.0,
        }
    }

    fn attributes(self) -> Attrs<'static> {
        let (family, weight) = match self {
            Style::Body | Style::Small => ("Inter", 430),
            Style::Strong | Style::Title => ("Inter", 600),
            Style::Large => ("Inter", 650),
            Style::Code | Style::SmallCode => ("JetBrains Mono", 430),
        };
        Attrs::new().family(Family::Name(family)).weight(Weight(weight))
    }
}

/// One line of text, ready to draw. Lengths are in pixels.
pub struct Line {
    pub width: f32,
    letters: Vec<LayoutGlyph>,
}

impl Line {
    /// The distance from the start to a place in the text, counted in bytes.
    pub fn position_of(&self, byte: usize) -> f32 {
        let letter = self.letters.iter().find(|letter| byte < letter.end);
        letter.map_or(self.width, |letter| {
            // A place inside a ligature is part of the way through it.
            let part = byte.saturating_sub(letter.start) as f32;
            letter.x + letter.w * part / (letter.end - letter.start) as f32
        })
    }

    /// The place in `text` that is closest to a distance from the start.
    pub fn byte_at(&self, text: &str, distance: f32) -> usize {
        let places = text.char_indices().map(|(byte, _)| byte).chain([text.len()]);
        let off_by = |byte: &usize| (self.position_of(*byte) - distance).abs();
        places.min_by(|a, b| off_by(a).total_cmp(&off_by(b))).unwrap_or(0)
    }
}

/// Where to draw a part of the atlas, in pixels from the top left of the window.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    pub left: f32,
    pub top: f32,
    pub spot: Spot,
}

#[derive(Clone, Copy)]
struct Letter {
    /// From the writing position to the top left of the picture.
    offset: [f32; 2],
    spot: Spot,
}

/// Lines by their text, with the frame they were last used in.
type Lines = HashMap<String, (Rc<Line>, u32)>;

/// Turns text and icons into pictures, and remembers them.
pub(crate) struct Fonts {
    system: FontSystem,
    drawer: SwashCache,
    pub atlas: Atlas,
    letters: HashMap<CacheKey, Letter>,
    icons: HashMap<(Icon, u32), Spot>,
    /// Lines by style and size in pixels.
    lines: HashMap<(Style, u32), Lines>,
    frame: u32,
}

impl Fonts {
    pub fn new() -> Fonts {
        let mut database = fontdb::Database::new();
        FONTS.into_iter().for_each(|font| database.load_font_data(font.to_vec()));
        Fonts {
            system: FontSystem::new_with_locale_and_db("en-US".to_owned(), database),
            drawer: SwashCache::new(),
            atlas: Atlas::new(FIRST_ATLAS_SIZE, 1),
            letters: HashMap::new(),
            icons: HashMap::new(),
            lines: HashMap::new(),
            frame: 0,
        }
    }

    pub fn next_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.frame.is_multiple_of(KEEP_LINES_FOR) {
            let frame = self.frame;
            for lines in self.lines.values_mut() {
                lines.retain(|_, (_, used)| frame.wrapping_sub(*used) < KEEP_LINES_FOR);
            }
        }
    }

    /// Lays out one line. `scale` is the number of pixels per point.
    pub fn line(&mut self, text: &str, style: Style, scale: f32) -> Rc<Line> {
        let size = style.size() * scale;
        let lines = self.lines.entry((style, size.to_bits())).or_default();
        if let Some((line, used)) = lines.get_mut(text) {
            *used = self.frame;
            return line.clone();
        }
        let mut buffer = Buffer::new_empty(Metrics::new(size, size * 1.5));
        buffer.set_wrap(Wrap::None);
        buffer.set_text(text, &style.attributes(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.system, false);
        let line =
            buffer.layout_runs().next().map_or(Line { width: 0.0, letters: Vec::new() }, |run| {
                Line { width: run.line_w, letters: run.glyphs.to_vec() }
            });
        let line = Rc::new(line);
        lines.insert(text.to_owned(), (line.clone(), self.frame));
        line
    }

    /// Finds or draws every letter of a line that starts at `left` and is
    /// vertically centered on `middle`, in pixels.
    pub fn place(
        &mut self,
        line: &Line,
        style: Style,
        scale: f32,
        left: f32,
        middle: f32,
    ) -> Vec<Placed> {
        // Whole pixels keep letters sharp.
        let base = (middle + style.size() * scale * CAPITAL_HEIGHT / 2.0).round();
        let mut placed = Vec::with_capacity(line.letters.len());
        for glyph in &line.letters {
            let glyph = glyph.physical((left, base), 1.0);
            if let Some(Letter { offset, spot }) = self.letter(glyph.cache_key)
                && spot.width > 0
            {
                let (left, top) = (glyph.x as f32 + offset[0], glyph.y as f32 + offset[1]);
                placed.push(Placed { left, top, spot });
            }
        }
        placed
    }

    fn letter(&mut self, key: CacheKey) -> Option<Letter> {
        if let Some(letter) = self.letters.get(&key) {
            return Some(*letter);
        }
        let empty = Letter { offset: [0.0; 2], spot: Spot::default() };
        let letter = match self.drawer.get_image_uncached(&mut self.system, key) {
            Some(image) if image.content == SwashContent::Mask => {
                let place = image.placement;
                let spot = self.add(place.width, place.height, &image.data)?;
                Letter { offset: [place.left as f32, -place.top as f32], spot }
            }
            _ => empty,
        };
        self.letters.insert(key, letter);
        Some(letter)
    }

    /// `size` is in pixels.
    pub fn icon(&mut self, icon: Icon, size: u32) -> Option<Spot> {
        if let Some(spot) = self.icons.get(&(icon, size)) {
            return Some(*spot);
        }
        let spot = self.add(size, size, &draw_icon(icon, size))?;
        self.icons.insert((icon, size), spot);
        Some(spot)
    }

    /// Starts a new, larger atlas when the current one is full. What was drawn
    /// this frame then looks wrong until the next one.
    fn add(&mut self, width: u32, height: u32, pixels: &[u8]) -> Option<Spot> {
        if let Some(spot) = self.atlas.add(width, height, pixels) {
            return Some(spot);
        }
        self.atlas = Atlas::new((self.atlas.size() * 2).min(LARGEST_ATLAS_SIZE), 1);
        self.letters.clear();
        self.icons.clear();
        self.atlas.add(width, height, pixels)
    }
}

/// In pixels.
const LARGEST_SMALL_WORM: u32 = 24;

/// One byte of opacity per pixel.
pub(crate) fn draw_icon(icon: Icon, size: u32) -> Vec<u8> {
    // The outlines use a grid of 24 by 24.
    let scale = size as f32 / 24.0;
    let mut pixels = vec![0; (size * size) as usize];
    let mut stroke = Stroke::new(1.9);
    stroke.cap(Cap::Round).join(Join::Round);
    let (path, style) = match icon {
        Icon::Worm if size <= LARGEST_SMALL_WORM => (SMALL_WORM, Fill::NonZero.into()),
        Icon::Worm => (icon.path(), Fill::NonZero.into()),
        _ => (icon.path(), zeno::Style::from(stroke)),
    };
    Mask::new(path)
        .style(style)
        .transform(Some(Transform::scale(scale, scale)))
        .size(size, size)
        .render_into(&mut pixels, None);
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_in_a_line_go_from_left_to_right() {
        let mut fonts = Fonts::new();
        for (text, style) in [("Å lantern -> 1.5", Style::Body), ("a != b => c", Style::Code)] {
            let line = fonts.line(text, style, 1.0);
            let mut before = -1.0;
            for (byte, _) in text.char_indices() {
                let position = line.position_of(byte);
                assert!(position > before, "{text} at {byte}");
                assert_eq!(line.byte_at(text, position), byte, "{text}");
                before = position;
            }
            assert_eq!(line.byte_at(text, 1e6), text.len());
        }
    }

    #[test]
    fn bold_text_is_wider_and_code_has_equal_widths() {
        let mut fonts = Fonts::new();
        let mut width = |text, style| fonts.line(text, style, 1.0).width;
        assert!(width("Lantern", Style::Strong) > width("Lantern", Style::Body));
        assert_eq!(width("iiii", Style::Code), width("MMMM", Style::Code));
    }

    #[test]
    fn a_full_atlas_starts_over() {
        let mut fonts = Fonts::new();
        for size in 16..230 {
            assert!(fonts.icon(Icon::Worm, size).is_some());
        }
        assert_eq!(fonts.atlas.size(), LARGEST_ATLAS_SIZE);
    }
}
