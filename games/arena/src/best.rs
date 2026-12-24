//! The best results so far. They stay when the game is closed.

use crate::{World, game};

/// In ticks. Only a game that is won has a time that counts.
const TIME: &str = "best_time";
const KILLS: &str = "most_kills";

/// Keeps what is better than ever before, and returns the words for it.
pub fn keep(world: &mut World) -> &'static str {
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
    match (is_quickest, has_most) {
        (true, _) => "New best time!",
        (false, true) => "Most kills so far!",
        (false, false) => "",
    }
}

/// Such as `Best time 2:31.4   Most kills 141`. Nothing before the first game.
pub fn words(world: &World) -> String {
    let time =
        world.saved.get(TIME).map(|time| format!("Best time {{#ffe08a}}{}{{#}}", clock(time)));
    let kills = world.saved.get::<i32>(KILLS);
    let kills = kills.map(|kills| format!("Most kills {{#ffe08a}}{kills}{{#}}"));
    let words: Vec<String> = time.into_iter().chain(kills).collect();
    words.join("    ")
}

/// Minutes, seconds and tenths of a number of ticks, such as `2:31.4`. A second has 60.
pub fn clock(ticks: i32) -> String {
    let tenths = ticks / 6;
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
