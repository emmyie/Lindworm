//! Physics remembers what stands still. Here nearly everything about a world changes at some
//! time, and each tick has to end as if nothing had been remembered.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Cell, Collider, EntityId, Form, Fx, Grid, Pad, Place, Points, Project, Rng, Scene,
    Sheet, Tile, TileForm, Tiles, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_rebuild, check_rollback};

lindworm::project! {
    components {}
    systems { change, ride, lindworm::physics }
}

/// Most of the time little happens, because only then there is something to remember.
fn change(world: &mut World) {
    if world.random.below(3) > 0 {
        return;
    }
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).collect();
    if ids.len() < 60 {
        add(world);
    }
    let (Some(id), Some(other)) =
        (one_of(&mut world.random, &ids), one_of(&mut world.random, &ids))
    else {
        return;
    };
    match world.random.below(16) {
        0 | 1 => world.objects.remove(id),
        2 | 3 => {
            let place = some_place(world);
            world.place.set(id, place);
        }
        4 => {
            let collider = some_collider(world);
            world.collider.set(id, collider);
        }
        5 => _ = world.collider.remove(id),
        6 if world.body.has(id) => _ = world.body.remove(id),
        6 => world.body.set(id, Body::default()),
        // Also into itself, or into something that is removed in the same tick.
        7 | 8 => world.objects.get_mut(id).unwrap().parent = Some(other),
        9 => world.objects.get_mut(id).unwrap().parent = None,
        10 => _ = world.place.remove(id),
        // Rules often go through all of them and change nothing.
        11 => world.place.iter_mut().for_each(|_| {}),
        12 => world.collider.iter_mut().for_each(|_| {}),
        13 => change_map(world, id),
        14 => world.objects.get_mut(id).unwrap().name = "lift".into(),
        _ => world.objects.get_mut(id).unwrap().name = "thing".into(),
    }
}

fn add(world: &mut World) {
    let name = if world.random.below(6) == 0 { "lift" } else { "thing" };
    let id = world.objects.add(name);
    let place = some_place(world);
    world.place.set(id, place);
    if world.random.below(12) == 0 {
        change_map(world, id);
        return;
    }
    let collider = some_collider(world);
    world.collider.set(id, collider);
    if world.random.below(5) == 0 {
        world.body.set(id, Body { gravity: fx!(3), ..Body::default() });
    }
}

fn change_map(world: &mut World, id: EntityId) {
    let picture = if world.random.below(2) == 0 { "land.png" } else { "comb.png" };
    let width = world.random.between(fx!(0.3), fx!(1.5));
    let mut tiles =
        Tiles { picture: picture.into(), size: Vec2::new(width, fx!(1)), ..Tiles::default() };
    for _ in 0..6 {
        let cell = Cell::new(world.random.below(7) as i32 - 3, world.random.below(5) as i32 - 2);
        let number = world.random.below(TileForm::all().count() as u32) as i32;
        tiles.cells.set(cell, Some(Tile::new(number)));
    }
    world.tiles.set(id, tiles);
}

fn some_place(world: &mut World) -> Place {
    // Some of them are alone, far away.
    let far = if world.random.below(12) == 0 { fx!(4000) } else { fx!(7) };
    let (x, y) = (world.random.between(-far, far), world.random.between(-far, far));
    let angle = Angle::degrees(world.random.below(4) as i32 * 30);
    let scale = if world.random.below(8) == 0 { vec2!(-2, 1.5) } else { vec2!(1, 1) };
    Place { position: Vec2::new(x, y), angle, scale }
}

fn some_collider(world: &mut World) -> Collider {
    let forms = [Form::Box, Form::Round, Form::Capsule, Form::Ramp, Form::Hexagon, Form::Free];
    let most = if world.random.below(15) == 0 { fx!(900) } else { fx!(3) };
    let size = [(); 2].map(|()| world.random.between(fx!(0.2), most));
    let names = ["", "", "", "wall", "ghost"];
    Collider {
        form: one_of(&mut world.random, &forms).unwrap(),
        size: Vec2::new(size[0], size[1]),
        // With a dent, so that it has several parts.
        points: Points::new([vec2!(-1, -1), vec2!(1, -1), vec2!(1, 1), vec2!(0, 0), vec2!(-1, 1)]),
        solid: world.random.below(4) > 0,
        one_way: world.random.below(8) == 0,
        layers: one_of(&mut world.random, &names).unwrap().into(),
        meets: one_of(&mut world.random, &names).unwrap().into(),
        ..Collider::default()
    }
}

/// Lifts go up and down, and stop in between. Some of them are maps, whose tiles are not solid
/// for a moment.
fn ride(world: &mut World) {
    let way = match world.tick / 20 % 4 {
        0 => fx!(0.05),
        2 => fx!(-0.05),
        _ => Fx::ZERO,
    };
    let lifts = world.objects.iter().filter(|(_, object)| &*object.name == "lift");
    let lifts: Vec<EntityId> = lifts.map(|(id, _)| id).collect();
    let picture = match world.tick % 7 {
        0 => None,
        1 => Some("bare.png"),
        _ => Some("land.png"),
    };
    for id in lifts.into_iter().filter(|_| way != Fx::ZERO) {
        if let (Some(tiles), Some(picture)) = (world.tiles.get_mut(id), picture) {
            tiles.picture = picture.into();
            // It waits, because physics looks at all that moves anyway.
            if picture == "bare.png" {
                continue;
            }
        }
        if let Some(place) = world.place.get_mut(id) {
            place.position.y += way;
            place.angle += Angle::degrees(1);
        }
    }
}

fn one_of<T: Copy>(random: &mut Rng, all: &[T]) -> Option<T> {
    let place = random.below(all.len().max(1) as u32);
    (0..).zip(all).find(|(index, _)| *index == place).map(|(_, one)| *one)
}

fn recording(seed: u64, ticks: u32) -> Recording<World> {
    let sheet = |name: &str, grid| {
        let forms = (0..).zip(TileForm::all()).collect();
        Sheet { grid, columns: 8, rows: 8, forms, ..Sheet::new(name) }
    };
    let bare = Sheet { columns: 8, rows: 8, ..Sheet::new("bare.png") };
    let sheets = vec![sheet("land.png", Grid::Square), sheet("comb.png", Grid::HexagonRows), bare];
    let mut recording = Recording::new(seed, &Scene { sheets, ..Scene::default() });
    (0..ticks).for_each(|_| recording.push(&[Pad::default()]));
    recording
}

/// One test for each world, so that they run at the same time.
#[test]
fn each_tick_ends_as_if_nothing_had_been_remembered() {
    check_rebuild(&recording(1, 400), 1).unwrap();
}

#[test]
fn another_world_ends_as_if_nothing_had_been_remembered() {
    check_rebuild(&recording(2, 400), 1).unwrap();
}

#[test]
fn a_third_world_ends_as_if_nothing_had_been_remembered() {
    check_rebuild(&recording(3, 400), 1).unwrap();
}

#[test]
fn going_back_forgets_what_was_remembered() {
    check_rollback(&recording(20, 300), 5).unwrap();
}

/// What was not solid for a tick is put somewhere, and did not come from where it was before.
#[test]
fn what_is_solid_again_has_no_speed_from_before() {
    let recording = recording(0, 0);
    let mut world = recording.first_state().game().clone();
    let (map, block) = (world.objects.add("map"), world.objects.add("block"));
    let cells = Tiles { picture: "land.png".into(), ..Tiles::default() };
    world.tiles.set(map, cells);
    world.tiles[map].cells.set(Cell::new(0, 0), Some(Tile::new(0)));
    for id in [map, block] {
        world.place.set(id, Place::default());
    }
    let step = |world: &mut World, is_solid: bool| {
        world.tiles[map].picture = if is_solid { "land.png" } else { "bare.png" }.into();
        world.collider.set(block, Collider { solid: is_solid, ..Collider::default() });
        lindworm::physics(world);
        [map, block].map(|id| world.velocity_of(id))
    };
    step(&mut world, true);
    let still = [Vec2::ZERO; 2];
    assert_eq!(step(&mut world, false), still);
    for id in [map, block] {
        world.place[id].position.y += fx!(0.1);
    }
    assert_eq!(step(&mut world, true), still, "it came from nowhere");
    for id in [map, block] {
        world.place[id].position.y += fx!(0.1);
    }
    assert!(step(&mut world, true).iter().all(|velocity| velocity.y > fx!(5)), "now it moves");
}

/// Otherwise the tests above would say nothing.
#[test]
fn enough_happens_in_these_worlds() {
    let (mut still, mut new, mut driven, mut with_maps) = (0, 0, 0, 0);
    let recording = recording(0, 600);
    let mut sim = recording.first_state();
    for inputs in recording.ticks() {
        sim.step(inputs);
        let world = sim.game();
        for touch in world.touches.iter() {
            let moves = |id: EntityId| {
                let mut around = std::iter::once(id).chain(world.objects.parents(id));
                around.any(|id| world.body.has(id) || world.objects.name(id) == "lift")
            };
            if touch.cell.is_some() {
                with_maps += 1;
            } else if !moves(touch.object) && !moves(touch.other) {
                still += 1;
                new += u32::from(touch.is_new);
            }
        }
        let ids = world.objects.iter().map(|(id, _)| id);
        driven +=
            ids.filter(|id| !world.body.has(*id) && world.velocity_of(*id) != Vec2::ZERO).count();
    }
    let counts = (still, new, driven, with_maps);
    assert!(still > 5000 && new > 50 && driven > 500 && with_maps > 200, "{counts:?}");
}
