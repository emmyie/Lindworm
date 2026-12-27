//! Several threads work out a tick together, and nobody can tell from the result how many.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Cell, Collider, Form, Fx, Hinge, Pad, Place, Scene, Sheet, Tile, TileForm, Tiles, Vec2,
    fx, physics, vec2,
};
use lindworm_crew::use_cores;
use lindworm_sim::{EntityId, Sim};

lindworm::project! {
    components {}
    systems { fill, stir, physics }
}

const TICKS: u32 = 90;

fn add(world: &mut World, name: &str, at: Vec2, form: Form) -> EntityId {
    let id = world.objects.add(name);
    world.place.set(id, Place::at(at));
    world.collider.set(id, Collider { form, size: vec2!(0.9, 0.9), ..Collider::default() });
    id
}

/// A heap in a valley of tiles, ropes that hang into it, and a wheel with more neighbors than
/// there are colors.
fn fill(world: &mut World) {
    if world.tick != 1 {
        return;
    }
    let mut tiles = Tiles { picture: "land.png".into(), ..Tiles::default() };
    for x in -20..20 {
        for y in -3..(x * x / 12 - 2).min(20) {
            tiles.cells.set(Cell::new(x, y), Some(Tile::new(0)));
        }
    }
    let map = world.objects.add("map");
    world.place.set(map, Place::default());
    world.tiles.set(map, tiles);
    let middle = vec2!(0, 11);
    let wheel = add(world, "wheel", middle, Form::Round);
    world.collider[wheel].size = vec2!(16, 16);
    world.body.set(wheel, Body { weight: fx!(20), ..Body::default() });
    for number in 0..600 {
        let at = Vec2::new(Fx::int(number % 24 - 12), Fx::int(number / 24 + 3));
        if (at - middle).length() < fx!(8.6) {
            continue;
        }
        let forms = [Form::Box, Form::Round, Form::Hexagon, Form::Capsule];
        let form = forms.into_iter().cycle().nth(number as _).unwrap();
        let id = add(world, "thing", at, form);
        world.body.set(id, Body { bounce: fx!(0.2), ..Body::default() });
    }
    for rope in 0..6 {
        let mut before = None;
        for piece in 0..12 {
            let id = add(
                world,
                "rope",
                Vec2::new(Fx::int(rope * 3 - 8), Fx::int(40 - piece)),
                Form::Box,
            );
            world.body.set(id, Body::default());
            world.hinge.set(
                id,
                Hinge { to: before, at: vec2!(0, 0.5), spring: fx!(1), ..Hinge::default() },
            );
            before = Some(id);
        }
    }
}

fn stir(world: &mut World) {
    let ids: Vec<EntityId> = world.body.iter().map(|(id, _)| id).collect();
    for _ in 0..3 {
        let place = world.random.below(ids.len() as u32);
        let (_, id) = (0..).zip(&ids).find(|(at, _)| *at == place).unwrap();
        world.body[*id].velocity.y = world.random.between(fx!(0), fx!(15));
    }
}

/// The hash after every tick, and the most neighbors that anything had.
fn hashes(cores: u32) -> (Vec<u64>, u32) {
    use_cores(cores);
    let mut scene = Scene::default();
    let mut sheet = Sheet::new("land.png");
    sheet.forms.insert(0, TileForm::FULL);
    scene.sheets.push(sheet);
    let mut sim: Sim<World> = Sim::new(7, &scene);
    let mut most = 0;
    let hashes = (0..TICKS).map(|_| {
        sim.step(&[Pad::default()]);
        let world = sim.game();
        let wheel = world.objects.find("wheel").unwrap();
        most = most.max(world.touches.of(wheel).count() as u32);
        sim.hash()
    });
    (hashes.collect(), most)
}

#[test]
fn any_number_of_threads_comes_to_the_same_result() {
    let (alone, most) = hashes(1);
    assert!(most > 24, "the wheel only had {most} neighbors at once");
    for cores in [3, 24] {
        let (together, _) = hashes(cores);
        let first = alone.iter().zip(&together).position(|(one, other)| one != other);
        assert_eq!(first, None, "with {cores} threads, this tick is the first one that differs");
    }
}
