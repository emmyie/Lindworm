//! The best results so far. They stay when the game is closed.

use std::fmt::Display;

use lindworm::Saved;
use lindworm::prelude::*;

use crate::{World, game};

/// In ticks. Only a game that is won has a time that counts.
const TIME: &str = "best_time";
const KILLS: &str = "most_kills";

/// Keeps what is better than ever before, and says so in the text `record`.
pub fn keep(world: &mut World, record: Option<EntityId>) {
    let (time, kills) = (game::time(world), game::kills(world));
    let has_won = game::health(world) > 0;
    let is_quickest = has_won && world.saved.get(TIME).is_none_or(|best: i32| time < best);
    let has_most = kills > world.saved.get(KILLS).unwrap_or(0);
    if is_quickest {
        world.saved.set(TIME, time);
    }
    if has_most {
        world.saved.set(KILLS, kills);
    }
    let words = match (is_quickest, has_most) {
        (true, _) => "New best time!",
        (false, true) => "Most kills so far!",
        (false, false) => "",
    };
    if let Some(text) = record.and_then(|record| world.text.get_mut(record)) {
        text.say(words);
    }
}

/// Shows the best results, such as `Best time 2:31.4    Most kills 141`. Nothing before
/// the first game.
pub fn show(saved: &Saved, text: &mut Text) {
    let time = saved.get(TIME).map(clock);
    let kills = saved.get::<i32>(KILLS);
    match (time, kills) {
        (Some(time), Some(kills)) => {
            let values: [(&str, &dyn Display); 2] = [("time", &time), ("kills", &kills)];
            let words = "Best time {#ffe08a}{time}{#}    Most kills {#ffe08a}{kills}{#}";
            text.say_with(words, &values);
        }
        (Some(time), None) => text.say_with("Best time {#ffe08a}{time}{#}", &[("time", &time)]),
        (None, Some(kills)) => {
            text.say_with("Most kills {#ffe08a}{kills}{#}", &[("kills", &kills)]);
        }
        (None, None) => text.say(""),
    }
}

/// Minutes, seconds and tenths of a number of ticks, such as `2:31.4`.
pub fn clock(ticks: i32) -> String {
    let tenths = ticks / (TICKS_PER_SECOND as i32 / 10);
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_has_minutes_and_tenths() {
        let clocks = [0, 59, 60, 3_599, 3_600, 9_084].map(clock);
        assert_eq!(clocks, ["0:00.0", "0:00.9", "0:01.0", "0:59.9", "1:00.0", "2:31.4"]);
    }
}
