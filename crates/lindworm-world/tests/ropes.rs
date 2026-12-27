//! Ropes: what they hold, how far they stretch, how they tear and rest.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Collider, EntityId, Fx, Game, Pad, Place, Project, Rope, Scene, Tick, Vec2, fx, vec2,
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

fn object(world: &mut World, position: Vec2) -> EntityId {
    let id = world.objects.add("Object");
    world.place.set(id, Place::at(position));
    id
}

fn body(world: &mut World, position: Vec2, weight: Fx) -> EntityId {
    let id = object(world, position);
    world.collider.set(id, Collider { size: vec2!(0.5, 0.5), ..Collider::default() });
    world.body.set(id, Body { weight, ..Body::default() });
    id
}

/// A box of this weight that hangs from the background, five units straight down.
fn hanging(world: &mut World, weight: Fx, rope: Rope) -> EntityId {
    let id = body(world, vec2!(0, -5), weight);
    world.rope.set(id, Rope { there: vec2!(0, 5), ..rope });
    id
}

fn height(world: &World, id: EntityId) -> Fx {
    world.place[id].position.y
}

#[track_caller]
fn assert_close(value: Fx, expected: Fx, by: Fx) {
    assert!((value - expected).abs() <= by, "{value} should be close to {expected}");
}

#[test]
fn a_rope_holds_a_heavy_load_at_its_length() {
    for weight in [fx!(1), fx!(20), fx!(100)] {
        let mut world = World::empty(0);
        let load = hanging(&mut world, weight, Rope::default());
        run(&mut world, 120);
        assert_close(height(&world, load), fx!(-5), fx!(0.05));
        run(&mut world, 600);
        assert_close(height(&world, load), fx!(-5), fx!(0.05));
    }
}

#[test]
fn a_rope_only_pulls() {
    let mut world = World::empty(0);
    // Thrown up from the end of a long and light rope, it flies almost as if there were none.
    let line = Rope { length: fx!(8), weight: fx!(0.1), ..Rope::default() };
    let load = hanging(&mut world, fx!(1), line);
    world.body[load].velocity = vec2!(0, 8);
    run(&mut world, 24);
    let flown = fx!(-5) + fx!(8) * fx!(0.4) - fx!(10) * fx!(0.16);
    assert_close(height(&world, load), flown, fx!(0.15));
    // Then it falls until the rope is taut.
    run(&mut world, 300);
    assert_close(height(&world, load), fx!(-8), fx!(0.05));
}

#[test]
fn a_swinging_load_stays_within_the_length() {
    let mut world = World::empty(0);
    let load = body(&mut world, vec2!(5, 0), fx!(30));
    world.rope.set(load, Rope { there: vec2!(-5, 0), ..Rope::default() });
    let mut lowest = Fx::ZERO;
    for _ in 0..300 {
        run(&mut world, 1);
        let from = world.place[load].position.length();
        assert!(from <= fx!(5.05), "{from}");
        lowest = lowest.min(height(&world, load));
    }
    assert!(lowest < fx!(-4.9), "it swings through the bottom: {lowest}");
}

#[test]
fn a_rope_tears_above_what_it_bears() {
    let is_torn = |weight: Fx| {
        let mut world = World::empty(0);
        let load = hanging(&mut world, weight, Rope { breaks_at: fx!(3), ..Rope::default() });
        run(&mut world, 120);
        let torn = world.rope[load].is_torn();
        assert_eq!(torn, height(&world, load) < fx!(-6), "{}", height(&world, load));
        torn
    };
    assert!(!is_torn(fx!(1.5)));
    assert!(is_torn(fx!(5)));
}

#[test]
fn a_rope_tears_once_and_nothing_of_it_falls_for_ever() {
    let mut world = World::empty(0);
    let hook = object(&mut world, vec2!(0, 0));
    world.rope.set(hook, Rope { there: vec2!(4, 0), loose: true, ..Rope::default() });
    run(&mut world, 30);
    world.cut_rope(hook, vec2!(0, -1));
    run(&mut world, 30);
    world.cut_rope(hook, vec2!(0, 0));
    run(&mut world, 600);
    assert!(world.rope[hook].is_torn());
    let points = world.rope_points(hook).unwrap();
    // What was cut off is gone, and what is left hangs from its end.
    assert!(points.iter().all(|point| point.y > fx!(-4.1)), "{points:?}");

    // A load that fell off has the rest of its rope with it, and can rest.
    let mut world = World::empty(0);
    let load = hanging(&mut world, fx!(8), Rope { breaks_at: fx!(3), ..Rope::default() });
    let floor = object(&mut world, vec2!(0, -8));
    world.collider.set(floor, Collider { size: vec2!(9, 1), ..Collider::default() });
    run(&mut world, 1800);
    let points = world.rope_points(load).unwrap();
    let lowest = points.iter().map(|point| point.y).min().unwrap();
    assert!(lowest > fx!(-13), "{lowest}");
    assert!(world.touches.is_asleep(load), "it lies still");
}

#[test]
fn a_rope_between_two_bodies_pulls_both() {
    let mut world = World::empty(0);
    let heavy = body(&mut world, vec2!(-1, 0), fx!(3));
    let light = body(&mut world, vec2!(1, 0), fx!(1));
    for id in [heavy, light] {
        world.body[id].gravity = Fx::ZERO;
    }
    let line = Rope { to: Some(light), there: Vec2::ZERO, ..Rope::default() };
    world.rope.set(heavy, Rope { gravity: Fx::ZERO, weight: fx!(0.1), ..line });
    world.body[light].velocity = vec2!(4, 0);
    run(&mut world, 60);
    // What the light one had is shared by their weights.
    let speeds = [heavy, light].map(|id| world.body[id].velocity.x);
    assert_close(speeds[0], fx!(1), fx!(0.1));
    assert_close(speeds[1], fx!(1), fx!(0.1));
    let apart = world.place[light].position.x - world.place[heavy].position.x;
    assert!(apart <= fx!(2.05), "{apart}");
}

#[test]
fn a_loose_end_hangs_down() {
    let mut world = World::empty(0);
    let hook = object(&mut world, vec2!(0, 0));
    let line = Rope { there: vec2!(3, 0), loose: true, ..Rope::default() };
    world.rope.set(hook, Rope { drag: fx!(2), ..line });
    run(&mut world, 1200);
    let end = *world.rope_points(hook).unwrap().last().unwrap();
    assert_close(end.x, Fx::ZERO, fx!(0.1));
    assert_close(end.y, fx!(-3), fx!(0.05));
}

#[test]
fn what_is_tied_to_something_that_goes_hangs_free() {
    let mut world = World::empty(0);
    let hook = object(&mut world, vec2!(0, 0));
    let other = object(&mut world, vec2!(4, 0));
    world.rope.set(hook, Rope { to: Some(other), there: Vec2::ZERO, ..Rope::default() });
    run(&mut world, 30);
    world.objects.remove(other);
    run(&mut world, 1200);
    let end = *world.rope_points(hook).unwrap().last().unwrap();
    assert_close(end.y, fx!(-4), fx!(0.1));
}

#[test]
fn what_hangs_still_sleeps_and_wakes_when_the_rope_changes() {
    let mut world = World::empty(0);
    let load = hanging(&mut world, fx!(2), Rope::default());
    run(&mut world, 900);
    assert!(world.touches.is_asleep(load), "it hangs still");
    world.rope[load].length = fx!(3);
    run(&mut world, 60);
    assert!(!world.touches.is_asleep(load));
    assert_close(height(&world, load), fx!(2) - fx!(5), fx!(0.1));
}

#[test]
fn a_rope_pulls_a_load_up_when_it_gets_shorter() {
    let mut world = World::empty(0);
    let load = hanging(&mut world, fx!(5), Rope::default());
    for step in 0..180 {
        world.rope[load].length = fx!(5) - Fx::int(step) * fx!(0.02);
        run(&mut world, 1);
    }
    run(&mut world, 60);
    assert_close(height(&world, load), fx!(179) * fx!(0.02) - fx!(5), fx!(0.1));
}

/// A rope bridge ten units wide, a little longer than that, and a box on it.
fn bridge(world: &mut World, weight: Fx, turned: i32) -> EntityId {
    let post = object(world, vec2!(-5, 0) * Fx::int(turned));
    let across = vec2!(10, 0) * Fx::int(turned);
    let line = Rope { there: across, length: fx!(10.5), solid: true, ..Rope::default() };
    world.rope.set(post, Rope { weight, ..line });
    post
}

fn crate_at(world: &mut World, position: Vec2, weight: Fx) -> EntityId {
    let id = body(world, position, weight);
    world.collider[id].size = vec2!(1, 1);
    id
}

#[test]
fn a_solid_rope_lies_on_a_floor_and_bends_around_corners() {
    let mut world = World::empty(0);
    // A table with nothing else around that moves.
    let table = object(&mut world, vec2!(0, -3));
    world.collider.set(table, Collider { size: vec2!(2, 1), ..Collider::default() });
    let rope = object(&mut world, vec2!(-2, 0));
    let line = Rope { there: vec2!(4, 0), loose: true, solid: true, ..Rope::default() };
    world.rope.set(rope, Rope { drag: fx!(2), ..line });
    let other = object(&mut world, vec2!(0, -1));
    world.rope.set(other, Rope { there: vec2!(0, 2), loose: true, solid: true, ..Rope::default() });
    run(&mut world, 900);
    let points = world.rope_points(rope).unwrap();
    // No point is inside of the table, which reaches from -1 to 1 and up to -2.5.
    let inside = |point: &&Vec2| point.x.abs() < fx!(0.95) && point.y < fx!(-2.45);
    assert_eq!(points.iter().find(inside), None);
    assert!(points.iter().any(|point| point.y < fx!(-2.3)), "it lies on it: {points:?}");
}

#[test]
fn a_solid_rope_carries_what_is_far_heavier() {
    for (weight, from) in [(fx!(1), fx!(1)), (fx!(50), fx!(1)), (fx!(10), fx!(20))] {
        let mut world = World::empty(0);
        bridge(&mut world, fx!(1), 1);
        let load = crate_at(&mut world, Vec2::new(Fx::ZERO, from), weight);
        for _ in 0..600 {
            run(&mut world, 1);
            assert!(height(&world, load) > fx!(-1.6), "{weight} from {from}");
        }
        assert!(world.ground_under(load).is_some(), "{weight} from {from}");
        // What touches it stays awake, as the rope is computed all the time.
        assert!(!world.touches.is_asleep(load));
    }
}

#[test]
fn what_stands_on_a_solid_rope_does_not_wander_off() {
    for turned in [1, -1] {
        let mut world = World::empty(0);
        bridge(&mut world, fx!(10), turned);
        let load = crate_at(&mut world, vec2!(0, 1), fx!(1));
        run(&mut world, 3600);
        assert_close(world.place[load].position.x, Fx::ZERO, fx!(0.15));
    }
}

#[test]
fn what_is_on_a_solid_rope_falls_once_it_is_cut() {
    let mut world = World::empty(0);
    let rope = bridge(&mut world, fx!(5), 1);
    let load = crate_at(&mut world, vec2!(0, 1), fx!(1));
    run(&mut world, 120);
    world.cut_rope(rope, vec2!(3, -1));
    run(&mut world, 240);
    assert!(height(&world, load) < fx!(-4), "{}", height(&world, load));
}

const BRIDGE: &str = "lindworm-scene 1

object 00000001 Post
  place
    position -4 2

object 00000002 Crate
  place
    position 0 0
  collider
  body
    weight 3
    velocity 2 0
  rope
    to 00000001
    breaks_at 40

object 00000003 Lamp
  place
    position 3 0
  collider
    form Round
    size 0.5 0.5
  body
  rope
    there 0 3
    length 4

object 00000004 Tail
  place
    position 6 3
  rope
    loose true
    there -2 0

object 00000005 Ball
  place
    position 0 3
  collider
    form Round
  body
    weight 6

object 00000006 Catwalk
  place
    position -9 -3
  rope
    there 8 0
    length 8.5
    solid true

object 00000007 Barrel
  place
    position -5 0
  collider
    form Round
  body
    weight 4
";

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_with_ropes_repeat_exactly() {
    let scene = Scene::parse(BRIDGE).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    for _ in 0..400 {
        history.push(&[Pad::default()]).unwrap();
    }
    let end = history.at(400);
    assert_eq!(end.hash(), 0x3079_e128_3fc6_a5f6, "{:#x}", end.hash());
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

#[test]
fn what_hangs_far_from_all_players_stays_where_it_hangs() {
    let game = lindworm::GameSettings { far: lindworm::WhenFar::Rests, ..Default::default() };
    let scene = Scene { game, ..Scene::default() };
    let mut world = lindworm_run::Recording::<World>::new(0, &scene).first_state().game().clone();
    let camera = object(&mut world, Vec2::ZERO);
    world.camera.set(camera, lindworm::Camera::default());
    let load = body(&mut world, vec2!(500, -5), Fx::ONE);
    world.rope.set(load, Rope { there: vec2!(500, 0), ..Rope::default() });
    run(&mut world, 200);
    assert_close(height(&world, load), fx!(-5), fx!(0.01));
}

#[test]
fn what_hangs_asleep_falls_once_the_rope_is_gone() {
    let mut world = World::empty(0);
    let own = hanging(&mut world, Fx::ONE, Rope::default());
    let post = object(&mut world, vec2!(10, 0));
    let tied = body(&mut world, vec2!(10, -5), Fx::ONE);
    world.rope.set(post, Rope { to: Some(tied), ..Rope::default() });
    run(&mut world, 300);
    for load in [own, tied] {
        assert_close(height(&world, load), fx!(-5), fx!(0.05));
    }
    world.rope.remove(own);
    world.objects.remove(post);
    run(&mut world, 60);
    for load in [own, tied] {
        assert!(height(&world, load) < fx!(-6), "it hangs in the air at {}", height(&world, load));
    }
}
