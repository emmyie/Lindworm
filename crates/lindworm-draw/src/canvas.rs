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
    pub shapes: Vec<Shape>,
}

impl Canvas {
    pub fn new(view_half: [f32; 2]) -> Canvas {
        Canvas { view_half, camera: [0.0; 2], background: Color::hex(0), shapes: Vec::new() }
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
