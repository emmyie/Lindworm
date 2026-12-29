//! How pictures are shown, and how long they take.

use std::time::Duration;

/// How a program wants its pictures to be drawn and shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quality {
    /// Draws only this many rows of pixels, and stretches them over the window. With 0, there
    /// are as many as the window has.
    pub rows: u32,
    /// Makes each of those pixels as large as a whole number of pixels in the window, with
    /// sharp edges. What is left over at the edges stays black.
    pub whole_pixels: bool,
    /// Shows a new picture without waiting for the screen to be ready.
    pub is_unsynced: bool,
    /// Prepares only one picture ahead, and not two.
    pub low_latency: bool,
    /// 1 leaves the colors as they are.
    pub brightness: f32,
}

impl Default for Quality {
    fn default() -> Quality {
        let (is_unsynced, low_latency) = (false, false);
        Quality { rows: 0, whole_pixels: false, is_unsynced, low_latency, brightness: 1.0 }
    }
}

/// How large the picture is that is drawn, and which part of the window it fills.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Fill {
    /// Width and height of the picture in its own pixels.
    pub size: [u32; 2],
    /// Left, top, width and height in pixels of the window.
    pub area: [u32; 4],
}

impl Fill {
    pub fn new(quality: &Quality, window: [u32; 2]) -> Fill {
        let ([width, height], rows) = (window, quality.rows);
        assert!(height > 0, "a window that is shown has a height");
        if rows == 0 || rows >= height {
            return Fill { size: window, area: [0, 0, width, height] };
        }
        if quality.whole_pixels {
            let side = height / rows;
            let columns = (width / side).max(1);
            let area = [columns * side, rows * side];
            let [left, top] = [width.saturating_sub(area[0]) / 2, (height - area[1]) / 2];
            return Fill { size: [columns, rows], area: [left, top, area[0].min(width), area[1]] };
        }
        let columns = f64::from(width) * f64::from(rows) / f64::from(height);
        Fill { size: [(columns.round() as u32).max(1), rows], area: [0, 0, width, height] }
    }

    /// How large a pixel of the window is in the picture. 1 is the same size.
    pub fn shrink(&self) -> f32 {
        self.size[1] as f32 / self.area[3] as f32
    }

    /// The place in the picture that is seen at this one of the window.
    pub fn inner(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [left, top, ..] = self.area.map(|side| side as f32);
        [(x - left) * self.shrink(), (y - top) * self.shrink()]
    }

    /// The other way around.
    pub fn outer(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [left, top, ..] = self.area.map(|side| side as f32);
        [x / self.shrink() + left, y / self.shrink() + top]
    }
}

/// How long the last frame took.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct FrameTimes {
    /// From the start of the frame before it to its own start, as the clock said it.
    pub frame: Duration,
    /// How long the screen shows a picture, if that is known.
    pub refresh: Option<Duration>,
    /// What the program did, without what comes after it.
    pub program: Duration,
    /// Handing the picture to the graphics card. Waiting for the screen is in neither of them.
    pub drawing: Duration,
    /// What the graphics card did for one of the last pictures, if it can tell. Only if
    /// [`Controls::wants_times`](crate::Controls::wants_times) was set.
    pub graphics: Option<Duration>,
    /// Waiting for the screen after the frame before, or for the pace that the game asks for.
    pub waiting: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_pixels_are_all_alike_and_in_the_middle() {
        let whole = Quality { rows: 180, whole_pixels: true, ..Quality::default() };
        let fill = Fill::new(&whole, [1920, 1080]);
        assert_eq!(fill, Fill { size: [320, 180], area: [0, 0, 1920, 1080] });
        // Four times as large, with a gap above and below. More of the world fits at the sides.
        let fill = Fill::new(&whole, [1366, 768]);
        assert_eq!(fill, Fill { size: [341, 180], area: [1, 24, 1364, 720] });
        assert_eq!(fill.inner([1.0, 24.0]), [0.0, 0.0]);
        assert_eq!(fill.inner([1365.0, 744.0]), [341.0, 180.0]);
        assert_eq!(fill.outer(fill.inner([500.0, 300.0])), [500.0, 300.0]);
        // A window that is smaller than the picture shows all it can.
        let fill = Fill::new(&whole, [200, 100]);
        assert_eq!(fill, Fill { size: [200, 100], area: [0, 0, 200, 100] });
        let fill = Fill::new(&whole, [1, 720]);
        assert_eq!(fill, Fill { size: [1, 180], area: [0, 0, 1, 720] });
    }

    #[test]
    fn other_pictures_fill_the_whole_window() {
        let half = Quality { rows: 540, ..Quality::default() };
        let fill = Fill::new(&half, [1920, 1080]);
        assert_eq!(fill, Fill { size: [960, 540], area: [0, 0, 1920, 1080] });
        assert_eq!((fill.shrink(), fill.inner([100.0, 50.0])), (0.5, [50.0, 25.0]));
        assert_eq!(Fill::new(&Quality::default(), [640, 480]).size, [640, 480]);
    }
}
