//! Measures what a tick and a frame of a large game cost on the processor, step by step, and how
//! often each step asks for memory. It draws nothing: `cargo test -p lindworm-app -- --ignored`
//! measures what the graphics card gets.
//!
//! ```sh
//! cargo run --release --manifest-path tools/bench/Cargo.toml --target-dir target -- [NAME]
//! ```

mod counting;

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use lindworm_link::Scenery;
use lindworm_player::{Blend, Fonts, Media, Pictures, fill_layers};
use lindworm_world::{
    Animation, Before, Body, Camera, Cell, Cells, Collider, Drawing, Form, Fx, Grid, Pad, Place,
    Project, Scene, Sheet, Sim, Sprite, Text, Tile, Tiles, Vec2, fx, vec2,
};

lindworm_world::project! {
    components {}
    systems { set_up, drift, lindworm_world::physics }
}

/// How large the window is that everything is painted for.
const SCREEN: [f32; 4] = [0.0, 0.0, 2560.0, 1440.0];
/// Ticks before anything is measured, and measured ticks.
const WARM_UP: u32 = 10;
const TICKS: u32 = 60;
/// Frames that are painted after each tick, as a screen of 240 pictures a second has.
const FRAMES: u32 = 4;

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    /// Sprites in a square around the camera, one unit and a fifth apart.
    sprites: u32,
    texts: u32,
    /// Distance between things, instead of the usual short spacing.
    spread: i32,
    /// Sheets in the scene, with a.png last so that lookup walks them all.
    sheets: u32,
    /// Whether every sprite also has an animation that looks up its sheet each tick.
    animations: bool,
    /// Whether sprites use different sheets instead of sharing a.png.
    distinct_pictures: bool,
    /// The side of a map in cells, or 0.
    map: i32,
    /// Whether each row of the map stands by itself.
    by_row: bool,
    /// Whether the cells of the map are diamonds.
    isometric: bool,
    /// How high the view is in the world.
    height: i32,
    /// With a small camera in a corner that shows the whole map.
    minimap: bool,
    /// Sprites are bodies that fly, and only the ticks are measured.
    bodies: bool,
    /// How many units the camera moves to the right and up in each tick.
    pan: i32,
}

const NOTHING: Scenario = Scenario {
    name: "",
    sprites: 0,
    texts: 0,
    spread: 0,
    sheets: 0,
    animations: false,
    distinct_pictures: false,
    map: 0,
    by_row: false,
    isometric: false,
    height: 20,
    minimap: false,
    bodies: false,
    pan: 0,
};

const SCENARIOS: [Scenario; 22] = [
    Scenario { name: "objects-1k", sprites: 1_000, height: 45, ..NOTHING },
    Scenario { name: "objects-10k", sprites: 10_000, height: 135, ..NOTHING },
    Scenario { name: "objects-20k", sprites: 20_000, height: 190, ..NOTHING },
    Scenario { name: "objects-100k", sprites: 100_000, height: 420, ..NOTHING },
    Scenario { name: "sheets-10k", sprites: 10_000, sheets: 10_000, height: 135, ..NOTHING },
    Scenario { name: "single-sheet-10k", sprites: 1, sheets: 10_000, height: 135, ..NOTHING },
    Scenario {
        name: "single-animated-sheet-10k",
        sprites: 1,
        sheets: 10_000,
        animations: true,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "animated-sheets-10k",
        sprites: 10_000,
        sheets: 10_000,
        animations: true,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "distinct-sheets-10k",
        sprites: 10_000,
        sheets: 10_000,
        distinct_pictures: true,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "animated-distinct-sheets-10k",
        sprites: 10_000,
        sheets: 10_000,
        animations: true,
        distinct_pictures: true,
        height: 135,
        ..NOTHING
    },
    Scenario {
        name: "offscreen-sheets-10k",
        sprites: 10_000,
        sheets: 10_000,
        spread: 100,
        height: 20,
        ..NOTHING
    },
    Scenario {
        name: "animated-offscreen-sheets-10k",
        sprites: 10_000,
        sheets: 10_000,
        animations: true,
        spread: 100,
        height: 20,
        ..NOTHING
    },
    Scenario { name: "texts-10k", texts: 10_000, height: 135, ..NOTHING },
    Scenario { name: "map-near-4096", map: 4096, by_row: true, ..NOTHING },
    Scenario { name: "map-far-4096", map: 4096, height: 4200, ..NOTHING },
    Scenario { name: "map-minimap-4096", map: 4096, by_row: true, minimap: true, ..NOTHING },
    Scenario { name: "mixed", sprites: 10_000, map: 1024, by_row: true, height: 135, ..NOTHING },
    Scenario { name: "iso-far-4096", map: 4096, isometric: true, height: 600, ..NOTHING },
    Scenario {
        name: "iso-minimap-4096",
        map: 4096,
        isometric: true,
        height: 600,
        minimap: true,
        ..NOTHING
    },
    Scenario { name: "bodies-100k", sprites: 100_000, bodies: true, ..NOTHING },
    // About a thousand pixels in a second.
    Scenario { name: "map-pan-4096", map: 4096, by_row: true, height: 600, pan: 7, ..NOTHING },
    Scenario { name: "iso-pan-4096", map: 4096, isometric: true, height: 600, pan: 7, ..NOTHING },
];

/// The place in [`SCENARIOS`] of the game that is set up next.
static SCENARIO: AtomicUsize = AtomicUsize::new(0);

/// Makes all of the game in its first tick.
fn set_up(world: &mut World) {
    if world.camera.iter().next().is_some() {
        return;
    }
    let scenario = SCENARIOS.get(SCENARIO.load(Relaxed)).unwrap_or(&NOTHING);
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    let height = Fx::int(scenario.height);
    world.camera.set(camera, Camera { height, ..Camera::default() });
    if scenario.minimap {
        let small = world.objects.add("Minimap");
        world.place.set(small, Place::default());
        let height = Fx::int(scenario.map + scenario.map / 20);
        let part = vec2!(0.25, 0.25);
        world.camera.set(small, Camera { height, part, ..Camera::default() });
    }
    if scenario.map > 0 {
        add_map(world, *scenario);
    }
    add_things(world, *scenario);
}

fn add_map(world: &mut World, scenario: Scenario) {
    let tiles = ["1", "2", "3", "4"].map(|tile| Tile::parse(tile).expect("a tile"));
    let mut cells = Cells::default();
    let mut random = 1_u64;
    for y in -(scenario.map / 2)..scenario.map / 2 {
        for x in -(scenario.map / 2)..scenario.map / 2 {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            cells.set(Cell::new(x, y), Some(tiles[(random >> 62) as usize]));
        }
    }
    let map = world.objects.add("Map");
    world.place.set(map, Place::default());
    let by_row = scenario.by_row;
    world.tiles.set(map, Tiles { picture: "t.png".into(), cells, by_row, ..Tiles::default() });
    world.drawing.set(map, Drawing { by_height: by_row, ..Drawing::default() });
}

fn add_things(world: &mut World, scenario: Scenario) {
    let count = scenario.sprites.max(scenario.texts);
    let side = count.isqrt().max(1);
    let spacing = if scenario.spread > 0 {
        Fx::int(scenario.spread)
    } else if scenario.bodies {
        fx!(3)
    } else {
        fx!(1.2)
    };
    for number in 0..count {
        let id = world.objects.add("Thing");
        let [x, y] = [number % side, number / side].map(|at| at as i32 - side as i32 / 2);
        let at = Vec2::new(Fx::int(x) * spacing, Fx::int(y) * spacing);
        world.place.set(id, Place::at(at));
        if scenario.texts > 0 {
            world.text.set(id, Text { text: format!("No. {number}"), ..Text::default() });
            continue;
        }
        let size = vec2!(1, 1);
        let picture = if scenario.distinct_pictures && scenario.sheets > 1 {
            format!("sheet-{}.png", number % (scenario.sheets - 1))
        } else {
            "a.png".to_owned()
        };
        world
            .sprite
            .set(id, Sprite { picture: picture.as_str().into(), size, ..Sprite::default() });
        if scenario.animations {
            world.animation.set(id, Animation::default());
        }
        if scenario.bodies {
            let velocity = vec2!(1, 0.5);
            world.collider.set(id, Collider { form: Form::Round, ..Collider::default() });
            world.body.set(id, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
        }
    }
}

/// Moves every second thing a little, so that frames between two ticks have to mix them.
fn drift(world: &mut World) {
    let scenario = SCENARIOS.get(SCENARIO.load(Relaxed)).unwrap_or(&NOTHING);
    if scenario.bodies {
        return;
    }
    if scenario.pan > 0
        && let Some(camera) = world.objects.find("Camera")
    {
        let step = Vec2::new(Fx::int(scenario.pan), Fx::int(scenario.pan));
        world.place[camera].position += step;
    }
    let way = if world.tick % 2 == 0 { fx!(0.05) } else { fx!(-0.05) };
    let moving = world.sprite.iter().map(|(id, _)| id).chain(world.text.iter().map(|(id, _)| id));
    let moving: Vec<_> = moving.step_by(2).collect();
    for id in moving {
        world.place[id].position.x += way;
    }
}

/// The times of one step, and what it asked for.
#[derive(Default)]
struct Step {
    name: &'static str,
    millis: Vec<f64>,
    asked: [u64; 2],
}

impl Step {
    fn new(name: &'static str) -> Step {
        Step { name, ..Step::default() }
    }

    fn run<T>(&mut self, measured: bool, work: impl FnOnce() -> T) -> T {
        let [times, bytes] = counting::asked();
        let start = Instant::now();
        let result = work();
        let millis = start.elapsed().as_secs_f64() * 1000.0;
        if measured {
            let [later, more] = counting::asked();
            self.millis.push(millis);
            self.asked = [self.asked[0] + later - times, self.asked[1] + more - bytes];
        }
        result
    }

    fn report(&mut self) {
        if self.millis.is_empty() {
            return;
        }
        self.millis.sort_by(f64::total_cmp);
        let count = self.millis.len();
        let middle = self.millis[count / 2];
        let worst = self.millis[count - 1];
        let [times, bytes] = self.asked.map(|asked| asked / count as u64);
        let kilobytes = bytes / 1024;
        println!(
            "  {:<8} {middle:>9.3} ms  worst {worst:>9.3} ms  {times:>8} asks  {kilobytes:>9} KB",
            self.name
        );
    }
}

fn pictures_of(sim: &Sim<World>) -> Vec<Scenery> {
    sim.game().pictures_in(0).iter().map(lindworm_link::picture).collect()
}

fn measure(scenario: Scenario, pictures: &Pictures, fonts: &mut Fonts) {
    let mut scene = Scene::default();
    let grid = if scenario.isometric { Grid::Isometric } else { Grid::Square };
    scene.sheets.push(Sheet { columns: 4, grid, ..Sheet::new("t.png") });
    for number in 0..scenario.sheets {
        let name = if number + 1 == scenario.sheets {
            "a.png".to_owned()
        } else {
            format!("sheet-{number}.png")
        };
        scene.sheets.push(Sheet::new(&name));
    }
    let mut sim = Sim::<World>::new(1, &scene);
    sim.step(&[Pad::default()]);
    let mut before = Before::new(&mut sim);
    let mut earlier = pictures_of(&sim);
    let mut mixing = Blend::default();
    let mut kept = Vec::new();
    let [mut tick, mut follow, mut picture, mut link, mut blend, mut paint] =
        ["tick", "follow", "picture", "link", "between", "paint"].map(Step::new);
    let (mut items, mut shapes, mut places) = (0, 0, 0);
    for number in 0..WARM_UP + TICKS {
        let measured = number >= WARM_UP;
        follow.run(measured, || before.follow(&mut sim));
        tick.run(measured, || sim.step(&[Pad::default()]));
        if scenario.bodies {
            continue;
        }
        let drawn = picture.run(measured, || sim.game().pictures_in(0));
        let now: Vec<Scenery> =
            link.run(measured, || drawn.iter().map(lindworm_link::picture).collect());
        for frame in 0..FRAMES {
            let part = (frame as f32 + 0.5) / FRAMES as f32;
            let of = [u64::from(number), u64::from(number) + 1];
            let mixed = blend.run(measured, || &*mixing.at(of, [&earlier, &now], part));
            paint.run(measured, || {
                pictures.begin_frame(1.0);
                fonts.begin_frame();
                fill_layers(&mut kept, mixed, SCREEN, Media { pictures, fonts });
            });
            items = mixed.iter().map(|view| view.items.len()).sum();
            shapes = kept.iter().map(|layer| layer.canvas.shapes.len()).sum();
            places = kept
                .iter()
                .flat_map(|layer| {
                    let width =
                        |run: &lindworm_draw::TileRun| layer.canvas.tiles[run.tiles].field.width;
                    layer.canvas.runs.iter().map(move |run| run.rows.len() * width(run) as usize)
                })
                .sum::<usize>();
            black_box(&kept);
        }
        earlier = now;
    }
    println!("{}: {items} items, {shapes} shapes, {places} places of tiles", scenario.name);
    for step in [&mut tick, &mut follow, &mut picture, &mut link, &mut blend, &mut paint] {
        step.report();
    }
}

/// A picture of one color, as a PNG file.
fn png_file(width: u32, height: u32) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().expect("a header");
    let pixels = [90, 160, 90, 255].repeat((width * height) as usize);
    writer.write_image_data(&pixels).expect("the pixels");
    writer.finish().expect("the end");
    file
}

fn main() {
    let wanted = std::env::args().nth(1).unwrap_or_default();
    let mut pictures = Pictures::default();
    pictures.add("a.png", &png_file(16, 16)).expect("a picture");
    pictures.add("t.png", &png_file(64, 16)).expect("tiles");
    pictures.arrange();
    let mut fonts = Fonts::default();
    for (place, scenario) in SCENARIOS.iter().enumerate() {
        if scenario.name.starts_with(&wanted) {
            SCENARIO.store(place, Relaxed);
            measure(*scenario, &pictures, &mut fonts);
        }
    }
}
