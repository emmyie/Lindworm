/// A rectangle in points, measured from the top left of the window. A point is
/// a pixel on a normal screen, and more on a sharper one.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(left: f32, top: f32, width: f32, height: f32) -> Rect {
        Rect { left, top, width, height }
    }

    pub fn right(self) -> f32 {
        self.left + self.width
    }

    pub fn bottom(self) -> f32 {
        self.top + self.height
    }

    pub fn center(self) -> [f32; 2] {
        [self.left + self.width / 2.0, self.top + self.height / 2.0]
    }

    pub fn contains(self, [x, y]: [f32; 2]) -> bool {
        x >= self.left && x < self.right() && y >= self.top && y < self.bottom()
    }

    /// The part that is inside both.
    pub fn overlap(self, other: Rect) -> Rect {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        let width = (self.right().min(other.right()) - left).max(0.0);
        let height = (self.bottom().min(other.bottom()) - top).max(0.0);
        Rect { left, top, width, height }
    }

    /// Takes a strip off the top, and leaves the rest.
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
        Rect { top: self.bottom(), height, ..*self }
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
        Rect { left: self.right(), width, ..*self }
    }

    /// Smaller by a margin on the left and right, and on the top and bottom.
    pub fn inset(self, x: f32, y: f32) -> Rect {
        Rect {
            left: self.left + x,
            top: self.top + y,
            width: (self.width - 2.0 * x).max(0.0),
            height: (self.height - 2.0 * y).max(0.0),
        }
    }

    /// A smaller rectangle with the same center.
    pub fn middle(self, width: f32, height: f32) -> Rect {
        let [x, y] = self.center();
        Rect { left: x - width / 2.0, top: y - height / 2.0, width, height }
    }
}
