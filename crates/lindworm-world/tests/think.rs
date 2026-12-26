//! Many objects decide at once what to do, and it is the same as one after the other.

extern crate lindworm_world as lindworm;

use lindworm::{Collider, Fx, Pad, Place, Project, Scene, Vec2, fx, vec2};
use lindworm_crew::use_cores;
use lindworm_sim::{EntityId, Sim};

lindworm::project! {
    components {}
    systems { ask }
}

fn add(world: &mut World, at: Vec2) -> EntityId {
    let id = world.objects.add("one");
    world.place.set(id, Place::at(at));
    world.collider.set(id, Collider::default());
    id
}

/// Who is near, and what is on the way to the middle.
fn look_around(world: &World, id: EntityId) -> (Vec<EntityId>, Vec<EntityId>) {
    let at = world.place[id].position;
    let on_way = world.on_line(at, vec2!(20, 5)).into_iter().map(|hit| hit.object).collect();
    (world.near(at, fx!(2)), on_way)
}

/// More and more things that move about. Each tick they all look around, together and then one
/// after the other.
fn ask(world: &mut World) {
    for number in 0..40 {
        let at = Vec2::new(Fx::int(number), Fx::int(world.tick as i32 % 13));
        add(world, at);
    }
    let ids = world.place.ids();
    for id in ids.iter().skip((world.tick % 7) as _).step_by(7) {
        world.place[*id].position.x += fx!(0.75);
    }
    // Nobody has asked since the changes above, so the answers have to take them over.
    let together = world.think_together(ids.clone(), look_around);
    let one_by_one: Vec<_> = ids.iter().map(|id| (*id, look_around(world, *id))).collect();
    assert_eq!(together, one_by_one);
    assert!(together.iter().any(|(_, (near, on_way))| near.len() > 2 && on_way.len() > 2));
    // The next question has to see what changes from here on.
    let moved = ids[ids.len() / 2];
    world.place[moved].position = vec2!(500, 500);
    assert_eq!(world.near(vec2!(500, 500), fx!(1)), [moved]);
    world.place[moved].position = vec2!(3, 3);
}

#[test]
fn any_number_of_threads_answers_like_one_after_the_other() {
    for cores in [1, 8, 24] {
        use_cores(cores);
        let mut sim = Sim::<World>::new(0, &Scene::default());
        for _ in 0..12 {
            sim.step(&[Pad::default()]);
        }
        assert_eq!(sim.game().place.ids().len(), 480);
    }
}

#[test]
fn every_object_of_the_list_gets_an_answer_in_order() {
    use_cores(8);
    let mut world = World::empty(0);
    for count in [0, 1, 2, 63, 64, 65, 500] {
        let ids: Vec<EntityId> = (0..count).map(|_| add(&mut world, vec2!(1, 1))).collect();
        let base = 7;
        let answers = world.think_together(ids.clone(), move |world, id| {
            world.objects.name(id).len() as i32 + base
        });
        assert_eq!(answers, ids.iter().map(|id| (*id, 10)).collect::<Vec<_>>(), "{count}");
    }
    // The world is there again, with everything in it.
    assert_eq!(world.objects.iter().count(), 695);
}
