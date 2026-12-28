//! Measures what the effects and interface paths of a large game cost on the processor,
//! step by step, and how often each step asks for memory. It draws nothing: the pictures
//! are plain data. The sounds are digital silence, mixed by the loudspeaker thread when
//! the machine has one.
//!
//! ```sh
//! cargo run --release --manifest-path tools/measure-layout/Cargo.toml -- [NAME]
//! ```
//!
//! Run from the root of the worktree. NAME selects the scenarios whose name starts with
//! it; without one, all of them run. `layout` times the interface layouts, and `eq`
//! dumps the state, the pictures and the stacks of the eq scenarios as text, so that two
//! builds of the engine can be compared byte for byte. `put_in_place` is not public and
//! is measured through the paths that call it. See README.md for the scenarios.

mod counting;

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use lindworm_player::SoundPlayer;
use lindworm_world::{
    Acoustics, Align, Before, Camera, Color, Drawing, EntityId, Fx, Game, GameSettings, Overlay,
    Pad, Pages, Pin, Place, Play, Project, Scene, Shape, Side, Sim, Sound, Sprite, Stack, StateHash,
    StateHasher, Text, Tick, Trail, Tween, Vec2, Vertical, WhenFar, fx, vec2,
};

lindworm_world::project! {
    components {}
    systems { set_up, drift, travel, noises, prune, lindworm_world::physics }
}

/// What a scenario measures.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Layout,
    Trails,
    Tweens,
    Transitions,
    Sound,
    /// Dumps the state and the pictures as text, to be compared between two builds.
    Eq,
}

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    kind: Kind,
    /// How high the view is in the world.
    height: i32,
    /// Layout: stacks, items in each, whether they are chained inside each other, pins.
    stacks: u32,
    items: u32,
    nested: bool,
    pins: u32,
    /// Trails and tweens: sprites in a square around the camera.
    sprites: u32,
    /// Trails: whether each sprite leaves one, and how many seconds it stays.
    trails: bool,
    trail_seconds: i32,
    /// Tweens: how many sprites have one (0 or 1).
    tweens: u32,
    /// Transitions: objects in each level, and ticks between swaps (0 for none).
    level_objects: u32,
    every: u32,
    /// Sound: loop sounds, one-shots in each tick, acoustics areas, distinct groups.
    loops: u32,
    one_shots: u32,
    acoustics: u32,
    groups: u32,
    /// Eq: remove the first item of the first stack every this many ticks (0 for never).
    prune: u32,
    /// Ticks before anything is measured, and measured ticks.
    warm_up: u32,
    ticks: u32,
}

const NOTHING: Scenario = Scenario {
    name: "",
    kind: Kind::Layout,
    height: 20,
    stacks: 0,
    items: 0,
    nested: false,
    pins: 0,
    sprites: 0,
    trails: false,
    trail_seconds: 3,
    tweens: 0,
    level_objects: 0,
    every: 0,
    loops: 0,
    one_shots: 0,
    acoustics: 0,
    groups: 1,
    prune: 0,
    warm_up: 10,
    ticks: 60,
};

const SCENARIOS: &[Scenario] = &[
    // Layout: 50 stacks of 200 items, flat and chained, against a control without any.
    Scenario {
        name: "layout-control",
        kind: Kind::Layout,
        sprites: 10_000,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "layout-flat",
        kind: Kind::Layout,
        stacks: 50,
        items: 200,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "layout-nested",
        kind: Kind::Layout,
        stacks: 50,
        items: 200,
        nested: true,
        pins: 10,
        height: 135,
        ..NOTHING
    },
    // Trails: 10k moving objects with a trail of 3 s (~180 knots), against a control.
    Scenario {
        name: "trails-control",
        kind: Kind::Trails,
        sprites: 10_000,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "trails-10k",
        kind: Kind::Trails,
        sprites: 10_000,
        trails: true,
        trail_seconds: 3,
        height: 135,
        warm_up: 200,
        ..NOTHING
    },
    // Tweens: 100k sprites with no tween and with exactly one.
    Scenario { name: "tweens-none", kind: Kind::Tweens, sprites: 100_000, height: 420, ..NOTHING },
    Scenario {
        name: "tweens-one",
        kind: Kind::Tweens,
        sprites: 100_000,
        tweens: 1,
        height: 420,
        ..NOTHING
    },
    // Transitions: two levels of 10k objects, swapped behind a fade every 150 ticks.
    Scenario {
        name: "transitions-control",
        kind: Kind::Transitions,
        level_objects: 10_000,
        height: 135,
        ticks: 300,
        ..NOTHING
    },
    Scenario {
        name: "transitions-10k",
        kind: Kind::Transitions,
        level_objects: 10_000,
        every: 150,
        height: 135,
        ticks: 600,
        ..NOTHING
    },
    // Sound: loop sounds, one-shots, acoustics areas and groups, scaled.
    Scenario { name: "sound-loops-1k", kind: Kind::Sound, loops: 1_000, ..NOTHING },
    Scenario { name: "sound-loops-5k", kind: Kind::Sound, loops: 5_000, ..NOTHING },
    Scenario { name: "sound-loops-20k", kind: Kind::Sound, loops: 20_000, ticks: 5, ..NOTHING },
    Scenario {
        name: "sound-oneshots-2k",
        kind: Kind::Sound,
        loops: 5_000,
        one_shots: 2_000,
        ..NOTHING
    },
    Scenario {
        name: "sound-acoustics-50",
        kind: Kind::Sound,
        loops: 5_000,
        acoustics: 50,
        ..NOTHING
    },
    Scenario {
        name: "sound-groups-50",
        kind: Kind::Sound,
        loops: 5_000,
        groups: 50,
        ..NOTHING
    },
    Scenario {
        name: "sound-full",
        kind: Kind::Sound,
        loops: 5_000,
        one_shots: 2_000,
        acoustics: 50,
        groups: 50,
        ..NOTHING
    },
    // Eq: layouts whose state, pictures and stacks are dumped as text, to be compared
    // between two builds of the engine. They exercise the layout paths: flat and nested
    // stacks, pins, empty and single stacks, extreme stack/item ratios, deep parents,
    // hidden items, texts, tweens, scrolling, pages, and items removed mid-run.
    Scenario { name: "eq-control", kind: Kind::Eq, sprites: 10_000, height: 135, ..NOTHING },
    Scenario { name: "eq-flat", kind: Kind::Eq, stacks: 50, items: 200, height: 135, ..NOTHING },
    Scenario {
        name: "eq-nested",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        nested: true,
        pins: 10,
        height: 135,
        ..NOTHING
    },
    Scenario { name: "eq-single", kind: Kind::Eq, stacks: 1, items: 1, height: 135, ..NOTHING },
    Scenario { name: "eq-empty", kind: Kind::Eq, stacks: 1, items: 0, height: 135, ..NOTHING },
    Scenario {
        name: "eq-one-big",
        kind: Kind::Eq,
        stacks: 1,
        items: 10_000,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-many-small",
        kind: Kind::Eq,
        stacks: 200,
        items: 50,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-deep",
        kind: Kind::Eq,
        stacks: 100,
        items: 10,
        nested: true,
        pins: 5,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-hidden",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-text",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-tween",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-scroll",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-pages",
        kind: Kind::Eq,
        stacks: 2,
        items: 20,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-prune",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        prune: 7,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "eq-mixed",
        kind: Kind::Eq,
        stacks: 50,
        items: 200,
        nested: true,
        pins: 10,
        prune: 11,
        height: 135,
        ..NOTHING
    },
    // A stack in the world, far from the camera, in a game where far things rest, with
    // drawings, texts and tweens on the items that stop.
    Scenario { name: "eq-resting", kind: Kind::Eq, height: 135, ..NOTHING },
];

/// The place in [`SCENARIOS`] of the game that is set up next.
static SCENARIO: AtomicUsize = AtomicUsize::new(0);

fn current() -> Scenario {
    SCENARIOS[SCENARIO.load(Relaxed)]
}

/// Makes all of the game in its first tick.
fn set_up(world: &mut World) {
    if world.camera.iter().next().is_some() {
        return;
    }
    let scenario = current();
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    let height = Fx::int(scenario.height);
    world.camera.set(camera, Camera { height, ..Camera::default() });
    match scenario.kind {
        Kind::Layout => add_layout(world, scenario),
        Kind::Trails | Kind::Tweens => add_sprites(world, scenario),
        Kind::Transitions => {}
        Kind::Sound => add_sounds(world, scenario),
        Kind::Eq => add_eq_layout(world, scenario),
    }
}

/// Moves everything that should leave a trail, so that the trails grow by one knot a tick.
fn drift(world: &mut World) {
    if current().kind != Kind::Trails {
        return;
    }
    let way = if world.tick % 2 == 0 { fx!(0.05) } else { fx!(-0.05) };
    let moving: Vec<EntityId> = world.sprite.iter().map(|(id, _)| id).collect();
    for id in moving {
        world.place[id].position.x += way;
    }
}

/// Swaps the level behind a fade every `every` ticks.
fn travel(world: &mut World) {
    let scenario = current();
    if scenario.kind != Kind::Transitions || scenario.every == 0 {
        return;
    }
    if world.tick % scenario.every != 0 {
        return;
    }
    let next: &'static str = match world.level() {
        Some("levelA") => "levelB",
        _ => "levelA",
    };
    world.open_level_with(next, "fade");
}

/// Plays the one-shots of a sound scenario.
fn noises(world: &mut World) {
    let scenario = current();
    if scenario.kind != Kind::Sound || scenario.one_shots == 0 {
        return;
    }
    for number in 0..scenario.one_shots {
        let x = number as i32 % 20 - 10;
        let y = number as i32 / 20 % 20 - 10;
        let at = Vec2::new(Fx::int(x), Fx::int(y));
        world.sounds.play_at(Sound::of("hit.wav"), at);
    }
}

/// Removes the first item of the first stack every `prune` ticks, so that the eq
/// scenarios also settle a stack that loses an item mid-run.
fn prune(world: &mut World) {
    let scenario = current();
    if scenario.kind != Kind::Eq || scenario.prune == 0 || world.tick % scenario.prune != 0 {
        return;
    }
    let first = world.stack.iter().next().map(|(id, _)| id);
    let item = first.and_then(|stack| world.stack[stack].items.first().copied());
    if let Some(item) = item {
        world.objects.remove(item);
    }
}

/// An overlay with stacks of things in them, or the control without any interface.
fn add_layout(world: &mut World, scenario: Scenario) {
    if scenario.stacks == 0 {
        // The control: as many plain things, but nothing that puts them in their place.
        let count = scenario.sprites;
        let side = count.isqrt().max(1);
        for number in 0..count {
            let id = world.objects.add("Thing");
            let [x, y] = [number % side, number / side].map(|at| at as i32 - side as i32 / 2);
            let at = Vec2::new(Fx::int(x), Fx::int(y));
            world.place.set(id, Place::at(at));
            let size = vec2!(4, 1);
            world.shape.set(id, Shape { size, ..Shape::default() });
        }
        return;
    }
    let overlay = world.objects.add("Menu");
    world.place.set(overlay, Place::default());
    world.overlay.set(overlay, Overlay::default());
    let mut outer = overlay;
    for _ in 0..scenario.stacks {
        let stack = world.objects.add("List");
        world.objects.get_mut(stack).unwrap().parent = Some(outer);
        world.place.set(stack, Place::default());
        world.stack.set(stack, Stack::default());
        if scenario.nested {
            // Chained inside the one before, so that the depths of the parents differ.
            outer = stack;
        }
        for _ in 0..scenario.items {
            let item = world.objects.add("Item");
            world.objects.get_mut(item).unwrap().parent = Some(stack);
            world.place.set(item, Place::default());
            let size = vec2!(4, 1);
            world.shape.set(item, Shape { size, ..Shape::default() });
        }
    }
    for _ in 0..scenario.pins {
        let pin = world.objects.add("Corner");
        world.objects.get_mut(pin).unwrap().parent = Some(outer);
        world.place.set(pin, Place::default());
        let size = vec2!(1, 1);
        world.shape.set(pin, Shape { size, ..Shape::default() });
        world.pin.set(pin, Pin { to: Side::TopRight, away: vec2!(0, 0) });
    }
}

/// Sprites in a square around the camera, one unit and a fifth apart, as in tools/bench.
fn add_sprites(world: &mut World, scenario: Scenario) {
    let count = scenario.sprites;
    let side = count.isqrt().max(1);
    let spacing = fx!(1.2);
    let mut first = None;
    for number in 0..count {
        let id = world.objects.add("Thing");
        let [x, y] = [number % side, number / side].map(|at| at as i32 - side as i32 / 2);
        let at = Vec2::new(Fx::int(x) * spacing, Fx::int(y) * spacing);
        world.place.set(id, Place::at(at));
        let size = vec2!(1, 1);
        world
            .sprite
            .set(id, Sprite { picture: "a.png".into(), size, ..Sprite::default() });
        if scenario.trails {
            let life = Fx::int(scenario.trail_seconds);
            world.trail.set(id, Trail { life, ..Trail::default() });
        }
        if first.is_none() {
            first = Some(id);
        }
    }
    // Exactly one tween, on the first sprite, long enough to outlast the run.
    if scenario.tweens > 0 && let Some(id) = first {
        world.tween.set(
            id,
            Tween {
                seconds: fx!(600),
                move_by: vec2!(1, 0),
                color: Color::hexa(0xFF0000FF),
                ..Tween::default()
            },
        );
    }
}

/// Loop sounds around the camera and acoustics areas over the middle of the view.
fn add_sounds(world: &mut World, scenario: Scenario) {
    let groups = scenario.groups.max(1);
    let side = scenario.loops.isqrt().max(1);
    for number in 0..scenario.loops {
        let id = world.objects.add("Loop");
        let [x, y] = [number % side, number / side].map(|at| at as i32 - side as i32 / 2);
        let at = Vec2::new(Fx::int(x), Fx::int(y));
        world.place.set(id, Place::at(at));
        let group = format!("g{}", number % groups);
        world.sound.set(
            id,
            Sound {
                file: "loop.wav".into(),
                play: Play::Loop,
                reach: fx!(100),
                group,
                ..Sound::default()
            },
        );
    }
    for number in 0..scenario.acoustics {
        let id = world.objects.add("Area");
        world.place.set(id, Place::default());
        let group = format!("a{}", number % groups);
        world.acoustics.set(
            id,
            Acoustics {
                // 0 by 0 is everywhere, so that the area is always wanted.
                size: vec2!(0, 0),
                dull: fx!(0.5),
                group,
                ..Acoustics::default()
            },
        );
    }
}

/// The two levels and the fade between them, as scene text like a game would have.
fn transitions_scene(scenario: Scenario) -> Scene {
    let main = format!(
        "lindworm-scene 1\n\nobject 00000001 Camera\n  place\n  camera\n    height {}\n",
        scenario.height
    );
    let mut scene = Scene::parse(&main).expect("the main scene");
    for (name, offset) in [("levelA", 0), ("levelB", 3)] {
        let text = level_text(scenario.level_objects, offset);
        let level = Scene::parse(&text).expect("a level");
        scene.others.push((name.to_owned(), level));
    }
    let fade = "lindworm-scene 1\n\nobject 00000001 Fade\n  place\n  overlay\n  transition\n";
    scene.others.push(("fade".to_owned(), Scene::parse(fade).expect("the fade")));
    scene.level = Some("levelA".to_owned());
    scene
}

/// A level of things in a square, as scene text. `offset` moves the second level aside.
fn level_text(count: u32, offset: i32) -> String {
    let side = count.isqrt().max(1);
    let mut text = String::from("lindworm-scene 1\n");
    for number in 0..count {
        let [x, y] =
            [number % side, number / side].map(|at| at as i32 - side as i32 / 2 + offset);
        text.push_str(&format!(
            "\nobject {:08x} Thing{}\n  place\n    position {} {}\n  sprite\n    picture a.png\n",
            number + 1,
            number,
            x,
            y
        ));
    }
    text
}

/// A WAV file of silence: 48 kHz, one channel, 16-bit samples, as lindworm-sound reads it.
fn wav_file(samples: usize) -> Vec<u8> {
    let data = samples * 2;
    let mut file = Vec::with_capacity(44 + data);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + data as u32).to_le_bytes());
    file.extend_from_slice(b"WAVE");
    file.extend_from_slice(b"fmt ");
    file.extend_from_slice(&16_u32.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&48_000_u32.to_le_bytes());
    file.extend_from_slice(&96_000_u32.to_le_bytes());
    file.extend_from_slice(&2_u16.to_le_bytes());
    file.extend_from_slice(&16_u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&(data as u32).to_le_bytes());
    file.resize(44 + data, 0);
    file
}

/// One measured step of one tick: its time, and what it asked for.
#[derive(Clone, Copy)]
struct Sample {
    millis: f64,
    asks: u64,
    bytes: u64,
}

#[derive(Default)]
struct Step {
    name: &'static str,
    samples: Vec<Sample>,
}

impl Step {
    fn new(name: &'static str) -> Step {
        Step { name, samples: Vec::new() }
    }

    fn run<T>(&mut self, measured: bool, work: impl FnOnce() -> T) -> T {
        let [times, bytes] = counting::asked();
        let start = Instant::now();
        let result = work();
        let millis = start.elapsed().as_secs_f64() * 1000.0;
        if measured {
            let [later, more] = counting::asked();
            self.samples.push(Sample { millis, asks: later - times, bytes: more - bytes });
        }
        result
    }

    fn report(&self) {
        if self.samples.is_empty() {
            return;
        }
        let mut millis: Vec<f64> = self.samples.iter().map(|sample| sample.millis).collect();
        millis.sort_by(f64::total_cmp);
        let count = millis.len();
        let (best, middle, worst) = (millis[0], millis[count / 2], millis[count - 1]);
        let asks = self.samples.iter().map(|sample| sample.asks).sum::<u64>() / count as u64;
        let bytes = self.samples.iter().map(|sample| sample.bytes).sum::<u64>() / count as u64;
        println!(
            "  {:<16} median {middle:>9.3} ms  worst {worst:>9.3} ms  best {best:>9.3} ms  \
             {asks:>8} asks  {:>9} KB",
            self.name,
            bytes / 1024
        );
    }

    /// Every sample on a line of its own, for the raw log.
    fn dump(&self) {
        for (at, sample) in self.samples.iter().enumerate() {
            println!(
                "  {}[{at}] {:.3} ms, {} asks, {} bytes",
                self.name, sample.millis, sample.asks, sample.bytes
            );
        }
    }
}

/// Steps a world through its systems, as `Sim::step` does.
fn step_world(world: &mut World, number: u32, pad: &Pad) {
    let tick = Tick { number, inputs: std::slice::from_ref(pad) };
    for system in World::SYSTEMS {
        (system.run)(world, &tick);
    }
}

/// Layout: a bare world stepped by hand, so that `finish_interface` can also be timed
/// on its own, without the rest of the tick. The game is built directly, not by the
/// `set_up` system, so that the first settlement — when everything is new and `order`
/// takes its new-item path — can be timed on its own.
fn measure_layout(scenario: Scenario) {
    let mut world = World::new(1, &Scene::default());
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    let height = Fx::int(scenario.height);
    world.camera.set(camera, Camera { height, ..Camera::default() });
    add_layout(&mut world, scenario);
    let pad = Pad::default();
    let mut cold = Step::new("finish_interface-cold");
    let mut tick = Step::new("tick");
    let mut settle = Step::new("finish_interface");
    let mut picture = Step::new("picture");
    // The first settlement, when everything is new.
    cold.run(true, || lindworm_world::__private::finish_interface(&mut world));
    for number in 0..scenario.warm_up {
        step_world(&mut world, number, &pad);
    }
    let mut number = scenario.warm_up;
    for _ in 0..scenario.ticks {
        tick.run(true, || step_world(&mut world, number, &pad));
        number += 1;
        picture.run(true, || black_box(world.pictures_in(0)));
        // What putting everything in its place costs, without the rest of the tick.
        settle.run(true, || lindworm_world::__private::finish_interface(&mut world));
    }
    let items: usize = world.pictures_in(0).iter().map(|picture| picture.items.len()).sum();
    println!("{}: {items} items in the pictures", scenario.name);
    for step in [&cold, &tick, &settle, &picture] {
        step.report();
    }
}

/// Trails and tweens: a running game, its snapshot, and its pictures, as tools/bench does.
fn measure_world(scenario: Scenario) {
    let mut sim = Sim::<World>::new(1, &Scene::default());
    sim.step(&[Pad::default()]);
    let mut before = Before::new(&mut sim);
    let mut tick = Step::new("tick");
    let mut follow = Step::new("follow");
    let mut picture = Step::new("picture");
    let mut items = 0;
    for number in 0..scenario.warm_up + scenario.ticks {
        let measured = number >= scenario.warm_up;
        follow.run(measured, || before.follow(&mut sim));
        tick.run(measured, || sim.step(&[Pad::default()]));
        let pictures = picture.run(measured, || sim.game().pictures_in(0));
        if measured {
            items = pictures.iter().map(|picture| picture.items.len()).sum();
        }
        black_box(pictures);
    }
    println!("{}: {items} items in the pictures", scenario.name);
    for step in [&tick, &follow, &picture] {
        step.report();
    }
}

/// Transitions: two large levels swapped behind a fade, with the raw series dumped so
/// that the worst ticks around a swap can be read off.
fn measure_transitions(scenario: Scenario) {
    let scene = transitions_scene(scenario);
    let mut sim = Sim::<World>::new(1, &scene);
    sim.step(&[Pad::default()]);
    let mut before = Before::new(&mut sim);
    let mut tick = Step::new("tick");
    let mut follow = Step::new("follow");
    let mut picture = Step::new("picture");
    let mut level = sim.game().level().unwrap_or("").to_owned();
    for number in 0..scenario.warm_up + scenario.ticks {
        let measured = number >= scenario.warm_up;
        follow.run(measured, || before.follow(&mut sim));
        tick.run(measured, || sim.step(&[Pad::default()]));
        picture.run(measured, || black_box(sim.game().pictures_in(0)));
        let now = sim.game().level().unwrap_or("").to_owned();
        if measured && now != level {
            println!("  tick {number}: level {level} -> {now}");
            level = now;
        }
    }
    println!(
        "{}: {} objects a level, a swap every {} ticks",
        scenario.name, scenario.level_objects, scenario.every
    );
    for step in [&tick, &follow, &picture] {
        step.report();
    }
    tick.dump();
}

/// Sound: what there is to hear, the plain numbers for the loudspeakers, and what the
/// player does with them — muted (no voices, no mixer work) and with silent files.
fn measure_sound(scenario: Scenario) {
    let mut sim = Sim::<World>::new(1, &Scene::default());
    let wav = wav_file(2400);
    let mut muted = SoundPlayer::default();
    muted.set_volume(0.0);
    let mut voices = SoundPlayer::default();
    voices.add("loop.wav", &wav).expect("a silent wav");
    voices.add("hit.wav", &wav).expect("a silent wav");
    let mut tick = Step::new("tick");
    let mut soundscape = Step::new("soundscape");
    let mut link = Step::new("link");
    let mut hear_muted = Step::new("hear-muted");
    let mut hear_voices = Step::new("hear-voices");
    for number in 0..scenario.warm_up + scenario.ticks {
        let measured = number >= scenario.warm_up;
        tick.run(measured, || sim.step(&[Pad::default()]));
        let heard = soundscape.run(measured, || sim.game().soundscape());
        let plain = link.run(measured, || lindworm_link::soundscape(&heard));
        hear_muted.run(measured, || muted.hear(&plain));
        hear_voices.run(measured, || voices.hear(&plain));
        if measured && number == scenario.warm_up {
            println!(
                "  played {}, going {}, effects {}",
                plain.played.len(),
                plain.going.len(),
                plain.effects.len()
            );
        }
        black_box(&plain);
    }
    println!(
        "{}: {} loops, {} one-shots a tick, {} areas, {} groups",
        scenario.name, scenario.loops, scenario.one_shots, scenario.acoustics, scenario.groups
    );
    for step in [&tick, &soundscape, &link, &hear_muted, &hear_voices] {
        step.report();
    }
}

/// FNV-1a over bytes, to sum up a text in one number that is the same in every run.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// A stack in the world, far from the camera, in a game where far things rest. Its items
/// stop, so that their rows are left out of `iter` while `finish_interface` still finds
/// them with `get`: hidden drawings, texts seen from the right, and tweens that have
/// moved a little before their items stop.
fn add_resting_layout(world: &mut World) {
    let stack = world.objects.add("List");
    world.place.set(stack, Place::at(Vec2::new(Fx::int(2000), Fx::ZERO)));
    world.stack.set(stack, Stack::default());
    for at in 0..24 {
        let item = world.objects.add("Item");
        world.objects.get_mut(item).unwrap().parent = Some(stack);
        world.place.set(item, Place::default());
        match at % 4 {
            0 => {
                world.shape.set(item, Shape { size: vec2!(4, 1), ..Shape::default() });
                world.drawing.set(item, Drawing { hidden: true, ..Drawing::default() });
            }
            1 => {
                world.text.set(
                    item,
                    Text {
                        text: "rest".to_owned(),
                        width: fx!(8),
                        align: Align::Right,
                        ..Text::default()
                    },
                );
            }
            2 => {
                world.shape.set(item, Shape { size: vec2!(4, 1), ..Shape::default() });
            }
            _ => {
                world.shape.set(item, Shape { size: vec2!(4, 1), ..Shape::default() });
                world.tween.set(
                    item,
                    Tween { seconds: fx!(600), move_by: vec2!(1, 0), ..Tween::default() },
                );
            }
        }
    }
}

/// The layout of an eq scenario: the plain layout, plus the extras its name asks for, so
/// that every path of putting an interface in its place is exercised: hidden items, texts
/// with and without a shape, tweens, scrolling with a thumb, pages, and pins.
fn add_eq_layout(world: &mut World, scenario: Scenario) {
    if scenario.name == "eq-resting" {
        add_resting_layout(world);
        return;
    }
    add_layout(world, scenario);
    let stacks: Vec<EntityId> = world.stack.iter().map(|(id, _)| id).collect();
    let items_of = |stack: EntityId| -> Vec<EntityId> {
        world.objects.iter().filter(|(_, o)| o.parent == Some(stack)).map(|(id, _)| id).collect()
    };
    let items: Vec<EntityId> = stacks.iter().flat_map(|stack| items_of(*stack)).collect();
    match scenario.name {
        "eq-hidden" => {
            for (at, item) in items.iter().enumerate() {
                if at % 3 == 0 {
                    world.drawing.set(*item, Drawing { hidden: true, ..Drawing::default() });
                } else if at % 7 == 0 {
                    world.drawing.set(
                        *item,
                        Drawing { hidden: false, by_height: true, order: 1, ..Drawing::default() },
                    );
                }
            }
        }
        "eq-text" => {
            for (at, item) in items.iter().enumerate() {
                if at % 5 == 0 {
                    // A text without a shape, so that its size comes from its letters.
                    world.shape.remove(*item);
                    let align = [Align::Left, Align::Center, Align::Right][at % 3];
                    let vertical = [Vertical::Top, Vertical::Middle, Vertical::Bottom][at % 3];
                    world.text.set(
                        *item,
                        Text {
                            text: "alpha\nbeta".to_owned(),
                            width: fx!(8),
                            align,
                            vertical,
                            ..Text::default()
                        },
                    );
                } else if at % 5 == 1 {
                    // A text on a shape, so that the shape wins and the text is aside.
                    world.text.set(
                        *item,
                        Text { text: "gamma".to_owned(), width: fx!(4), ..Text::default() },
                    );
                }
            }
        }
        "eq-tween" => {
            for (at, item) in items.iter().enumerate() {
                if at % 7 == 0 {
                    world.tween.set(
                        *item,
                        Tween {
                            seconds: fx!(600),
                            move_by: vec2!(1, 0),
                            color: Color::hexa(0xFF0000FF),
                            ..Tween::default()
                        },
                    );
                }
            }
        }
        "eq-scroll" => {
            for (at, stack) in stacks.iter().enumerate() {
                if at % 2 == 0 {
                    world.stack[*stack].shows = fx!(5);
                }
                if at % 3 == 0 {
                    world.stack[*stack].columns = 3;
                }
            }
            // A thumb on a track around the first stack, so that the thumb is moved.
            if let Some(first) = stacks.first() {
                let around = world.objects.get(*first).and_then(|o| o.parent);
                let track = world.objects.add("Track");
                world.objects.get_mut(track).unwrap().parent = around;
                world.place.set(track, Place::default());
                world.shape.set(track, Shape { size: vec2!(20, 2), ..Shape::default() });
                let thumb = world.objects.add("Thumb");
                world.objects.get_mut(thumb).unwrap().parent = Some(track);
                world.place.set(thumb, Place::default());
                world.shape.set(thumb, Shape { size: vec2!(1, 1), ..Shape::default() });
                world.stack[*first].thumb = Some(thumb);
                world.stack[*first].shows = fx!(5);
            }
        }
        "eq-pages" => {
            // A pages object inside the first stack, with three pages of which the second
            // is shown, so that the size and the middle come from the shown page.
            if let Some(first) = stacks.first() {
                let pages = world.objects.add("Pages");
                world.objects.get_mut(pages).unwrap().parent = Some(*first);
                world.place.set(pages, Place::default());
                let mut page_ids = Vec::new();
                for _ in 0..3 {
                    let page = world.objects.add("Page");
                    world.objects.get_mut(page).unwrap().parent = Some(pages);
                    world.place.set(page, Place::default());
                    world.shape.set(page, Shape { size: vec2!(4, 1), ..Shape::default() });
                    page_ids.push(page);
                }
                world.pages.set(pages, Pages { shown: Some(page_ids[1]) });
            }
        }
        _ => {}
    }
}

/// Dumps the state of a world as text: one line of hashes for every tick, and the full
/// pictures, stacks and places at the ticks that are asked for. Two builds that put an
/// interface in its place the same way produce the same text.
fn dump(world: &World, name: &str, tick: i64, full: bool) {
    let mut hasher = StateHasher::new();
    world.hash_into(&mut hasher);
    let pictures = world.pictures_in(0);
    let items: usize = pictures.iter().map(|picture| picture.items.len()).sum();
    let pichash = fnv1a(format!("{:?}", pictures).as_bytes());
    let mut stacks = String::new();
    for (id, stack) in world.stack.iter() {
        stacks.push_str(&format!(
            "{:?}{:?}{:?}{:?}{:?}{:?}{:?};",
            id, stack.items, stack.seen, stack.all, stack.middle, stack.scrolled, stack.glided
        ));
    }
    println!(
        "{name} tick {tick} world {:016x} pictures {} items {items} pichash {:016x} stackhash {:016x}",
        hasher.finish(),
        pictures.len(),
        pichash,
        fnv1a(stacks.as_bytes())
    );
    // Who rests now: during the tick's end, `finish_interface` ran while the rows of
    // these places were left out of `iter` and still found by `get`.
    let blocks = world.blocks();
    let far = |id: EntityId| blocks.resting.is_far(id);
    let far_all = blocks.objects.iter().filter(|(id, _)| far(*id)).count();
    let far_drawing = world.drawing.iter_all().filter(|(id, _)| far(*id)).count();
    let far_text = world.text.iter_all().filter(|(id, _)| far(*id)).count();
    let far_tween = world.tween.iter_all().filter(|(id, _)| far(*id)).count();
    println!(
        "{name} tick {tick} far {far_all} far_drawing {far_drawing} far_text {far_text} far_tween {far_tween}"
    );
    if full {
        println!("{name} tick {tick} pictures {:?}", pictures);
        for (id, stack) in world.stack.iter() {
            println!("{name} tick {tick} stack {:?} {:?}", id, stack);
        }
        for (id, place) in world.place.iter() {
            println!("{name} tick {tick} place {:?} {:?}", id, place);
        }
    }
}

/// Eq: settles a layout once while everything is new, then steps ticks, dumping the state
/// after the cold settlement and after every tick, with a direct settlement in between as
/// the timing runs do.
fn measure_eq(scenario: Scenario) {
    let scene = match scenario.name {
        "eq-resting" => Scene {
            game: GameSettings { far: WhenFar::Rests, ..GameSettings::default() },
            ..Scene::default()
        },
        _ => Scene::default(),
    };
    let mut world = World::new(1, &scene);
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    let height = Fx::int(scenario.height);
    world.camera.set(camera, Camera { height, ..Camera::default() });
    add_eq_layout(&mut world, scenario);
    let pad = Pad::default();
    lindworm_world::__private::finish_interface(&mut world);
    dump(&world, scenario.name, -1, true);
    for number in 0..40 {
        step_world(&mut world, number, &pad);
        lindworm_world::__private::finish_interface(&mut world);
        dump(&world, scenario.name, i64::from(number), number == 0 || number == 39);
    }
}

fn main() {
    let wanted = std::env::args().nth(1).unwrap_or_default();
    for (place, scenario) in SCENARIOS.iter().enumerate() {
        if !scenario.name.starts_with(&wanted) {
            continue;
        }
        SCENARIO.store(place, Relaxed);
        match scenario.kind {
            Kind::Layout => measure_layout(*scenario),
            Kind::Trails | Kind::Tweens => measure_world(*scenario),
            Kind::Transitions => measure_transitions(*scenario),
            Kind::Sound => measure_sound(*scenario),
            Kind::Eq => measure_eq(*scenario),
        }
    }
}
