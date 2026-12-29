//! Finds the letters of a line, and draws each of them.

use std::ops::Range;

use swash::FontRef;
use swash::scale::image::Image;
use swash::scale::{Render, ScaleContext, Source};
use swash::shape::ShapeContext;
use swash::shape::cluster::GlyphCluster;
use swash::text::{Codepoint, Script};
use swash::zeno::Vector;

const INTER: &[u8] = include_bytes!("../fonts/Inter.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono.ttf");

const SPACES_PER_TAB: f32 = 8.0;

/// One of the two fonts that the editor brings along. Each can have any weight.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Font {
    Inter,
    JetBrainsMono,
}

impl Font {
    fn other(self) -> Font {
        match self {
            Font::Inter => Font::JetBrainsMono,
            Font::JetBrainsMono => Font::Inter,
        }
    }
}

/// One line of text, ready to draw. Lengths are in pixels.
#[derive(Default)]
pub struct Line {
    pub width: f32,
    pub(crate) letters: Vec<Letter>,
}

/// A picture from a font, and which part of the text it shows. That can be more
/// than one letter, such as `->`.
pub(crate) struct Letter {
    start: usize,
    end: usize,
    left: f32,
    width: f32,
    /// How far it is moved, to the right and up. Accents need this.
    offset: [f32; 2],
    font: Font,
    glyph: u16,
}

/// Everything that a picture of a letter depends on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Look {
    font: Font,
    glyph: u16,
    weight: u16,
    /// The size in pixels, as bits.
    size: u32,
    /// How many quarters of a pixel it is moved to the right.
    quarters: u8,
}

impl Line {
    /// The distance from the start to a place in the text, counted in bytes.
    pub fn position_of(&self, byte: usize) -> f32 {
        // Letters are in the order of the text. Searching from the start would take
        // far too long for a very long line.
        let letter = self.letters.get(self.letters.partition_point(|letter| letter.end <= byte));
        letter.map_or(self.width, |letter| {
            // A place inside a ligature is part of the way through it.
            let part = byte.saturating_sub(letter.start) as f32;
            letter.left + letter.width * part / (letter.end - letter.start) as f32
        })
    }

    /// The place in `text` that is closest to a distance from the start.
    pub fn byte_at(&self, text: &str, distance: f32) -> usize {
        let places = text.char_indices().map(|(byte, _)| byte).chain([text.len()]);
        let off_by = |byte: &usize| (self.position_of(*byte) - distance).abs();
        places.min_by(|a, b| off_by(a).total_cmp(&off_by(b))).expect("there is always a byte place")
    }

    /// Makes the last space as wide as a tab in its place.
    fn end_at_tab_stop(&mut self) {
        let Some(space) = self.letters.last_mut() else { return };
        let stop = space.width * SPACES_PER_TAB;
        // A tab right at a stop goes on to the next one, whatever was rounded.
        let before = space.left + space.width / 10.0;
        self.width = ((before / stop).floor() + 1.0) * stop;
        space.width = self.width - space.left;
    }

    /// `start` is where the part begins that this comes from.
    fn add(&mut self, cluster: &GlyphCluster, font: Font, start: usize) {
        for glyph in cluster.glyphs {
            self.letters.push(Letter {
                start: start + cluster.source.start as usize,
                end: start + cluster.source.end as usize,
                left: self.width,
                width: glyph.advance,
                offset: [glyph.x, glyph.y],
                font,
                glyph: glyph.id,
            });
            self.width += glyph.advance;
        }
    }
}

impl Letter {
    /// Where to draw it if the line starts at `start`, in whole pixels, and what it
    /// looks like there.
    pub fn at(&self, start: [f32; 2], weight: u16, size: f32) -> ([i32; 2], Look) {
        let quarters = ((start[0] + self.left + self.offset[0]) * 4.0).round() as i32;
        let look = Look {
            font: self.font,
            glyph: self.glyph,
            weight,
            size: size.to_bits(),
            quarters: quarters.rem_euclid(4) as u8,
        };
        // Whole pixels keep letters sharp.
        ([quarters.div_euclid(4), (start[1] - self.offset[1]) as i32], look)
    }
}

pub(crate) struct Letters {
    inter: FontRef<'static>,
    jetbrains_mono: FontRef<'static>,
    shaping: ShapeContext,
    scaling: ScaleContext,
}

impl Letters {
    pub fn new() -> Letters {
        let read = |file| FontRef::from_index(file, 0).expect("the fonts are part of the editor");
        Letters {
            inter: read(INTER),
            jetbrains_mono: read(JETBRAINS_MONO),
            shaping: ShapeContext::new(),
            scaling: ScaleContext::new(),
        }
    }

    fn file(&self, font: Font) -> FontRef<'static> {
        match font {
            Font::Inter => self.inter,
            Font::JetBrainsMono => self.jetbrains_mono,
        }
    }

    /// Only looks at the first line of the text. `size` is in pixels.
    pub fn line(&mut self, text: &str, font: Font, weight: u16, size: f32) -> Line {
        let text = text.split(['\n', '\r']).next().unwrap_or_default();
        let mut line = Line::default();
        for (range, font, script) in self.parts(text, font) {
            let file = self.file(font);
            let shaper = self.shaping.builder(file).script(script).size(size);
            let mut shaper = shaper.variations([("wght", f32::from(weight))]).build();
            let part = &text[range.clone()];
            shaper.add_str(if part == "\t" { " " } else { part });
            shaper.shape_with(|cluster| line.add(cluster, font, range.start));
            if part == "\t" {
                line.end_at_tab_stop();
            }
        }
        line
    }

    /// Splits a text where the script changes, such as from Latin to Greek, or where
    /// only the other font has the letters. A tab is a part of its own.
    fn parts(&self, text: &str, wanted: Font) -> Vec<(Range<usize>, Font, Script)> {
        let mut parts: Vec<(Range<usize>, Font, Script)> = Vec::new();
        for (start, letter) in text.char_indices() {
            let end = start + letter.len_utf8();
            let has = |font: Font| self.file(font).charmap().map(letter) != 0;
            let font = if !has(wanted) && has(wanted.other()) { wanted.other() } else { wanted };
            let script = letter.script();
            let is_shared = matches!(script, Script::Common | Script::Inherited | Script::Unknown);
            match parts.last_mut() {
                Some((range, last, known))
                    if *last == font
                        && (is_shared || *known == script)
                        && letter != '\t'
                        && !text[range.clone()].starts_with('\t') =>
                {
                    range.end = end;
                }
                _ => parts.push((start..end, font, if is_shared { Script::Latin } else { script })),
            }
        }
        parts
    }

    /// One byte of opacity per pixel.
    pub fn draw(&mut self, look: Look) -> Option<Image> {
        let file = self.file(look.font);
        // Unlike `variations`, this forgets the weight that the last letter had.
        let weight = file.variations().normalized_coords([("wght", f32::from(look.weight))]);
        let scaler = self.scaling.builder(file).size(f32::from_bits(look.size)).hint(true);
        let mut scaler = scaler.normalized_coords(weight).build();
        Render::new(&[Source::Outline])
            .offset(Vector::new(f32::from(look.quarters) / 4.0, 0.0))
            .render(&mut scaler, look.glyph)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, font: Font) -> Line {
        Letters::new().line(text, font, 430, 13.0)
    }

    #[test]
    fn tabs_end_below_each_other() {
        let width = |text| line(text, Font::JetBrainsMono).width;
        let letter = width("a");
        for text in ["\tb", "a\tb", "sevenxx\tb"] {
            assert!((width(text) - 9.0 * letter).abs() < 0.01, "{text:?}");
        }
        assert!((width("eight888\tb") - 17.0 * letter).abs() < 0.01);
        assert_eq!(line("a\tb", Font::JetBrainsMono).position_of(2), 8.0 * letter);
    }

    /// A game can print a whole world in one line, which is shortened in every frame.
    #[test]
    fn a_very_long_line_is_searched_quickly() {
        let text = "ab ".repeat(33_334);
        let line = line(&text, Font::JetBrainsMono);
        let start = std::time::Instant::now();
        let place = line.byte_at(&text, line.position_of(600));
        assert_eq!(place, 600);
        // Searching from the start for every letter takes many seconds.
        assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
    }

    #[test]
    fn only_the_first_line_counts() {
        assert_eq!(line("a\r\nb", Font::Inter).width, line("a", Font::Inter).width);
        assert_eq!(line("", Font::Inter).width, 0.0);
    }

    #[test]
    fn missing_letters_come_from_the_other_font() {
        let fonts = |text| -> Vec<Font> {
            line(text, Font::Inter).letters.iter().map(|letter| letter.font).collect()
        };
        assert_eq!(fonts("a┌b"), [Font::Inter, Font::JetBrainsMono, Font::Inter]);
        assert_eq!(fonts("漢"), [Font::Inter], "no font has it");
    }

    #[test]
    fn a_letter_looks_the_same_whatever_was_drawn_before() {
        let mut letters = Letters::new();
        let mut draw = |font, weight| {
            let line = letters.line("g", font, weight, 13.0);
            let (_, look) = line.letters[0].at([0.0; 2], weight, 13.0);
            letters.draw(look).unwrap().data
        };
        let first = draw(Font::Inter, 430);
        draw(Font::JetBrainsMono, 700);
        assert_eq!(draw(Font::Inter, 430), first);
        assert_ne!(draw(Font::Inter, 600), first);
    }
}
