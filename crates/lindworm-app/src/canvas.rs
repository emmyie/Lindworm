use bytemuck::{Pod, Zeroable};

use crate::font;

/// Red, green, blue and opacity, from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color(pub [f32; 4]);

impl Color {
    /// From a hexadecimal color such as `0xff8800`.
    pub fn hex(rgb: u32) -> Color {
        let part = |shift: u32| ((rgb >> shift) & 0xff) as f32 / 255.0;
        Color([part(16), part(8), part(0), 1.0])
    }

    pub fn opacity(self, opacity: f32) -> Color {
        let Color([r, g, b, a]) = self;
        Color([r, g, b, a * opacity])
    }
}

/// One shape as the graphics card reads it.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct Shape {
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub color: [f32; 4],
    /// 1 for a circle, 0 for a box.
    pub round: f32,
}

/// A list of shapes for one frame, drawn in the order they are added.
///
/// Positions use world units, with the origin in the middle and `y` up.
pub struct Canvas {
    /// Half the visible width and height in world units.
    pub(crate) view_half: [f32; 2],
    /// The world position in the middle of the view. Move it to shake or scroll.
    pub camera: [f32; 2],
    pub background: Color,
    pub(crate) shapes: Vec<Shape>,
}

impl Canvas {
    pub fn new(view_half: [f32; 2]) -> Canvas {
        Canvas { view_half, camera: [0.0; 2], background: Color::hex(0), shapes: Vec::new() }
    }

    pub fn circle(&mut self, center: [f32; 2], radius: f32, color: Color) {
        self.shape(center, [radius, radius], color, 1.0);
    }

    pub fn rect(&mut self, center: [f32; 2], half: [f32; 2], color: Color) {
        self.shape(center, half, color, 0.0);
    }

    /// Writes blocky letters, digits and common signs, centered on `center`.
    /// Letters become capitals, and other characters are left blank.
    pub fn text(&mut self, center: [f32; 2], height: f32, color: Color, text: &str) {
        let left = center[0] - Canvas::text_width(height, text) / 2.0;
        self.text_from([left, center[1]], height, color, text);
    }

    pub fn text_width(height: f32, text: &str) -> f32 {
        let columns: usize = text.chars().map(|letter| font::width(letter) + 1).sum();
        columns.saturating_sub(1) as f32 * height / font::HEIGHT as f32
    }

    /// Like [`Canvas::text`], but `start` is the middle of the left edge.
    pub fn text_from(&mut self, start: [f32; 2], height: f32, color: Color, text: &str) {
        let pixel = height / font::HEIGHT as f32;
        let mut left = start[0];
        let top = start[1] + height / 2.0;
        for letter in text.chars() {
            for (column, row) in font::pixels(letter) {
                let x = left + (column as f32 + 0.5) * pixel;
                let y = top - (row as f32 + 0.5) * pixel;
                self.rect([x, y], [pixel / 2.0, pixel / 2.0], color);
            }
            left += (font::width(letter) + 1) as f32 * pixel;
        }
    }

    fn shape(&mut self, center: [f32; 2], half: [f32; 2], color: Color, round: f32) {
        self.shapes.push(Shape { center, half, color: color.0, round });
    }
}
