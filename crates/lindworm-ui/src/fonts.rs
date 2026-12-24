use std::collections::HashMap;
use std::rc::Rc;

use lindworm_draw::{Atlas, Spot};
use swash::zeno::{Cap, Fill, Join, Mask, Stroke, Style as Drawn, Transform};

use crate::Icon;
use crate::icons::SMALL_WORM;
use crate::line::{Font, Letters, Line, Look};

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

    /// The font and its weight. A normal text has 400, and a bold one 700.
    fn font(self) -> (Font, u16) {
        match self {
            Style::Body | Style::Small => (Font::Inter, 430),
            Style::Strong | Style::Title => (Font::Inter, 600),
            Style::Large => (Font::Inter, 650),
            Style::Code | Style::SmallCode => (Font::JetBrainsMono, 430),
        }
    }
}

/// Where to draw a part of the atlas, in pixels from the top left of the window.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    pub left: f32,
    pub top: f32,
    pub spot: Spot,
}

/// The picture of a letter.
#[derive(Clone, Copy)]
struct Drawing {
    /// From the writing position to the top left of the picture.
    offset: [f32; 2],
    spot: Spot,
}

/// Lines by their text, with the frame they were last used in.
type Lines = HashMap<String, (Rc<Line>, u32)>;

/// Turns text and icons into pictures, and remembers them.
pub(crate) struct Fonts {
    letters: Letters,
    pub atlas: Atlas,
    drawings: HashMap<Look, Drawing>,
    icons: HashMap<(Icon, u32), Spot>,
    /// Lines by style and size in pixels.
    lines: HashMap<(Style, u32), Lines>,
    frame: u32,
}

impl Fonts {
    pub fn new() -> Fonts {
        Fonts {
            letters: Letters::new(),
            atlas: Atlas::new(FIRST_ATLAS_SIZE, 1),
            drawings: HashMap::new(),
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
        let (font, weight) = style.font();
        let line = Rc::new(self.letters.line(text, font, weight, size));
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
        let base = (middle + style.size() * scale * CAPITAL_HEIGHT / 2.0).round();
        let mut placed = Vec::with_capacity(line.letters.len());
        for letter in &line.letters {
            let ([x, y], look) = letter.at([left, base], style.font().1, style.size() * scale);
            if let Some(Drawing { offset, spot }) = self.drawing(look)
                && spot.width > 0
            {
                let (left, top) = (x as f32 + offset[0], y as f32 + offset[1]);
                placed.push(Placed { left, top, spot });
            }
        }
        placed
    }

    fn drawing(&mut self, look: Look) -> Option<Drawing> {
        if let Some(drawing) = self.drawings.get(&look) {
            return Some(*drawing);
        }
        let drawing = match self.letters.draw(look) {
            Some(image) => {
                let place = image.placement;
                let spot = self.add(place.width, place.height, &image.data)?;
                Drawing { offset: [place.left as f32, -place.top as f32], spot }
            }
            None => Drawing { offset: [0.0; 2], spot: Spot::default() },
        };
        self.drawings.insert(look, drawing);
        Some(drawing)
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
        self.drawings.clear();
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
        _ => (icon.path(), Drawn::from(stroke)),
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

        // The place of the first one was given up, so it has to be drawn again.
        let spot = fonts.icon(Icon::Worm, 16).unwrap();
        let width = fonts.atlas.size();
        let (first, pixels) = fonts.atlas.take_changes().unwrap();
        let rows = pixels.chunks(width as usize).skip((spot.top - first) as usize);
        let shown = rows.take(16).flat_map(|row| &row[spot.left as usize..][..16]);
        assert!(shown.eq(&draw_icon(Icon::Worm, 16)));
    }
}
