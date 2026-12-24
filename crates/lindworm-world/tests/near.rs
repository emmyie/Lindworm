//! Asks what is near a place.

extern crate lindworm_world as lindworm;

use lindworm::{Angle, Collider, EntityId, Form, Fx, Place, Points, Project, Rng, Vec2, fx, vec2};

lindworm::project! {
    components {}
    systems { lindworm::physics }
}

fn add(world: &mut World, place: Place, collider: Collider) -> EntityId {
    let id = world.objects.add("Something");
    world.place.set(id, place);
    world.collider.set(id, collider);
    id
}

fn between(random: &mut Rng, low: Fx, high: Fx) -> Vec2 {
    Vec2::new(random.between(low, high), random.between(low, high))
}

/// Every form in many sizes, turned, mirrored, and inside of each other.
fn add_many(world: &mut World) {
    let hook = "-1 -1, 1 -1, 1 -0.5, 0 -0.5, 0 1, 2 2, -1 1.5";
    let forms = [
        Form::Box,
        Form::Round,
        Form::Capsule,
        Form::Triangle,
        Form::Ramp,
        Form::Diamond,
        Form::Hexagon,
        Form::Free,
    ];
    let mut before = None;
    for (form, number) in forms.into_iter().cycle().take(80).zip(0..) {
        let mut random = Rng::new(number, 0);
        let mut place = Place::at(between(&mut random, fx!(-8), fx!(8)));
        place.angle = Angle::degrees(random.below(360) as i32);
        place.scale = between(&mut random, fx!(-1.5), fx!(1.5));
        let size = between(&mut random, fx!(0.2), fx!(3));
        let points = Points::parse(hook).unwrap();
        let solid = random.below(2) == 0;
        let id = add(world, place, Collider { form, size, points, solid, ..Collider::default() });
        if number % 5 == 0 {
            world.objects.get_mut(id).unwrap().parent = before;
        }
        before = Some(id);
    }
}

/// A round collider at the same place has to touch the same objects.
#[test]
fn it_finds_what_a_circle_touches() {
    let mut world = World::empty(0);
    add_many(&mut world);
    let mut random = Rng::new(7, 0);
    let mut most = 0;
    for _ in 0..200 {
        let position = between(&mut random, fx!(-10), fx!(10));
        let radius = random.between(fx!(0.05), fx!(4));
        let mut found = world.near(position, radius);
        most = most.max(found.len());
        found.sort();

        let size = vec2!(2, 2) * radius;
        let circle = Collider { form: Form::Round, size, ..Collider::default() };
        let circle = add(&mut world, Place::at(position), circle);
        lindworm::physics(&mut world);
        let mut touched: Vec<EntityId> =
            world.touches.of(circle).map(|touch| touch.other).collect();
        touched.dedup();
        world.objects.remove(circle);
        world.collider.remove(circle);
        assert_eq!(found, touched, "{radius} around {position:?}");
    }
    assert!(most > 20, "{most}");
}

#[test]
fn the_closest_comes_first() {
    let mut world = World::empty(0);
    let round = Collider { form: Form::Round, ..Collider::default() };
    let long = Collider { size: vec2!(9, 1), ..Collider::default() };
    let far = add(&mut world, Place::at(vec2!(3, 0)), round.clone());
    let wall = add(&mut world, Place::at(vec2!(-6, 0)), long);
    let twins = [0; 2].map(|_| add(&mut world, Place::at(vec2!(0, 1)), round.clone()));
    let around = add(&mut world, Place::default(), round);
    let all = [around, twins[0], twins[1], wall, far];
    assert_eq!(world.near(Vec2::ZERO, fx!(2.5)), all, "from the edge, not the middle");
    assert_eq!(world.near(Vec2::ZERO, fx!(2.4)), all[..4]);
    assert_eq!(world.near(Vec2::ZERO, Fx::ZERO), [around]);
    assert_eq!(world.near(vec2!(0, 9), fx!(1)), []);
}

#[test]
fn it_can_be_asked_everywhere() {
    let mut world = World::empty(0);
    let edge = Place::at(Vec2::new(Fx::MAX, Fx::MIN));
    let id = add(&mut world, edge, Collider { size: vec2!(9000, 9000), ..Collider::default() });
    let flat = Collider { size: vec2!(0, 1), ..Collider::default() };
    add(&mut world, Place::default(), flat);
    assert_eq!(world.near(Vec2::ZERO, fx!(1)), [], "something flat is never touched either");
    for position in [vec2!(0, 0), Vec2::new(Fx::MIN, Fx::MAX), Vec2::new(Fx::MAX, Fx::MIN)] {
        let found = world.near(position, Fx::MAX);
        assert!(found.len() <= 1 && found.iter().all(|it| *it == id));
    }
    assert_eq!(world.near(Vec2::new(Fx::MAX, Fx::MIN), Fx::ZERO), [id]);
}
