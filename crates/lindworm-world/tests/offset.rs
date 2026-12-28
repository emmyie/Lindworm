//! A collider whose middle is beside the place of its object.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Collider, EntityId, Fx, Game, Pad, Pathfinder, Place, Project, Tick, Vec2, fx,
    vec2,
};

lindworm::project! {
    components {}
    systems { lindworm::physics }
}

fn add(world: &mut World, position: Vec2, collider: Collider) -> EntityId {
    let id = world.objects.add("Thing");
    world.place.set(id, Place::at(position));
    world.collider.set(id, collider);
    id
}

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        world.tick = number;
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
    world.tick += 1;
}

/// Something whose foot is below it, such as a tree.
fn foot() -> Collider {
    let (size, offset) = (vec2!(1, 0.5), vec2!(0, -1));
    Collider { size, offset, ..Collider::default() }
}

#[test]
fn it_is_where_its_offset_says() {
    let mut world = World::empty(0);
    let floor = Collider { size: vec2!(10, 2), ..Collider::default() };
    add(&mut world, vec2!(0, -1), floor);
    let falls = add(&mut world, vec2!(0, 3), foot());
    world.body.set(falls, Body::default());
    run(&mut world, 120);
    // It stands on its foot, whose middle is 1 below it and which is 0.5 high.
    assert!((world.place[falls].position.y - fx!(1.25)).abs() < fx!(0.01));
}

#[test]
fn rules_find_it_there_and_not_around_the_object() {
    let mut world = World::empty(0);
    let stands = add(&mut world, vec2!(0, 0), foot());
    // It is asked often enough for the engine to keep an index of where things are.
    for _ in 0..90 {
        run(&mut world, 1);
        assert_eq!(world.near(vec2!(0, -1), fx!(0.1)), [stands]);
        assert_eq!(world.near(vec2!(0, 0), fx!(0.1)), []);
    }
    let hit = world.on_line(vec2!(-5, -1), vec2!(5, -1));
    assert_eq!(hit.len(), 1);
    assert_eq!(world.on_line(vec2!(-5, 0), vec2!(5, 0)), []);
}

#[test]
fn it_turns_and_grows_with_its_object() {
    let mut world = World::empty(0);
    let stands = add(&mut world, vec2!(0, 0), foot());
    world.place[stands].angle = Angle::degrees(90);
    world.place[stands].scale = vec2!(2, 2);
    // Turned, down is to the right, and twice as large, it is twice as far.
    assert_eq!(world.near(vec2!(2, 0), fx!(0.1)), [stands]);
    assert_eq!(world.near(vec2!(0, -2), fx!(0.1)), []);
    assert!((world.place[stands].position.x - Fx::ZERO).abs() < fx!(0.01));
}

#[test]
fn a_walker_brings_the_middle_of_its_collider_to_where_it_goes() {
    let mut world = World::empty(0);
    let walker = add(&mut world, vec2!(0, 1), foot());
    world.body.set(walker, Body { gravity: Fx::ZERO, ..Body::default() });
    let speed = Pathfinder { speed: fx!(4), ..Pathfinder::default() };
    world.pathfinder.set(walker, speed);
    world.pathfinder[walker].go_to(vec2!(4, 0));
    run(&mut world, 120);
    let at = world.place[walker].position;
    assert!((at.x - fx!(4)).abs() < fx!(0.1) && (at.y - fx!(1)).abs() < fx!(0.1), "{at:?}");
}
