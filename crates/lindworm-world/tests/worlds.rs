//! Small games built from the blocks, run the way the editor runs them.

extern crate lindworm_world as lindworm;

use lindworm::{
    Animation, Body, Button, Camera, Choice, Collider, Component, EntityId, Fx, Game, Kind, Look,
    Pad, Place, Project, STEP, Scene, Shape, Sprite, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback, play};

#[derive(Choice, Default, Debug)]
enum Mood {
    #[default]
    Calm,
    Curious,
}

/// Flies to the closest light.
///
/// It gets there sooner or later.
#[derive(Component)]
struct Moth {
    /// Units per second.
    #[default(4.5)]
    #[range(0..=12)]
    speed: Fx,
    #[default("dust")]
    trail: String,
    mood: Mood,
    /// Where it wants to go.
    target: Option<EntityId>,
    #[hidden]
    seen: Vec<EntityId>,
}

#[derive(Component)]
struct Spark;

fn fly(world: &mut World) {
    for (id, moth) in world.moth.iter() {
        let Some(target) = moth.target.filter(|target| world.objects.get(*target).is_some()) else {
            continue;
        };
        let way = world.place[target].position - world.place[id].position;
        world.body[id].velocity = way.normalized_or(Vec2::ZERO) * moth.speed;
    }
}

fn burn_out(world: &mut World) {
    for id in world.moth.ids() {
        for touch in world.touches.of(id) {
            if world.moth[id].target == Some(touch.other) {
                world.log.write(format!("{} got there", world.objects.name(id)));
                world.objects.remove(touch.other);
            }
        }
    }
}

fn shoot(world: &mut World) {
    if world.keys.pressed(Button::Space) {
        let spark = world.objects.add("Spark");
        world.spark.set(spark, Spark);
        world.place.set(spark, Place::at(world.mouse()));
        let speed = world.random.between(fx!(1), fx!(3));
        world.body.set(spark, Body { velocity: Vec2::new(speed, fx!(0)), ..Body::default() });
    }
}

lindworm::project! {
    components {
        moth: Moth,
        spark: Spark,
    }
    systems {
        fly,
        shoot,
        lindworm::physics,
        burn_out,
    }
}

const NIGHT: &str = "lindworm-scene 1

object 00000001 Night
  camera
    height 20
  place
    position 5 0

object 00000002 Moth
  place
  body
  collider
    form Round
  moth
    target 00000003

object 00000003 Lantern
  place
    position 6 0
  collider
    solid false

object 00000004 Glow
  in 00000003
  place
    position 0 1
  shape
";

fn world(text: &str) -> World {
    let (world, issues) = World::load(1, &Scene::parse(text).unwrap());
    assert_eq!(issues, []);
    world
}

fn run(world: &mut World, ticks: u32, pad: Pad) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &lindworm::Tick { number, inputs: &[pad] });
        }
    }
}

fn named(world: &World, name: &str) -> Option<EntityId> {
    world.objects.find(name)
}

#[test]
fn components_describe_themselves() {
    assert_eq!(Moth::DOC, "Flies to the closest light.\nIt gets there sooner or later.");
    let [speed, trail, mood, target, seen] = Moth::FIELDS else { panic!("five fields") };
    assert_eq!((speed.doc, speed.range), ("Units per second.", Some([fx!(0), fx!(12)])));
    assert_eq!((speed.kind, trail.kind, target.kind), (Kind::Number, Kind::Text, Kind::Object));
    assert_eq!((mood.kind, seen.kind), (Kind::Choice(&["Calm", "Curious"]), Kind::Hidden));

    let mut world = world(NIGHT);
    let moth = named(&world, "Moth").unwrap();
    let read = |world: &World, field| world.moth[moth].read(field, &world.objects);
    assert_eq!(read(&world, "speed").as_deref(), Some("4.5"));
    assert_eq!(read(&world, "target").as_deref(), Some("00000003"));
    assert_eq!(read(&world, "wings"), None);
    let mut write = |field, text| world.moth[moth].write(field, text, &world.objects);
    assert_eq!(write("mood", "Curious"), Ok(()));
    assert!(write("mood", "Angry").is_err());
    assert_eq!(write("speed", "fast"), Err("`fast` is not a number from -32768 to 32767".into()));
    assert!(write("seen", "[]").is_err(), "hidden fields belong to the rules");
}

#[test]
fn objects_move_with_the_one_they_are_inside_of() {
    let mut world = world(NIGHT);
    let (lantern, glow) = (named(&world, "Lantern").unwrap(), named(&world, "Glow").unwrap());
    let glow_at = |world: &World| world.objects.place(&world.place, glow).position;
    assert_eq!(glow_at(&world), vec2!(6, 1));
    world.place[lantern].angle = lindworm::Angle::degrees(90);
    world.place[lantern].scale = vec2!(2, 2);
    assert_eq!(glow_at(&world), vec2!(4, 0));

    world.objects.remove(lantern);
    run(&mut world, 1, Pad::default());
    assert_eq!(named(&world, "Glow"), None, "what is inside goes as well");
    assert!(!world.shape.has(glow));
}

#[test]
fn rules_react_to_touches_and_log_what_happened() {
    let mut world = world(NIGHT);
    let moth = named(&world, "Moth").unwrap();
    let mut ticks = 0;
    while world.log.lines().is_empty() {
        run(&mut world, 1, Pad::default());
        ticks += 1;
        assert!(ticks < 200, "the moth never arrived");
    }
    assert_eq!(world.log.lines(), ["Moth got there"]);
    assert_eq!(named(&world, "Lantern"), None);
    assert!(world.moth[moth].target.is_some(), "a moth keeps the id, but nobody has it");
    run(&mut world, 1, Pad::default());
    assert!(world.log.lines().is_empty());
}

#[test]
fn a_ball_lands_on_the_floor_and_bounces() {
    let mut world = World::empty(0);
    let floor = world.objects.add("Floor");
    world.place.set(floor, Place::at(vec2!(0, -1)));
    world.collider.set(floor, Collider { size: vec2!(20, 2), ..Collider::default() });
    let ball = world.objects.add("Ball");
    world.place.set(ball, Place::at(vec2!(0, 3)));
    world.collider.set(ball, Collider { form: lindworm::Form::Round, ..Collider::default() });
    world.body.set(ball, Body { gravity: fx!(20), bounce: fx!(0.5), ..Body::default() });

    let mut highest_after_landing = fx!(0);
    let mut landed = false;
    for _ in 0..400 {
        run(&mut world, 1, Pad::default());
        landed |= world.touches.of(ball).any(|touch| touch.other == floor && touch.is_new);
        if landed {
            highest_after_landing = highest_after_landing.max(world.place[ball].position.y);
        }
    }
    assert!(highest_after_landing > fx!(0.9), "it bounces: {highest_after_landing}");
    assert!(highest_after_landing < fx!(2), "but not all the way: {highest_after_landing}");
    let rest = world.place[ball].position.y;
    assert!((rest - fx!(0.5)).abs() < fx!(0.02), "it rests on the floor: {rest}");
    let touch = world.touches.between(ball, floor).expect("it stands on the floor");
    assert_eq!((touch.away, touch.is_new), (vec2!(0, 1), false));
}

#[test]
fn a_scene_keeps_what_the_game_does_not_know() {
    let text = NIGHT.replace("  moth\n", "  wasp\n    sting 4\n  moth\n    wings 2\n");
    let scene = Scene::parse(&text).unwrap();
    assert_eq!(scene.write(), text);
    let (world, issues) = World::load(1, &scene);
    let found: Vec<_> = issues.iter().map(|i| (i.component.as_str(), i.field.as_str())).collect();
    assert_eq!(found, [("wasp", ""), ("moth", "wings")]);
    let moth = named(&world, "Moth").unwrap();
    assert!(world.moth[moth].target.is_some(), "the rest still works");
}

#[test]
fn broken_scenes_name_the_line() {
    let problem = |text: &str| Scene::parse(text).unwrap_err().line;
    assert_eq!(problem(""), 1);
    assert_eq!(problem("lindworm-scene 2\n"), 1);
    assert_eq!(problem("lindworm-scene 1\nobject xyz Name"), 2);
    assert_eq!(problem("lindworm-scene 1\n  place"), 2);
    assert_eq!(problem("lindworm-scene 1\n\nobject 1 A\n    position 1 2"), 4);
    assert_eq!(problem("lindworm-scene 1\nobject 1 A\nobject 01 B"), 3);
    assert_eq!(problem("lindworm-scene 1\nobject 1 A\n   place"), 3);
}

#[test]
fn texts_with_several_lines_survive() {
    let mut scene = Scene::parse(NIGHT).unwrap();
    scene.objects[0].name = "a\\nb \\ c\nd".to_owned();
    assert_eq!(Scene::parse(&scene.write()), Ok(scene));
}

#[test]
fn the_picture_shows_shapes_from_the_camera() {
    let world = world(NIGHT);
    let picture = world.picture();
    assert_eq!((picture.center, picture.height), (vec2!(5, 0), fx!(20)));
    let [glow] = picture.items.as_slice() else { panic!("one shape") };
    assert_eq!((glow.center, glow.half), (vec2!(6, 1), vec2!(0.5, 0.5)));
    assert_eq!(glow.color, Shape::default().color);
    assert_eq!(World::empty(0).picture().height, Camera::default().height);
}

/// The checks that every game in this repository must pass.
#[test]
fn runs_repeat_exactly() {
    let scene = Scene::parse(NIGHT).unwrap();
    let mut history = History::<World>::new(7, &scene);
    for tick in 0..240_u32 {
        let space = (tick % 20 == 0).then_some(Button::Space);
        history.push(&[Pad::new(space.into_iter(), [tick as i16 * 8, -500])]).unwrap();
    }
    let end = history.at(240);
    assert!(named(end.game(), "Spark").is_some());
    assert_eq!(play(history.recording()).unwrap().last(), Some(&end.hash()));
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

#[test]
fn a_restart_begins_the_scene_again() {
    let mut world = world(NIGHT);
    let hold = Pad::new([Button::Space].into_iter(), [0, 0]);
    run(&mut world, 200, hold);
    assert!(named(&world, "Spark").is_some());
    assert!(named(&world, "Lantern").is_none(), "the moth got there");
    let random = world.random.clone();
    world.restart();
    run(&mut world, 1, hold);
    assert!(named(&world, "Spark").is_none());
    assert!(named(&world, "Lantern").is_some());
    assert_eq!((world.tick, world.random == random), (201, true));
    assert!(world.keys.held(Button::Space), "what is held down is not pressed again");
    run(&mut world, 1, hold);
    assert_eq!(world.tick, 202);
    assert!(named(&world, "Lantern").is_some(), "it only starts again once");
}

#[test]
fn objects_added_after_a_restart_get_new_ids() {
    let mut world = world(NIGHT);
    let hold = Pad::new([Button::Space].into_iter(), [0, 0]);
    let mut old = Vec::new();
    for _ in 0..200 {
        run(&mut world, 1, hold);
        old.extend(world.objects.iter().map(|(id, _)| id));
    }
    assert!(named(&world, "Lantern").is_none(), "its place is free again");
    world.restart();
    run(&mut world, 1, hold);
    let lantern = named(&world, "Lantern").unwrap();
    assert!(old.contains(&lantern), "objects of the scene keep their IDs");
    world.objects.remove(lantern);
    run(&mut world, 1, hold);
    for _ in 0..20 {
        let added = world.objects.add("New");
        assert!(!old.contains(&added), "{added:?} was used before the restart");
    }
}

#[test]
fn a_tick_is_a_sixtieth_of_a_second() {
    assert!((STEP * fx!(60) - fx!(1)).abs() < fx!(0.001));
}

#[test]
fn animations_go_on_by_themselves() {
    let mut world = World::empty(1);
    let id = world.objects.add("Lantern");
    world.place.set(id, Place::default());
    world.sprite.set(id, Sprite { columns: 4, ..Sprite::default() });
    // Every frame stays for 6 ticks.
    world
        .animation
        .set(id, Animation { first: 1, last: 3, speed: fx!(10), ..Animation::default() });
    let mut frames = Vec::new();
    for _ in 0..24 {
        run(&mut world, 1, Pad::default());
        frames.push(world.sprite[id].frame);
    }
    for (number, frame) in [1, 2, 3, 1].into_iter().enumerate() {
        // The number of a tick is not exact, so a frame may come one tick later.
        assert_eq!(frames[number * 6 + 1..number * 6 + 6], [frame; 5], "{frames:?}");
    }

    let animation = &mut world.animation[id];
    animation.repeat = false;
    animation.play(4..=5);
    run(&mut world, 3, Pad::default());
    assert_eq!(world.sprite[id].frame, 4);
    // Asking for the same again does not start it over.
    world.animation[id].play(4..=5);
    run(&mut world, 8, Pad::default());
    assert_eq!(world.sprite[id].frame, 5);
    assert!(!world.animation[id].is_over());
    run(&mut world, 8, Pad::default());
    assert_eq!(world.sprite[id].frame, 5, "it stays at the last frame");
    assert!(world.animation[id].is_over());

    // The inspector allows a last frame before the first one.
    let backwards = Animation { first: 9, last: 2, speed: fx!(-5), ..Animation::default() };
    world.animation.set(id, backwards);
    run(&mut world, 100, Pad::default());
    assert_eq!(world.sprite[id].frame, 9, "nonsense shows the first frame");
}

#[test]
fn a_mirrored_place_mirrors_the_sprite() {
    let mut world = World::empty(1);
    let id = world.objects.add("Bat");
    let flip = |world: &World| match &world.picture().items[0].look {
        Look::Sprite(frame) => frame.flip,
        other => panic!("{other:?}"),
    };
    world.place.set(id, Place { scale: vec2!(-2, 1), ..Place::default() });
    world.sprite.set(id, Sprite { picture: "bat.png".into(), ..Sprite::default() });
    assert!(flip(&world));
    assert_eq!(world.picture().items[0].half, vec2!(1, 0.5));
    world.sprite[id].flip = true;
    assert!(!flip(&world));
}
