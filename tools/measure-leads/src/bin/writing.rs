//! Lead 3: the cost of the `letters` rescans in `write_on` (`writing.rs`), and the ablation
//! of the fix: the fast path in `letters()` alone, against the fast path with the kept
//! counts (`Tally`).
//!
//! `write_on` runs at the end of every tick. It asks `text.is_over()` of every text, and
//! `is_over()` works out `letters(&self.text)` — a rescan of the whole text — unless
//! `speed <= 0` answers first. Every unfinished text is then advanced, and `advance()` asks
//! `is_over()` again. So a tick rescans every text once, and every unfinished text twice.
//! With `speed = 0` nothing is rescanned, which is why the existing `texts-10k` scenario of
//! `tools/bench` skips the work.
//!
//! Three measurements, all through the public API, so that the same harness runs against
//! the baseline, the fast path alone and the fast path with kept counts:
//!
//! 1. Tick level: a world with N texts of a given length, `speed = 1` (unfinished) or
//!    `speed = 0` (control). `sim.step` is timed; the difference between the two speeds is
//!    what `write_on` costs, because nothing else differs.
//! 2. Picture level: `sim.game().pictures_in(0)` is timed, which is what a window asks for
//!    every frame. `Writing::new` asks `is_over()` and works out `same_part`, which rescans
//!    the text of the game and the words in the language of the player.
//! 3. Text level: `Text::is_over()` and `Text::letters_shown()` directly, both public.
//!
//! Modes: `writing` (the benchmark), `writing hashes` (per-tick state hashes and scenery
//! hashes, to compare runs of different builds), `writing memory` (memory of worlds with
//! many or sparse texts).

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use lindworm_world::{Camera, EntityId, Fx, Pad, Place, Project, Scene, Sim, Text, Vec2, fx};
use measure_leads::Step;
use measure_leads::counting::{self, Counting};

#[global_allocator]
static COUNTING: Counting = Counting;

lindworm_world::project! {
    components {}
    systems { set_up, churn }
}

#[derive(Clone, Copy)]
struct Config {
    name: &'static str,
    /// Texts in the world.
    count: u32,
    /// Characters of each text, before marks are counted.
    len: usize,
    /// Letters per second. 0 means all letters are there at once.
    speed: Fx,
    /// Whether the text is made of color marks, as in "{#ff5555}a{#}".
    marks: bool,
    /// Whether a system says something else in every tenth text, every tick.
    churn: bool,
    /// Objects without components before the texts, so that the texts get high places.
    dummies: u32,
}

fn configs() -> &'static [Config] {
    static CONFIGS: OnceLock<Vec<Config>> = OnceLock::new();
    CONFIGS.get_or_init(|| {
        let mut all = Vec::new();
        for (count, c) in [(1_000, "1k"), (10_000, "10k")] {
            for len in [16, 4096] {
                for speed in [1, 0] {
                    let name = Box::leak(
                        format!("w{c}-l{len}-s{speed}").into_boxed_str(),
                    ) as &'static str;
                    all.push(Config {
                        name,
                        count,
                        len,
                        speed: Fx::int(speed),
                        marks: false,
                        churn: false,
                        dummies: 0,
                    });
                }
            }
        }
        all.push(Config {
            name: "w10k-l4096-s1-marks",
            count: 10_000,
            len: 4096,
            speed: Fx::int(1),
            marks: true,
            churn: false,
            dummies: 0,
        });
        // The new configs come after the ones of the baseline log, which name them by index.
        all.push(Config {
            name: "w1k-l4096-s1-marks",
            count: 1_000,
            len: 4096,
            speed: Fx::int(1),
            marks: true,
            churn: false,
            dummies: 0,
        });
        all.push(Config {
            name: "w1k-l16-s60",
            count: 1_000,
            len: 16,
            speed: Fx::int(60),
            marks: false,
            churn: false,
            dummies: 0,
        });
        all.push(Config {
            name: "w1k-l64-s1-churn",
            count: 1_000,
            len: 64,
            speed: Fx::int(1),
            marks: false,
            churn: true,
            dummies: 0,
        });
        all.push(Config {
            name: "w200-l64-s1-marks-churn",
            count: 200,
            len: 64,
            speed: Fx::int(1),
            marks: true,
            churn: true,
            dummies: 0,
        });
        all.push(Config {
            name: "mem-10k",
            count: 10_000,
            len: 16,
            speed: Fx::ZERO,
            marks: false,
            churn: false,
            dummies: 0,
        });
        all.push(Config {
            name: "mem-100k",
            count: 100_000,
            len: 16,
            speed: Fx::ZERO,
            marks: false,
            churn: false,
            dummies: 0,
        });
        all.push(Config {
            name: "mem-sparse",
            count: 1_000,
            len: 16,
            speed: Fx::ZERO,
            marks: false,
            churn: false,
            dummies: 200_000,
        });
        all
    })
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn current() -> Config {
    configs()[CURRENT.load(Relaxed)]
}

fn content(cfg: &Config) -> String {
    if cfg.marks {
        "{#ff5555}a{#}".repeat(cfg.len / 12)
    } else {
        "a".repeat(cfg.len)
    }
}

/// What the churn says instead, in the other color if the text has marks.
fn churn_content(cfg: &Config, tick: u32) -> String {
    let letter = if tick % 2 == 0 { 'a' } else { 'b' };
    if cfg.marks {
        let color = if tick % 2 == 0 { "ff5555" } else { "00ff00" };
        format!("{{#{color}}}{letter}{{#}}").repeat(cfg.len / 12)
    } else {
        letter.to_string().repeat(cfg.len)
    }
}

/// Makes the camera and the texts in the first tick.
fn set_up(world: &mut World) {
    if world.camera.iter().next().is_some() {
        return;
    }
    let cfg = current();
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    let side = (cfg.count as f64).sqrt().ceil() as u32;
    let height = Fx::int((side * 2 + 20) as i32);
    world.camera.set(camera, Camera { height, ..Camera::default() });
    for _ in 0..cfg.dummies {
        world.objects.add("Dummy");
    }
    let spacing = fx!(1.2);
    let words = content(&cfg);
    for number in 0..cfg.count {
        let id = world.objects.add("Text");
        let [x, y] = [number % side, number / side].map(|at| at as i32 - side as i32 / 2);
        let at = Vec2::new(Fx::int(x) * spacing, Fx::int(y) * spacing);
        world.place.set(id, Place::at(at));
        world.text.set(
            id,
            Text { text: words.clone(), speed: cfg.speed, ..Text::default() },
        );
    }
}

/// Says something else in every tenth text, so that those texts are read again every tick.
fn churn(world: &mut World) {
    let cfg = current();
    if !cfg.churn || world.camera.iter().next().is_none() {
        return;
    }
    let words = churn_content(&cfg, world.tick);
    let ids: Vec<EntityId> = world.text.iter().map(|(id, _)| id).collect();
    for (number, id) in ids.iter().enumerate() {
        if number % 10 == 0 {
            world.text[*id].say(&words);
        }
    }
}

const WARM_UP: u32 = 10;
const TICKS: u32 = 60;
const ROUNDS: u32 = 3;
const PICTURE_WARM_UP: u32 = 2;
const PICTURES: u32 = 5;

fn measure(index: usize, cfg: Config) {
    CURRENT.store(index, Relaxed);
    let scene = Scene::default();
    let mut sim = Sim::<World>::new(1, &scene);
    sim.step(&[Pad::default()]);
    let unfinished =
        sim.game().text.iter().filter(|(_, it)| !it.is_over()).count();
    let chars = sim.game().text.iter().next().map_or(0, |(_, it)| it.text.chars().count());
    let mut tick = Step::new("tick");
    for number in 0..WARM_UP + TICKS {
        let measured = number >= WARM_UP;
        tick.run(measured, || sim.step(&[Pad::default()]));
    }
    let mut picture = Step::new("picture");
    for number in 0..PICTURE_WARM_UP + PICTURES {
        let measured = number >= PICTURE_WARM_UP;
        picture.run(measured, || black_box(sim.game().pictures_in(0)));
    }
    println!(
        "{} texts={} chars_per_text={chars} speed={:?} unfinished={unfinished} marks={} churn={}",
        cfg.name, cfg.count, cfg.speed, cfg.marks, cfg.churn
    );
    println!("{}", tick.report());
    println!("{}", picture.report());
}

/// `is_over()` and `letters_shown()` directly, over all texts of a config.
/// The number of passes is chosen so that every config does about as much work.
fn micro(cfg: Config) {
    let words = content(&cfg);
    let texts: Vec<Text> = (0..cfg.count)
        .map(|_| Text { text: words.clone(), speed: cfg.speed, ..Text::default() })
        .collect();
    let work = (cfg.count as usize * cfg.len).max(1);
    let reps = (20_000_000 / work).clamp(5, 2_000) as u32;
    let (mut over, mut shown) = (Step::new("is_over-pass"), Step::new("letters_shown-pass"));
    for _ in 0..reps {
        over.run(true, || {
            for text in &texts {
                black_box(text.is_over());
            }
        });
        shown.run(true, || {
            for text in &texts {
                black_box(text.letters_shown());
            }
        });
    }
    println!(
        "micro {} texts={} chars={} speed={:?} marks={} reps={reps}",
        cfg.name, cfg.count, cfg.len, cfg.speed, cfg.marks
    );
    println!("{}", over.report());
    println!("{}", shown.report());
}

/// FNV-1a over bytes, as the state hash does, to summarize a scenery in one number.
fn fnv(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Per-tick state hashes and scenery hashes, to compare two builds of the engine.
/// The world has marks, churn and texts that finish, so that every path is exercised.
fn hashes() {
    const DUMP: usize = 12;
    CURRENT.store(DUMP, Relaxed);
    let cfg = configs()[DUMP];
    let scene = Scene::default();
    let mut sim = Sim::<World>::new(1, &scene);
    let mut clone = None;
    for tick in 0..300u32 {
        sim.step(&[Pad::default()]);
        println!("main {} {:016x}", sim.game().tick, sim.hash());
        if tick == 100 {
            clone = Some(sim.clone());
        }
        if tick % 25 == 0 {
            let pictures = sim.game().pictures_in(0);
            let scenery = format!("{pictures:?}");
            let mut texts = String::new();
            for (id, text) in sim.game().text.iter() {
                texts.push_str(&format!(
                    "{id:?} {} {} {};",
                    text.shown.raw(),
                    text.letters_shown(),
                    text.is_over()
                ));
            }
            println!(
                "scenery {} {:016x} {:016x} {:016x}",
                sim.game().tick,
                fnv(scenery.as_bytes()),
                fnv(texts.as_bytes()),
                pictures.len() as u64
            );
        }
        if tick == 100 {
            // A copy of the world goes on from here, as a rollback does.
            let mut copied = clone.take().expect("cloned at tick 100");
            for step in 0..50 {
                copied.step(&[Pad::default()]);
                println!("clone {} {:016x}", copied.game().tick, copied.hash());
                if step % 25 == 0 {
                    let pictures = copied.game().pictures_in(0);
                    println!(
                        "clone-scenery {} {:016x}",
                        copied.game().tick,
                        fnv(format!("{pictures:?}").as_bytes())
                    );
                }
            }
        }
    }
    println!("dump config {} texts={} marks={} churn={}", cfg.name, cfg.count, cfg.marks, cfg.churn);
}

/// The memory of worlds with many texts, and with texts at high places.
fn memory() {
    println!("size_of Text = {} bytes", std::mem::size_of::<Text>());
    for (index, cfg) in configs().iter().enumerate() {
        if !cfg.name.starts_with("mem-") {
            continue;
        }
        CURRENT.store(index, Relaxed);
        let before = measure_leads::rss();
        let [times, bytes] = counting::asked();
        let scene = Scene::default();
        let mut sim = Sim::<World>::new(1, &scene);
        sim.step(&[Pad::default()]);
        let [later, more] = counting::asked();
        let after = measure_leads::rss();
        let texts = sim.game().text.iter().count();
        let highest = sim.game().text.iter().map(|(id, _)| id.index()).max().unwrap_or(0);
        println!(
            "{} texts={texts} highest_place={highest} rss_before={before} rss_after={after} rss_delta={} asks={} kb={}",
            cfg.name,
            after.saturating_sub(before),
            later - times,
            (more - bytes) / 1024
        );
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match mode.as_str() {
        "hashes" => hashes(),
        "memory" => memory(),
        _ => {
            println!(
                "writing lead, tick level: tick = sim.step, {WARM_UP} warm-up + {TICKS} measured ticks, picture = pictures_in(0), {PICTURE_WARM_UP} warm-up + {PICTURES} measured, {ROUNDS} alternating rounds"
            );
            for round in 0..ROUNDS {
                for (index, cfg) in configs().iter().enumerate() {
                    if cfg.name.starts_with("mem-") {
                        continue;
                    }
                    println!("--- round {} ---", round + 1);
                    measure(index, *cfg);
                }
            }
            println!("writing lead, text level: is_over() and letters_shown() passes directly");
            for cfg in configs() {
                if cfg.name.starts_with("mem-") {
                    continue;
                }
                micro(*cfg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Look, Piece, pieces};

    use super::*;

    fn world_at(index: usize) -> Sim<World> {
        CURRENT.store(index, Relaxed);
        let scene = Scene::default();
        let mut sim = Sim::<World>::new(1, &scene);
        sim.step(&[Pad::default()]);
        sim
    }

    #[test]
    fn an_unfinished_text_advances_and_stays_unfinished() {
        // w1k-l16-s1: speed 1, sixteen letters.
        let sim = world_at(0);
        let text = sim.game().text.iter().next().expect("a text").1;
        assert!(!text.is_over());
        assert!(text.shown > Fx::ZERO, "shown was {:?}", text.shown);
        assert_eq!(text.letters_shown(), 0, "no whole letter after one tick");
    }

    #[test]
    fn a_text_without_speed_is_over_at_once() {
        // w1k-l16-s0.
        let sim = world_at(1);
        let text = sim.game().text.iter().next().expect("a text").1;
        assert!(text.is_over());
        assert_eq!(text.letters_shown(), 16);
        assert_eq!(text.shown, Fx::ZERO, "nothing was written on");
    }

    #[test]
    fn is_over_answers_without_a_rescan_only_at_speed_zero() {
        let long = Text { text: "a".repeat(4096), speed: Fx::int(1), ..Text::default() };
        assert!(!long.is_over());
        let still = Text { text: "a".repeat(4096), speed: Fx::ZERO, ..Text::default() };
        assert!(still.is_over());
        // letters_shown counts all letters either way.
        assert_eq!(still.letters_shown(), 4096);
        assert_eq!(long.letters_shown(), 0);
    }

    /// How many letters the pieces say there are, worked out here from the public API,
    /// so that the engine's own count is checked against an independent one.
    fn expected_letters(text: &str) -> i32 {
        let mut count = 0i32;
        for piece in pieces(text) {
            match piece {
                Piece::Letters(letters) => {
                    for _ in letters.chars() {
                        count = (count + 1).min(30_000);
                    }
                }
                Piece::Color(_) => {}
                Piece::Picture(..) | Piece::Action(_) => count = (count + 1).min(30_000),
            }
        }
        count
    }

    #[test]
    fn every_text_agrees_with_its_pieces_while_the_world_runs() {
        // w1k-l64-s1-churn: texts are said again every tick, and marks are counted.
        for index in [9usize, 10, 11] {
            let mut sim = world_at(index);
            for tick in 0..120 {
                sim.step(&[Pad::default()]);
                if tick % 15 != 0 {
                    continue;
                }
                for (id, text) in sim.game().text.iter() {
                    let all = expected_letters(&text.text);
                    let over = text.speed <= Fx::ZERO || text.shown >= Fx::int(all);
                    assert_eq!(text.is_over(), over, "tick {tick} {id:?} {:?}", text.text);
                    let shown = if text.speed <= Fx::ZERO {
                        Fx::int(all)
                    } else {
                        text.shown.min(Fx::int(all))
                    };
                    assert_eq!(
                        text.letters_shown(),
                        shown.floor().max(0) as u32,
                        "tick {tick} {id:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn pictures_show_the_texts() {
        let sim = world_at(0);
        let pictures = sim.game().pictures_in(0);
        let texts = pictures
            .iter()
            .flat_map(|picture| picture.items.iter())
            .filter(|item| matches!(item.look, Look::Text(_)))
            .count();
        assert_eq!(texts, 1_000, "pictures: {}", pictures.len());
    }

    #[test]
    fn the_same_run_hashes_the_same() {
        let mut one = world_at(10);
        let mut two = world_at(10);
        for _ in 0..60 {
            one.step(&[Pad::default()]);
            two.step(&[Pad::default()]);
            assert_eq!(one.hash(), two.hash());
        }
    }
}
