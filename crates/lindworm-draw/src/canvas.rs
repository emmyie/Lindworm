use std::ops::Range;

use crate::{Color, Shape, TileRun, Tiles, pixel_font as font};

/// A list of shapes for one frame, drawn in the order they are added.
///
/// Positions use world units, with the origin in the middle and `y` up.
#[derive(PartialEq)]
pub struct Canvas {
    /// Half the visible width and height in world units.
    pub view_half: [f32; 2],
    /// The world position in the middle of the view. Move it to shake or scroll.
    pub camera: [f32; 2],
    /// How much of the world one pixel of the screen covers, or 0 if nobody said it. Maps whose
    /// cells are smaller than a few pixels are drawn as charts then.
    pub pixel: f32,
    /// Draws what is smaller than a pixel too, as large as one, as an editor does.
    pub shows_tiny: bool,
    pub background: Color,
    /// How strongly what glows shines on what is around it, from 0 to 1.
    pub bloom: f32,
    pub shapes: Vec<Shape>,
    /// The tiles of maps, which the graphics card places itself.
    pub tiles: Vec<Tiles>,
    /// Which rows of them are drawn before which shapes, in the order they are drawn.
    pub runs: Vec<TileRun>,
    /// The corners of all forms from [`Canvas::form`], one after the other.
    pub corners: Vec<[f32; 2]>,
}

/// A point that a ribbon goes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bend {
    pub at: [f32; 2],
    /// Half the width of the ribbon there.
    pub half: f32,
    /// How much of the color of its end it has, from 0 to 1.
    pub part: f32,
}

/// The graphics card looks at all lines of a piece for each of its pixels, so a long ribbon is
/// made of several.
const LINES_IN_PIECE: usize = 16;

impl Canvas {
    pub fn new(view_half: [f32; 2]) -> Canvas {
        let (shapes, corners) = (Vec::new(), Vec::new());
        let (camera, background, bloom) = ([0.0; 2], Color::hex(0), 0.0);
        let (pixel, shows_tiny) = (0.0, false);
        let (tiles, runs) = (Vec::new(), Vec::new());
        Canvas {
            view_half,
            camera,
            pixel,
            shows_tiny,
            background,
            bloom,
            shapes,
            tiles,
            runs,
            corners,
        }
    }

    /// Draws some rows of tiles, which are one of [`Canvas::tiles`], on top of what there is.
    pub fn tile_rows(&mut self, tiles: usize, rows: Range<u32>) {
        if rows.is_empty() {
            return;
        }
        let before = self.shapes.len();
        match self.runs.last_mut() {
            // Rows that follow each other are drawn in one go.
            Some(last) if last.tiles == tiles && last.before == before => {
                if last.rows.end == rows.start {
                    last.rows.end = rows.end;
                    return;
                }
                self.runs.push(TileRun { before, tiles, rows });
            }
            _ => self.runs.push(TileRun { before, tiles, rows }),
        }
    }

    /// Turns all tiles into shapes, each where it is in the order. It looks the same, and is for
    /// what reads shapes instead of drawing them.
    pub fn expand_tiles(&mut self) {
        if self.runs.is_empty() {
            self.tiles.clear();
            return;
        }
        let shapes = std::mem::take(&mut self.shapes);
        let mut taken = 0;
        for run in std::mem::take(&mut self.runs) {
            self.shapes.extend_from_slice(&shapes[taken..run.before]);
            taken = run.before;
            self.tiles[run.tiles].expand(run.rows, &mut self.shapes);
        }
        self.shapes.extend_from_slice(&shapes[taken..]);
        self.tiles.clear();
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

    /// Draws a line through all of these places, with round ends. Where it crosses itself, or
    /// where two of its lines meet, nothing is drawn twice.
    pub fn ribbon(&mut self, bends: &[Bend], color: Color, end_color: Color) {
        let lines = bends.len().saturating_sub(1);
        for start in (0..lines).step_by(LINES_IN_PIECE) {
            let end = (start + LINES_IN_PIECE).min(lines);
            let Some((center, half)) = box_around(&bends[start..=end]) else { continue };
            // With one more line at both sides, a piece knows where the next one begins.
            let first = start.saturating_sub(1);
            let all = &bends[first..=(end + 1).min(lines)];
            let place = self.corners.len();
            for bend in all {
                let at = [0, 1].map(|axis| (bend.at[axis] - center[axis]) / half[axis]);
                self.corners.extend([at, [bend.half / half[1], bend.part]]);
            }
            let shape = Shape::rect(center, half, color).bordered(0.0, end_color);
            self.shapes.push(shape.with_bends(place, all.len(), [start - first, end - first]));
        }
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

/// The middle and half the size of a box around a piece of a ribbon. Nothing if it has no width.
fn box_around(bends: &[Bend]) -> Option<([f32; 2], [f32; 2])> {
    let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
    for Bend { at, half, .. } in bends {
        for axis in [0, 1] {
            low[axis] = low[axis].min(at[axis] - half);
            high[axis] = high[axis].max(at[axis] + half);
        }
    }
    let center = [0, 1].map(|axis| (low[axis] + high[axis]) / 2.0);
    let half = [0, 1].map(|axis| (high[axis] - low[axis]) / 2.0);
    let is_there = bends.iter().any(|bend| bend.half > 0.0) && half[0] > 0.0 && half[1] > 0.0;
    is_there.then_some((center, half))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_ribbon_is_made_of_pieces_that_know_their_neighbors() {
        let bend = |x: usize| Bend { at: [x as f32, 0.0], half: 0.5, part: 0.0 };
        let bends: Vec<Bend> = (0..40).map(bend).collect();
        let mut canvas = Canvas::new([1.0; 2]);
        canvas.ribbon(&bends, Color::hex(0), Color::hex(0));
        let spots: Vec<[f32; 4]> = canvas.shapes.iter().map(|shape| shape.spot).collect();
        // 39 lines, of which each belongs to one piece.
        assert_eq!(
            spots,
            [[0.0, 18.0, 0.0, 16.0], [36.0, 19.0, 1.0, 17.0], [74.0, 9.0, 1.0, 8.0],]
        );
        assert_eq!(canvas.corners.len(), 92);
        assert_eq!((canvas.shapes[2].center, canvas.shapes[2].half), ([35.5, 0.0], [4.0, 0.5]));
    }

    #[test]
    fn a_ribbon_without_length_or_width_is_nothing() {
        let bend = Bend { at: [0.0; 2], half: 0.0, part: 0.0 };
        let mut canvas = Canvas::new([1.0; 2]);
        for bends in [&[][..], &[Bend { half: 1.0, ..bend }], &[bend, bend]] {
            canvas.ribbon(bends, Color::hex(0), Color::hex(0));
        }
        assert!(canvas.shapes.is_empty() && canvas.corners.is_empty());
    }
}
