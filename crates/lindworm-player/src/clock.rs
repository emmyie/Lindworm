//! Says when the ticks of the rules are due, and when each one has to begin, so that it is done
//! in time.

use std::mem;
use std::time::Duration;

use lindworm_world::TICKS_PER_SECOND;

/// After a pause longer than this, the game slows down instead of racing to
/// catch up.
pub const LONGEST_CATCH_UP: Duration = Duration::from_millis(100);
/// How long one tick of the rules lasts.
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// How long the ticks of one frame may take in a game that is too slow. It is three ticks,
/// because a screen that waits for its refresh makes each frame a little longer than its
/// work, and fewer ticks then have to share that. With two, such a game could run a third
/// slower than without a limit. With four, it would show fewer pictures.
const SLOW_FRAME: Duration = TICK.saturating_mul(3);
/// Frames that take this long by themselves cannot keep up with one tick in each.
const LONG_FRAME: Duration = Duration::from_micros(12_500);
/// A tick that takes this long at most is quick enough to be waited for.
const QUICK: Duration = Duration::from_nanos(TICK.as_nanos() as u64 / 4);
/// How much earlier a tick begins than it seems to need.
const SPARE: Duration = Duration::from_millis(1);

/// A tick that was taken over.
pub(crate) struct Ended {
    /// How long the tick took.
    pub(crate) took: Duration,
    /// How long the frame stood still for it.
    pub(crate) waited: Duration,
}

/// Who does the ticks.
pub(crate) trait Ticking {
    /// Whether a tick is done somewhere else, while pictures are drawn.
    fn is_done_elsewhere(&self) -> bool;

    /// Begins a tick with what is held now. Nothing if one is under way already.
    fn begin(&mut self);

    /// Takes over the tick that is under way. Without `waits`, only one that is done.
    fn end(&mut self, waits: bool) -> Option<Ended>;
}

#[derive(Default)]
pub(crate) struct Clock {
    /// Time that has passed but was not played yet.
    due: Duration,
    /// How long the ticks of this frame took.
    spent: Duration,
    /// How many of the last ticks in a row took longer than they last, up to two.
    slow: u8,
    /// About the longest that one of the last ticks took.
    takes: Duration,
    /// How long the last frame stood still for its ticks.
    waited: Duration,
}

impl Clock {
    /// Plays a frame's worth of the game. The frame comes this long after the last one.
    /// `vsync` is whether the game waits for the screen.
    pub(crate) fn run(
        &mut self,
        elapsed: Duration,
        fps_cap: u32,
        vsync: bool,
        game: &mut impl Ticking,
    ) {
        self.due = (self.due + elapsed).min(longest_catch_up(fps_cap));
        self.spent = Duration::ZERO;
        // How long this frame would have been without standing still. A frame that waited
        // must not look like a long one, or the next one would wait too, and so on.
        let own = elapsed.saturating_sub(mem::take(&mut self.waited)).max(frame_gap(fps_cap));
        // Where the game waits for the screen and frames are long, there is time to spare for
        // a quick tick: begun when it is due and waited for, it reads the keys late. Without
        // another thread, there is nothing to draw while a tick runs.
        let is_in_step =
            !game.is_done_elsewhere() || vsync && elapsed >= LONG_FRAME && self.takes <= QUICK;
        while self.due >= TICK {
            game.begin();
            // Otherwise drawing only waits where frames are so long that the next one would owe
            // two ticks, and never for ticks that take longer than they last. Short frames
            // catch up by themselves, with one tick in each.
            let is_behind = own >= LONG_FRAME && self.due + own >= TICK * 2;
            let waits = is_in_step || self.slow < 2 && is_behind;
            let Some(Ended { took, waited }) = game.end(waits) else { break };
            self.waited += waited;
            self.due -= TICK;
            self.takes = took.max(self.takes.mul_f32(0.98));
            if self.gives_up(took, fps_cap, waits) {
                break;
            }
        }
        if is_in_step {
            return;
        }
        // The next one begins in the last frame that leaves enough time for it.
        let takes = self.takes + SPARE;
        let early = if takes <= elapsed { elapsed } else { takes + elapsed };
        if self.due + early >= TICK {
            game.begin();
        }
    }

    /// How long the last frame stood still for its ticks.
    pub(crate) fn waited(&self) -> Duration {
        self.waited
    }

    /// Asked after each tick with the time that it took. If it says yes, the frame has
    /// to be shown now, and the rest of what is due is never played.
    ///
    /// Ticks that take longer than they last can never be caught up with, and trying to
    /// would only show a few pictures a second. One slow tick says nothing about that, so
    /// it takes two in a row. And if the game wants long frames, ticks may fill them.
    fn gives_up(&mut self, took: Duration, fps_cap: u32, waits: bool) -> bool {
        self.spent += took;
        self.slow = if took > TICK { (self.slow + 1).min(2) } else { 0 };
        // A frame that did not wait for its ticks has lost no time to them.
        let is_long = !waits || self.spent >= frame_gap(fps_cap).max(SLOW_FRAME);
        let gives_up = self.slow == 2 && is_long;
        if gives_up {
            self.due = self.due.min(TICK);
        }
        gives_up
    }

    /// How far the picture is from the tick before the last one to the last one.
    pub(crate) fn part(&self) -> f32 {
        (self.due.as_secs_f32() / TICK.as_secs_f32()).min(1.0)
    }
}

/// How much time a frame may catch up on. If the game wants long frames, those are not a
/// computer that is too slow, and the rules have to keep their speed.
fn longest_catch_up(fps_cap: u32) -> Duration {
    LONGEST_CATCH_UP + frame_gap(fps_cap)
}

/// The time from one frame to the next that the game asks for, or nothing without a cap.
fn frame_gap(fps_cap: u32) -> Duration {
    Duration::from_secs(1).checked_div(fps_cap).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_cap_does_not_slow_the_rules_down() {
        for cap in [1, 5, 10, 30] {
            let gap = Duration::from_secs(1) / cap;
            assert!(longest_catch_up(cap) >= gap + LONGEST_CATCH_UP, "{cap}");
        }
        assert_eq!(longest_catch_up(0), LONGEST_CATCH_UP);
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// A screen, and what a game that runs on it needs.
    #[derive(Clone, Copy, Debug)]
    struct Run {
        /// Pictures that the screen shows in a second.
        screen: u32,
        vsync: bool,
        fps_cap: u32,
        /// How long it takes to draw a picture.
        drawing: Duration,
        /// Whether the window stands still now and then.
        stalls: bool,
    }

    #[derive(PartialEq, Debug)]
    struct Played {
        /// The ticks of each frame, and how far the picture was between two of them.
        frames: Vec<(u32, f32)>,
        ticks_per_second: f64,
        frames_per_second: f64,
    }

    /// Ticks that are done as soon as they begin, or waited for. Every one adds its time to the
    /// frame.
    struct AtOnce<F> {
        took: F,
        may_give_up: bool,
        ticks: u32,
        done: u32,
        work: Duration,
        under_way: Option<Duration>,
    }

    impl<F: Fn(u32) -> Duration> Ticking for AtOnce<F> {
        fn is_done_elsewhere(&self) -> bool {
            false
        }

        fn begin(&mut self) {
            let took = (self.took)(self.ticks);
            self.work += took;
            self.under_way = Some(took);
        }

        fn end(&mut self, _: bool) -> Option<Ended> {
            let took = self.under_way.take()?;
            (self.ticks, self.done) = (self.ticks + 1, self.done + 1);
            // A tick that takes no time is never a reason to give up.
            let took = if self.may_give_up { took } else { Duration::ZERO };
            Some(Ended { took, waited: took })
        }
    }

    /// Ten seconds or more of a game. `took` says how long the tick with a number takes,
    /// and `may_give_up` whether the clock may drop time.
    fn play_frames(run: Run, took: impl Fn(u32) -> Duration, may_give_up: bool) -> Played {
        let Run { screen, vsync, fps_cap, drawing, stalls } = run;
        let mut clock = Clock::default();
        let refresh = Duration::from_secs(1) / screen;
        let (mut elapsed, mut passed) = (refresh, Duration::ZERO);
        let work = Duration::ZERO;
        let mut game = AtOnce { took, may_give_up, ticks: 0, done: 0, work, under_way: None };
        let mut frames = Vec::new();
        for frame in 0..600_u32 {
            (game.done, game.work) = (0, drawing);
            clock.run(elapsed, fps_cap, vsync, &mut game);
            frames.push((game.done, clock.part()));
            // Without a screen to wait for, a frame still takes a moment.
            elapsed = game.work.max(frame_gap(fps_cap)).max(Duration::from_micros(500));
            if vsync {
                // Shown at the next refresh.
                let refreshes = elapsed.as_nanos().div_ceil(refresh.as_nanos()) as u32;
                elapsed = refresh * refreshes;
            }
            if stalls && frame % 97 == 50 {
                elapsed += millis(u64::from(frame) * 3);
            }
            passed += elapsed;
        }
        Played {
            frames,
            ticks_per_second: f64::from(game.ticks) / passed.as_secs_f64(),
            frames_per_second: 600.0 / passed.as_secs_f64(),
        }
    }

    fn screens() -> impl Iterator<Item = Run> {
        [30, 60, 144].into_iter().flat_map(|screen| {
            [true, false].into_iter().flat_map(move |vsync| {
                [0, 2, 5].map(|drawing| Run {
                    screen,
                    vsync,
                    fps_cap: 0,
                    drawing: millis(drawing),
                    stalls: false,
                })
            })
        })
    }

    #[test]
    fn ticks_that_are_fast_enough_run_as_if_there_were_no_limit() {
        let costs = [0, 1_000, 5_000, 12_000, 16_000, TICK.as_micros() as u64];
        for screen in screens() {
            for fps_cap in [0, 10, 30, 60, 144] {
                let run = Run { fps_cap, stalls: true, ..screen };
                for cost in costs.map(Duration::from_micros) {
                    let play = |may| play_frames(run, |_| cost, may);
                    assert_eq!(play(true), play(false), "{run:?}, {cost:?}");
                }
                // One slow tick among fast ones, such as one that loads a level.
                let took = |tick| millis(if tick % 41 == 7 { 500 } else { 5 });
                let play = |may| play_frames(run, took, may);
                assert_eq!(play(true), play(false), "{run:?}");
            }
        }
    }

    #[test]
    fn a_long_stall_is_made_up_as_far_as_ever() {
        let took = |_| millis(1);
        let work = Duration::ZERO;
        let mut game = AtOnce { took, may_give_up: true, ticks: 0, done: 0, work, under_way: None };
        Clock::default().run(millis(5000), 0, true, &mut game);
        assert_eq!(game.ticks, 6);
    }

    /// Against a clock without a limit. A screen that waits for its refresh costs a slow
    /// game some of its ticks, but never more than a sixth.
    #[test]
    fn ticks_that_are_too_slow_show_more_pictures_and_lose_little() {
        for run in screens() {
            for cost in [17, 18, 20, 25, 30, 40, 60] {
                let [now, before] =
                    [true, false].map(|may| play_frames(run, |_| millis(cost), may));
                let ticks = now.ticks_per_second / before.ticks_per_second;
                assert!(ticks > 0.83, "{run:?}, {cost} ms: {ticks} of the ticks");
                let pictures = now.frames_per_second / before.frames_per_second;
                assert!(pictures > 0.999, "{run:?}, {cost} ms: {pictures} of the pictures");
            }
        }
    }

    #[test]
    fn a_frame_of_a_slow_game_gets_the_time_of_three_ticks() {
        let screen = Run { fps_cap: 0, screen: 60, vsync: true, drawing: millis(2), stalls: true };
        for (cost, ticks) in [(17, 3), (20, 3), (30, 2), (40, 2), (60, 1)] {
            let frames = play_frames(screen, |_| millis(cost), true).frames;
            assert!(frames[10..].iter().all(|&frame| frame == (ticks, 1.0)), "{cost} ms");
        }
        // Where the game asks for long frames, ticks fill them.
        for (fps_cap, ticks) in [(60, 2), (30, 2), (10, 4)] {
            let frames = play_frames(Run { fps_cap, ..screen }, |_| millis(28), true).frames;
            assert!(frames[10..].iter().all(|&frame| frame == (ticks, 1.0)), "cap {fps_cap}");
        }
    }

    #[test]
    fn a_game_that_is_fast_again_runs_as_before() {
        let screen = Run { fps_cap: 0, screen: 60, vsync: true, drawing: millis(2), stalls: true };
        let took = |tick| millis(if tick < 100 { 30 } else { 5 });
        let frames = play_frames(screen, took, true).frames;
        // Once nothing is left over, there is one tick for each frame.
        assert!(frames[110..140].iter().all(|frame| frame.0 == 1), "{:?}", &frames[95..115]);
    }

    /// Ticks that are done somewhere else, on a screen that waits for its refresh.
    struct Elsewhere<F> {
        took: F,
        now: Duration,
        ticks: u32,
        /// When the one that is under way is done, and how long it takes.
        under_way: Option<(Duration, Duration)>,
        /// How long frames waited for ticks, together.
        waited: Duration,
        /// When each tick began and when it was taken over.
        began: Vec<Duration>,
        taken: Vec<Duration>,
    }

    impl<F: Fn(u32) -> Duration> Ticking for Elsewhere<F> {
        fn is_done_elsewhere(&self) -> bool {
            true
        }

        fn begin(&mut self) {
            if self.under_way.is_none() {
                let took = (self.took)(self.ticks);
                self.under_way = Some((self.now + took, took));
                self.began.push(self.now);
            }
        }

        fn end(&mut self, waits: bool) -> Option<Ended> {
            let (done, took) = self.under_way?;
            if done > self.now && !waits {
                return None;
            }
            let waited = done.saturating_sub(self.now);
            self.waited += waited;
            self.now = self.now.max(done);
            self.under_way = None;
            self.ticks += 1;
            self.taken.push(self.now);
            Some(Ended { took, waited })
        }
    }

    /// Ten seconds of a game on a screen with so many pictures a second, whose ticks are done
    /// somewhere else.
    fn play_elsewhere<F: Fn(u32) -> Duration>(screen: u32, took: F) -> Elsewhere<F> {
        play_while_painting(screen, Duration::ZERO, took).0
    }

    /// The same, with so much to do for every picture besides. A picture that is not done in
    /// time is shown at a later refresh, and the next frame comes so much later. Also says how
    /// long the frames were, after the first second.
    fn play_while_painting<F: Fn(u32) -> Duration>(
        screen: u32,
        painting: Duration,
        took: F,
    ) -> (Elsewhere<F>, Vec<Duration>) {
        let refresh = Duration::from_secs(1) / screen;
        let mut clock = Clock::default();
        let none = Duration::ZERO;
        let (began, taken) = (Vec::new(), Vec::new());
        let mut game =
            Elsewhere { took, now: none, ticks: 0, under_way: None, waited: none, began, taken };
        let (mut start, mut elapsed, mut frames) = (refresh, refresh, Vec::new());
        while start < Duration::from_secs(10) {
            game.now = start;
            clock.run(elapsed, 0, true, &mut game);
            let done = game.now + painting - start;
            elapsed = refresh * done.as_nanos().div_ceil(refresh.as_nanos()).max(1) as u32;
            start += elapsed;
            if start > Duration::from_secs(1) {
                frames.push(elapsed);
            }
        }
        (game, frames)
    }

    /// How long after its time each tick was taken over, at most, without the first ones.
    fn latest(taken: &[Duration]) -> Duration {
        let late = taken.iter().zip(1..).skip(30);
        late.map(|(&at, tick)| at.saturating_sub(TICK * tick)).max().unwrap_or_default()
    }

    #[test]
    fn a_fast_screen_never_waits_and_shows_every_tick_in_time() {
        for screen in [120, 144, 240, 500] {
            for cost in [1, 3, 7, 12] {
                let game = play_elsewhere(screen, |_| millis(cost));
                let frame = Duration::from_secs(1) / screen;
                assert!((598..=600).contains(&game.ticks), "{screen}, {cost}: {}", game.ticks);
                assert_eq!(game.waited, Duration::ZERO, "{screen} pictures, {cost} ms");
                // At the first frame that comes after its time, as if it took no time at all.
                assert!(
                    latest(&game.taken) <= frame,
                    "{screen}, {cost}: {:?}",
                    latest(&game.taken)
                );
                // And no earlier than it has to, so that keys are read late.
                let ahead = game.taken.iter().zip(&game.began).skip(30);
                let ahead = ahead.map(|(&taken, &began)| taken - began).max().unwrap();
                assert!(ahead <= millis(cost) + frame * 2 + SPARE, "{screen}, {cost}: {ahead:?}");
            }
        }
    }

    #[test]
    fn ticks_that_are_too_slow_do_not_hold_up_a_fast_screen() {
        for cost in [20, 25, 40, 90] {
            let game = play_elsewhere(240, |_| millis(cost));
            assert_eq!(game.waited, Duration::ZERO, "{cost} ms");
            // One after the other, with a frame at most between them.
            let most = 10_000 / cost as u32;
            assert!(game.ticks >= most * 4 / 5, "{cost} ms: {} of {most}", game.ticks);
        }
    }

    #[test]
    fn a_game_that_was_too_slow_does_not_race_once_it_is_fast_again() {
        let game = play_elsewhere(240, |tick| millis(if tick < 50 { 40 } else { 3 }));
        let fast = &game.taken[52..];
        let closest = fast.windows(2).map(|pair| pair[1] - pair[0]).min().unwrap();
        assert!(closest >= TICK / 2, "{closest:?} between two ticks");
    }

    /// Waiting for a tick makes a frame long, and a long frame must not be a reason to wait
    /// for the next one too.
    #[test]
    fn a_frame_that_waited_does_not_make_the_next_one_wait() {
        for (painting, cost) in [(2, 53), (15, 53), (10, 12), (14, 30), (13, 9)] {
            let (game, frames) = play_while_painting(240, millis(painting), |_| millis(cost));
            let average = frames.iter().sum::<Duration>() / frames.len() as u32;
            let refresh = Duration::from_secs(1) / 240;
            // No longer than the painting takes, rounded up to a refresh.
            let most = millis(painting) + refresh;
            assert!(average <= most, "{painting} ms, ticks of {cost} ms: {average:?} a frame");
            if cost <= 12 {
                assert!(game.ticks >= 590, "{painting} ms, {cost} ms: {} ticks", game.ticks);
            }
        }
    }

    #[test]
    fn a_slow_screen_keeps_the_speed_of_the_game() {
        for screen in [20, 30, 50, 60] {
            for cost in [2, 8, 12] {
                let game = play_elsewhere(screen, |_| millis(cost));
                assert!(game.ticks >= 590, "{screen}, {cost} ms: {} ticks", game.ticks);
            }
        }
    }

    #[test]
    fn one_slow_tick_is_made_up_without_waiting() {
        let game = play_elsewhere(240, |tick| millis(if tick == 100 { 90 } else { 3 }));
        assert_eq!(game.waited, Duration::ZERO);
        assert!((598..=600).contains(&game.ticks), "{}", game.ticks);
    }

    #[test]
    fn a_slow_screen_reads_keys_as_late_as_it_can() {
        for screen in [30, 60, 75] {
            let game = play_elsewhere(screen, |_| millis(3));
            let frame = Duration::from_secs(1) / screen;
            // Nothing is begun before its time.
            let early = game.began.iter().zip(1..).filter(|&(&at, tick)| at < TICK * tick);
            assert_eq!(early.count(), 0, "{screen}");
            assert!(latest(&game.taken) <= frame + millis(3), "{screen}");
        }
    }
}
