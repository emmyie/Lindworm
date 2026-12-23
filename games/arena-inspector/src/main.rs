use std::process::ExitCode;

use arena::{Arena, BULLET_RADIUS, ENEMY_RADIUS, Outcome, PLAYER_RADIUS};
use arena_app::ArenaView;
use lindworm_app::{Color, to_f32, to_point};
use lindworm_inspector::{Event, Inspect, Thing, run};

const USAGE: &str = "\
arena-inspector             play a new game, and press Tab to freeze it
arena-inspector <replay>    look at a recording";

struct ArenaInspector;

impl Inspect for ArenaInspector {
    type View = ArenaView;

    fn things(game: &Arena) -> Vec<Thing<'_>> {
        let bullets = game.bullets.iter().map(|(id, bullet)| Thing {
            name: format!("bullet {id:?}"),
            position: to_point(bullet.position),
            radius: to_f32(BULLET_RADIUS),
            state: bullet,
        });
        let enemies = game.enemies.iter().map(|(id, enemy)| Thing {
            name: format!("enemy {id:?}"),
            position: to_point(enemy.position),
            radius: to_f32(ENEMY_RADIUS),
            state: enemy,
        });
        let player = Thing {
            name: "player".to_owned(),
            position: to_point(game.player.position),
            radius: to_f32(PLAYER_RADIUS),
            state: &game.player,
        };
        bullets.chain(enemies).chain([player]).collect()
    }

    fn events(before: &Arena, after: &Arena) -> Vec<Event> {
        let mut events = Vec::new();
        let mut add = |happened: bool, text: String, color: u32| {
            if happened {
                events.push(Event { text, color: Color::hex(color) });
            }
        };
        let wave = after.waves.number;
        add(wave > before.waves.number, format!("WAVE {wave}"), 0x8a93a8);
        add(after.kills > before.kills, format!("KILL {}", after.kills), 0x6fae78);
        let health = after.player.health;
        add(health < before.player.health, format!("HIT, {health} LEFT"), 0xff5d5d);
        let decided = after.outcome != before.outcome;
        add(decided && after.outcome == Outcome::Won, "WON".to_owned(), 0x9be88f);
        add(decided && after.outcome == Outcome::Lost, "DIED".to_owned(), 0xff5d5d);
        events
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match &args[..] {
        [] => run::<ArenaInspector>(None),
        [replay] if !replay.starts_with('-') => run::<ArenaInspector>(Some(replay)),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}
