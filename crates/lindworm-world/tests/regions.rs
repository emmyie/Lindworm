//! A level that is loaded in regions.

extern crate lindworm_world as lindworm;

use std::sync::Arc;

use lindworm::{
    Cell, Cells, EntityId, Far, FarObjects, Fx, Game, GameSettings, LandRef, MemoryLand, Pad,
    Place, Region, RegionKey, Scene, StateHash, StateHasher, Tick, Tile, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_rebuild, check_rollback};

#[derive(lindworm::Component)]
pub struct Chest {
    pub coins: i32,
    #[hidden]
    pub looked: u32,
}

lindworm::project! {
    components { chest: Chest }
    systems { shuttle, lindworm::physics }
}

/// In a world with an object called `Shuttle`: moves the camera far away and back, opens chests
/// on the way, digs, and drops things.
fn shuttle(world: &mut World) {
    if world.objects.find("Shuttle").is_none() {
        return;
    }
    let camera = world.camera.ids_all()[0];
    let way = if (world.tick / 120) % 2 == 0 { fx!(4) } else { fx!(-4) };
    world.place[camera].position.x += way;
    for (_, chest) in world.chest.iter_mut() {
        chest.coins += 1;
        chest.looked += 2;
    }
    let ground = world.objects.find("Ground").expect("the map");
    if world.tick % 11 == 0 {
        let cell = Cell::new((world.tick % 400) as i32, 1);
        let tile = (world.tick % 22 == 0).then(|| Tile::new(3));
        world.tiles[ground].cells.set(cell, tile);
    }
    if world.tick % 37 == 0 {
        let id = world.objects.add("Dropped");
        let position = world.place[camera].position;
        world.place.set(id, Place::at(position));
        world.chest.set(id, Chest::default());
    }
}

const SIDE: i32 = 32;
/// Far from the camera at the start: the tenth region to the right.
const THERE: Vec2 = vec2!(330, 10);

const MAIN_SCENE: &str = "lindworm-scene 1

object 00000001 Camera
  place
  camera
";

const ISLAND: &str = "lindworm-scene 1

regions 32

object 00000010 Ground
  place
  tiles

object 00000011 Sign
  place
    position 4 4
  chest
";

/// A region with a row of four tiles at its lower left, and a chest.
fn region(x: i32, id: u32) -> (RegionKey, Region) {
    let cells = Cells::parse(&format!("{} 0 1*4", x * SIDE)).expect("cells");
    let text = format!(
        "lindworm-scene 1\n\nobject {id:08x} Chest\n  place\n    position {} 5\n  chest\n    coins 7\n",
        x * SIDE + 8,
    );
    let objects = Scene::parse(&text).expect("a scene").objects;
    (RegionKey::new(x, 0), Region { maps: vec![(0x10, cells)], objects })
}

fn scene(game: GameSettings) -> Scene {
    let mut scene = Scene::gather(MAIN_SCENE, &[("island", ISLAND)], &[]).expect("scenes");
    let mut land = MemoryLand::default();
    for (x, id) in [(0, 0x100), (10, 0x200)] {
        let (key, region) = region(x, id);
        land.insert("island", key, region);
    }
    scene.land = Some(LandRef(Arc::new(land)));
    scene.level = Some("island".to_owned());
    scene.set_game(game);
    scene
}

fn world_of(game: GameSettings) -> World {
    Recording::<World>::new(0, &scene(game)).first_state().game().clone()
}

fn leaving() -> GameSettings {
    GameSettings { far_objects: FarObjects::Leave, ..GameSettings::default() }
}

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

fn look_at(world: &mut World, position: Vec2) {
    let camera = world.camera.ids_all()[0];
    world.place[camera].position = position;
}

fn ground(world: &World) -> EntityId {
    world.objects.find("Ground").expect("the map")
}

fn tile(world: &World, x: i32, y: i32) -> Option<i32> {
    world.tiles[ground(world)].cells.get(Cell::new(x, y)).map(|tile| tile.number)
}

/// The chest of the region that is this many to the right, if it is in the world.
fn chest_at(world: &World, x: i32) -> Option<EntityId> {
    let is_there = |id: &EntityId| {
        let position = world.place[*id].position.x.floor();
        world.objects.name(*id) == "Chest" && position.div_euclid(SIDE) == x
    };
    world.chest.ids_all().into_iter().find(is_there)
}

fn hash(world: &World) -> u64 {
    let mut hasher = StateHasher::new();
    world.hash_into(&mut hasher);
    hasher.finish()
}

#[test]
fn what_is_near_is_there_and_the_rest_arrives_a_set_time_after_it_is_wanted() {
    let mut world = world_of(GameSettings::default());
    assert_eq!(tile(&world, 0, 0), Some(1), "what the players see is there from the start");
    assert!(chest_at(&world, 0).is_some() && chest_at(&world, 10).is_none());
    assert_eq!(tile(&world, 10 * SIDE, 0), None);
    assert!(world.is_loaded(vec2!(1, 1)) && !world.is_loaded(THERE));

    look_at(&mut world, THERE);
    run(&mut world, 30);
    assert_eq!(tile(&world, 10 * SIDE, 0), None, "it was asked for, and is on its way");
    assert_eq!(tile(&world, 0, 0), None, "what nobody is near any more has left the map");
    run(&mut world, 1);
    assert_eq!(tile(&world, 10 * SIDE, 0), Some(1));
    assert!(chest_at(&world, 10).is_some() && world.is_loaded(THERE));
    assert!(chest_at(&world, 0).is_some(), "objects stay unless the game says otherwise");
}

#[test]
fn a_game_that_asks_for_no_time_has_it_at_once() {
    let mut world = world_of(GameSettings { load_ticks: 0, ..GameSettings::default() });
    look_at(&mut world, THERE);
    run(&mut world, 1);
    assert_eq!(tile(&world, 10 * SIDE, 0), Some(1));
}

#[test]
fn what_was_changed_is_still_so_after_coming_back() {
    for game in [GameSettings::default(), leaving()] {
        let mut world = world_of(game);
        let chest = chest_at(&world, 0).expect("the chest");
        world.chest[chest] = Chest { coins: 99, looked: 5 };
        let ground = ground(&world);
        world.tiles[ground].cells.set(Cell::new(0, 0), None);
        world.tiles[ground].cells.set(Cell::new(9, 9), Some(Tile::new(2)));

        look_at(&mut world, THERE);
        run(&mut world, 40);
        look_at(&mut world, Vec2::ZERO);
        run(&mut world, 40);

        assert_eq!(chest_at(&world, 0), Some(chest), "it is the same object, not a new one");
        assert_eq!((world.chest[chest].coins, world.chest[chest].looked), (99, 5));
        assert_eq!(
            [tile(&world, 0, 0), tile(&world, 1, 0), tile(&world, 9, 9)],
            [None, Some(1), Some(2)]
        );
        let chests = world.objects.iter_all().filter(|(_, object)| object.name == "Chest");
        assert_eq!(chests.count(), 2, "no object is there twice");
    }
}

#[test]
fn objects_that_leave_are_out_of_all_loops_but_their_ids_stay() {
    let mut world = world_of(leaving());
    let chest = chest_at(&world, 0).expect("the chest");
    look_at(&mut world, THERE);
    run(&mut world, 40);
    assert!(world.objects.is_away(chest) && world.objects.get(chest).is_some());
    assert!(!world.chest.has(chest) && !world.place.has(chest));
    assert!(world.objects.iter().all(|(id, _)| id != chest));
    assert!(world.objects.iter_all().any(|(id, _)| id == chest));
    // A new object does not take its place.
    let new = world.objects.add("New");
    assert!(new != chest && !world.objects.is_away(new));

    // Rules may remove what is away. It does not come back then.
    world.objects.remove(chest);
    run(&mut world, 1);
    look_at(&mut world, Vec2::ZERO);
    run(&mut world, 40);
    assert!(world.objects.get(chest).is_none());
    assert_eq!(chest_at(&world, 0), None);
}

#[test]
fn what_belongs_to_the_level_or_is_marked_to_stay_is_not_taken_along() {
    let mut world = world_of(leaving());
    let sign = world.objects.find("Sign").expect("the sign");
    let chest = chest_at(&world, 0).expect("the chest");
    world.far.set(chest, Far { always_loaded: true, ..Far::default() });
    let dropped = world.objects.add("Dropped");
    world.place.set(dropped, Place::at(vec2!(6, 6)));
    world.chest.set(dropped, Chest::default());
    let rules = world.objects.add("Rules");
    world.chest.set(rules, Chest::default());

    look_at(&mut world, THERE);
    run(&mut world, 40);
    assert!(world.chest.has(sign), "the scene of the level is always there");
    assert!(world.chest.has(chest), "it is marked");
    assert!(world.chest.has(rules), "what has no place is nowhere");
    assert!(world.objects.is_away(dropped), "what rules add leaves with its land");
    look_at(&mut world, Vec2::ZERO);
    run(&mut world, 40);
    assert!(world.chest.has(dropped));
}

#[test]
fn a_tile_that_rules_put_where_nothing_is_loaded_is_not_lost() {
    let mut world = world_of(GameSettings::default());
    let ground = ground(&world);
    world.tiles[ground].cells.set(Cell::new(10 * SIDE, 0), Some(Tile::new(4)));
    look_at(&mut world, THERE);
    run(&mut world, 40);
    assert_eq!([tile(&world, 10 * SIDE, 0), tile(&world, 10 * SIDE + 1, 0)], [Some(4), Some(1)]);
}

#[test]
fn what_is_at_the_edge_does_not_come_and_go() {
    let mut world = world_of(GameSettings { load_ticks: 0, ..leaving() });
    let chest = chest_at(&world, 0).expect("the chest");
    // Loaded within half a region beyond what is awake, kept within a whole one.
    let mut was_away = Vec::new();
    for x in [95, 112, 95, 112, 95] {
        look_at(&mut world, vec2!(0, 0) + Vec2::new(Fx::int(x), Fx::ZERO));
        run(&mut world, 1);
        was_away.push(world.objects.is_away(chest));
    }
    assert_eq!(was_away, [false, true, true, true, true], "{was_away:?}");
}

#[test]
fn another_level_forgets_all_of_it() {
    let mut world = world_of(leaving());
    let chest = chest_at(&world, 0).expect("the chest");
    look_at(&mut world, THERE);
    run(&mut world, 40);
    assert!(world.objects.is_away(chest));
    look_at(&mut world, Vec2::ZERO);
    world.open_level("island");
    run(&mut world, 1);
    assert!(world.objects.get(chest).is_none(), "nothing of the old one stays behind");
    assert_eq!(world.chest.ids_all().len(), 2);
    let new = chest_at(&world, 0).expect("the chest, as it was at the start");
    assert_eq!(world.chest[new].coins, 7);
}

#[test]
fn a_world_without_regions_has_the_state_that_it_always_had() {
    let mut without = scene(leaving());
    without.others[0].1.regions = 0;
    let mut no_land = scene(leaving());
    no_land.land = None;
    let [one, other] = [without, no_land].map(|scene| {
        let mut world = Recording::<World>::new(0, &scene).first_state().game().clone();
        run(&mut world, 5);
        assert_eq!(world.chest.ids().len(), 1, "only the sign");
        hash(&world)
    });
    assert_eq!(one, other);
}

#[test]
fn a_run_with_regions_can_be_rewound_and_rebuilt() {
    for game in [GameSettings::default(), leaving()] {
        let mut scene = scene(game);
        let shuttle = Scene::parse("lindworm-scene 1\n\nobject 00000002 Shuttle\n").expect("one");
        scene.objects.extend(shuttle.objects);
        let mut recording = Recording::<World>::new(0, &scene);
        (0..600).for_each(|_| recording.push(&[Pad::default()]));
        check_rollback(&recording, 8).expect("the same after going back");
        check_rebuild(&recording, 37).expect("the same after a rebuild");
    }
}
