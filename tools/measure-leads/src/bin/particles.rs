//! Lead 1: the picture-side cost of `Flight::new` in `particles.rs`.
//!
//! `dots()` builds a `Flight` for `oldest + 1` ticks, once per emitter per picture.
//! With `ahead = true` the oldest speck is about `life` ticks old, so the work per
//! emitter per picture grows with `life`, while the number of alive dots follows
//! `rate * life`. The configs below separate the two:
//!
//! - `life1-r6` vs `life10-r6`: the literal comparison, life 1s versus 10s at a fixed
//!   low rate (alive dots grow with life).
//! - `life1-r6` vs `life10-r0.6`: rate scaled so the alive count stays the same
//!   (about 6 per emitter), which isolates `Flight::new` from dot generation.
//! - `life10-r6` vs `life10-r0.6`: same `Flight`, different alive counts, which
//!   isolates dot generation.
//! - `off`: the same emitters with `on = false` (no specks, no `Flight`).
//! - `none`: the same objects with no `Particles` component at all.
//!
//! All other `Particles` settings are fixed and printed with every config.

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use lindworm_world::{Camera, Fx, Look, Pad, Particles, Place, Project, Scene, Sim, Vec2, fx};
use measure_leads::counting::Counting;
use measure_leads::Step;

#[global_allocator]
static COUNTING: Counting = Counting;

lindworm_world::project! {
    components {}
    systems { set_up }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    /// `Particles` is there, but `on = false`, so no speck ever comes.
    Off,
    /// The objects have no `Particles` component at all.
    None,
}

#[derive(Clone, Copy)]
struct Config {
    name: &'static str,
    emitters: u32,
    life_seconds: i32,
    rate: Fx,
    mode: Mode,
}

fn configs() -> &'static [Config] {
    static CONFIGS: OnceLock<Vec<Config>> = OnceLock::new();
    CONFIGS.get_or_init(|| {
        let mut all = Vec::new();
        for emitters in [1, 100, 1000] {
            let e = emitters;
            let name = |suffix: &str| Box::leak(format!("e{e}-{suffix}").into_boxed_str()) as &'static str;
            all.push(Config {
                name: name("life1-r6"),
                emitters,
                life_seconds: 1,
                rate: fx!(6),
                mode: Mode::Normal,
            });
            all.push(Config {
                name: name("life10-r6"),
                emitters,
                life_seconds: 10,
                rate: fx!(6),
                mode: Mode::Normal,
            });
            all.push(Config {
                name: name("life10-r0.6"),
                emitters,
                life_seconds: 10,
                rate: Fx::ratio(6, 10),
                mode: Mode::Normal,
            });
            all.push(Config {
                name: name("off"),
                emitters,
                life_seconds: 1,
                rate: fx!(6),
                mode: Mode::Off,
            });
        }
        all.push(Config {
            name: "e1000-none",
            emitters: 1000,
            life_seconds: 1,
            rate: fx!(6),
            mode: Mode::None,
        });
        all
    })
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn current() -> Config {
    configs()[CURRENT.load(Relaxed)]
}

/// Makes the camera and the emitters in the first tick.
fn set_up(world: &mut World) {
    if world.camera.iter().next().is_some() {
        return;
    }
    let cfg = current();
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    let side = (cfg.emitters as f64).sqrt().ceil() as u32;
    // The sight of a camera reaches `height` units above and below its middle.
    let height = Fx::int((side * 2 + 20) as i32);
    world.camera.set(camera, Camera { height, ..Camera::default() });
    let spacing = fx!(1.2);
    for number in 0..cfg.emitters {
        let id = world.objects.add("Emitter");
        let [x, y] = [number % side, number / side].map(|at| at as i32 - side as i32 / 2);
        let at = Vec2::new(Fx::int(x) * spacing, Fx::int(y) * spacing);
        world.place.set(id, Place::at(at));
        if cfg.mode == Mode::None {
            continue;
        }
        let particles = Particles {
            on: cfg.mode == Mode::Normal,
            rate: cfg.rate,
            burst: 0,
            seconds: Fx::ZERO,
            ahead: true,
            life: Fx::int(cfg.life_seconds),
            vary: Fx::ZERO,
            area: Vec2::ZERO,
            speed: Fx::ZERO,
            gravity: Fx::ZERO,
            drag: Fx::ZERO,
            sway: Fx::ZERO,
            swirl: Fx::ZERO,
            pull: Fx::ZERO,
            stretch: Fx::ZERO,
            spin: Fx::ZERO,
            follows: false,
            soft: Fx::ZERO,
            end_size: Fx::ZERO,
            glow: Fx::ZERO,
            order: 0,
            ..Particles::default()
        };
        world.particles.set(id, particles);
    }
}

const WARM_UP: u32 = 5;
const PICTURES: u32 = 30;
const ROUNDS: u32 = 3;

fn measure(index: usize, cfg: Config) {
    CURRENT.store(index, Relaxed);
    let scene = Scene::default();
    let mut sim = Sim::<World>::new(1, &scene);
    for _ in 0..3 {
        sim.step(&[Pad::default()]);
    }
    let alive: u32 = sim.game().particles.iter().map(|(_, it)| it.count()).sum();
    let objects = sim.game().objects.iter_all().count();
    let mut picture = Step::new("picture");
    let (mut items, mut dots) = (0, 0);
    for number in 0..WARM_UP + PICTURES {
        let measured = number >= WARM_UP;
        let drawn = picture.run(measured, || sim.game().pictures_in(0));
        if measured && number == WARM_UP {
            items = drawn.iter().map(|it| it.items.len()).sum();
            dots = drawn
                .iter()
                .flat_map(|it| it.items.iter())
                .map(|item| match &item.look {
                    Look::Particles(swarm) => swarm.dots.len(),
                    _ => 0,
                })
                .sum();
        }
        black_box(&drawn);
    }
    let settings = sim
        .game()
        .particles
        .iter()
        .next()
        .map(|(_, it)| format!("{it:?}"))
        .unwrap_or_default();
    println!(
        "{} emitters={} alive_specks={alive} objects={objects} items={items} dots={dots}",
        cfg.name, cfg.emitters
    );
    println!("  settings: {settings}");
    println!("{}", picture.report());
}

fn main() {
    println!(
        "particles lead: picture = sim.game().pictures_in(0), {WARM_UP} warm-up + {PICTURES} measured pictures, {ROUNDS} alternating rounds"
    );
    for round in 0..ROUNDS {
        for (index, cfg) in configs().iter().enumerate() {
            println!("--- round {} ---", round + 1);
            measure(index, *cfg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the setup of one config and returns the sim after three ticks.
    fn world_at(index: usize) -> Sim<World> {
        CURRENT.store(index, Relaxed);
        let scene = Scene::default();
        let mut sim = Sim::<World>::new(1, &scene);
        for _ in 0..3 {
            sim.step(&[Pad::default()]);
        }
        sim
    }

    fn dots_in_picture(sim: &Sim<World>) -> usize {
        sim.game()
            .pictures_in(0)
            .iter()
            .flat_map(|it| it.items.iter())
            .map(|item| match &item.look {
                Look::Particles(swarm) => swarm.dots.len(),
                _ => 0,
            })
            .sum()
    }

    #[test]
    fn ahead_fills_the_cloud_and_the_picture_shows_every_speck() {
        // e1-life1-r6: one emitter, life 1s, rate 6/s, ahead.
        let sim = world_at(0);
        let alive: u32 = sim.game().particles.iter().map(|(_, it)| it.count()).sum();
        assert!((5..=8).contains(&alive), "alive was {alive}");
        assert_eq!(dots_in_picture(&sim), alive as usize);
    }

    #[test]
    fn a_longer_life_keeps_more_specks_alive_at_the_same_rate() {
        // e1-life10-r6 against e1-life1-r6: ten times the life, ten times the specks.
        let short = world_at(0);
        let long = world_at(1);
        let count = |sim: &Sim<World>| sim.game().particles.iter().map(|(_, it)| it.count()).sum::<u32>();
        assert!((5..=8).contains(&count(&short)));
        assert!((50..=80).contains(&count(&long)), "long lived {}", count(&long));
    }

    #[test]
    fn an_emitter_that_is_off_has_no_specks_and_no_dots() {
        // e1-off.
        let sim = world_at(3);
        assert_eq!(sim.game().particles.iter().map(|(_, it)| it.count()).sum::<u32>(), 0);
        assert_eq!(dots_in_picture(&sim), 0);
    }

    #[test]
    fn objects_without_particles_make_no_particle_items() {
        // e1000-none.
        let sim = world_at(12);
        let items: usize = sim.game().pictures_in(0).iter().map(|it| it.items.len()).sum();
        assert_eq!(items, 0);
    }
}
