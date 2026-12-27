//! A level whose land a function of the game makes.

extern crate lindworm_world as lindworm;

use std::collections::BTreeMap;
use std::sync::Arc;

use lindworm::{
    Cell, FarObjects, Fx, Game, GameSettings, LandRef, Layer, MemoryLand, NewLand, Pad, Paint,
    Patch, Region, RegionKey, Scene, StateHash, StateHasher, Tick, Tile, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_rebuild, check_rollback};

#[derive(lindworm::Component)]
pub struct Bush {
    pub column: i32,
}

lindworm::project! {
    components { bush: Bush }
    systems { wander, lindworm::physics }
    generate { "island" => island, "lake" => reads_itself }
}

/// Moves the camera right in the first two seconds, and back in the next two.
fn wander(world: &mut World) {
    if world.objects.find("Wanderer").is_none() {
        return;
    }
    let camera = world.camera.ids_all()[0];
    let way = if (world.tick / 120) % 2 == 0 { fx!(4) } else { fx!(-4) };
    world.place[camera].position.x += way;
}

/// How high the ground is, for each column of a patch of 16.
const HEIGHTS: Layer<BTreeMap<i32, i32>> = Layer::new("heights", 16, heights);

fn heights(patch: &mut Patch) -> BTreeMap<i32, i32> {
    let (low, seeded) = (patch.corners().0.x.floor(), patch.seeded());
    let height = |x| {
        let at = Vec2::new(Fx::int(x) * Fx::ratio(1, 8), Fx::ZERO);
        (x, 1 + (seeded.noise(at, 1) * fx!(6)).floor())
    };
    (low..low + 16).map(height).collect()
}

fn height_at(patch: &mut Patch, x: i32) -> i32 {
    let columns = patch.read(&HEIGHTS, Vec2::new(Fx::int(x), Fx::ZERO));
    columns[&x]
}

/// Ground up to the height of each column, and a bush above every eighth one.
fn island(land: &mut NewLand) {
    land.fill("Ground", |patch, cell, _| {
        let is_ground = cell.y >= 0 && cell.y < height_at(patch, cell.x);
        is_ground.then(|| Paint::Tile(Tile::new(1)))
    });
    for (cell, middle) in land.cells("Ground") {
        if cell.y == 8 && cell.x.rem_euclid(8) == 0 {
            land.add("bush", middle).with("bush", "column", cell.x);
        }
    }
}

const ITSELF: Layer<()> = Layer::new("itself", 16, itself);

fn itself(patch: &mut Patch) {
    patch.read(&ITSELF, vec2!(100, 0));
}

fn reads_itself(land: &mut NewLand) {
    land.read(&ITSELF, vec2!(0, 0));
}

const MAIN_SCENE: &str = "lindworm-scene 1

object 00000001 Camera
  place
  camera
";

const ISLAND: &str = "lindworm-scene 1

regions 16

object 00000010 Ground
  place
  tiles
";

const BUSH: &str = "lindworm-scene 1

object 00000020 Bush
  place
  bush
";

fn scene(level: &str, land: MemoryLand) -> Scene {
    let others = [("island", ISLAND), ("lake", ISLAND), ("bush", BUSH)];
    let mut scene = Scene::gather(MAIN_SCENE, &others, &[]).expect("scenes");
    scene.land = Some(LandRef(Arc::new(land)));
    scene.level = Some(level.to_owned());
    scene.set_game(GameSettings { far_objects: FarObjects::Leave, ..GameSettings::default() });
    scene
}

fn world_of(seed: u64, land: MemoryLand) -> World {
    Recording::<World>::new(seed, &scene("island", land)).first_state().game().clone()
}

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

fn look_at(world: &mut World, x: i32) {
    let camera = world.camera.ids_all()[0];
    world.place[camera].position = Vec2::new(Fx::int(x), Fx::ZERO);
    run(world, 120);
}

/// The tiles from this column on, 16 to the right and 16 up.
fn tiles(world: &World, x: i32) -> Vec<Option<i32>> {
    let ground = world.objects.find("Ground").expect("the map");
    let cells = (0..16).flat_map(|y| (x..x + 16).map(move |x| Cell::new(x, y)));
    cells.map(|cell| world.tiles[ground].cells.get(cell).map(|tile| tile.number)).collect()
}

fn bushes(world: &World) -> Vec<i32> {
    let mut columns: Vec<i32> = world.bush.iter_all().map(|(_, bush)| bush.column).collect();
    columns.sort();
    columns
}

fn hash(world: &World) -> u64 {
    let mut hasher = StateHasher::new();
    world.hash_into(&mut hasher);
    hasher.finish()
}

#[test]
fn land_is_made_wherever_the_camera_goes_and_is_the_same_after_coming_back() {
    let mut world = world_of(7, MemoryLand::default());
    let (start, first_bushes) = (tiles(&world, 0), bushes(&world));
    assert!(start.iter().any(Option::is_some) && start.iter().any(Option::is_none));
    assert!(!first_bushes.is_empty());

    look_at(&mut world, 100_000);
    assert!(tiles(&world, 0).iter().all(Option::is_none), "far land stayed");
    assert!(tiles(&world, 100_000).iter().any(Option::is_some));

    look_at(&mut world, 0);
    assert_eq!(tiles(&world, 0), start);
    // Those of the start are there once, not again.
    let back = bushes(&world);
    let near: Vec<i32> = back.iter().copied().filter(|column| column.abs() < 200).collect();
    assert_eq!(near, first_bushes);
}

#[test]
fn what_was_changed_in_new_land_is_kept() {
    let mut world = world_of(7, MemoryLand::default());
    let ground = world.objects.find("Ground").expect("the map");
    world.tiles[ground].cells.set(Cell::new(3, 12), Some(Tile::new(5)));
    world.tiles[ground].cells.set(Cell::new(3, 0), None);
    look_at(&mut world, 100_000);
    look_at(&mut world, 0);
    assert_eq!(world.tiles[ground].cells.get(Cell::new(3, 12)), Some(Tile::new(5)));
    assert_eq!(world.tiles[ground].cells.get(Cell::new(3, 0)), None);
}

#[test]
fn land_does_not_depend_on_the_way_there() {
    let mut walked = world_of(7, MemoryLand::default());
    for x in (0..=480).step_by(16) {
        look_at(&mut walked, x);
    }
    let mut jumped = world_of(7, MemoryLand::default());
    look_at(&mut jumped, 480);
    assert_eq!(tiles(&walked, 480), tiles(&jumped, 480));

    let mut other = world_of(8, MemoryLand::default());
    look_at(&mut other, 480);
    assert_ne!(tiles(&other, 480), tiles(&jumped, 480), "the seed changes nothing");
}

#[test]
fn what_was_made_by_hand_stays_in_new_land() {
    let mut land = MemoryLand::default();
    let cells = lindworm::Cells::parse("0 12 4*3").expect("cells");
    let region = Region { maps: vec![(0x10, cells)], objects: Vec::new() };
    land.insert("island", RegionKey::new(0, 0), region);
    let world = world_of(7, land);
    let ground = world.objects.find("Ground").expect("the map");
    assert_eq!(world.tiles[ground].cells.get(Cell::new(2, 12)), Some(Tile::new(4)));
    assert!(tiles(&world, 0).iter().filter(|tile| **tile == Some(1)).count() > 0);
}

#[test]
fn a_run_in_new_land_can_be_rewound_and_rebuilt() {
    let mut scene = scene("island", MemoryLand::default());
    scene.objects.extend(
        Scene::parse("lindworm-scene 1\n\nobject 00000002 Wanderer\n  place\n")
            .expect("a scene")
            .objects,
    );
    let mut recording = Recording::<World>::new(3, &scene);
    for _ in 0..300 {
        recording.push(&[Pad::default()]);
    }
    check_rollback(&recording, 30).expect("the same after going back");
    check_rebuild(&recording, 25).expect("the same when worked out again");
    let mut again = recording.first_state();
    let mut other = recording.first_state();
    for _ in 0..300 {
        again.step(&[Pad::default()]);
        other.step(&[Pad::default()]);
    }
    assert_eq!(hash(again.game()), hash(other.game()));
}

#[test]
#[should_panic(expected = "the layer `itself` reads itself")]
fn a_layer_that_needs_itself_says_so() {
    Recording::<World>::new(0, &scene("lake", MemoryLand::default())).first_state();
}

#[test]
fn more_awake_land_than_any_computer_holds_is_left_out_and_said() {
    let mut all = scene("island", MemoryLand::default());
    let keeps =
        "lindworm-scene 1\n\nobject 00000030 Beacon\n  place\n  far\n    keeps_awake 10000000\n";
    let beacon = Scene::parse(keeps).expect("the beacon");
    all.objects.extend(beacon.objects);
    let (world, issues) = World::load(7, &all);
    assert!(issues.iter().any(|issue| issue.field == "keeps_awake"), "{issues:?}");
    // The land around the camera is made all the same.
    assert!(tiles(&world, 0).iter().any(Option::is_some));
}
