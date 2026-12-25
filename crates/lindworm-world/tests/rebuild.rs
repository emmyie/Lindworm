//! A world with everything that is kept to save time: many questions about what is near,
//! so that they get an index, free forms, maps that rules change, and actions. Going on
//! from a copy without any of it has to give the same states.

extern crate lindworm_world as lindworm;

use lindworm::{
    Actions, Body, Cell, Collider, EntityId, Form, Fx, Pad, Place, Points, Project, Scene, Tile,
    Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_rebuild, check_rollback, play};

/// Enough colliders for an index, some of them of a free form.
fn fill(world: &mut World) {
    if world.tick != 1 {
        return;
    }
    let hook = Points::parse("-1 -1, 1 -1, 1 -0.5, 0 -0.5, 0 1, 2 2, -1 1.5").unwrap();
    for number in 0..90 {
        let id = world.objects.add("Thing");
        let at = Vec2::new(Fx::int(number % 10 - 5), Fx::int(number / 10));
        world.place.set(id, Place::at(at));
        let form = if number % 7 == 0 { Form::Free } else { Form::Round };
        let size = vec2!(0.6, 0.6);
        let points = hook.clone();
        world.collider.set(id, Collider { form, size, points, ..Collider::default() });
        if number % 3 == 0 {
            world.body.set(id, Body::default());
        }
    }
}

/// Asks more often than an index takes to pay off, and uses every answer.
fn ask(world: &mut World) {
    let ids: Vec<EntityId> = world.collider.ids();
    let mut found = 0;
    for &id in ids.iter().take(30) {
        let position = world.objects.place(&world.place, id).position;
        let near = world.near(position, fx!(1.5));
        found += near.len();
        if let Some(&other) = near.last().filter(|_| world.random.below(20) == 0) {
            world.place[other].position.x += fx!(0.25);
        }
    }
    world.log.write(found.to_string());
}

fn dig(world: &mut World) {
    let Some(map) = world.objects.find("Land") else { return };
    let cell = Cell::new(world.random.below(20) as i32 - 10, -1);
    let tile = (world.random.below(2) == 0).then(|| Tile::new(0));
    world.set_tile(map, cell, tile);
    if world.keys.pressed("jump") {
        world.set_tile(map, cell.beside(0, -1), Some(Tile::new(0)));
    }
}

lindworm::project! {
    components {}
    systems { fill, ask, dig, lindworm::physics }
}

const SCENE: &str = "lindworm-scene 1

picture land.png
  solid full 0

object 00000001 Land
  place
    position 0 -3
  tiles
    picture land.png
    cells
      -10 -1 0*20
";

fn recording(ticks: u32) -> Recording<World> {
    let actions = Actions::parse("lindworm-actions 1\nbutton jump\n").unwrap();
    let scene = Scene { actions, ..Scene::parse(SCENE).unwrap() };
    let mut recording = Recording::new(1, &scene);
    let (world, issues) = World::load(1, &scene);
    assert_eq!(issues, []);
    for tick in 0..ticks {
        let held: &[&str] = if tick % 5 == 0 { &["jump"] } else { &[] };
        recording.push(&[world.act(held, &[], Vec2::ZERO)]);
    }
    recording
}

#[test]
fn going_on_without_shortcuts_changes_nothing() {
    let recording = recording(60);
    assert_eq!(play(&recording).unwrap().len(), 61);
    for every in [1, 7, 40] {
        check_rebuild(&recording, every).unwrap();
    }
    check_rollback(&recording, 2).unwrap();
}

#[test]
fn a_copy_without_shortcuts_has_the_same_state() {
    let mut sim = recording(30).first_state();
    (0..30).for_each(|_| sim.step(&[Pad::default()]));
    assert!(sim.game().collider.ids().len() >= 90, "there is something to work out");
    assert_eq!(sim.rebuilt().hash(), sim.hash());
}
