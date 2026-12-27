//! When a window may stop drawing.
//!
//! A game draws all the time. A tool shows the same picture for most of the day, and drawing it
//! again and again would only warm the computer. So once nothing has happened for a moment and
//! the picture stayed the same, nothing is drawn. The program is still asked now and then,
//! because things can change without the user: a file, a build, the clock.

use std::time::Duration;

use web_time::Instant;

use crate::Layer;

/// How long nothing must have happened before the drawing stops.
const STILL_FOR: Duration = Duration::from_millis(500);
/// How often a program that rests is asked whether something changed.
pub const LOOK_EVERY: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Rest {
    /// The last picture that was made.
    shown: Vec<Layer>,
    /// Since when nothing has happened and the picture has been the same.
    since: Option<Instant>,
    is_resting: bool,
    /// The frame that comes now was not asked for by anything that happened.
    is_only_looking: bool,
}

impl Rest {
    pub fn is_resting(&self) -> bool {
        self.is_resting
    }

    /// Something happened, so the window is drawn again for a while.
    pub fn wake(&mut self) {
        (self.since, self.is_resting, self.is_only_looking) = (None, false, false);
    }

    /// It is time to ask a resting program whether something changed.
    pub fn look(&mut self) {
        self.is_only_looking = true;
    }

    /// Takes the picture that was made now, and tells whether it has to be drawn. `may_rest`
    /// is what the program says, and `is_new` whether something that the picture shows changed
    /// that is not in the layers.
    pub fn note(&mut self, now: Instant, layers: &[Layer], may_rest: bool, is_new: bool) -> bool {
        let is_only_looking = std::mem::take(&mut self.is_only_looking);
        if !may_rest || is_new || layers != self.shown {
            (self.since, self.is_resting) = (None, false);
            return true;
        }
        let since = *self.since.get_or_insert(now);
        self.is_resting = now.duration_since(since) >= STILL_FOR;
        // One that only looks and sees the same as before leaves the window as it is.
        !(is_only_looking && self.is_resting)
    }

    /// Keeps the picture to compare the next one with.
    pub fn keep(&mut self, layers: Vec<Layer>) {
        self.shown = layers;
    }
}

#[cfg(test)]
mod tests {
    use lindworm_draw::{Canvas, Color};

    use super::*;

    fn picture(width: f32) -> Vec<Layer> {
        let mut canvas = Canvas::new([4.0, 3.0]);
        canvas.background = Color::hex(0x10_10_10);
        vec![Layer { viewport: [0.0, 0.0, width, 100.0], canvas }]
    }

    /// Takes a picture at some time after the start, as the window loop does.
    fn take(rest: &mut Rest, start: Instant, millis: u64, width: f32, may_rest: bool) -> bool {
        let layers = picture(width);
        let is_drawn = rest.note(start + Duration::from_millis(millis), &layers, may_rest, false);
        rest.keep(layers);
        is_drawn
    }

    #[test]
    fn it_rests_once_the_picture_stays_the_same_and_wakes_when_it_changes() {
        let (mut rest, start) = (Rest::default(), Instant::now());
        for millis in [0, 16, 300, 499] {
            assert!(take(&mut rest, start, millis, 100.0, true));
            assert!(!rest.is_resting(), "at {millis}");
        }
        assert!(take(&mut rest, start, 600, 100.0, true));
        assert!(rest.is_resting());
        // Looking at it again draws nothing.
        rest.look();
        assert!(!take(&mut rest, start, 700, 100.0, true));
        assert!(rest.is_resting());
        // Unless something changed.
        rest.look();
        assert!(take(&mut rest, start, 800, 120.0, true));
        assert!(!rest.is_resting());
    }

    #[test]
    fn what_happens_wakes_it_even_if_the_picture_is_the_same() {
        let (mut rest, start) = (Rest::default(), Instant::now());
        take(&mut rest, start, 0, 100.0, true);
        take(&mut rest, start, 100, 100.0, true);
        take(&mut rest, start, 700, 100.0, true);
        assert!(rest.is_resting());
        rest.wake();
        assert!(take(&mut rest, start, 710, 100.0, true));
        assert!(!rest.is_resting());
    }

    #[test]
    fn one_that_may_not_rest_never_does() {
        let (mut rest, start) = (Rest::default(), Instant::now());
        for millis in [0, 700, 1400, 9000] {
            assert!(take(&mut rest, start, millis, 100.0, false));
            assert!(!rest.is_resting());
        }
    }
}
