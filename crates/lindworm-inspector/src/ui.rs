//! Buttons, text and a slider, drawn anew every frame.
//!
//! Sizes are in units: one pixel on a normal screen, and several whole pixels
//! on a screen with larger scaling. Positions count from the top left.

use lindworm_app::{Canvas, Color, Controls, Layer, MouseButton, Screen};

pub const TEXT_HEIGHT: f32 = 10.0;
pub const LINE_HEIGHT: f32 = 16.0;

const BACKGROUND: u32 = 0x10131d;
const BUTTON: u32 = 0x2b3349;
const BUTTON_UNDER_MOUSE: u32 = 0x3d4867;
pub const TEXT: u32 = 0xe8ecf5;
pub const DIM: u32 = 0x8a93a8;
pub const ACCENT: u32 = 0x5ad1ff;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// Takes a strip off the top and returns it. The other `cut` functions do
    /// the same for the other sides.
    pub fn cut_top(&mut self, height: f32) -> Rect {
        let height = height.min(self.height);
        let strip = Rect { height, ..*self };
        self.top += height;
        self.height -= height;
        strip
    }

    pub fn cut_bottom(&mut self, height: f32) -> Rect {
        let height = height.min(self.height);
        self.height -= height;
        Rect { top: self.top + self.height, height, ..*self }
    }

    pub fn cut_left(&mut self, width: f32) -> Rect {
        let width = width.min(self.width);
        let strip = Rect { width, ..*self };
        self.left += width;
        self.width -= width;
        strip
    }

    pub fn cut_right(&mut self, width: f32) -> Rect {
        let width = width.min(self.width);
        self.width -= width;
        Rect { left: self.left + self.width, width, ..*self }
    }

    pub fn inset(self, margin: f32) -> Rect {
        Rect {
            left: self.left + margin,
            top: self.top + margin,
            width: (self.width - 2.0 * margin).max(0.0),
            height: (self.height - 2.0 * margin).max(0.0),
        }
    }

    pub fn contains(&self, [x, y]: [f32; 2]) -> bool {
        (self.left..self.left + self.width).contains(&x)
            && (self.top..self.top + self.height).contains(&y)
    }
}

pub struct Ui {
    canvas: Canvas,
    scale: f32,
    size: [f32; 2],
    pub mouse: [f32; 2],
    pub clicked: bool,
    pub held: bool,
}

impl Ui {
    pub fn new(screen: Screen, controls: &Controls) -> Ui {
        // Whole pixels keep the text sharp.
        let scale = screen.scale.round().max(1.0);
        let size = screen.size.map(|pixels| pixels / scale);
        let mut canvas = Canvas::new([size[0] / 2.0, size[1] / 2.0]);
        // Puts the origin at the top left. `y` is negated when drawing.
        canvas.camera = [size[0] / 2.0, -size[1] / 2.0];
        canvas.background = Color::hex(BACKGROUND);
        Ui {
            canvas,
            scale,
            size,
            mouse: controls.mouse_pixels.map(|pixels| pixels / scale),
            clicked: controls.clicked(MouseButton::Left),
            held: controls.button(MouseButton::Left),
        }
    }

    pub fn area(&self) -> Rect {
        Rect { left: 0.0, top: 0.0, width: self.size[0], height: self.size[1] }
    }

    /// Left, top, width and height in pixels, at least one pixel large.
    pub fn pixels(&self, rect: Rect) -> [f32; 4] {
        let Rect { left, top, width, height } = rect;
        [
            left * self.scale,
            top * self.scale,
            (width * self.scale).max(1.0),
            (height * self.scale).max(1.0),
        ]
    }

    pub fn into_layer(self) -> Layer {
        Layer { viewport: self.pixels(self.area()), canvas: self.canvas }
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        let half = [rect.width / 2.0, rect.height / 2.0];
        self.canvas.rect([rect.left + half[0], -rect.top - half[1]], half, color);
    }

    /// One line of text in the vertical middle of `rect`, cut off at its right
    /// edge.
    pub fn label(&mut self, rect: Rect, color: Color, text: &str) {
        let mut text = text;
        while Canvas::text_width(TEXT_HEIGHT, text) > rect.width {
            let Some((end, _)) = text.char_indices().next_back() else { return };
            text = &text[..end];
        }
        let middle = (rect.top + rect.height / 2.0).floor();
        self.canvas.text_from([rect.left.floor(), -middle], TEXT_HEIGHT, color, text);
    }

    /// Draws a button at the left of `row`, takes its space from the row, and
    /// returns whether it was clicked.
    pub fn button(&mut self, row: &mut Rect, text: &str) -> bool {
        let rect = row.cut_left(Canvas::text_width(TEXT_HEIGHT, text) + 20.0);
        row.cut_left(6.0);
        let under_mouse = rect.contains(self.mouse);
        self.fill(rect, Color::hex(if under_mouse { BUTTON_UNDER_MOUSE } else { BUTTON }));
        self.label(rect.inset(10.0).widened(rect), Color::hex(TEXT), text);
        under_mouse && self.clicked
    }
}

impl Rect {
    /// Keeps the horizontal extent, and takes the vertical one from `other`.
    fn widened(self, other: Rect) -> Rect {
        Rect { top: other.top, height: other.height, ..self }
    }
}
