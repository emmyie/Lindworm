//! Things far from all players rest.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Camera, Collider, EntityId, Far, Form, Fx, Game, GameSettings, Lifetime, Pad, Place,
    Scene, StateHash, StateHasher, Tick, Vec2, WhenFar, fx, vec2,
};
use lindworm_run::{Recording, check_rebuild, check_rollback};

/// Notes how often the rules saw an object, and how much time they were told had passed.
#[derive(lindworm::Component)]
pub struct Watched {
    pub times: i32,
    pub passed: i32,
}

lindworm::project! {
    components { watched: Watched }
    systems { shuttle, note, lindworm::physics }
}

fn note(world: &mut World) {
    for id in world.watched.ids() {
        let passed = world.passed(id) as i32;
        let watched = &mut world.watched[id];
        watched.times += 1;
        watched.passed += passed;
    }
}

const FAR_AWAY: Vec2 = vec2!(500, 0);

/// Each thing is looked at again within this many ticks.
const SOON: u32 = 8;

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

/// A world with a camera in the middle, in a game with these settings.
fn world_of(game: GameSettings) -> (World, EntityId) {
    let scene = Scene { game, ..Scene::default() };
    let mut world = Recording::<World>::new(0, &scene).first_state().game().clone();
    let camera = world.objects.add("Camera");
    world.place.set(camera, Place::default());
    world.camera.set(camera, Camera::default());
    (world, camera)
}

fn resting() -> (World, EntityId) {
    world_of(GameSettings { far: WhenFar::Rests, ..GameSettings::default() })
}

fn thing(world: &mut World, position: Vec2) -> EntityId {
    let id = world.objects.add("Thing");
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider::default());
    world.watched.set(id, Watched::default());
    id
}

/// A body that flies to the right without gravity.
fn flying(world: &mut World, position: Vec2) -> EntityId {
    let id = thing(world, position);
    world.body.set(id, Body { velocity: vec2!(3, 0), gravity: Fx::ZERO, ..Body::default() });
    id
}

fn x(world: &World, id: EntityId) -> Fx {
    world.place[id].position.x
}

#[test]
fn what_rests_does_not_follow_from_the_shape_of_the_window() {
    let far_screens = Fx::ZERO;
    let game = GameSettings { far: WhenFar::Rests, far_screens, ..GameSettings::default() };
    let (mut world, _) = world_of(game);
    // A camera that is 10 high sees 8.9 to each side at 16 : 9, and 25 at 5 : 1.
    let there = thing(&mut world, vec2!(20, 0));
    let pad = Pad::default().with_window(5 * Pad::WINDOW_UNIT);
    for number in 0..SOON {
        for system in World::SYSTEMS {
            (system.run)(&mut world, &Tick { number, inputs: &[pad] });
        }
    }
    assert!(world.is_resting(there));
}

#[test]
fn what_is_far_stands_still_and_goes_on_as_before_when_somebody_comes() {
    let (mut world, camera) = resting();
    let near = flying(&mut world, vec2!(0, 0));
    let far = flying(&mut world, FAR_AWAY);
    run(&mut world, 60);
    assert!(x(&world, near) > fx!(2));
    assert!(x(&world, far) < FAR_AWAY.x + fx!(0.1), "{}", x(&world, far));
    assert!(world.is_resting(far) && !world.is_resting(near));
    assert_eq!(world.watched[far].times, 0);
    assert_eq!(world.watched.ids_all().len(), 2);
    assert_eq!(world.body[far].velocity, vec2!(3, 0), "it keeps its speed");

    world.place[camera].position = FAR_AWAY;
    run(&mut world, SOON);
    assert!(!world.is_resting(far) && world.is_resting(near));
    let at = x(&world, far);
    run(&mut world, 60);
    assert!(x(&world, far) > at + fx!(2.9), "{}", x(&world, far) - at);
    let watched = &world.watched[far];
    assert_eq!(watched.times, watched.passed, "its time stood still");
}

#[test]
fn nothing_rests_in_a_game_that_does_not_ask_for_it_and_its_state_is_no_different() {
    let hash = |game: GameSettings| {
        let (mut world, _) = world_of(game);
        flying(&mut world, vec2!(0, 0));
        flying(&mut world, FAR_AWAY);
        run(&mut world, 60);
        assert_eq!(world.watched.ids().len(), 2);
        let mut hasher = StateHasher::new();
        world.hash_into(&mut hasher);
        hasher.finish()
    };
    let as_ever = hash(GameSettings::default());
    let everything_near =
        GameSettings { far: WhenFar::Rests, far_screens: fx!(1000), ..GameSettings::default() };
    assert_eq!(hash(everything_near), as_ever);
}

#[test]
fn what_counts_time_is_told_how_long_it_rested() {
    let (mut world, camera) = resting();
    let plant = thing(&mut world, FAR_AWAY);
    world.far.set(plant, Far { counts_time: true, ..Far::default() });
    let stone = thing(&mut world, FAR_AWAY);
    run(&mut world, 100);
    world.place[camera].position = FAR_AWAY;
    run(&mut world, SOON);
    let of = |world: &World, id: EntityId| (world.watched[id].times, world.watched[id].passed);
    let (times, passed) = of(&world, plant);
    assert!(times >= 1 && passed == 100 + SOON as i32, "{times} {passed}");
    let (times, passed) = of(&world, stone);
    assert!(times >= 1 && passed == times, "{times} {passed}");
    run(&mut world, 10);
    assert_eq!(of(&world, plant).1, 110 + SOON as i32);
}

#[test]
fn what_runs_slower_is_seen_every_few_ticks_and_told_the_time() {
    let (mut world, camera) = resting();
    let slow = flying(&mut world, FAR_AWAY);
    world.far.set(slow, Far { does: WhenFar::RunsSlower, every: 7, ..Far::default() });
    run(&mut world, 100);
    let watched = &world.watched[slow];
    assert!((14..=15).contains(&watched.times), "{}", watched.times);
    assert!((94..=100).contains(&watched.passed), "{}", watched.passed);
    assert!(x(&world, slow) < FAR_AWAY.x + fx!(0.1), "physics leaves it alone");
    world.place[camera].position = FAR_AWAY;
    run(&mut world, SOON);
    let passed = world.watched[slow].passed;
    assert_eq!(passed, 100 + SOON as i32, "no tick is lost or counted twice");
}

#[test]
fn time_stands_still_for_what_rests() {
    let (mut world, _) = resting();
    let near = thing(&mut world, vec2!(0, 0));
    let far = thing(&mut world, FAR_AWAY);
    let counts = thing(&mut world, FAR_AWAY);
    world.far.set(counts, Far { counts_time: true, ..Far::default() });
    for id in [near, far, counts] {
        world.lifetime.set(id, Lifetime::of(fx!(0.5)));
    }
    run(&mut world, 60);
    let left = [near, far, counts].map(|id| world.objects.get(id).is_some());
    assert_eq!(left, [false, true, false]);
}

#[test]
fn a_folder_of_things_does_not_make_them_one() {
    let (mut world, _) = resting();
    let folder = world.objects.add("Enemies");
    world.place.set(folder, Place::default());
    let (near, far) = (thing(&mut world, vec2!(1, 0)), thing(&mut world, FAR_AWAY));
    for id in [near, far] {
        world.objects.get_mut(id).unwrap().parent = Some(folder);
    }
    run(&mut world, 3);
    assert_eq!([near, far].map(|id| world.is_resting(id)), [false, true]);
}

#[test]
fn what_is_inside_of_a_thing_goes_along_with_it() {
    let (mut world, _) = resting();
    let car = thing(&mut world, vec2!(0, 0));
    let wheel = thing(&mut world, FAR_AWAY);
    world.objects.get_mut(wheel).unwrap().parent = Some(car);
    let cart = thing(&mut world, FAR_AWAY);
    let load = thing(&mut world, vec2!(1, 0));
    world.objects.get_mut(load).unwrap().parent = Some(cart);
    run(&mut world, 3);
    let asleep = [car, wheel, cart, load].map(|id| world.is_resting(id));
    assert_eq!(asleep, [false, false, true, true]);
}

#[test]
fn a_thing_can_keep_the_world_around_it_awake() {
    let (mut world, _) = resting();
    let tower = thing(&mut world, FAR_AWAY);
    world.far.set(tower, Far { keeps_awake: fx!(10), ..Far::default() });
    let beside = thing(&mut world, FAR_AWAY + vec2!(5, 0));
    let further = thing(&mut world, FAR_AWAY + vec2!(40, 0));
    run(&mut world, 3);
    let asleep = [tower, beside, further].map(|id| world.is_resting(id));
    assert_eq!(asleep, [false, false, true]);
}

#[test]
fn what_rests_is_solid_moves_when_it_is_hit_and_rests_again() {
    let (mut world, _) = resting();
    let resting = thing(&mut world, FAR_AWAY);
    world.body.set(resting, Body { gravity: Fx::ZERO, drag: fx!(3), ..Body::default() });
    let ball = flying(&mut world, FAR_AWAY + vec2!(-4, 0));
    world.collider[ball].form = Form::Round;
    world.body[ball].velocity = vec2!(20, 0);
    world.far.set(ball, Far { does: WhenFar::Runs, ..Far::default() });
    run(&mut world, 12);
    assert!(x(&world, ball) < x(&world, resting), "the ball did not go through");
    // It slides on by itself after the blow.
    world.objects.remove(ball);
    run(&mut world, 30);
    assert!(!world.is_resting(resting));
    let pushed = x(&world, resting) - FAR_AWAY.x;
    assert!(pushed > fx!(2), "{pushed}");
    run(&mut world, 600);
    assert!(world.is_resting(resting));
    assert!(world.touches.is_asleep(resting));
}

#[test]
fn a_body_in_the_air_that_rested_falls_once_somebody_comes() {
    let (mut world, camera) = resting();
    let stone = thing(&mut world, FAR_AWAY);
    world.body.set(stone, Body::default());
    run(&mut world, 120);
    assert!(world.place[stone].position.y > fx!(-0.1));
    world.place[camera].position = FAR_AWAY;
    run(&mut world, 60);
    assert!(world.place[stone].position.y < fx!(-2), "{}", world.place[stone].position.y);
}

/// In a world with an object called `Shuttle`: moves the camera back and forth, and adds things
/// that fly, so that all the time something begins to rest or wakes.
fn shuttle(world: &mut World) {
    if world.objects.find("Shuttle").is_none() {
        return;
    }
    let camera = world.camera.ids_all()[0];
    let way = if (world.tick / 90) % 2 == 0 { fx!(2) } else { fx!(-2) };
    world.place[camera].position.x += way;
    if world.tick % 7 != 0 {
        return;
    }
    let position = Vec2::new(Fx::int((world.tick % 100) as i32 * 3), fx!(5));
    let id = thing(world, position);
    world.body.set(id, Body { velocity: vec2!(1, 1), ..Body::default() });
    if world.tick % 21 == 0 {
        world.far.set(id, Far { does: WhenFar::RunsSlower, every: 5, ..Far::default() });
    } else if world.tick % 14 == 0 {
        world.far.set(id, Far { counts_time: true, ..Far::default() });
    }
}

#[test]
fn a_run_with_resting_can_be_rewound_and_rebuilt() {
    let scene = "lindworm-scene 1

object 00000001 Shuttle

object 00000002 Camera
  place
  camera

object 00000003 Floor
  place
    position 0 -3
  collider
    size 600 1
";
    let mut scene = Scene::parse(scene).unwrap();
    scene.game.far = WhenFar::Rests;
    let mut recording = Recording::<World>::new(0, &scene);
    (0..500).for_each(|_| recording.push(&[Pad::default()]));
    check_rollback(&recording, 8).unwrap();
    check_rebuild(&recording, 37).unwrap();
}

#[test]
fn what_is_at_the_edge_stays_as_it_is() {
    let (mut world, _) = resting();
    // A camera sees 10 units from top to bottom. Two screens beyond its edge is at 44.4.
    let thing = thing(&mut world, vec2!(47, 0));
    let mut at = |x: Fx| {
        world.place[thing].position.x = x;
        run(&mut world, SOON);
        world.is_resting(thing)
    };
    let seen = [fx!(47), fx!(60), fx!(47), fx!(44), fx!(47), fx!(52)].map(&mut at);
    assert_eq!(seen, [false, true, true, false, false, true]);
}

#[test]
fn a_large_thing_counts_by_its_edge() {
    let (mut world, _) = resting();
    let long = thing(&mut world, vec2!(80, 0));
    let short = thing(&mut world, vec2!(80, 4));
    world.collider[long].size = vec2!(100, 1);
    run(&mut world, SOON);
    assert_eq!([long, short].map(|id| world.is_resting(id)), [false, true]);
}

#[test]
fn what_is_on_the_screen_never_rests() {
    let (mut world, camera) = resting();
    world.place[camera].position = FAR_AWAY;
    let menu = world.objects.add("Menu");
    world.overlay.set(menu, lindworm::Overlay::default());
    let button = thing(&mut world, vec2!(0, 0));
    let badge = thing(&mut world, vec2!(-500, 0));
    world.objects.get_mut(button).unwrap().parent = Some(menu);
    world.objects.get_mut(badge).unwrap().parent = Some(camera);
    run(&mut world, 3);
    assert_eq!([button, badge].map(|id| world.is_resting(id)), [false, false]);
}

/// Removes something that rests, and in a later rule of the same tick adds something, which may
/// get its place in memory.
mod replacing {
    use lindworm::{Place, Shape};

    use super::{FAR_AWAY, Watched};

    lindworm::project! {
        components { watched: Watched }
        systems { remove, add, count }
    }

    fn remove(world: &mut World) {
        if world.tick == 5 {
            let id = world.watched.ids_all()[0];
            world.objects.remove(id);
        }
    }

    fn add(world: &mut World) {
        if world.tick == 5 {
            let id = world.objects.add("New");
            world.place.set(id, Place::at(FAR_AWAY));
            world.shape.set(id, Shape::default());
            world.watched.set(id, Watched::default());
        }
    }

    fn count(world: &mut World) {
        let seen = world.watched.ids().len();
        world.saved.set("seen", seen.to_string());
    }
}

#[test]
fn what_is_new_does_not_rest_because_something_else_did_in_its_place() {
    let game = GameSettings { far: WhenFar::Rests, ..GameSettings::default() };
    let scene = Scene { game, ..Scene::default() };
    let mut world = Recording::<replacing::World>::new(0, &scene).first_state().game().clone();
    let camera = world.objects.add("Camera");
    world.camera.set(camera, Camera::default());
    let old = world.objects.add("Old");
    world.place.set(old, Place::at(FAR_AWAY));
    world.shape.set(old, Default::default());
    world.watched.set(old, Watched::default());
    let mut seen = Vec::new();
    for number in 0..14 {
        for system in replacing::World::SYSTEMS {
            (system.run)(&mut world, &Tick { number, inputs: &[Pad::default()] });
        }
        seen.push(world.saved.get::<u32>("seen").unwrap_or_default());
    }
    // It is seen in the tick in which it came, and rests once it has had its turn.
    assert_eq!(seen[..5], [0, 0, 0, 0, 1]);
    assert_eq!(seen.last(), Some(&0));
}

#[test]
fn a_far_walker_with_a_body_waits_and_then_walks_on() {
    let (mut world, camera) = resting();
    let start = FAR_AWAY;
    let walker = thing(&mut world, start);
    world.far.set(walker, Far { counts_time: true, ..Far::default() });
    world.body.set(walker, Body { gravity: Fx::ZERO, ..Body::default() });
    world.pathfinder.set(walker, lindworm::Pathfinder { speed: Fx::int(4), ..Default::default() });
    world.pathfinder[walker].go_to(start + vec2!(8, 0));
    for _ in 0..90 {
        run(&mut world, 10);
        assert!(!world.pathfinder[walker].is_stuck(), "it gave up where nothing was in the way");
    }
    world.place[camera].position = start;
    run(&mut world, 300);
    assert!(world.pathfinder[walker].is_there(), "at {:?}", world.place[walker].position);
}
