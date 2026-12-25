use crate::{Color, Shape, pixel_font as font};

/// A list of shapes for one frame, drawn in the order they are added.
///
/// Positions use world units, with the origin in the middle and `y` up.
pub struct Canvas {
    /// Half the visible width and height in world units.
    pub view_half: [f32; 2],
    /// The world position in the middle of the view. Move it to shake or scroll.
    pub camera: [f32; 2],
    pub background: Color,
    /// How strongly what glows shines on what is around it, from 0 to 1.
    pub bloom: f32,
    pub shapes: Vec<Shape>,
    /// The corners of all forms from [`Canvas::form`], one after the other.
    pub corners: Vec<[f32; 2]>,
}

impl Canvas {
    pub fn new(view_half: [f32; 2]) -> Canvas {
        let (shapes, corners) = (Vec::new(), Vec::new());
        let (camera, background, bloom) = ([0.0; 2], Color::hex(0), 0.0);
        Canvas { view_half, camera, background, bloom, shapes, corners }
    }

    /// Draws a box as a form with straight sides that goes around these corners, in one
    /// direction or the other. They are counted in halves of the width and height, so
    /// that -1, -1 is the lower left corner of the box.
    pub fn form(&mut self, shape: Shape, corners: &[[f32; 2]]) {
        // All particles of an effect have the same ones, and there can be millions.
        if !self.corners.ends_with(corners) {
            self.corners.extend_from_slice(corners);
        }
        let first = self.corners.len() - corners.len();
        self.shapes.push(shape.with_corners(first, corners.len()));
    }

    pub fn rect(&mut self, center: [f32; 2], half: [f32; 2], color: Color) {
        self.shapes.push(Shape::rect(center, half, color));
    }

    /// Writes blocky letters, digits and common signs, centered on `center`.
    /// Letters become capitals, and other characters are left blank.
    pub fn text(&mut self, center: [f32; 2], height: f32, color: Color, text: &str) {
        let pixel = height / font::HEIGHT as f32;
        let mut left = center[0] - Canvas::text_width(height, text) / 2.0;
        let top = center[1] + height / 2.0;
        for letter in text.chars() {
            // Bars that cross would show in a color that is seen through.
            let is_solid = color.0[3] == 255;
            let bars = if is_solid { font::bars(letter) } else { font::squares(letter) };
            for bar in bars {
                let [column, row, columns, rows] = bar.map(|pixels| pixels as f32 * pixel);
                let half = [columns / 2.0, rows / 2.0];
                self.rect([left + column + half[0], top - row - half[1]], half, color);
            }
            left += (font::width(letter) + 1) as f32 * pixel;
        }
    }

    pub fn text_width(height: f32, text: &str) -> f32 {
        let columns: usize = text.chars().map(|letter| font::width(letter) + 1).sum();
        columns.saturating_sub(1) as f32 * height / font::HEIGHT as f32
    }
}
