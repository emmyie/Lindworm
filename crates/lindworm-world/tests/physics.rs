//! How things with a body behave together.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Collider, EntityId, Form, Fx, Game, Hinge, Pad, Place, Scene, Tick, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
}

const BOX: Vec2 = vec2!(1, 1);

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

fn fixed(world: &mut World, name: &str, position: Vec2, size: Vec2) -> EntityId {
    let id = world.objects.add(name);
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider { size, ..Collider::default() });
    id
}

fn loose(world: &mut World, name: &str, position: Vec2, size: Vec2) -> EntityId {
    let id = fixed(world, name, position, size);
    world.body.set(id, Body::default());
    id
}

fn ball(world: &mut World, name: &str, position: Vec2) -> EntityId {
    let id = loose(world, name, position, BOX);
    world.collider[id].form = Form::Round;
    id
}

/// A world with a floor whose top is at 0.
fn with_floor() -> World {
    let mut world = World::empty(0);
    fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
    world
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
fn a_pile_stands_still() {
    let mut world = with_floor();
    let heights = (0..12).map(|floor| Fx::int(floor) + fx!(0.5));
    let pile: Vec<_> =
        heights.map(|y| loose(&mut world, "Box", Vec2::new(fx!(0), y), BOX)).collect();
    run(&mut world, 600);
    for (id, height) in pile.iter().zip(0..) {
        let position = world.place[*id].position;
        assert_close(position.x, fx!(0), fx!(0.01));
        assert_close(position.y, Fx::int(height) + fx!(0.5), fx!(0.03));
        assert_close(angle(&world, *id), fx!(0), fx!(0.1));
    }
}

#[test]
fn weight_decides_who_gives_way() {
    let speeds_after_a_hit = |weight: Fx| {
        let mut world = World::empty(0);
        let hitting = ball(&mut world, "Hitting", vec2!(-3, 0));
        let hit = ball(&mut world, "Hit", vec2!(0, 0));
        for id in [hitting, hit] {
            world.body[id].gravity = fx!(0);
        }
        world.body[hitting].weight = weight;
        world.body[hitting].velocity = vec2!(6, 0);
        run(&mut world, 60);
        [hitting, hit].map(|id| world.body[id].velocity.x)
    };
    // Nothing bounces here, so both go on together with the shared momentum.
    for (weight, together) in [(fx!(1), fx!(3)), (fx!(5), fx!(5)), (fx!(0.2), fx!(1))] {
        for speed in speeds_after_a_hit(weight) {
            assert_close(speed, together, fx!(0.02));
        }
    }
}

#[test]
fn something_light_carries_something_heavy() {
    let mut world = with_floor();
    let light = loose(&mut world, "Light", vec2!(0, 0.5), BOX);
    let heavy = loose(&mut world, "Heavy", vec2!(0, 2), vec2!(2, 2));
    world.body[heavy].weight = fx!(100);
    run(&mut world, 600);
    assert_close(world.place[light].position.y, fx!(0.5), fx!(0.05));
    assert_close(world.place[heavy].position.y, fx!(2), fx!(0.05));
}

#[test]
fn friction_holds_until_the_slope_is_too_steep() {
    let slides = |degrees: i32, friction: Fx| {
        let mut world = World::empty(0);
        let slope = fixed(&mut world, "Slope", vec2!(0, 0), vec2!(100, 1));
        let turned = Angle::degrees(degrees);
        let id = loose(&mut world, "Box", vec2!(0, 1).turned_by(turned), BOX);
        for id in [slope, id] {
            world.place[id].angle = turned;
            world.collider[id].friction = friction;
        }
        let start = world.place[id].position;
        run(&mut world, 60);
        (world.place[id].position - start).length()
    };
    // The tangent of 26.6 degrees is 0.5.
    assert!(slides(25, fx!(0.5)) < fx!(0.02));
    assert!(slides(30, fx!(0.5)) > fx!(0.5));
    // Without friction, half of 20 * sin(25 degrees) in the first second.
    assert_close(slides(25, fx!(0)), fx!(4.23), fx!(0.06));
}

#[test]
fn things_tip_over_an_edge_unless_they_stay_upright() {
    let mut world = with_floor();
    fixed(&mut world, "Table", vec2!(0, 1), vec2!(2, 2));
    let tipping = loose(&mut world, "Tipping", vec2!(1.2, 2.5), BOX);
    run(&mut world, 120);
    assert!(world.place[tipping].position.y < fx!(1), "it fell off");

    world.place[tipping] = Place::at(vec2!(1.2, 2.5));
    world.body[tipping] = Body { upright: true, ..Body::default() };
    run(&mut world, 120);
    assert_close(world.place[tipping].position.y, fx!(2.5), fx!(0.01));
    assert_eq!(world.place[tipping].angle, Angle::default());
}

#[test]
fn a_hit_changes_no_spin_that_a_rule_gave_to_something_upright() {
    let mut world = World::empty(0);
    let hitting = ball(&mut world, "Hitting", vec2!(-3, 0.4));
    let turning = loose(&mut world, "Turning", Vec2::ZERO, BOX);
    for id in [hitting, turning] {
        world.body[id].gravity = fx!(0);
    }
    world.body[hitting].velocity = vec2!(8, 0);
    world.body[turning].spin = fx!(90);
    world.body[turning].upright = true;
    run(&mut world, 60);
    assert!(world.body[turning].velocity.x > fx!(1), "it was hit");
    assert_close(world.body[turning].spin, fx!(90), fx!(0.01));
}

/// Next to each other is not inside of each other yet.
#[test]
fn what_is_not_solid_notices_only_what_is_inside() {
    let mut world = World::empty(0);
    let goal = fixed(&mut world, "Goal", Vec2::ZERO, BOX);
    world.collider[goal].solid = false;
    let id = loose(&mut world, "Box", vec2!(1, 0), BOX);
    world.body[id].gravity = fx!(0);
    run(&mut world, 1);
    assert!(world.touches.between(id, goal).is_none());
    world.place[id].position.x = fx!(0.99);
    run(&mut world, 1);
    assert!(world.touches.between(id, goal).is_some());
}

#[test]
fn balls_roll() {
    let mut world = with_floor();
    let id = ball(&mut world, "Ball", vec2!(0, 0.5));
    world.body[id].velocity.x = fx!(3);
    run(&mut world, 120);
    let Body { velocity, spin, .. } = world.body[id];
    // A third of the speed went into rolling.
    assert_close(velocity.x, fx!(2), fx!(0.05));
    let rim = -spin * Fx::ratio(355, 113 * 180) * fx!(0.5);
    assert_close(rim, velocity.x, fx!(0.02));
}

#[test]
fn a_seesaw_tips_to_the_heavier_side() {
    let plank_after = |left: Fx, right: Fx, spring: Fx| {
        let mut world = World::empty(0);
        let plank = loose(&mut world, "Plank", vec2!(0, 0), vec2!(8, 0.5));
        world.body[plank].drag = fx!(1);
        world.hinge.set(plank, Hinge { spring, ..Hinge::default() });
        for (weight, x) in [(left, fx!(-2)), (right, fx!(2))] {
            let id = loose(&mut world, "Box", Vec2::new(x, fx!(0.75)), BOX);
            world.body[id].weight = weight;
        }
        run(&mut world, 30);
        assert_close(world.place[plank].position.length(), fx!(0), fx!(0.01));
        angle(&world, plank)
    };
    assert_close(plank_after(fx!(2), fx!(2), fx!(0)), fx!(0), fx!(0.1));
    assert!(plank_after(fx!(2), fx!(3), fx!(0)) < fx!(-3));
    assert!(plank_after(fx!(3), fx!(2), fx!(0)) > fx!(3));
    let held = plank_after(fx!(3), fx!(2), fx!(1));
    assert!(held > fx!(0.5) && held < plank_after(fx!(3), fx!(2), fx!(0)), "{held}");
}

#[test]
fn a_spring_swings_as_often_as_it_says() {
    let mut world = World::empty(0);
    let id = loose(&mut world, "Plank", vec2!(3, 4), vec2!(8, 0.5));
    world.place[id].angle = Angle::degrees(10);
    world.hinge.set(id, Hinge { spring: fx!(2), ..Hinge::default() });
    world.body[id].spin = fx!(90);
    let mut turns = 0;
    let mut before = world.body[id].spin;
    for _ in 0..600 {
        run(&mut world, 1);
        let spin = world.body[id].spin;
        turns += u32::from((spin < fx!(0)) != (before < fx!(0)));
        before = spin;
    }
    assert!((39..=41).contains(&turns), "it turns around twice per swing: {turns}");
    assert_close(angle(&world, id), fx!(10), fx!(8));
}

#[test]
fn a_chain_hangs_together_until_its_top_is_gone() {
    let mut world = World::empty(0);
    let hook = world.objects.add("Hook");
    world.place.set(hook, Place::at(vec2!(0, 10)));
    let mut chain = vec![hook];
    for link in 0..8 {
        let x = Fx::int(link) + fx!(0.5);
        let id = loose(&mut world, "Link", Vec2::new(x, fx!(10)), vec2!(1, 0.2));
        world.body[id].drag = fx!(1);
        let to = chain.last().copied();
        world.hinge.set(id, Hinge { to, at: vec2!(-0.5, 0), ..Hinge::default() });
        chain.push(id);
    }
    let last = chain[8];
    world.body[last].weight = fx!(10);
    for _ in 0..900 {
        run(&mut world, 1);
        for (above, below) in chain[1..].iter().zip(&chain[2..]) {
            let end = world.place[*above].point(vec2!(0.5, 0));
            let start = world.place[*below].point(vec2!(-0.5, 0));
            assert!(end.is_within(fx!(0.05), start), "torn apart by {:?}", end - start);
        }
    }
    let lowest = world.place[last].position;
    assert_close(lowest.x, fx!(0), fx!(0.5));
    assert_close(lowest.y, fx!(2.5), fx!(0.1));

    world.objects.remove(hook);
    run(&mut world, 60);
    assert!(world.place[last].position.y < fx!(-3), "it falls");
}

#[test]
fn colliders_inside_a_body_belong_to_it() {
    // A table: the top is the body, and the legs are only colliders.
    let mut world = with_floor();
    let top = loose(&mut world, "Top", vec2!(0, 3), vec2!(4, 0.5));
    for x in [fx!(-1.75), fx!(1.75)] {
        let leg = fixed(&mut world, "Leg", Vec2::new(x, fx!(-1)), vec2!(0.5, 2));
        world.objects.get_mut(leg).unwrap().parent = Some(top);
    }
    run(&mut world, 240);
    assert_close(world.place[top].position.y, fx!(2), fx!(0.02));
    assert_close(angle(&world, top), fx!(0), fx!(0.1));
    assert_eq!(world.touches.of(top).count(), 0, "it does not touch its own legs");
}

#[test]
fn a_body_inside_a_turned_object_falls_straight_down() {
    let mut world = with_floor();
    let outer = world.objects.add("Outer");
    let turned = Place { angle: Angle::degrees(30), scale: vec2!(2, 2), ..Place::at(vec2!(3, 4)) };
    world.place.set(outer, turned);
    let id = loose(&mut world, "Box", vec2!(1, 1), vec2!(0.5, 0.5));
    world.objects.get_mut(id).unwrap().parent = Some(outer);
    let start = world.objects.place(&world.place, id).position;
    run(&mut world, 20);
    let falling = world.objects.place(&world.place, id).position;
    assert_close(falling.x, start.x, fx!(0.001));
    assert!(falling.y < start.y - fx!(1));
    run(&mut world, 600);
    let resting = world.objects.place(&world.place, id);
    run(&mut world, 600);
    let later = world.objects.place(&world.place, id).position;
    assert!(resting.position.is_within(fx!(0.002), later), "it creeps: {:?}", later);
}

#[test]
fn fast_things_do_not_pass_through_walls() {
    let mut world = World::empty(0);
    fixed(&mut world, "Wall", vec2!(5, 0), vec2!(0.5, 10));
    let id = ball(&mut world, "Ball", vec2!(0, 0));
    world.body[id] = Body { velocity: vec2!(100, 0), gravity: fx!(0), ..Body::default() };
    run(&mut world, 60);
    assert!(world.place[id].position.x < fx!(4.3), "{:?}", world.place[id].position);
}

/// It moves eight times its own size in one tick. The manual promises less.
#[test]
fn a_small_and_fast_ball_does_not_pass_through_a_thin_wall() {
    // Wherever it starts, so that no tick happens to end in the right place.
    for start in 0..20 {
        let mut world = World::empty(0);
        fixed(&mut world, "Wall", vec2!(5, 0), vec2!(0.1, 10));
        let size = vec2!(0.2, 0.2);
        let id = loose(&mut world, "Ball", Vec2::new(Fx::ratio(start, 10), Fx::ZERO), size);
        world.collider[id].form = Form::Round;
        world.body[id] = Body { velocity: vec2!(100, 0), gravity: fx!(0), ..Body::default() };
        run(&mut world, 30);
        assert!(world.place[id].position.x < fx!(5), "from {start}: {:?}", world.place[id]);
    }
}

#[test]
fn slow_turns_are_not_lost() {
    let mut world = World::empty(0);
    let id = loose(&mut world, "Clock hand", vec2!(0, 0), BOX);
    world.body[id] = Body { spin: fx!(0.1), gravity: fx!(0), ..Body::default() };
    run(&mut world, 3600);
    assert_close(angle(&world, id), fx!(6), fx!(0.02));
}

#[test]
fn wild_numbers_do_not_end_the_game() {
    let mut world = with_floor();
    let mut wild = Vec::new();
    for (index, size) in [vec2!(0.001, 0.001), vec2!(30000, 30000), BOX].into_iter().enumerate() {
        for weight in [Fx::MIN, fx!(0), fx!(0.0001), Fx::MAX] {
            // All of them start in the same place.
            let id = loose(&mut world, "Wild", vec2!(0, 0), size);
            let velocity = Vec2::new(Fx::MAX, Fx::MIN);
            let (spin, gravity, bounce) = (Fx::MAX, Fx::MAX, Fx::MAX);
            let drag = if index == 0 { Fx::MAX } else { Fx::MIN };
            let upright = false;
            world.body.set(
                id,
                Body { velocity, spin, weight, gravity, drag, bounce, upright, ..Body::default() },
            );
            world.collider[id].friction = if index == 1 { Fx::MAX } else { Fx::MIN };
            let to = wild.last().copied();
            world
                .hinge
                .set(id, Hinge { to, at: vec2!(100, 100), spring: Fx::MAX, ..Hinge::default() });
            wild.push(id);
        }
    }
    world.hinge[wild[0]].to = Some(wild[0]);
    run(&mut world, 120);
    // Two places can always be subtracted.
    let positions = wild.iter().map(|id| world.place[*id].position);
    let furthest = positions.map(|at| at.x.abs().max(at.y.abs())).max().unwrap();
    assert!(furthest <= fx!(1000000000));
}

#[test]
fn a_body_says_once_that_it_stops_at_the_edge() {
    let mut world = World::empty(0);
    let far = loose(&mut world, "Far", vec2!(2000000000, 5), BOX);
    let near = loose(&mut world, "Near", vec2!(999999999, 0), BOX);
    world.body[near].velocity = vec2!(300, 0);
    let mut lines = Vec::new();
    for _ in 0..30 {
        run(&mut world, 1);
        lines.extend(world.log.lines().to_vec());
    }
    let told = |name: &str| {
        format!(
            "{name} stops a billion units away from the middle of the world. No body gets further."
        )
    };
    assert_eq!(lines, [told("Far"), told("Near")]);
    assert_eq!([far, near].map(|id| world.place[id].position.x), [fx!(1000000000); 2]);
}

#[test]
fn a_hinge_can_reach_across_the_world() {
    let mut world = World::empty(0);
    let far = fixed(&mut world, "Far", vec2!(-20000, 0), BOX);
    let id = loose(&mut world, "Near", vec2!(20000, 0), BOX);
    world.hinge.set(id, Hinge { to: Some(far), ..Hinge::default() });
    run(&mut world, 60);
}

#[test]
fn a_body_can_be_inside_of_something_tiny() {
    let mut world = World::empty(0);
    let outer = fixed(&mut world, "Outer", vec2!(0, 0), BOX);
    let id = loose(&mut world, "Inner", vec2!(1, 1), BOX);
    world.objects.get_mut(id).unwrap().parent = Some(outer);
    world.place[outer].scale = Vec2::new(Fx::from_raw(1), Fx::from_raw(1));
    run(&mut world, 600);
}

#[test]
fn a_body_can_be_far_away_inside_of_one_that_turns() {
    let mut world = World::empty(0);
    let outer = loose(&mut world, "Outer", vec2!(-10000, 0), BOX);
    let id = loose(&mut world, "Inner", vec2!(26000, 0), BOX);
    world.objects.get_mut(id).unwrap().parent = Some(outer);
    // Half a turn in one tick.
    world.body[outer].spin = fx!(10800);
    run(&mut world, 60);
}

const PLAYGROUND: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -4
    angle 3
  collider
    size 30 1

object 00000002 Seesaw
  place
    position 0 -1
  collider
    size 8 0.4
  body
    drag 0.5
  hinge
    spring 0.5

object 00000003 Swing
  place
    position -3 4
  collider
    size 0.5 3
  body
    spin 200
  hinge
    at 0 1.5

object 00000004 Weight
  in 00000003
  place
    position 0 -2
  collider
    form Round
  body
    weight 5
  hinge
    to 00000003
    at 0 0.5

object 00000005 Ball
  place
    position 2 2
  collider
    form Round
  body
    bounce 0.8

object 00000006 Box
  place
    position -1.2 2
    angle 20
  collider
  body
    weight 3
    velocity 2 0

object 00000007 Box
  place
    position 1.1 5
  collider
    friction 0.1
  body
";

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_repeat_exactly() {
    let scene = Scene::parse(PLAYGROUND).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    for _ in 0..600 {
        history.push(&[Pad::default()]).unwrap();
    }
    let end = history.at(600);
    assert_eq!(end.hash(), 0xe0df_52a7_b01a_52af, "{:#x}", end.hash());
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

#[test]
fn nothing_gets_faster_than_the_top_speed() {
    let mut world = World::empty(0);
    let id = ball(&mut world, "Ball", Vec2::ZERO);
    world.body[id].velocity = vec2!(30000, -30000);
    run(&mut world, 1);
    assert_eq!(world.body[id].velocity, vec2!(2000, -2000));
}

/// Where a body is inside of another one follows from where that one is after the tick.
#[test]
fn bodies_inside_of_each_other_fall_together() {
    let mut world = World::empty(0);
    // The inner one is older, so its ID comes first.
    let inner = loose(&mut world, "Inner", vec2!(3, 0), BOX);
    let outer = loose(&mut world, "Outer", vec2!(0, 0), BOX);
    world.objects.get_mut(inner).unwrap().parent = Some(outer);
    run(&mut world, 60);
    assert!(world.place[outer].position.y < fx!(-4));
    assert_close(world.place[inner].position.y, fx!(0), fx!(0.001));
}

/// Each place is inside of the one around it, so they are written from the outside in.
#[test]
fn bodies_three_deep_move_as_one() {
    let mut world = World::empty(0);
    fixed(&mut world, "Floor", vec2!(0, -1), BOX);
    // The innermost one is the oldest, so its ID comes first.
    let inner = loose(&mut world, "Inner", vec2!(3, 0), BOX);
    let middle = loose(&mut world, "Middle", vec2!(3, 0), BOX);
    let outer = loose(&mut world, "Outer", vec2!(0, 0), BOX);
    world.objects.get_mut(inner).unwrap().parent = Some(middle);
    world.objects.get_mut(middle).unwrap().parent = Some(outer);
    run(&mut world, 60);
    // The outer one lies on the floor, and the two others fall beside it.
    assert_close(world.place[outer].position.y, fx!(0), fx!(0.05));
    assert!(world.place[middle].position.y < fx!(-4));
    assert_close(world.place[inner].position.y, fx!(0), fx!(0.001));
}
