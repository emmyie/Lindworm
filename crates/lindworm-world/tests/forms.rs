//! Colliders with other forms than boxes and circles.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Collider, EntityId, Form, Fx, Game, Look, Pad, Place, Points, Project, Scene,
    Shape, Tick, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
}

fn step(world: &mut World) {
    let number = world.tick;
    for system in World::SYSTEMS {
        (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
    }
}

fn run(world: &mut World, ticks: u32) {
    (0..ticks).for_each(|_| step(world));
}

fn fixed(world: &mut World, position: Vec2, collider: Collider) -> EntityId {
    let id = world.objects.add("Something");
    world.place.set(id, Place::at(position));
    world.collider.set(id, collider);
    id
}

fn loose(world: &mut World, position: Vec2, collider: Collider) -> EntityId {
    let id = fixed(world, position, collider);
    world.body.set(id, Body::default());
    id
}

fn form(form: Form, size: Vec2) -> Collider {
    Collider { form, size, ..Collider::default() }
}

fn free(points: &str) -> Collider {
    let points = Points::parse(points).unwrap();
    Collider { form: Form::Free, points, ..Collider::default() }
}

/// A world with a floor whose top is at 0.
fn with_floor() -> World {
    let mut world = World::empty(0);
    fixed(&mut world, vec2!(0, -1), form(Form::Box, vec2!(40, 2)));
    world
}

#[track_caller]
fn assert_close(value: Fx, expected: Fx, by: Fx) {
    assert!((value - expected).abs() <= by, "{value} should be close to {expected}");
}

fn degrees(world: &World, id: EntityId) -> Fx {
    Fx::parse(&world.place[id].angle.to_string()).unwrap()
}

/// A cross with four dents, 3 wide and high.
const CROSS: &str = "-0.5 -1.5, 0.5 -1.5, 0.5 -0.5, 1.5 -0.5, 1.5 0.5, 0.5 0.5, 0.5 1.5, -0.5 1.5, \
                     -0.5 0.5, -1.5 0.5, -1.5 -0.5, -0.5 -0.5";

#[test]
fn every_form_comes_to_rest_on_its_lowest_side() {
    let all = [
        (form(Form::Capsule, vec2!(2, 1)), fx!(0.5)),
        (form(Form::Triangle, vec2!(2, 1)), fx!(0.5)),
        (form(Form::Ramp, vec2!(2, 1)), fx!(0.5)),
        (form(Form::Hexagon, vec2!(2, 1.6)), fx!(0.8)),
        (free("-1 -0.5, 1 -0.5, 1 0.5, -1 0.5"), fx!(0.5)),
        (free(CROSS), fx!(1.5)),
        // A bridge that stands on two feet.
        (free("-2 -1, -1 -1, -1 0, 1 0, 1 -1, 2 -1, 2 1, -2 1"), fx!(1)),
    ];
    for (collider, height) in all {
        let mut world = with_floor();
        let id = loose(&mut world, Vec2::new(fx!(0.3), height + fx!(0.5)), collider.clone());
        run(&mut world, 300);
        let place = &world.place[id];
        assert_close(place.position.y, height, fx!(0.02));
        assert_close(place.position.x, fx!(0.3), fx!(0.02));
        assert_close(degrees(&world, id), fx!(0), fx!(0.3));
        assert!(world.body[id].velocity.length() < fx!(0.01), "{collider:?}");
    }
}

#[test]
fn a_diamond_falls_over_and_a_capsule_lies_down() {
    let mut world = with_floor();
    let diamond = loose(&mut world, vec2!(-5, 1), form(Form::Diamond, vec2!(2, 2)));
    let capsule = loose(&mut world, vec2!(5, 1.5), form(Form::Capsule, vec2!(1, 3)));
    world.place[diamond].angle = Angle::degrees(3);
    world.place[capsule].angle = Angle::degrees(3);
    run(&mut world, 600);
    // From the middle to the side of a square whose corners are 1 away.
    assert_close(world.place[diamond].position.y, fx!(0.707), fx!(0.03));
    assert_close(world.place[capsule].position.y, fx!(0.5), fx!(0.03));
}

/// Boxes and forms with corners of their own meet in different code.
#[test]
fn a_box_of_points_is_like_a_box() {
    let ends = [form(Form::Box, vec2!(1, 1)), free("-0.5 -0.5, 0.5 -0.5, 0.5 0.5, -0.5 0.5")].map(
        |collider| {
            let mut world = with_floor();
            fixed(&mut world, vec2!(3, 1), form(Form::Box, vec2!(1, 2)));
            let id = loose(&mut world, vec2!(0, 3), collider);
            world.place[id].angle = Angle::degrees(20);
            world.body[id] = Body { velocity: vec2!(4, 0), bounce: fx!(0.4), ..Body::default() };
            run(&mut world, 300);
            world.place[id].clone()
        },
    );
    let [as_box, as_points] = ends;
    assert_close(as_box.position.x, as_points.position.x, fx!(0.02));
    assert_close(as_box.position.y, as_points.position.y, fx!(0.02));
}

#[test]
fn a_ball_rolls_into_a_dent_and_stays_there() {
    let mut world = World::empty(0);
    let bowl = "-6 3, -5 3, -3 0, 3 0, 5 3, 6 3, 6 -1, -6 -1";
    fixed(&mut world, vec2!(0, 0), free(bowl));
    let balls = [fx!(-4), fx!(0), fx!(4)]
        .map(|x| loose(&mut world, Vec2::new(x, fx!(4)), form(Form::Round, vec2!(0.8, 0.8))));
    run(&mut world, 900);
    for id in balls {
        let position = world.place[id].position;
        assert_close(position.y, fx!(0.4), fx!(0.03));
        assert!(position.x.abs() < fx!(3), "{position:?}");
    }
}

/// The mirror of a ramp goes up to the other side.
#[test]
fn a_ramp_can_be_mirrored() {
    for (scale, way) in [(fx!(1), fx!(-1)), (fx!(-1), fx!(1))] {
        let mut world = World::empty(0);
        let mut ramp = form(Form::Ramp, vec2!(8, 4));
        ramp.friction = Fx::ZERO;
        let ramp = fixed(&mut world, vec2!(0, 0), ramp);
        world.place[ramp].scale.x = scale;
        let id = loose(&mut world, vec2!(0, 1), form(Form::Round, vec2!(0.5, 0.5)));
        run(&mut world, 40);
        assert!(world.place[id].position.x * way > fx!(1), "{:?}", world.place[id].position);
    }
}

/// On a ground with many dents, at the speed that something walks with.
#[test]
fn hills_can_be_walked_over() {
    let ground = "-10 0, -6 0, -4 1, -2 1.2, 0 0.6, 2 0.4, 4 1.5, 6 1.7, 8 0, 12 0, 12 -2, -10 -2";
    let walkers = [
        form(Form::Box, vec2!(0.8, 0.8)),
        form(Form::Round, vec2!(0.8, 0.8)),
        form(Form::Capsule, vec2!(0.6, 1.2)),
        form(Form::Hexagon, vec2!(0.8, 0.8)),
    ];
    for walker in walkers {
        let mut world = World::empty(0);
        fixed(&mut world, vec2!(0, 0), free(ground));
        let id = loose(&mut world, vec2!(-9, 1), Collider { friction: Fx::ZERO, ..walker.clone() });
        world.body[id].upright = true;
        let mut ticks = 0;
        while world.place[id].position.x < fx!(10) {
            ticks += 1;
            let position = world.place[id].position;
            assert!(ticks < 360, "{walker:?} got stuck at {position:?}");
            assert!(position.y > fx!(0.3) && position.y < fx!(3), "{walker:?} at {position:?}");
            world.body[id].velocity.x = fx!(5);
            step(&mut world);
        }
    }
}

/// Something that lies on a corner between two parts is held by both of them once.
#[test]
fn a_peak_where_parts_meet_holds_things() {
    let mut world = World::empty(0);
    fixed(&mut world, vec2!(0, 0), free("-3 0, -1 -1, 1 -1, 3 0, 1 0.2, 0 1, -1 0.2"));
    let id = loose(&mut world, vec2!(0, 1.6), form(Form::Box, vec2!(3, 0.5)));
    world.body[id].upright = true;
    run(&mut world, 300);
    let position = world.place[id].position;
    assert_close(position.y, fx!(1.25), fx!(0.02));
    assert_close(position.x, fx!(0), fx!(0.02));
}

/// How often two objects started to touch, and in how many directions at most.
fn touches(world: &mut World, id: EntityId, ticks: u32) -> (u32, u32) {
    let (mut new, mut most) = (0, 0);
    for _ in 0..ticks {
        step(world);
        new += world.touches.of(id).filter(|touch| touch.is_new).count() as u32;
        most = most.max(world.touches.of(id).count() as u32);
    }
    (new, most)
}

#[test]
fn a_form_of_many_parts_is_touched_once() {
    let mut world = World::empty(0);
    let goal = Collider { solid: false, ..free(CROSS) };
    fixed(&mut world, vec2!(0, 0), goal);
    let id = loose(&mut world, vec2!(-4, 0.1), form(Form::Round, vec2!(0.4, 0.4)));
    world.body[id] = Body { velocity: vec2!(2, 0), gravity: Fx::ZERO, ..Body::default() };
    // It also is inside where the parts meet, and must not leave in between.
    assert_eq!(touches(&mut world, id, 240), (1, 1));
}

#[test]
fn a_floor_and_a_wall_of_the_same_form_are_two_touches() {
    let mut world = World::empty(0);
    let corner = fixed(&mut world, vec2!(0, 0), free("-5 0, 3 0, 3 4, 4 4, 4 -1, -5 -1"));
    let id = loose(&mut world, vec2!(1, 0.6), form(Form::Box, vec2!(1, 1)));
    world.body[id].upright = true;
    for _ in 0..60 {
        world.body[id].velocity.x = fx!(3);
        step(&mut world);
    }
    let found: Vec<Vec2> = world.touches.of(id).map(|touch| touch.away).collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().any(|away| away.y > fx!(0.99)) && found.iter().any(|away| away.x < fx!(-0.99))
    );
    assert_eq!(world.touches.of(corner).count(), 2);
}

/// Also a capsule that is as wide as it is high, which is a circle with another name.
#[test]
fn every_form_holds_every_other_one() {
    let kinds = [
        form(Form::Box, vec2!(1, 1)),
        form(Form::Round, vec2!(1, 1)),
        form(Form::Capsule, vec2!(1, 1)),
        form(Form::Capsule, vec2!(1, 0.6)),
        form(Form::Triangle, vec2!(1, 1)),
        form(Form::Ramp, vec2!(1, 1)),
        form(Form::Diamond, vec2!(1, 1)),
        form(Form::Hexagon, vec2!(1, 1)),
        free("-0.5 -0.5, 0.5 -0.5, 0.5 0.5, -0.5 0.5"),
    ];
    for lower in &kinds {
        for upper in &kinds {
            let mut world = World::empty(0);
            let below = fixed(&mut world, vec2!(0, 0), lower.clone());
            let id = loose(&mut world, vec2!(0, 1.5), upper.clone());
            let touched = (0..60).any(|_| {
                step(&mut world);
                world.touches.between(id, below).is_some()
            });
            assert!(touched, "{:?} fell through {:?}", upper.form, lower.form);
            assert!(world.place[id].position.y > fx!(0.3));
        }
    }
}

/// Thin and pointed things too, wherever they are hit.
#[test]
fn nothing_leaves_a_closed_room() {
    // A ring with a gap that is closed by a box.
    let ring = "0 0, 16 0, 16 10, 9 10, 9 9, 12 9, 15 7, 15 1, 11 1, 10 2, 8 2.5, 6 1, 5 1, 5 3, 4 3, \
                4 1, 2 1, 1 2, 1 9, 7 9, 7 10, 0 10";
    for turn in [0, 25] {
        let mut world = World::empty(3);
        let room = fixed(&mut world, vec2!(-8, -5), free(ring));
        world.place[room].angle = Angle::degrees(turn);
        let lid = world.place[room].point(vec2!(8, 10));
        let lid = fixed(&mut world, lid, form(Form::Box, vec2!(4, 2)));
        world.place[lid].angle = Angle::degrees(turn);
        let kinds = [
            form(Form::Box, vec2!(0.7, 0.4)),
            form(Form::Round, vec2!(0.6, 0.6)),
            form(Form::Capsule, vec2!(0.4, 1)),
            form(Form::Triangle, vec2!(0.9, 0.7)),
            form(Form::Ramp, vec2!(0.9, 0.5)),
            form(Form::Diamond, vec2!(0.5, 0.8)),
            form(Form::Hexagon, vec2!(0.8, 0.7)),
            free("-0.4 -0.4, 0.4 -0.4, 0.4 -0.1, 0 -0.1, 0 0.4, -0.4 0.4"),
        ];
        let mut all = Vec::new();
        for (kind, place) in kinds.iter().cycle().take(16).zip(0..) {
            let inner = Vec2::new(Fx::int(3 + place % 8), Fx::int(5 + place / 8 * 2));
            let position = world.place[room].point(inner);
            let id = loose(&mut world, position, kind.clone());
            world.body[id].bounce = fx!(0.9);
            all.push(id);
        }
        for tick in 0..900 {
            if tick % 60 == 0 {
                for id in &all {
                    let kick = |random: &mut lindworm::Rng| random.between(fx!(-35), fx!(35));
                    world.body[*id].velocity =
                        Vec2::new(kick(&mut world.random), kick(&mut world.random));
                }
            }
            step(&mut world);
            for id in &all {
                let inner = world.place[room].inner_point(world.place[*id].position);
                // The middle of a ramp is on its slope, and what lies there sinks in a little.
                let is_inside = (fx!(0.99)..fx!(15.01)).contains(&inner.x)
                    && (fx!(0.99)..fx!(9.01)).contains(&inner.y);
                let kind = &world.collider[*id];
                assert!(is_inside, "turned {turn}, tick {tick}: {inner:?} of {kind:?}");
            }
        }
        for id in &all {
            world.body[*id].bounce = Fx::ZERO;
        }
        run(&mut world, 600);
        for id in &all {
            let speed = world.body[*id].velocity.length();
            assert!(speed < fx!(0.3), "turned {turn}: {speed} at {:?}", world.place[*id]);
        }
    }
}

#[test]
fn a_free_form_without_points_or_size_does_nothing() {
    let mut world = with_floor();
    let empty = Collider { form: Form::Free, ..Collider::default() };
    let id = loose(&mut world, vec2!(0, 2), empty);
    let flat = loose(&mut world, vec2!(3, 2), free(CROSS));
    world.place[flat].scale.y = Fx::ZERO;
    run(&mut world, 60);
    assert!(world.place[id].position.y < fx!(-3) && world.place[flat].position.y < fx!(-3));
    assert_eq!(world.touches.iter().count(), 0);
}

#[test]
fn a_shape_is_drawn_where_its_collider_is() {
    let mut world = World::empty(0);
    let id = world.objects.add("Hill");
    world.place.set(id, Place { scale: vec2!(-2, 1), ..Place::at(vec2!(10, 0)) });
    let points = Points::parse("1 0, 5 0, 5 2").unwrap();
    world.shape.set(id, Shape { form: Form::Free, points, ..Shape::default() });
    let item = world.picture().items.remove(0);
    assert_eq!((item.center, item.half), (vec2!(4, 1), vec2!(4, 1)));
    let Look::Shape { corners, .. } = item.look else { panic!("it is a shape") };
    assert_eq!(*corners, [vec2!(1, -1), vec2!(-1, -1), vec2!(-1, 1)]);
}

const SCENE: &str = "lindworm-scene 1

object 00000001 Ground
  collider
    form Free
    points -10 0, -4 0.5, 0 -1, 5 1, 9 0.8, 10 4, 11 4, 11 -3, -11 -3, -11 3, -10 3
  place
    position 0 -2

object 00000002 Star
  place
    position -3 4
    angle 20
  collider
    form Free
    points 0 1, -0.3 0.3, -1 0.2, -0.4 -0.3, -0.6 -1, 0 -0.6, 0.6 -1, 0.4 -0.3, 1 0.2, 0.3 0.3
  body
    bounce 0.5
    spin 90

object 00000003 Capsule
  place
    position 1 5
    angle 70
  collider
    size 2 0.8
    form Capsule
  body
    weight 3

object 00000004 Triangle
  place
    position 3 3
  collider
    form Triangle
  body
    velocity -3 2

object 00000005 Ball
  place
    position 4 6
  collider
    form Round
  body
    bounce 0.8
";

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_with_free_forms_repeat_exactly() {
    let scene = Scene::parse(SCENE).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    for _ in 0..600 {
        history.push(&[Pad::default()]).unwrap();
    }
    let end = history.at(600);
    assert_eq!(end.hash(), 0x7c0e_73bc_a59d_b327, "{:#x}", end.hash());
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}
