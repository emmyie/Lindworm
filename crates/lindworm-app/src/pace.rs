//! When the next frame may begin.

use std::time::Duration;

use web_time::Instant;

/// A browser asks for frames a little sooner or later than the screen shows them. Without
/// this, a cap that is as fast as the screen would leave out every second one.
const CLOSE_ENOUGH: Duration = Duration::from_millis(2);

/// Keeps a program from drawing more often in a second than it wants to.
pub struct Pace {
    due: Instant,
}

impl Pace {
    pub fn new(now: Instant) -> Pace {
        Pace { due: now }
    }

    /// Plans the frame after the one that began at `began`. With a `cap` of 0, it may begin
    /// at once.
    pub fn plan(&mut self, began: Instant, cap: u32) {
        let Some(gap) = Duration::from_secs(1).checked_div(cap) else {
            self.due = began;
            return;
        };
        // Counted from when it should have begun, so that small delays do not add up. After
        // a long one, there is nothing to catch up on.
        let is_late = began > self.due + gap;
        let start = if is_late || self.due > began + gap { began } else { self.due };
        self.due = start + gap;
    }

    /// How long to wait until the frame that was planned.
    pub fn rest(&self, now: Instant) -> Duration {
        self.due.saturating_duration_since(now)
    }

    /// For a program that cannot wait, but is asked again soon.
    pub fn is_too_early(&self, now: Instant) -> bool {
        self.rest(now) > CLOSE_ENOUGH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many frames begin in a second if each takes `work` and waiting always takes
    /// `too_long`.
    fn frames(cap: u32, work: Duration, too_long: Duration) -> u32 {
        let start = Instant::now();
        let (mut pace, mut now, mut count) = (Pace::new(start), start, 0);
        while now.duration_since(start) < Duration::from_secs(1) {
            count += 1;
            pace.plan(now, cap);
            now += work;
            let rest = pace.rest(now);
            now += if rest.is_zero() { rest } else { rest + too_long };
        }
        count
    }

    #[test]
    fn a_cap_is_kept_although_no_wait_is_exact() {
        let (work, too_long) = (Duration::from_micros(300), Duration::from_micros(80));
        for cap in [1, 30, 60, 144, 1000] {
            let count = frames(cap, work, too_long);
            assert!(count.abs_diff(cap) <= 1, "{count} and not {cap}");
        }
        assert_eq!(frames(0, Duration::from_millis(1), too_long), 1000, "nothing is waited for");
    }

    #[test]
    fn slow_frames_are_not_caught_up_on() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let late = start + Duration::from_secs(5);
        pace.plan(late, 100);
        assert_eq!(pace.rest(late), Duration::from_millis(10));
    }

    /// Otherwise a cap of 1 would still hold back the first frames of a higher one.
    #[test]
    fn a_new_cap_counts_at_once() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        pace.plan(start, 1);
        pace.plan(start, 100);
        assert_eq!(pace.rest(start), Duration::from_millis(10));
        pace.plan(start, 0);
        assert!(pace.rest(start).is_zero());
    }

    #[test]
    fn a_browser_with_the_same_speed_shows_every_frame() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let mut shown = 0;
        for frame in 0..60 {
            // The screen has 60 frames in a second, and the browser is not quite steady.
            let early = Duration::from_micros(if frame % 2 == 0 { 0 } else { 700 });
            let now = start + (Duration::from_secs(1) * frame / 60).saturating_sub(early);
            if !pace.is_too_early(now) {
                pace.plan(now, 60);
                shown += 1;
            }
        }
        assert_eq!(shown, 60);
    }
}
