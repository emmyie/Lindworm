//! How long the rules of a run took, tick by tick.

use std::fmt::Write;
use std::ops::Range;

use lindworm_link::RuleTimes;
use lindworm_world::TICKS_PER_SECOND;

/// Nanoseconds in a millisecond.
const MILLI: f32 = 1e6;
/// In milliseconds. With more, a game falls behind.
const LONGEST_TICK: f32 = 1000.0 / TICKS_PER_SECOND as f32;
/// How many rules an AI hears about.
const MOST_TOLD: usize = 8;

/// The times of a run. They are not the same when it is repeated, and nothing in the game
/// knows them.
#[derive(Default)]
pub struct Speed {
    /// The names of the rules, in their order.
    rules: Vec<String>,
    /// One for each tick from the first on. It is empty if nobody measured it.
    ticks: Vec<RuleTimes>,
    /// Of each rule over all ticks, so that a long run does not have to be added up in every
    /// frame.
    all: Vec<Sum>,
}

/// What a rule took in many ticks.
#[derive(Clone, Copy, Default)]
struct Sum {
    time: u64,
    worst: u32,
    /// The first one that took this long.
    worst_tick: u32,
    ticks: u32,
}

/// The same for people, in milliseconds.
#[derive(Clone, PartialEq, Debug)]
pub struct RuleSpeed {
    /// Its place in the order of the rules.
    pub rule: usize,
    pub name: String,
    pub average: f32,
    pub worst: f32,
    pub worst_tick: u32,
}

impl Speed {
    pub fn new(rules: Vec<String>) -> Speed {
        Speed { rules, ..Speed::default() }
    }

    /// Forgets everything after this tick.
    pub fn cut(&mut self, tick: u32) {
        if (tick as usize) < self.ticks.len() {
            let mut ticks = std::mem::take(&mut self.ticks);
            ticks.truncate(tick as usize);
            self.replace(ticks);
        }
    }

    /// Puts other times in place of all, as after a repetition.
    pub fn replace(&mut self, ticks: Vec<RuleTimes>) {
        (self.ticks, self.all) = (Vec::new(), Vec::new());
        for (times, tick) in ticks.into_iter().zip(1..) {
            self.add(tick, times);
        }
    }

    /// Notes what a tick took, which is the one after the last or has been cut off.
    pub fn add(&mut self, tick: u32, times: RuleTimes) {
        let Some(before) = tick.checked_sub(1) else { return };
        self.cut(before);
        self.ticks.resize(before as usize, Vec::new());
        self.all.resize(self.rules.len(), Sum::default());
        for (sum, time) in self.all.iter_mut().zip(&times) {
            sum.add(tick, *time);
        }
        self.ticks.push(times);
    }

    /// The same for the tick after the last one.
    pub fn push(&mut self, times: RuleTimes) {
        self.add(self.ticks.len() as u32 + 1, times);
    }

    /// For the AI tools.
    pub fn tell(&self) -> String {
        let Some((average, tick, worst)) = self.total_of_last(u32::MAX) else {
            return "No tick was measured.".to_owned();
        };
        let mut text = format!(
            "The rules took {average:.3} ms per tick, and at worst {worst:.3} ms in tick {tick}. \
             The game runs smoothly up to {LONGEST_TICK:.1} ms. The slowest rules:"
        );
        for rule in self.of_rules().iter().take(MOST_TOLD) {
            let RuleSpeed { name, average, worst, worst_tick, .. } = rule;
            let _ = write!(
                text,
                "\n  {name}: {average:.3} ms, and at worst {worst:.3} ms in tick {worst_tick}"
            );
        }
        text
    }

    /// What one rule took in a tick, or all of them, in milliseconds.
    pub fn at(&self, tick: u32, rule: Option<usize>) -> Option<f32> {
        let times = self.ticks.get(tick.checked_sub(1)? as usize)?;
        match rule {
            Some(rule) => times.get(rule).map(|time| *time as f32 / MILLI),
            None if times.is_empty() => None,
            None => Some(total(times) as f32 / MILLI),
        }
    }

    /// The slowest of some ticks with its time.
    pub fn slowest_in(&self, ticks: Range<u32>, rule: Option<usize>) -> Option<(u32, f32)> {
        let known = ticks.start..ticks.end.min(self.ticks.len() as u32 + 1);
        let times = known.filter_map(|tick| Some((tick, self.at(tick, rule)?)));
        times.max_by(|one, other| one.1.total_cmp(&other.1))
    }

    /// Of the whole run. The slowest rules come first.
    pub fn of_rules(&self) -> Vec<RuleSpeed> {
        self.read(&self.all)
    }

    /// Only of the last ticks, and so many of them.
    pub fn of_last(&self, count: u32) -> Vec<RuleSpeed> {
        let mut all = vec![Sum::default(); self.rules.len()];
        for tick in self.last(count) {
            for (sum, time) in all.iter_mut().zip(&self.ticks[tick as usize - 1]) {
                sum.add(tick, *time);
            }
        }
        self.read(&all)
    }

    /// The average of all rules together over the last ticks, and the tick that took the
    /// longest with its time.
    pub fn total_of_last(&self, count: u32) -> Option<(f32, u32, f32)> {
        let (tick, worst) = self.slowest_in(self.last(count), None)?;
        let times = self.last(count).filter_map(|tick| self.at(tick, None));
        let (sum, ticks) = times.fold((0.0, 0), |(sum, ticks), time| (sum + time, ticks + 1));
        Some((sum / ticks as f32, tick, worst))
    }

    fn last(&self, count: u32) -> Range<u32> {
        let end = self.ticks.len() as u32;
        end.saturating_sub(count) + 1..end + 1
    }

    fn read(&self, all: &[Sum]) -> Vec<RuleSpeed> {
        let read = |(rule, (name, sum)): (usize, (&String, &Sum))| RuleSpeed {
            rule,
            name: name.clone(),
            average: sum.time as f32 / sum.ticks.max(1) as f32 / MILLI,
            worst: sum.worst as f32 / MILLI,
            worst_tick: sum.worst_tick,
        };
        let mut rules: Vec<RuleSpeed> = self.rules.iter().zip(all).enumerate().map(read).collect();
        rules.sort_by(|one, other| other.average.total_cmp(&one.average));
        rules
    }
}

impl Sum {
    fn add(&mut self, tick: u32, time: u32) {
        self.time += u64::from(time);
        self.ticks += 1;
        if time > self.worst {
            (self.worst, self.worst_tick) = (time, tick);
        }
    }
}

fn total(times: &[u32]) -> u64 {
    times.iter().map(|time| u64::from(*time)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speed() -> Speed {
        let mut speed = Speed::new(vec!["walk".to_owned(), "fall".to_owned()]);
        for (tick, times) in [(1, [1, 2]), (2, [5, 2]), (3, [0, 5])] {
            speed.add(tick, times.map(|time| time * 1_000_000).to_vec());
        }
        speed
    }

    fn rule(rule: usize, name: &str, average: f32, worst: f32, worst_tick: u32) -> RuleSpeed {
        RuleSpeed { rule, name: name.to_owned(), average, worst, worst_tick }
    }

    #[test]
    fn slow_rules_come_first_with_their_worst_tick() {
        let speed = speed();
        assert_eq!(speed.of_rules(), [rule(1, "fall", 3.0, 5.0, 3), rule(0, "walk", 2.0, 5.0, 2)]);
        assert_eq!(speed.of_last(2)[0], rule(1, "fall", 3.5, 5.0, 3));
        assert_eq!(speed.total_of_last(3), Some((5.0, 2, 7.0)));
        assert_eq!([speed.at(2, None), speed.at(2, Some(1))], [Some(7.0), Some(2.0)]);
        assert_eq!([speed.at(0, None), speed.at(4, None), speed.at(1, Some(2))], [None; 3]);
    }

    #[test]
    fn what_is_cut_off_no_longer_counts() {
        let mut speed = speed();
        speed.cut(1);
        assert_eq!(speed.of_rules(), [rule(1, "fall", 2.0, 2.0, 1), rule(0, "walk", 1.0, 1.0, 1)]);
        // One that nobody measured, and then another way to go on.
        speed.add(3, vec![4_000_000, 0]);
        assert_eq!([speed.at(2, None), speed.at(3, None)], [None, Some(4.0)]);
        assert_eq!(speed.of_rules()[0], rule(0, "walk", 2.5, 4.0, 3));
        assert_eq!(speed.total_of_last(9), Some((3.5, 3, 4.0)));
        speed.push(vec![0, 6_000_000]);
        assert_eq!(speed.at(4, None), Some(6.0));
        assert!(speed.tell().contains("at worst 6.000 ms in tick 4"), "{}", speed.tell());
        speed.replace(Vec::new());
        assert_eq!((speed.of_rules(), speed.total_of_last(9)), (Vec::new(), None));
    }
}
