//! The fonts of a game, and how texts are drawn with them.

mod face;
mod field;
mod kept;
mod layout;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use foldhash::fast::FixedState;
use lindworm_draw::{Atlas, Canvas, Color, SIGN_REACH, Shape, Spot};
use lindworm_link::{Drawn, DrawnLook, Scenery, Words};
use swash::scale::ScaleContext;
use swash::shape::ShapeContext;

use crate::Pictures;
use face::Face;
use kept::{Asked, Layouts};
use layout::{Layout, Placed, Sign, Sources};

const PIXEL: &[u8] = include_bytes!("../../fonts/Pixel.ttf");
const SMOOTH: &[u8] = include_bytes!("../../fonts/Smooth.ttf");

const FIRST_SIZE: u32 = 512;
/// Nearly every graphics card can hold this much. Where [`Fonts::allow`] says more, the
/// letters may take more.
const USUAL_LARGEST: u32 = 4096;
/// The widest outline of a font made of squares, in squares.
const MOST_GROWTH: f32 = 8.0;

/// What a scenery is drawn with.
#[derive(Clone, Copy)]
pub struct Media<'a> {
    pub pictures: &'a Pictures,
    pub fonts: &'a Fonts,
}

/// The fonts of a game, ready to write with.
pub struct Fonts {
    /// The font without a name, which only has capitals.
    capitals: Rc<Face>,
    /// Those of [`FontFile::BUILT_IN`](lindworm_world::FontFile::BUILT_IN).
    pixel: Rc<Face>,
    smooth: Rc<Face>,
    files: BTreeMap<String, Rc<Face>>,
    /// How many fonts were read so far.
    count: u32,
    /// Letters are drawn when a text needs them for the first time.
    letters: RefCell<Letters>,
    layouts: Layouts,
}

/// All letters that were needed so far.
struct Letters {
    atlas: Atlas,
    /// Looked at for every letter of every text in every frame, so it is hashed fast.
    known: HashMap<Look, Option<Drawing>, FixedState>,
    /// The atlas cannot give space back. When it was full, the next frame starts over.
    is_full: bool,
    /// How far the atlas grows.
    largest: u32,
    shaping: ShapeContext,
    scaling: ScaleContext,
}

/// Everything that a picture of a letter depends on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Look {
    face: u32,
    letter: u32,
    growth: u32,
    is_hollow: bool,
}

/// Where the picture of a letter is in the atlas, and how far to the right and up of the
/// start of the letter.
#[derive(Clone, Copy)]
struct Drawing {
    spot: Spot,
    left: i32,
    top: i32,
}

/// Every letter can be drawn more than once, from the bottom to the top.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Coat {
    Shadow,
    Outline,
    Letters,
}

impl Default for Fonts {
    fn default() -> Fonts {
        let (shaping, mut scaling) = (ShapeContext::new(), ScaleContext::new());
        let mut read = |id, file| {
            let face = Face::read(id, Cow::Borrowed(file), &mut scaling);
            Rc::new(face.expect("this font is a part of the program"))
        };
        Fonts {
            capitals: Rc::new(Face::capitals(0)),
            pixel: read(1, PIXEL),
            smooth: read(2, SMOOTH),
            files: BTreeMap::new(),
            count: 3,
            letters: RefCell::new(Letters {
                atlas: Atlas::new(FIRST_SIZE, 1),
                known: HashMap::default(),
                is_full: false,
                largest: USUAL_LARGEST,
                shaping,
                scaling,
            }),
            layouts: Layouts::default(),
        }
    }
}

impl Fonts {
    /// Adds a TTF or OTF file, or replaces the one of that name.
    ///
    /// # Errors
    ///
    /// If it is no such file, or has no letters. A font that had the name before is then
    /// still used.
    pub fn add(&mut self, name: &str, file: &[u8]) -> Result<(), String> {
        let scaling = &mut self.letters.get_mut().scaling;
        let face = Face::read(self.count, Cow::Owned(file.to_vec()), scaling)?;
        self.count += 1;
        self.files.insert(name.to_owned(), Rc::new(face));
        self.layouts.clear();
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.files.remove(name);
        self.layouts.clear();
    }

    /// Lets the letters take as much as a graphics card holds, which is `size` pixels along
    /// a side. 0 if nobody knows.
    pub fn allow(&mut self, size: u32) {
        if size != 0 {
            self.letters.get_mut().largest = size;
        }
    }

    /// Call this before the shapes of a frame are made. It makes space if the letters did
    /// not all fit in the last one. That cannot happen later in a frame: shapes point to
    /// places in the atlas. Letters that find no place are left out until the next frame.
    /// Texts that the last frame did not have are forgotten.
    pub fn begin_frame(&mut self) {
        self.layouts.begin_frame();
        let letters = self.letters.get_mut();
        if std::mem::take(&mut letters.is_full) {
            letters.atlas = Atlas::new(letters.atlas.size(), 1);
            letters.known.clear();
        }
    }

    /// The pictures of all letters that were needed so far.
    pub fn atlas(&mut self) -> &mut Atlas {
        &mut self.letters.get_mut().atlas
    }

    /// The font of this name, and the others for the letters that it does not have.
    fn faces(&self, name: &str) -> Vec<Rc<Face>> {
        let face = match name {
            "" => &self.capitals,
            "pixel" => &self.pixel,
            "smooth" => &self.smooth,
            file => self.files.get(file).unwrap_or(&self.pixel),
        };
        let mut others = [&self.pixel, &self.smooth];
        if face.is_smooth() {
            others.reverse();
        }
        let others = others.into_iter().chain(self.files.values());
        let others = others.filter(|other| !Rc::ptr_eq(face, other));
        [face].into_iter().chain(others).cloned().collect()
    }

    /// Where the letters of an item are. With `keep`, the next frame finds them again.
    fn layout(&self, item: &Drawn, words: &Words, pictures: &Pictures, keep: bool) -> Rc<Layout> {
        let size = item.half[1] * 2.0;
        let width = item.half[0] * 2.0;
        let width = (width > 0.0 && size > 0.0).then_some(width / size);
        let asked = Asked::new(words, width, pictures);
        if let Some(layout) = self.layouts.find(&asked) {
            return layout;
        }
        let sources = Sources { faces: self.faces(&words.font), pictures };
        let shaping = &mut self.letters.borrow_mut().shaping;
        let layout = Rc::new(Layout::new(words, width, &sources, shaping));
        if keep {
            self.layouts.keep(&asked, layout.clone());
        }
        layout
    }

    /// Why a file cannot be used as a font.
    ///
    /// # Errors
    ///
    /// As in [`add`](Self::add).
    pub fn check(file: &[u8]) -> Result<(), String> {
        Face::read(0, Cow::Owned(file.to_vec()), &mut ScaleContext::new()).map(drop)
    }

    /// How many squares a capital letter of this font is high. Nothing for a font that is
    /// not made of squares.
    pub fn squares(&self, name: &str) -> Option<f32> {
        self.faces(name).first().filter(|face| !face.is_smooth()).map(|face| face.capital)
    }

    /// Finds out how large all texts are. One that has a width is as wide as that. This can
    /// also be done without any frames, so nothing is kept for the next one.
    pub fn measure(&self, scenery: &mut Scenery, pictures: &Pictures) {
        for item in &mut scenery.items {
            let DrawnLook::Text(words) = &item.look else { continue };
            let area = self.area(item, words, pictures);
            if let DrawnLook::Text(words) = &mut item.look {
                words.area = Some(area);
            }
        }
    }

    fn area(&self, item: &Drawn, words: &Words, pictures: &Pictures) -> [[f32; 2]; 2] {
        let [left, bottom, right, top] =
            self.layout(item, words, pictures, false).bounds.map(|side| side * item.half[1]);
        // `half` is half of a letter, so that the sides are halves now.
        [placed(item, [left + right, bottom + top]), [right - left, top - bottom]]
    }

    pub(crate) fn paint(
        &self,
        canvas: &mut Canvas,
        item: &Drawn,
        words: &Words,
        pictures: &Pictures,
    ) {
        if item.half[1] <= 0.0 {
            return;
        }
        let layout = self.layout(item, words, pictures, true);
        let is_shown = |sign: &&Placed| words.shown.is_none_or(|shown| sign.number < shown);
        let letters = &mut self.letters.borrow_mut();
        for coat in [Coat::Shadow, Coat::Outline, Coat::Letters] {
            let is_there = match coat {
                Coat::Shadow => words.shadow != [0.0; 2],
                Coat::Outline => words.outline > 0.0,
                Coat::Letters => true,
            };
            if !is_there {
                continue;
            }
            for sign in layout.signs.iter().filter(is_shown) {
                let size = item.half[1] * 2.0 * layout.shrunk;
                let brush = Brush { item, words, coat, size };
                let shape = brush.shape(sign, letters, pictures);
                // What lies around the letters is there to be darker than them.
                let glow = if coat == Coat::Letters { item.glow } else { 0.0 };
                canvas.shapes.extend(shape.map(|shape| Shape {
                    center: placed(item, shape.center),
                    glow,
                    ..shape.turned(item.angle)
                }));
            }
        }
    }
}

/// Where something is in the world that is this far away from a turned item.
fn placed(item: &Drawn, [x, y]: [f32; 2]) -> [f32; 2] {
    let (sine, cosine) = item.angle.sin_cos();
    [item.center[0] + x * cosine - y * sine, item.center[1] + x * sine + y * cosine]
}

/// What the letters of one text are drawn with.
#[derive(Clone, Copy)]
struct Brush<'a> {
    item: &'a Drawn,
    words: &'a Words,
    coat: Coat,
    /// The height of a capital letter.
    size: f32,
}

impl Brush<'_> {
    fn color(self, sign: &Placed) -> Color {
        let color = Color(self.item.color);
        let opacity = f32::from(color.0[3]) / 255.0;
        match self.coat {
            Coat::Shadow => Color(self.words.shadow_color).opacity(opacity),
            Coat::Outline => Color(self.words.outline_color).opacity(opacity),
            Coat::Letters => sign.color.map_or(color, |own| own.opacity(opacity)),
        }
    }

    /// The shape for a letter or picture, seen from the place of a text that is not turned.
    fn shape(self, sign: &Placed, letters: &mut Letters, pictures: &Pictures) -> Option<Shape> {
        let Brush { item, words, coat, size } = self;
        let shift = if coat == Coat::Shadow { words.shadow } else { [0.0; 2] };
        let start = [0, 1].map(|axis| sign.at[axis] * size + shift[axis]);
        let color = self.color(sign);
        match &sign.sign {
            Sign::Letter(face, letter) => {
                let scale = size / face.capital;
                self.letter(letters, face, *letter, (start, scale), color)
            }
            Sign::Picture(..) if coat == Coat::Outline => None,
            Sign::Picture(frame, half) => {
                let half = half.map(|side| side * size);
                let center = [start[0] + half[0], start[1] + half[1]];
                let white = Color::hex(0xFF_FF_FF).opacity(f32::from(item.color[3]) / 255.0);
                let color = if coat == Coat::Shadow { color } else { white };
                let look = Drawn { center, half, angle: 0.0, color: color.0, ..item.clone() };
                Some(pictures.shape(&look, frame))
            }
            Sign::Unknown if coat == Coat::Letters => {
                let center = [start[0] + 0.35 * size, start[1] + 0.5 * size];
                let shape = Shape::rect(center, [0.3 * size, 0.5 * size], Color::CLEAR);
                Some(shape.bordered(0.1 * size, color))
            }
            Sign::Unknown => None,
        }
    }

    fn letter(
        self,
        letters: &mut Letters,
        face: &Face,
        letter: u32,
        (start, scale): ([f32; 2], f32),
        color: Color,
    ) -> Option<Shape> {
        let outline = if self.coat == Coat::Letters { 0.0 } else { self.words.outline };
        let is_outline = self.coat == Coat::Outline;
        // Through a letter that is seen through, its outline must not be seen.
        let is_hollow = is_outline && self.item.color[3] < 255;
        let growth =
            if outline > 0.0 { (outline / scale).round().clamp(1.0, MOST_GROWTH) } else { 0.0 };
        let look = (growth as u32, is_hollow);
        let look = if face.is_smooth() { (0, false) } else { look };
        let Drawing { spot, left, top } = letters.drawing(face, letter, look)?;
        let half = [spot.width, spot.height].map(|side| side as f32 * scale / 2.0);
        let center =
            [start[0] + left as f32 * scale + half[0], start[1] + top as f32 * scale - half[1]];
        if !face.is_smooth() {
            return Some(Shape::pixel_sign(center, half, spot, color));
        }
        // The picture does not reach further than this.
        let growth = outline.min((SIGN_REACH - 1) as f32 * scale);
        let shape = Shape::smooth_sign(center, half, spot, growth, color);
        Some(if is_outline { shape.sign_line() } else { shape })
    }
}

impl Letters {
    /// Nothing if there is nothing to see, or no space.
    fn drawing(&mut self, face: &Face, letter: u32, look: (u32, bool)) -> Option<Drawing> {
        let (growth, is_hollow) = look;
        let key = Look { face: face.id, letter, growth, is_hollow };
        if let Some(known) = self.known.get(&key) {
            return *known;
        }
        let drawing = face.draw(letter, look, &mut self.scaling).and_then(|image| {
            let spot = self.place(image.width, image.height, &image.pixels)?;
            Some(Drawing { spot, left: image.left, top: image.top })
        });
        self.known.insert(key, drawing);
        drawing
    }

    fn place(&mut self, width: u32, height: u32, pixels: &[u8]) -> Option<Spot> {
        loop {
            let spot = self.atlas.add(width, height, pixels);
            if spot.is_some() {
                return spot;
            }
            if self.atlas.size() >= self.largest {
                self.is_full = true;
                return None;
            }
            self.atlas.grow();
        }
    }
}
