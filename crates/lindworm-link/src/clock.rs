//! Measures the rules. Only here, because rules must never know what time it is.

use std::time::{Duration, Instant};

use crate::RuleTimes;

/// Gets told when each rule starts, and when the last one is done.
#[derive(Default)]
pub struct RuleClock {
    /// When the rule began that runs now.
    began: Option<Instant>,
    times: RuleTimes,
    /// When the last one was done.
    done: Option<Instant>,
}

impl RuleClock {
    /// See `watch` of [`History::push_or_break`](lindworm_run::History::push_or_break).
    pub fn next(&mut self, rule: Option<&'static str>) {
        let now = Instant::now();
        if let Some(began) = self.began.take() {
            self.times.push(nanos(now - began));
        }
        match rule {
            Some(_) => self.began = Some(now),
            None => self.done = Some(now),
        }
    }

    /// Of all rules, and of what came after them until now.
    pub fn stop(self) -> (RuleTimes, u32) {
        (self.times, self.done.map_or(0, |done| nanos(done.elapsed())))
    }
}

/// What does not fit is shown as the longest time that does.
pub fn nanos(time: Duration) -> u32 {
    time.as_nanos().try_into().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::thread::sleep;

    use super::*;

    #[test]
    fn each_rule_has_its_own_time() {
        let mut clock = RuleClock::default();
        let long = Duration::from_millis(30);
        clock.next(Some("quick"));
        clock.next(Some("slow"));
        sleep(long);
        clock.next(Some("also quick"));
        clock.next(None);
        sleep(long);
        let (times, after) = clock.stop();
        let [quick, slow, also_quick] = times[..] else { panic!("{times:?}") };
        let long = nanos(long);
        assert!(slow >= long && after >= long, "{times:?} and {after}");
        assert!(quick < slow && also_quick < slow, "{times:?}");
        assert_eq!(nanos(Duration::from_secs(100)), u32::MAX);
    }
}
