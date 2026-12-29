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

/// Takes the noise out of the time between frames.
///
/// A screen shows its pictures in even steps, but a program wakes up a little sooner or later
/// each time. Whatever moves by the measured time then trembles. So a time that is close to
/// whole steps of the screen becomes just that, and what is missing is made up for little by
/// little. Nothing gets lost: over many frames, the sum stays that of the clock.
#[derive(Default)]
pub struct Steady {
    /// How much more time passed than was told, in seconds. Below 0, it is less.
    owed: f64,
}

impl Steady {
    /// How far from whole steps a frame may be, as a part of a step. One that is further away
    /// is really late, or its screen has no even steps.
    const CLOSE: f64 = 1.0 / 8.0;
    /// How much of what is missing each frame makes up for.
    const MADE_UP: f64 = 1.0 / 8.0;

    /// `refresh` is how long the screen shows a picture, if that is known.
    pub fn smooth(&mut self, elapsed: Duration, refresh: Option<Duration>) -> Duration {
        let time = elapsed.as_secs_f64() + self.owed;
        let step = refresh.unwrap_or_default().as_secs_f64();
        if step == 0.0 {
            // No screen with even steps is known, so nothing is made even, but what was
            // owed is paid out, so that no time is lost.
            self.owed = 0.0;
            return Duration::try_from_secs_f64(time.max(0.0)).unwrap_or(elapsed);
        }
        let even = step * (time / step).round().max(1.0);
        self.owed = time - even;
        // Without a step, nothing is close.
        let told = if self.owed.abs() <= step * Steady::CLOSE {
            even + self.owed * Steady::MADE_UP
        } else {
            time.max(0.0)
        };
        self.owed = if told.is_finite() { time - told } else { 0.0 };
        Duration::try_from_secs_f64(told).unwrap_or(elapsed)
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

    /// Frames that come `noise` too soon or too late in turn, in an uneven order.
    fn told(steady: &mut Steady, step: f64, noise: f64, refresh: Option<f64>) -> Vec<f64> {
        let late = |frame: u32| match frame * 7 % 5 {
            0 => noise,
            1 => -noise,
            2 => noise / 3.0,
            _ => 0.0,
        };
        let refresh = refresh.map(Duration::from_secs_f64);
        let frames = (1..2000).map(|frame| step + late(frame) - late(frame - 1));
        let frames = frames.map(Duration::from_secs_f64);
        frames.map(|frame| steady.smooth(frame, refresh).as_secs_f64()).collect()
    }

    #[test]
    fn frames_of_a_screen_are_even_although_the_clock_is_not() {
        for rate in [30.0, 60.0, 75.0, 144.0, 240.0] {
            // Screens say 60 when they mean 59.94.
            for real in [rate, rate * 0.999] {
                // With every picture, and with every second one.
                for step in [1.0 / real, 2.0 / real] {
                    let noise = 0.05 / rate;
                    let all = told(&mut Steady::default(), step, noise, Some(1.0 / rate));
                    let settled = &all[200..];
                    let worst = settled.iter().map(|told| (told - step).abs()).fold(0.0, f64::max);
                    assert!(worst < noise / 3.0, "{rate} {real} {step}: {worst} of {noise}");
                    let sum: f64 = all.iter().sum();
                    let missing = (sum - step * all.len() as f64).abs();
                    assert!(missing < 0.2 / rate, "{rate} {real} {step}: {missing}");
                }
            }
        }
    }

    #[test]
    fn a_frame_that_is_really_late_is_told_as_it_was() {
        let millis = |millis: f64| Duration::from_secs_f64(millis / 1000.0);
        let refresh = Some(millis(10.0));
        let mut steady = Steady::default();
        assert_eq!(steady.smooth(millis(10.0), refresh), millis(10.0));
        assert_eq!(steady.smooth(millis(14.0), refresh), millis(14.0));
        assert_eq!(steady.smooth(millis(5000.0), refresh), millis(5000.0));
        // Nobody knows how fast the screen is.
        assert_eq!(steady.smooth(millis(9.7), None), millis(9.7));
        assert_eq!(steady.smooth(millis(0.0), None), Duration::ZERO);
        // One that waits for the program has no even steps, and loses no time either.
        let sum = |frames: &[f64], steady: &mut Steady| -> f64 {
            frames.iter().map(|frame| steady.smooth(millis(*frame), refresh).as_secs_f64()).sum()
        };
        let frames = [13.0, 14.5, 12.0, 16.0, 11.2, 18.9, 13.3];
        let missing = frames.iter().sum::<f64>() / 1000.0 - sum(&frames, &mut Steady::default());
        assert!(missing.abs() < 0.00125, "{missing}");
    }
}
