//! Fills the screen with a window or not, and gives it the size that a program wants.

use std::time::Duration;

use web_time::Instant;
use winit::dpi::PhysicalSize;
use winit::window::{Fullscreen, Window};

use crate::Controls;

/// How long to wait for a window that comes back from a full screen, if no event tells.
const LONGEST_WAY_BACK: Duration = Duration::from_millis(500);

/// What [`Fitting`] needs of a window. Tests stand in for one with it.
pub(crate) trait Fitted {
    fn fills_screen(&self) -> bool;
    fn fill_screen(&self, fills: bool);
    /// Width and height of the screen that the window is on, if the system tells.
    fn screen_size(&self) -> Option<[u32; 2]>;
    /// Returns the size of the window if the system changes it at once, as Wayland does.
    /// No event tells about it then. Others send one later, and this returns nothing.
    fn request_size(&self, size: [u32; 2]) -> Option<[u32; 2]>;
}

impl Fitted for Window {
    fn fills_screen(&self) -> bool {
        self.fullscreen().is_some()
    }

    fn fill_screen(&self, fills: bool) {
        self.set_fullscreen(fills.then_some(Fullscreen::Borderless(None)));
    }

    fn screen_size(&self) -> Option<[u32; 2]> {
        self.current_monitor().map(|monitor| monitor.size().into())
    }

    fn request_size(&self, [width, height]: [u32; 2]) -> Option<[u32; 2]> {
        self.request_inner_size(PhysicalSize::new(width, height)).map(Into::into)
    }
}

pub(crate) struct Fitting {
    /// What the system was asked for.
    is_full_screen: bool,
    /// Whether it did that.
    fills_screen: bool,
    /// When the window should have become a window again. Until then, systems ignore
    /// what size it should have.
    left_full_screen: Option<Instant>,
    next_size: Option<[u32; 2]>,
}

impl Fitting {
    /// For a window that opens like this.
    pub fn new(is_full_screen: bool) -> Fitting {
        Fitting { is_full_screen, fills_screen: false, left_full_screen: None, next_size: None }
    }

    /// Escape in a browser leaves the full screen without asking the program.
    pub fn notice_escape(&mut self, controls: &mut Controls, window: &impl Fitted) {
        let filled_screen = self.fills_screen;
        self.fills_screen = window.fills_screen();
        if self.is_full_screen && filled_screen && !self.fills_screen {
            self.is_full_screen = false;
            controls.full_screen = false;
        }
    }

    /// An event said that the window has another size.
    pub fn notice_size(&mut self) {
        self.left_full_screen = None;
    }

    /// Does what the program wants. If the window has another size right after that, this
    /// returns it. What is drawn must get the same size, or the mouse points elsewhere.
    #[must_use]
    pub fn fit(&mut self, controls: &mut Controls, window: &impl Fitted) -> Option<[u32; 2]> {
        if controls.full_screen != self.is_full_screen {
            self.is_full_screen = controls.full_screen;
            window.fill_screen(self.is_full_screen);
            self.left_full_screen = (!self.is_full_screen).then(Instant::now);
        }
        self.next_size = controls.wanted_size.take().or(self.next_size);
        let is_on_the_way = self.left_full_screen.is_some_and(|at| at.elapsed() < LONGEST_WAY_BACK);
        if self.is_full_screen || is_on_the_way {
            return None;
        }
        // The page decides how large a game in it is.
        let [width, height] = self.next_size.take().filter(|_| !cfg!(target_family = "wasm"))?;
        let most = window.screen_size().unwrap_or([u32::MAX; 2]);
        window.request_size([width.min(most[0]), height.min(most[1])])
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const SCREEN: [u32; 2] = [2560, 1440];

    /// Stands in for a window.
    struct Stand {
        /// Whether it takes a new size at once, as on Wayland.
        is_quick: bool,
        fills_screen: Cell<bool>,
        requested: Cell<Option<[u32; 2]>>,
    }

    impl Stand {
        fn new(is_quick: bool) -> Stand {
            Stand { is_quick, fills_screen: Cell::new(false), requested: Cell::new(None) }
        }
    }

    impl Fitted for Stand {
        fn fills_screen(&self) -> bool {
            self.fills_screen.get()
        }

        fn fill_screen(&self, fills: bool) {
            self.fills_screen.set(fills);
        }

        fn screen_size(&self) -> Option<[u32; 2]> {
            Some(SCREEN)
        }

        fn request_size(&self, size: [u32; 2]) -> Option<[u32; 2]> {
            self.requested.set(Some(size));
            self.is_quick.then_some(size)
        }
    }

    /// The picture once kept its old size on Wayland. It was stretched over the window,
    /// and the mouse was somewhere else than its arrow.
    #[test]
    fn a_size_that_no_event_tells_about_is_returned() {
        let (mut fitting, mut controls) = (Fitting::new(false), Controls::default());
        let window = Stand::new(true);
        controls.wanted_size = Some([1600, 900]);
        assert_eq!(fitting.fit(&mut controls, &window), Some([1600, 900]));
        assert_eq!(fitting.fit(&mut controls, &window), None, "it was asked for only once");

        controls.wanted_size = Some([5120, 2880]);
        assert_eq!(fitting.fit(&mut controls, &window), Some(SCREEN));
    }

    #[test]
    fn a_size_that_comes_with_an_event_is_not_returned() {
        let (mut fitting, mut controls) = (Fitting::new(false), Controls::default());
        let window = Stand::new(false);
        controls.wanted_size = Some([1600, 900]);
        assert_eq!(fitting.fit(&mut controls, &window), None);
        assert_eq!(window.requested.get(), Some([1600, 900]));
    }

    #[test]
    fn a_size_waits_until_the_full_screen_is_a_window_again() {
        let (mut fitting, mut controls) = (Fitting::new(false), Controls::default());
        let window = Stand::new(true);
        controls.full_screen = true;
        controls.wanted_size = Some([1600, 900]);
        assert_eq!(fitting.fit(&mut controls, &window), None);
        assert!(window.fills_screen());

        controls.full_screen = false;
        assert_eq!(fitting.fit(&mut controls, &window), None);
        assert!(!window.fills_screen());
        assert_eq!(window.requested.get(), None, "systems would ignore it now");

        fitting.notice_size();
        assert_eq!(fitting.fit(&mut controls, &window), Some([1600, 900]));
    }
}
