//! Things that take a while.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table};

use crate::{Animation, Component, FieldValue, Kind, Objects, Particles, TICKS_PER_SECOND};

/// How long the life of particles and of trails can be at most, which is more than nine
/// hours. Beyond it a value looks strange rather than filling the memory. A `Timer` can
/// hold more; this bound is for the lists that grow with the time.
pub(crate) const LONGEST_LIFE: Fx = Fx::int(32_767);
/// The same in ticks, and the most an object with `ahead` goes through when it is made.
pub(crate) const LONGEST: u32 = LONGEST_LIFE.floor() as u32 * TICKS_PER_SECOND;

/// Counts down to zero, such as the time until the next shot.
///
/// ```
/// # use lindworm_world::{Timer, fx};
/// # let is_shooting = true;
/// # let mut reload = Timer::default();
/// // Once in every tick:
/// reload.run();
/// if is_shooting && !reload.is_running() {
///     reload.start(fx!(0.25));
///     // Shoot.
/// }
/// # assert!(reload.is_running());
/// ```
///
/// In the editor, it is a number of seconds. It never gets out of step, because it
/// counts whole ticks.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Timer {
    /// How many are left.
    ticks: u32,
}

impl Timer {
    /// One that is running, for as many ticks as come closest to this. It is at least
    /// one if there is any time at all.
    pub fn of(seconds: Fx) -> Timer {
        let ticks = nearest_ticks_of(seconds);
        Timer { ticks: ticks.max(u32::from(seconds > Fx::ZERO)) }
    }

    /// Runs for this many seconds from now on, whether it was running or not.
    pub fn start(&mut self, seconds: Fx) {
        *self = Timer::of(seconds);
    }

    pub fn stop(&mut self) {
        self.ticks = 0;
    }

    /// Goes on by one tick, so call it once in every tick. Returns whether it ran out
    /// just now. One that is not running does nothing.
    pub fn run(&mut self) -> bool {
        let was_running = self.is_running();
        self.ticks = self.ticks.saturating_sub(1);
        was_running && !self.is_running()
    }

    /// The same for something that happens again and again. It returns `true` once
    /// every so many seconds, for the first time when they have passed.
    pub fn run_every(&mut self, seconds: Fx) -> bool {
        if !self.is_running() {
            self.start(seconds);
        }
        self.run()
    }

    pub fn is_running(&self) -> bool {
        self.ticks > 0
    }

    /// How many seconds are left.
    pub fn left(&self) -> Fx {
        Fx::ratio(self.ticks as i32, TICKS_PER_SECOND as i32)
    }

    /// The same in hundredths, which are enough to tell two ticks apart.
    fn hundredths(&self) -> u32 {
        // In u64, so that even the longest timer that fits in `ticks` cannot overflow:
        // ticks is at most i32::MAX, so this is at most about 3.6G, which fits in u32.
        ((u64::from(self.ticks) * 100 + u64::from(TICKS_PER_SECOND / 2))
            / u64::from(TICKS_PER_SECOND)) as u32
    }
}

/// The seconds that are left. The editor shows this for a hidden field, where the
/// number of ticks would mean little.
impl fmt::Debug for Timer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.is_running() {
            return f.write_str("not running");
        }
        let hundredths = self.hundredths();
        write!(f, "{}.{:02} s", hundredths / 100, hundredths % 100)
    }
}

impl StateHash for Timer {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.ticks.hash_into(hasher);
    }
}

impl FieldValue for Timer {
    const KIND: Kind = Kind::Number;

    fn to_text(&self, _: &Objects) -> String {
        let hundredths = self.hundredths();
        let text = format!("{}.{:02}", hundredths / 100, hundredths % 100);
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }

    fn from_text(text: &str, _: &Objects) -> Option<Timer> {
        Fx::parse(text).map(Timer::of)
    }
}

/// Removes the object by itself, such as a bullet that hits nothing, or a cloud of
/// smoke.
#[derive(Component, Debug)]
pub struct Lifetime {
    /// How long the object is there. Everything inside of it goes as well. With 0, it
    /// goes when its animation is over and the last particle is gone, also of what is
    /// inside.
    #[default(1)]
    #[range(0..=10)]
    pub seconds: Timer,
}

impl Lifetime {
    pub fn of(seconds: Fx) -> Lifetime {
        Lifetime { seconds: Timer::of(seconds) }
    }
}

/// What it takes to remove objects whose time is over.
pub struct Aging<'a> {
    pub objects: &'a mut Objects,
    pub lifetime: &'a mut Table<Lifetime>,
    pub animation: &'a Table<Animation>,
    pub particles: &'a Table<Particles>,
}

/// Runs at the end of every tick. Animations go on after it, so that the last frame
/// is shown for its full time.
pub fn end_lifetimes(world: Aging) {
    let waits = |id: EntityId| world.lifetime.get(id).is_some_and(|it| !it.seconds.is_running());
    // The effects that wait, with whether one of their emitters is over. Every emitter is
    // asked once, because there can be thousands of effects at the same time.
    let mut particles: Vec<(EntityId, bool)> = Vec::new();
    if world.lifetime.iter().any(|(_, lifetime)| !lifetime.seconds.is_running()) {
        for (id, one) in world.particles.iter() {
            let around = core::iter::once(id).chain(world.objects.parents(id));
            particles.extend(around.filter(|id| waits(*id)).map(|id| (id, one.is_over())));
        }
        particles.sort();
    }
    for (id, lifetime) in world.lifetime.iter_mut() {
        let is_over = if lifetime.seconds.is_running() {
            lifetime.seconds.run()
        } else {
            let start = particles.partition_point(|(effect, _)| *effect < id);
            let own = particles[start..].iter().take_while(|(effect, _)| *effect == id);
            let animation = world.animation.get(id).map(Animation::is_over);
            let mut all = animation.into_iter().chain(own.map(|(_, is_over)| *is_over));
            // It waits for the last of them. Without any, there is nothing to wait for.
            all.next().is_some_and(|first| first && all.all(|is_over| is_over))
        };
        if is_over {
            world.objects.remove(id);
        }
    }
}

/// How many whole ticks fit into this time. The most there are still fit in an `i32`, so that
/// they can be turned back into seconds. That is more than a year.
pub(crate) fn ticks_of(seconds: Fx) -> u32 {
    ticks_with(seconds, 0)
}

/// How many ticks come closest to this time.
pub(crate) fn nearest_ticks_of(seconds: Fx) -> u32 {
    ticks_with(seconds, Fx::ONE.raw() / 2)
}

fn ticks_with(seconds: Fx, more: i64) -> u32 {
    let ticks = (seconds.max(Fx::ZERO).raw() * i64::from(TICKS_PER_SECOND) + more) / Fx::ONE.raw();
    ticks.min(i32::MAX.into()) as u32
}

#[cfg(test)]
mod tests {
    use lindworm_sim::fx;

    use super::*;

    #[test]
    fn a_timer_runs_out_once() {
        let mut timer = Timer::of(fx!(0.05));
        assert_eq!([(); 5].map(|()| timer.run()), [false, false, true, false, false]);
        assert!(!timer.is_running());
        assert_eq!(timer.left(), Fx::ZERO);
    }

    #[test]
    fn it_repeats_without_getting_out_of_step() {
        let mut timer = Timer::default();
        let ticks = (1..=600).filter(|_| timer.run_every(fx!(0.1))).count();
        assert_eq!(ticks, 100, "10 seconds");
    }

    #[test]
    fn every_time_is_some_ticks() {
        let ticks = [-3, 0].map(|seconds| Timer::of(Fx::int(seconds)).ticks);
        assert_eq!(ticks, [0, 0]);
        assert_eq!(Timer::of(Fx::from_raw(1)).ticks, 1);
        assert_eq!(Timer::of(fx!(2)).ticks, 120);
        // More than a year.
        assert_eq!(Timer::of(Fx::MAX).ticks, i32::MAX as u32);
        assert!(Timer::of(Fx::MAX).left() > Fx::int(35_000_000));
    }

    #[test]
    fn it_is_shown_as_the_seconds_that_are_left() {
        assert_eq!(format!("{:?}", Timer { ticks: 65 }), "1.08 s");
        assert_eq!(format!("{:?}", Some(Timer { ticks: 120 })), "Some(2.00 s)");
        assert_eq!(format!("{:?}", Timer::default()), "not running");
        // The longest timer there is must not overflow when it is shown.
        let longest = format!("{:?}", Timer { ticks: i32::MAX as u32 });
        assert_eq!(longest, "35791394.12 s");
    }

    #[test]
    fn it_is_the_same_after_it_was_written_down() {
        let objects = Objects::new();
        for ticks in 0..2_000 {
            let text = Timer { ticks }.to_text(&objects);
            assert_eq!(Timer::from_text(&text, &objects), Some(Timer { ticks }), "{text}");
        }
        for text in ["1.5", "0.1", "0.02", "10", "0", "32767"] {
            assert_eq!(Timer::from_text(text, &objects).unwrap().to_text(&objects), text);
        }
    }
}
