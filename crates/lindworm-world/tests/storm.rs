//! Objects come and go at random while levels change, the game starts again, stops and
//! goes on. It must end the same way on every system, also in a release build. Keys can
//! ask for the same things, for runs that somebody guesses wrong.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Button, Collider, EntityId, Form, Fx, Hinge, Lifetime, Pad, Place, Rng, Scene, Vec2, fx,
    vec2,
};
use lindworm_run::peers::check_wrong_guesses;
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
            world
                .hinge
                .set(id, Hinge { to, at: vec2!(0.5, 0), spring: fx!(2), ..Hinge::default() });
        }
        5..10 => world.lifetime.set(id, Lifetime::of(fx!(0.3))),
        10..13 => {
            let parent = one_of(world, others);
            world.objects.get_mut(id).unwrap().parent = Some(parent);
        }
        13 => {
            let velocity = Vec2::new(fx!(300), fx!(-300));
            // The largest number there was when these runs were stored.
            let spin = Fx::from_raw(i32::MAX.into());
            world.body.set(id, Body { velocity, spin, ..Body::default() });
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

/// Without any key it does nothing, so it leaves the stored runs as they are.
fn obey(world: &mut World) {
    if world.keys.pressed(Button::Left) {
        world.open_level("a");
    }
    if world.keys.pressed(Button::Right) {
        world.open_level("b");
    }
    if world.keys.pressed(Button::Up) {
        world.restart();
    }
    if world.keys.pressed(Button::Down) {
        if world.is_paused() {
            world.resume();
        } else {
            world.pause();
        }
    }
}

fn go_on(world: &mut World) {
    if world.random.below(10) == 0 {
        world.resume();
    }
}

lindworm::project! {
    components {}
    always { go_on, obey }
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

fn scene() -> Scene {
    let mut scene = Scene::parse(SCENE).unwrap();
    for name in ["a", "b"] {
        scene.others.push((name.to_owned(), Scene::parse(LEVEL).unwrap()));
    }
    scene.level = Some("a".to_owned());
    scene
}

fn recording(seed: u64, ticks: u32) -> Recording<World> {
    let mut recording = Recording::new(seed, &scene());
    (0..ticks).for_each(|_| recording.push(&[Pad::default()]));
    recording
}

#[test]
fn a_storm_ends_the_same_way_on_every_system() {
    let ends = [1, 2, 3].map(|seed| *play(&recording(seed, 2000)).unwrap().last().unwrap());
    // See `docs/DETERMINISM.md` before you change these.
    assert_eq!(
        ends,
        [0xa884_a11e_e2d0_ebd9, 0x391d_a94a_2d06_3b1b, 0x67f6_8396_bc3b_7a9b],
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

/// A wrong guess opens another level, restarts, or stops the game, and then goes back.
#[test]
fn a_storm_can_be_rolled_back_after_wrong_guesses() {
    for seed in [5, 6] {
        check_wrong_guesses(&with_keys(seed, 400), 1..=16).unwrap();
    }
}

/// The same run, with a key that is pressed now and then.
fn with_keys(seed: u64, ticks: u32) -> Recording<World> {
    let mut recording = Recording::new(seed, &scene());
    let mut random = Rng::new(seed, 1);
    for _ in 0..ticks {
        let keys = [Button::Left, Button::Right, Button::Up, Button::Down];
        let draw = random.below(40);
        let key = (0..).zip(keys).find(|(place, _)| *place == draw).map(|(_, key)| key);
        recording.push(&[Pad::new(key.into_iter(), [0, 0])]);
    }
    recording
}
