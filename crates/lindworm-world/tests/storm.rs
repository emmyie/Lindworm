//! Objects come and go at random while levels change, the game starts again, stops and
//! goes on. It must end the same way on every system, also in a release build.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Collider, EntityId, Form, Fx, Hinge, Lifetime, Pad, Place, Scene, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_independent, check_rebuild, check_rollback, play};

fn storm(world: &mut World) {
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).collect();
    for _ in 0..world.random.below(4) {
        add_junk(world, &ids);
    }
    for _ in 0..world.random.below(4) {
        let id = one_of(world, &ids);
        if world.objects.name(id) == "junk" {
            world.objects.remove(id);
        }
    }
    match world.random.below(60) {
        0 => world.open_level("a"),
        1 => world.open_level("b"),
        2 => world.restart(),
        3 => world.pause(),
        _ => {}
    }
}

fn add_junk(world: &mut World, others: &[EntityId]) {
    let x = world.random.between(fx!(-6), fx!(6));
    let y = world.random.between(fx!(0), fx!(8));
    let id = world.objects.add("junk");
    world.place.set(id, Place::at(Vec2::new(x, y)));
    let form = match world.random.below(4) {
        0 => Form::Box,
        1 => Form::Round,
        2 => Form::Capsule,
        _ => Form::Triangle,
    };
    world.collider.set(id, Collider { form, ..Collider::default() });
    // The others stay where they are, and touch each other.
    if world.random.below(4) > 0 {
        world.body.set(id, Body::default());
    }
    match world.random.below(20) {
        0..5 => {
            let to = Some(one_of(world, others));
            world.hinge.set(id, Hinge { to, at: vec2!(0.5, 0), spring: fx!(2) });
        }
        5..10 => world.lifetime.set(id, Lifetime::of(fx!(0.3))),
        10..13 => {
            let parent = one_of(world, others);
            world.objects.get_mut(id).unwrap().parent = Some(parent);
        }
        13 => {
            let velocity = Vec2::new(fx!(300), fx!(-300));
            world.body.set(id, Body { velocity, spin: Fx::MAX, ..Body::default() });
        }
        _ => {}
    }
    for (_, camera) in world.camera.iter_mut() {
        camera.follow = Some(id);
    }
}

fn one_of(world: &mut World, ids: &[EntityId]) -> EntityId {
    let place = world.random.below(ids.len() as u32);
    *(0..).zip(ids).find(|(index, _)| *index == place).unwrap().1
}

fn go_on(world: &mut World) {
    if world.random.below(10) == 0 {
        world.resume();
    }
}

lindworm::project! {
    components {}
    always { go_on }
    systems { storm, lindworm::physics }
}

const SCENE: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -2
  collider
    size 30 1

object 00000002 Camera
  place
  camera
";
const LEVEL: &str = "lindworm-scene 1

object 00000003 Box
  place
    position 1 3
  collider
  body
  hinge
    spring 1
";

fn recording(seed: u64, ticks: u32) -> Recording<World> {
    let mut scene = Scene::parse(SCENE).unwrap();
    for name in ["a", "b"] {
        scene.others.push((name.to_owned(), Scene::parse(LEVEL).unwrap()));
    }
    scene.level = Some("a".to_owned());
    let mut recording = Recording::new(seed, &scene);
    (0..ticks).for_each(|_| recording.push(&[Pad::default()]));
    recording
}

#[test]
fn a_storm_ends_the_same_way_on_every_system() {
    let ends = [1, 2, 3].map(|seed| *play(&recording(seed, 2000)).unwrap().last().unwrap());
    // See `docs/DETERMINISM.md` before you change these.
    assert_eq!(
        ends,
        [0xa884_a11e_e2d0_ebd9, 0xd1d5_f50f_8273_685a, 0x10bc_e308_d1b4_d35d],
        "{ends:#018x?}"
    );
}

#[test]
fn a_storm_can_be_rolled_back() {
    let recording = recording(4, 200);
    check_rollback(&recording, 4).unwrap();
    check_independent(&recording).unwrap();
    check_rebuild(&recording, 1).unwrap();
    check_rebuild(&recording, 30).unwrap();
}
