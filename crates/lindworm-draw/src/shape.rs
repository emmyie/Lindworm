use bytemuck::{Pod, Zeroable};

use crate::{Color, OWN_TEXTURE, Spot};

/// A box with styled corners, or a letter or picture from an
/// [`Atlas`](crate::Atlas).
///
/// Lengths use the units of the canvas it is drawn on.
#[derive(Clone, Copy, PartialEq, Pod, Zeroable, Debug)]
#[repr(C)]
pub struct Shape {
    pub center: [f32; 2],
    /// Half the width and height. A picture with a negative width is mirrored.
    pub half: [f32; 2],
    /// Cosine and sine of the angle, counterclockwise.
    pub turn: [f32; 2],
    pub border: f32,
    /// How far the edge is blurred, for shadows.
    pub blur: f32,
    /// Size of the top left, top right, bottom right and bottom left corners.
    /// Positive corners are round, and negative ones are cut off straight.
    pub corners: [f32; 4],
    /// Left, bottom, right and top of the area outside of which nothing shows.
    pub clip: [f32; 4],
    /// Place in the atlas in pixels: left, top, width and height. For a form with corners
    /// of its own, the place of the first one in the list of the canvas, and their number.
    pub spot: [f32; 4],
    pub fill: Color,
    pub border_color: Color,
    /// What it is made of: one of the numbers below, which the shader knows too.
    /// The functions of this type choose the right one.
    pub source: u32,
    /// From 0 to 1. At 0 it covers what is behind it, and at 1 its color is added to that.
    /// It also shines on what is around it, as far as [`Canvas::bloom`](crate::Canvas::bloom)
    /// says.
    pub glow: f32,
}

/// What [`Shape::reads`] of the textures of pictures.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reads {
    Nothing,
    /// The atlases that small pictures share.
    Pages,
    /// The picture with this place among those with a texture of their own.
    Own(usize),
}

/// The page of a picture is above what the source says otherwise. The same as in the shader.
const PAGE_SHIFT: u32 = 16;

const BOX: u32 = 0;
const LETTER: u32 = 1;
const PIXEL_PICTURE: u32 = 2;
const SMOOTH_PICTURE: u32 = 3;
const PIXEL_TILE: u32 = 4;
const SMOOTH_TILE: u32 = 5;
const FORM: u32 = 6;
const SMOOTH_SIGN: u32 = 7;
const SIGN_LINE: u32 = 8;
const PIXEL_SIGN: u32 = 9;
const RIBBON: u32 = 10;
const CHART: u32 = 11;
/// Added to one of the numbers above if the edges are not blended.
const HARD: u32 = 256;
/// Added as well if a picture that is drawn small stays made of sharp pixels.
const SHARP_SMALL: u32 = 512;

/// How far the picture of a [smooth sign](Shape::smooth_sign) reaches out from its edge,
/// in pixels of the atlas. The shader knows this number too.
pub const SIGN_REACH: u32 = 12;

/// Larger than any canvas, and still exact enough for the graphics card.
const NO_CLIP: [f32; 4] = [-1e9, -1e9, 1e9, 1e9];

impl Shape {
    pub const fn rect(center: [f32; 2], half: [f32; 2], fill: Color) -> Shape {
        Shape {
            center,
            half,
            turn: [1.0, 0.0],
            border: 0.0,
            blur: 0.0,
            corners: [0.0; 4],
            clip: NO_CLIP,
            spot: [0.0; 4],
            fill,
            border_color: Color::CLEAR,
            source: BOX,
            glow: 0.0,
        }
    }

    pub const fn circle(center: [f32; 2], radius: f32, fill: Color) -> Shape {
        Shape::rect(center, [radius; 2], fill).rounded(radius)
    }

    /// A line with round ends.
    pub fn line(from: [f32; 2], to: [f32; 2], width: f32, color: Color) -> Shape {
        let [x, y] = [to[0] - from[0], to[1] - from[1]];
        let length = x.hypot(y);
        let center = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
        let turn = if length > 0.0 { [x / length, y / length] } else { [1.0, 0.0] };
        let half = [(length + width) / 2.0, width / 2.0];
        Shape { turn, ..Shape::rect(center, half, color).rounded(width / 2.0) }
    }

    pub const fn letter(center: [f32; 2], half: [f32; 2], spot: Spot, color: Color) -> Shape {
        Shape { spot: numbers(spot), source: LETTER, ..Shape::rect(center, half, color) }
    }

    /// A letter of a game, which is sharp in any size. Its picture does not say how much of
    /// a pixel is filled, but how far it is from the edge: 0 is [`SIGN_REACH`] pixels
    /// outside of the letter, and 255 as many inside. `growth` makes it wider on all sides.
    pub const fn smooth_sign(
        center: [f32; 2],
        half: [f32; 2],
        spot: Spot,
        growth: f32,
        color: Color,
    ) -> Shape {
        let shape = Shape::rect(center, half, color).bordered(growth, Color::CLEAR);
        Shape { spot: numbers(spot), source: SMOOTH_SIGN, ..shape }
    }

    /// Without blending its edges: every pixel of the screen has the color of a single
    /// thing. Letters and the inside of smooth pictures stay as they are. Call this last,
    /// because other methods choose anew what is drawn.
    pub const fn with_hard_edges(self) -> Shape {
        Shape { source: self.source | HARD, ..self }
    }

    /// Whether a picture or tile that is drawn smaller than it is shows single pixels of it
    /// then, and not the mean of those next to each other. Call this after what chooses what is
    /// drawn.
    pub const fn sharp_when_small(self, is_sharp: bool) -> Shape {
        let source = if is_sharp { self.source | SHARP_SMALL } else { self.source };
        Shape { source, ..self }
    }

    /// Only what `growth` adds to a [smooth sign](Shape::smooth_sign).
    pub const fn sign_line(self) -> Shape {
        Shape { source: SIGN_LINE, ..self }
    }

    /// A letter of a game made of squares, which stay sharp.
    pub const fn pixel_sign(center: [f32; 2], half: [f32; 2], spot: Spot, color: Color) -> Shape {
        Shape { spot: numbers(spot), source: PIXEL_SIGN, ..Shape::rect(center, half, color) }
    }

    /// The picture is multiplied with the color. Without `smooth`, its pixels stay
    /// sharp squares.
    pub const fn picture(
        center: [f32; 2],
        half: [f32; 2],
        spot: Spot,
        smooth: bool,
        color: Color,
    ) -> Shape {
        let kind = if smooth { SMOOTH_PICTURE } else { PIXEL_PICTURE };
        let source = kind | (spot.page as u32) << PAGE_SHIFT;
        Shape { spot: numbers(spot), source, ..Shape::rect(center, half, color) }
    }

    /// Like [`Shape::picture`], for a piece that others are placed next to. Its edges are
    /// not softened, because the background would shine through between two of them.
    pub const fn tile(
        center: [f32; 2],
        half: [f32; 2],
        spot: Spot,
        smooth: bool,
        color: Color,
    ) -> Shape {
        let kind = if smooth { SMOOTH_TILE } else { PIXEL_TILE };
        let source = kind | (spot.page as u32) << PAGE_SHIFT;
        Shape { source, ..Shape::picture(center, half, spot, smooth, color) }
    }

    /// A small picture of a part of a map, which can be slanted, as isometric maps are. It
    /// reaches from its `center` by `across` to the right side of its picture, and by `down` to
    /// the bottom. Its spot is in the atlas of charts, and it is multiplied with the color.
    pub fn chart(
        center: [f32; 2],
        across: [f32; 2],
        down: [f32; 2],
        spot: Spot,
        color: Color,
    ) -> Shape {
        let half = [across[0].hypot(across[1]), down[0].hypot(down[1])];
        let corners = [across[0], across[1], down[0], down[1]];
        Shape { corners, spot: numbers(spot), source: CHART, ..Shape::rect(center, half, color) }
    }

    /// Which texture of pictures it reads, if it reads any.
    pub fn reads(&self) -> Reads {
        let kind = self.source % HARD;
        if ![PIXEL_PICTURE, SMOOTH_PICTURE, PIXEL_TILE, SMOOTH_TILE].contains(&kind) {
            return Reads::Nothing;
        }
        let page = (self.source >> PAGE_SHIFT) as u16;
        match page.checked_sub(OWN_TEXTURE) {
            Some(number) => Reads::Own(usize::from(number)),
            None => Reads::Pages,
        }
    }

    /// Whether it is a [chart](Shape::chart), whose corners are the two directions from its
    /// center, and not sizes of corners.
    pub fn is_chart(&self) -> bool {
        self.source % HARD == CHART
    }

    pub(crate) const fn with_corners(self, first: usize, count: usize) -> Shape {
        Shape { spot: [first as f32, count as f32, 0.0, 0.0], source: FORM, ..self }
    }

    /// A piece of a ribbon in a box around it. `first` is the place of its first bend in the
    /// list of corners, where each takes two. Of `count` bends, it only draws what is closest
    /// to the lines from number `from` to number `to`.
    pub(crate) const fn with_bends(self, first: usize, count: usize, own: [usize; 2]) -> Shape {
        let spot = [first as f32, count as f32, own[0] as f32, own[1] as f32];
        Shape { spot, source: RIBBON, ..self }
    }

    /// The same shape on a canvas whose list of corners comes after this many others.
    pub fn after_corners(self, others: usize) -> Shape {
        let [first, rest @ ..] = self.spot;
        let has_corners = [FORM, RIBBON].contains(&(self.source % HARD));
        let [second, third, last] = rest;
        let first = if has_corners { first + others as f32 } else { first };
        Shape { spot: [first, second, third, last], ..self }
    }

    pub const fn rounded(self, radius: f32) -> Shape {
        Shape { corners: [radius; 4], ..self }
    }

    pub const fn bordered(self, width: f32, color: Color) -> Shape {
        Shape { border: width, border_color: color, ..self }
    }

    pub fn turned(self, radians: f32) -> Shape {
        Shape { turn: [radians.cos(), radians.sin()], ..self }
    }
}

const fn numbers(spot: Spot) -> [f32; 4] {
    [spot.left as f32, spot.top as f32, spot.width as f32, spot.height as f32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_forms_in_a_row_share_their_corners() {
        let shape = Shape::rect([0.0; 2], [1.0; 2], Color::CLEAR);
        let (one, other) = ([[-1.0, -1.0], [1.0, -1.0], [0.0, 1.0]], [[1.0, -1.0], [0.0, 1.0]]);
        let mut canvas = crate::Canvas::new([1.0; 2]);
        (0..1000).for_each(|_| canvas.form(shape, &one));
        assert_eq!(canvas.corners.len(), 3);
        canvas.form(shape, &[[0.5, 0.5]]);
        canvas.form(shape, &one);
        canvas.form(shape, &other);
        for (form, corners) in
            canvas.shapes[998..].iter().zip([&one[..], &one, &[[0.5; 2]], &one, &other])
        {
            let [first, count, ..] = form.spot.map(|part| part as usize);
            assert_eq!(&canvas.corners[first..first + count], corners);
        }
    }

    #[test]
    fn a_form_finds_its_corners_behind_those_of_other_layers() {
        let form = Shape::rect([0.0; 2], [1.0; 2], Color::CLEAR).with_corners(3, 5);
        for form in [form, form.with_hard_edges()] {
            let moved = form.after_corners(10);
            assert_eq!(moved, Shape { spot: [13.0, 5.0, 0.0, 0.0], ..form });
        }
        let ribbon = form.with_bends(3, 5, [1, 4]);
        for ribbon in [ribbon, ribbon.with_hard_edges()] {
            let moved = ribbon.after_corners(10);
            assert_eq!(moved, Shape { spot: [13.0, 5.0, 1.0, 4.0], ..ribbon });
        }
        let letter = Shape { source: LETTER, ..form };
        assert_eq!(letter.after_corners(10), letter);
    }
}
