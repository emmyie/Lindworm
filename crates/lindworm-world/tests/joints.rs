//! Motors, limits, rails and what breaks.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Collider, EntityId, Fx, Game, Hinge, Pad, Place, Rail, Scene, Tick, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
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

fn fixed(world: &mut World, position: Vec2, size: Vec2) -> EntityId {
    let id = world.objects.add("Still");
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider { size, ..Collider::default() });
    id
}

fn body(world: &mut World, position: Vec2, size: Vec2, weight: Fx) -> EntityId {
    let id = fixed(world, position, size);
    world.body.set(id, Body { weight, ..Body::default() });
    id
}

/// A small weight that hangs on the background one unit to the left of its middle.
fn arm(world: &mut World, hinge: Hinge) -> EntityId {
    let id = body(world, vec2!(1, 0), vec2!(0.2, 0.2), fx!(1));
    world.hinge.set(id, Hinge { at: vec2!(-1, 0), ..hinge });
    id
}

fn rail(world: &mut World, size: Vec2, weight: Fx, rail: Rail) -> EntityId {
    let id = body(world, vec2!(0, 0), size, weight);
    world.rail.set(id, rail);
    id
}

/// In degrees, from -180 to 180.
fn angle(world: &World, id: EntityId) -> Fx {
    Fx::parse(&world.place[id].angle.to_string()).unwrap()
}

#[track_caller]
fn assert_close(value: Fx, expected: Fx, by: Fx) {
    assert!((value - expected).abs() <= by, "{value} should be close to {expected}");
}

#[test]
fn a_motor_turns_at_its_speed() {
    let mut world = World::empty(0);
    let wheel = body(&mut world, vec2!(0, 0), vec2!(2, 2), fx!(3));
    world
        .hinge
        .set(wheel, Hinge { motor_speed: fx!(90), motor_force: fx!(50), ..Hinge::default() });
    run(&mut world, 60);
    assert_close(angle(&world, wheel), fx!(90), fx!(3));
    run(&mut world, 120);
    assert_close(angle(&world, wheel), fx!(-90), fx!(4));
}

#[test]
fn a_motor_lifts_what_its_force_says() {
    let turned = |force: Fx| {
        let mut world = World::empty(0);
        let motor = Hinge { motor_speed: fx!(45), motor_force: force, ..Hinge::default() };
        let id = arm(&mut world, motor);
        run(&mut world, 60);
        angle(&world, id)
    };
    // The weight is 1 and hangs one unit out, so a force of 1 just holds it.
    assert!(turned(fx!(1.2)) > fx!(30), "{}", turned(fx!(1.2)));
    assert!(turned(fx!(0.8)) < fx!(-30), "{}", turned(fx!(0.8)));
}

#[test]
fn a_motor_without_a_speed_holds_it_still() {
    let mut world = World::empty(0);
    let id = arm(&mut world, Hinge { motor_force: fx!(2), ..Hinge::default() });
    run(&mut world, 120);
    assert_close(angle(&world, id), fx!(0), fx!(0.1));
}

#[test]
fn limits_stop_what_falls_and_what_a_motor_turns() {
    let mut world = World::empty(0);
    let limits = Hinge { limited: true, lowest: fx!(-30), highest: fx!(45), ..Hinge::default() };
    let falls = arm(&mut world, limits.clone());
    run(&mut world, 180);
    assert_close(angle(&world, falls), fx!(-30), fx!(0.2));

    let mut world = World::empty(0);
    let motor = Hinge { motor_speed: fx!(180), motor_force: fx!(5), ..limits };
    let turns = arm(&mut world, motor);
    run(&mut world, 120);
    assert_close(angle(&world, turns), fx!(45), fx!(0.2));
}

#[test]
fn a_hinge_breaks_under_more_than_it_bears() {
    let hung = |weight: Fx| {
        let mut world = World::empty(0);
        let id = body(&mut world, vec2!(0, 0), vec2!(1, 1), weight);
        world.hinge.set(id, Hinge { breaks_at: fx!(3), ..Hinge::default() });
        run(&mut world, 60);
        (world.hinge[id].is_broken(), world.place[id].position.y)
    };
    let (is_broken, height) = hung(fx!(2));
    assert!(!is_broken);
    assert_close(height, fx!(0), fx!(0.01));
    let (is_broken, height) = hung(fx!(5));
    assert!(is_broken);
    assert!(height < fx!(-5), "{height}");
}

#[test]
fn a_rail_holds_it_on_its_line_and_it_never_turns() {
    let mut world = World::empty(0);
    let id = rail(&mut world, vec2!(1, 1), fx!(1), Rail::default());
    // Pushed aside and spun, under gravity.
    world.body[id].velocity = vec2!(3, 4);
    world.body[id].spin = fx!(400);
    world.body[id].drag = Fx::ZERO;
    run(&mut world, 60);
    let place = &world.place[id];
    assert_close(place.position.x, fx!(3), fx!(0.05));
    assert_close(place.position.y, fx!(0), fx!(0.01));
    assert_close(angle(&world, id), fx!(0), fx!(0.1));
}

#[test]
fn a_rail_can_go_any_way_and_stops_at_its_ends() {
    let mut world = World::empty(0);
    let slope = Rail { direction: fx!(-45), limited: true, highest: fx!(2), ..Rail::default() };
    let id = rail(&mut world, vec2!(1, 1), fx!(1), slope);
    run(&mut world, 240);
    // It slid down the line to its end, which is 2 units away.
    let at = world.place[id].position;
    assert_close(at.x, fx!(1.414), fx!(0.03));
    assert_close(at.y, fx!(-1.414), fx!(0.03));
}

#[test]
fn a_lift_on_a_rail_carries_what_is_on_it() {
    let mut world = World::empty(0);
    let motor = Rail {
        direction: fx!(90),
        motor_speed: fx!(1),
        motor_force: fx!(10),
        limited: true,
        highest: fx!(3),
        ..Rail::default()
    };
    let lift = rail(&mut world, vec2!(3, 0.5), fx!(2), motor);
    let load = body(&mut world, vec2!(0, 0.75), vec2!(1, 1), fx!(2));
    run(&mut world, 120);
    assert_close(world.place[lift].position.y, fx!(2), fx!(0.05));
    assert_close(world.place[load].position.y, fx!(2.75), fx!(0.05));
    run(&mut world, 180);
    assert_close(world.place[lift].position.y, fx!(3), fx!(0.02));
    assert_close(world.place[load].position.y, fx!(3.75), fx!(0.05));
    assert!(!world.touches.is_asleep(lift), "a motor keeps it awake");
}

#[test]
fn a_rail_slides_back_with_a_spring_and_breaks_under_too_much() {
    let mut world = World::empty(0);
    let spring = Rail { direction: fx!(90), spring: fx!(2), ..Rail::default() };
    let id = rail(&mut world, vec2!(1, 1), fx!(1), spring);
    world.body[id].velocity = vec2!(0, 5);
    world.body[id].gravity = Fx::ZERO;
    world.body[id].drag = fx!(3);
    run(&mut world, 300);
    assert_close(world.place[id].position.y, fx!(0), fx!(0.02));

    let sideways = |weight: Fx| {
        let mut world = World::empty(0);
        let id =
            rail(&mut world, vec2!(1, 1), weight, Rail { breaks_at: fx!(3), ..Rail::default() });
        run(&mut world, 60);
        (world.rail[id].is_broken(), world.place[id].position.y)
    };
    assert!(!sideways(fx!(2)).0);
    let (is_broken, height) = sideways(fx!(5));
    assert!(is_broken && height < fx!(-5), "{is_broken} {height}");
}

#[test]
fn a_rail_on_something_that_moves_moves_with_it() {
    let mut world = World::empty(0);
    let cart = body(&mut world, vec2!(0, 0), vec2!(1, 1), fx!(50));
    world.body[cart].gravity = Fx::ZERO;
    // Pulling on something above it would turn it otherwise.
    world.body[cart].upright = true;
    world.body[cart].velocity = vec2!(2, 0);
    let slide = Rail { to: Some(cart), direction: fx!(90), ..Rail::default() };
    let id = body(&mut world, vec2!(0, 3), vec2!(1, 1), fx!(1));
    world.body[id].gravity = Fx::ZERO;
    world.rail.set(id, slide);
    run(&mut world, 120);
    assert_close(world.place[id].position.x, world.place[cart].position.x, fx!(0.05));
    assert_close(world.place[id].position.y - world.place[cart].position.y, fx!(3), fx!(0.02));
}

#[test]
fn what_is_held_together_hits_each_other_only_if_told_to() {
    let swung = |collides: bool| {
        let mut world = World::empty(0);
        let post = fixed(&mut world, vec2!(0, -1), vec2!(0.5, 1));
        let id = body(&mut world, vec2!(1, 0), vec2!(1.6, 0.2), fx!(1));
        world
            .hinge
            .set(id, Hinge { to: Some(post), at: vec2!(-1, 0), collides, ..Hinge::default() });
        world.body[id].drag = fx!(2);
        run(&mut world, 240);
        angle(&world, id)
    };
    assert_close(swung(false), fx!(-90), fx!(3));
    // The post is in the way.
    assert!(swung(true) > fx!(-75), "{}", swung(true));
}

#[test]
fn a_rule_that_changes_a_motor_wakes_what_sleeps() {
    let mut world = World::empty(0);
    let rest = Rail { motor_force: fx!(5), ..Rail::default() };
    let id = rail(&mut world, vec2!(1, 1), fx!(1), rest);
    run(&mut world, 120);
    assert!(world.touches.is_asleep(id), "with a speed of 0, nothing happens");
    world.rail[id].motor_speed = fx!(1);
    run(&mut world, 60);
    assert_close(world.place[id].position.x, fx!(1), fx!(0.05));
}

const MACHINES: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -6
  collider
    size 30 1

object 00000002 Wheel
  place
    position -4 0
  collider
    form Round
    size 2 2
  body
  hinge
    motor_speed 120
    motor_force 4

object 00000003 Arm
  place
    position -2 0
  collider
    size 2 0.2
  body
  hinge
    to 00000002
    at -1 0
    limited true
    lowest -40
    highest 20
    breaks_at 40

object 00000004 Lift
  place
    position 3 -4
  collider
    size 3 0.4
  body
  rail
    direction 90
    limited true
    highest 4
    motor_speed 1.5
    motor_force 8

object 00000005 Box
  place
    position 3 -3
  collider
  body

object 00000006 Drawer
  place
    position 0 2
  collider
  body
    velocity 3 0
  rail
    spring 1
    breaks_at 1.5

object 00000007 Weight
  place
    position 0 5
  collider
    form Round
  body
    weight 4
";

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_with_motors_and_rails_repeat_exactly() {
    let scene = Scene::parse(MACHINES).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    for _ in 0..400 {
        history.push(&[Pad::default()]).unwrap();
    }
    let end = history.at(400);
    assert_eq!(end.hash(), 0xdb86_d7fb_f0f0_3bbf, "{:#x}", end.hash());
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

/// An angle is read from -180 to 180, so both ends are where it goes over from one to the other.
#[test]
fn a_limit_of_half_a_turn_holds() {
    let ends = [
        (fx!(-90), fx!(180), fx!(180)),
        (fx!(-180), fx!(90), fx!(-180)),
        // Both ends at once, with a little left between them.
        (fx!(-180), fx!(180), fx!(180)),
        (fx!(-180), fx!(180), fx!(-180)),
    ];
    for (lowest, highest, motor_speed) in ends {
        let mut world = World::empty(0);
        let limits = Hinge { limited: true, lowest, highest, ..Hinge::default() };
        let id = arm(&mut world, Hinge { motor_speed, motor_force: fx!(5), ..limits });
        let end = if motor_speed > Fx::ZERO { highest } else { lowest };
        for _ in 0..30 {
            run(&mut world, 10);
            // It never comes out on the other side.
            let at = angle(&world, id);
            assert!(at * end >= Fx::ZERO || at.abs() > fx!(170), "{at} on the way to {end}");
        }
        let short = if highest - lowest == fx!(360) { fx!(2) } else { Fx::ZERO };
        assert_close(angle(&world, id).abs(), fx!(180) - short, fx!(0.5));
    }
}

/// A limit wider than a full turn still holds, with the same little left between its ends.
#[test]
fn a_limit_wider_than_a_turn_holds() {
    let mut world = World::empty(0);
    let limits = Hinge { limited: true, lowest: fx!(-200), highest: fx!(200), ..Hinge::default() };
    let id = arm(&mut world, Hinge { motor_speed: fx!(180), motor_force: fx!(5), ..limits });
    let mut previous = angle(&world, id);
    for _ in 0..300 {
        run(&mut world, 1);
        let at = angle(&world, id);
        // It never goes over the end to the other side.
        assert!((at - previous).abs() < fx!(90), "{previous} to {at} went over the end");
        previous = at;
    }
    assert_close(angle(&world, id).abs(), fx!(178), fx!(0.5));
}

/// A post with a hinge and a rail. What the one holds falls asleep and wakes, and the other one
/// is as it was before.
#[test]
fn a_rail_stays_as_it_was_when_a_hinge_beside_it_wakes() {
    let mut world = World::empty(0);
    let post = world.objects.add("Post");
    world.place.set(post, Place::default());
    let hangs = body(&mut world, vec2!(0, -1), vec2!(0.2, 0.2), fx!(1));
    let cart = body(&mut world, vec2!(5, 0), vec2!(0.5, 0.5), fx!(1));
    world.body[cart].gravity = Fx::ZERO;
    world.hinge.set(post, Hinge { to: Some(hangs), ..Hinge::default() });
    let motor = Rail { motor_speed: fx!(1), motor_force: fx!(50), ..Rail::default() };
    world.rail.set(post, Rail { to: Some(cart), limited: true, highest: fx!(2), ..motor });
    run(&mut world, 300);
    assert!(world.touches.is_asleep(hangs) && !world.touches.is_asleep(cart));
    assert_close(world.place[cart].position.x, fx!(3), fx!(0.05));
    world.body[hangs].velocity = vec2!(1, 0);
    run(&mut world, 200);
    assert_close(world.place[cart].position.x, fx!(3), fx!(0.05));
}
