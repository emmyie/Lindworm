//! Everything this game is made of. The editor adds new components here.

mod bots;
mod bullet;
mod chaser;
mod display;
mod effects;
mod player;
#[cfg(test)]
mod tests;
mod waves;

lindworm::project! {
    components {
        player: player::Player,
        bullet: bullet::Bullet,
        chaser: chaser::Chaser,
        waves: waves::Waves,
        gate: waves::Gate,
        spark: effects::Spark,
        shake: effects::Shake,
        heart: display::Heart,
        counter: display::Counter,
        ending: display::Ending,
    }
    // They run one after the other, 60 times per second.
    systems {
        player::walk,
        player::shoot,
        waves::update,
        chaser::update,
        lindworm::physics,
        bullet::update,
        player::get_hurt,
        effects::fade_sparks,
        effects::shake,
        display::show_health,
        display::count,
        display::end,
    }
    bots {
        bots::careful,
    }
}

fn main() -> std::io::Result<()> {
    lindworm::run!(World, "../scenes/main.scene")
}
