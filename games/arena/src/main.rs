//! Everything this game is made of. The editor adds new components here.
//!
//! What can be seen is in `scenes`. `main` stays for the whole game, with the camera
//! and [`game::Game`]. One level at a time is open inside of it: `title`, `arena1` to
//! `arena3`, and `ending`. `pause` and `settings` lie over a level. The floor and the
//! walls of a level are one map, painted with `pictures/tiles.png`. The pieces of all of
//! them are in `scenes/parts`. Something is a scene of its own if it is placed more than
//! once, added by rules, or opened as a level.

mod best;
mod bots;
mod bullet;
mod chaser;
mod checks;
mod counter;
mod ending;
mod game;
mod gate;
mod guide;
mod heart;
mod hud;
mod menu;
mod player;
mod portal;
mod room;
mod settings;
mod swarm;
#[cfg(test)]
mod tests;
mod title;
mod waves;
mod words;

lindworm::project! {
    components {
        game: game::Game,
        title: title::Title,
        player: player::Player,
        bullet: bullet::Bullet,
        chaser: chaser::Chaser,
        waves: waves::Waves,
        gate: gate::Gate,
        portal: portal::Portal,
        guide: guide::Guide,
        speech: guide::Speech,
        room: room::Room,
        hud: hud::Hud,
        heart: heart::Heart,
        counter: counter::Counter,
        ending: ending::Ending,
    }
    tables {
        swarms: swarm::Swarm,
    }
    // These also run while the game is paused, before all others.
    always {
        menu::update,
        menu::show_pointer,
        game::let_others_join,
    }
    // They run one after the other, 60 times per second.
    systems {
        game::open_first_level,
        title::count_players,
        game::count_time,
        hud::update,
        player::come_and_go,
        player::walk,
        player::aim,
        player::shoot,
        waves::update,
        chaser::update,
        lindworm::physics,
        bullet::update,
        player::get_hurt,
        portal::update,
        guide::update,
        room::follow,
        heart::update,
        counter::update,
        ending::update,
    }
    bots {
        bots::careful,
        bots::together,
    }
    checks {
        checks::everyone_is_on_the_floor,
    }
}

fn main() -> std::io::Result<()> {
    lindworm::run!(World, "../scenes/main.scene")
}
