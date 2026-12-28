//! Small games built from the blocks, run the way the editor runs them.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Animation, Body, Button, Camera, Choice, Collider, Color, Component, EntityId, Frames,
    Fx, Game, GameSettings, Kind, Look, Pad, Place, Project, Scene, Shape, Sprite, Vec2, fx, vec2,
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

#[derive(Component)]
struct Below {
    #[default(-0.5)]
    #[range(-12..=-0.25)]
    depth: Fx,
    #[default(-1, -2.5)]
    at: Vec2,
    #[default(-90)]
    turn: Angle,
}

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

#[test]
fn components_describe_themselves() {
    assert_eq!(Moth::DOC, "Flies to the closest light.\nIt gets there sooner or later.");
    let [speed, trail, mood, target, seen] = Moth::FIELDS else { panic!("five fields") };
    assert_eq!((speed.doc, speed.range), ("Units per second.", Some([fx!(0), fx!(12)])));
    assert_eq!((speed.kind, trail.kind, target.kind), (Kind::Number, Kind::Text, Kind::Object));
    assert_eq!((mood.kind, seen.kind), (Kind::Choice(&["Calm", "Curious"]), Kind::Hidden));

    let mut world = world(NIGHT);
    let moth = world.objects.find("Moth").unwrap();
    let read = |world: &World, field| world.moth[moth].read(field, &world.objects);
    assert_eq!(read(&world, "speed").as_deref(), Some("4.5"));
    assert_eq!(read(&world, "target").as_deref(), Some("00000003"));
    assert_eq!(read(&world, "wings"), None);
    let mut write = |field, text| world.moth[moth].write(field, text, &world.objects);
    assert_eq!(write("mood", "Curious"), Ok(()));
    assert!(write("mood", "Angry").is_err());
    assert_eq!(
        write("speed", "fast"),
        Err("`fast` is not a number from -2147483648 to 2147483647".into())
    );
    assert!(write("seen", "[]").is_err(), "hidden fields belong to the rules");
    let far = world.place[moth].write("position", "3000000000 0", &world.objects);
    assert_eq!(far, Err("`3000000000 0` is not two numbers from -2147483648 to 2147483647".into()));
}

#[test]
fn numbers_of_fields_can_be_negative() {
    let below = Below::default();
    assert_eq!((below.depth, below.at), (fx!(-0.5), vec2!(-1, -2.5)));
    assert_eq!(below.turn, Angle::degrees(-90));
    assert_eq!(Below::FIELDS[0].range, Some([fx!(-12), fx!(-0.25)]));
}

#[test]
fn objects_move_with_the_one_they_are_inside_of() {
    let mut world = world(NIGHT);
    let (lantern, glow) =
        (world.objects.find("Lantern").unwrap(), world.objects.find("Glow").unwrap());
    let glow_at = |world: &World| world.objects.place(&world.place, glow).position;
    assert_eq!(glow_at(&world), vec2!(6, 1));
    world.place[lantern].angle = lindworm::Angle::degrees(90);
    world.place[lantern].scale = vec2!(2, 2);
    assert_eq!(glow_at(&world), vec2!(4, 0));

    world.objects.remove(lantern);
    run(&mut world, 1, Pad::default());
    assert_eq!(world.objects.find("Glow"), None, "what is inside goes as well");
    assert!(!world.shape.has(glow));
}

#[test]
fn rules_react_to_touches_and_log_what_happened() {
    let mut world = world(NIGHT);
    let moth = world.objects.find("Moth").unwrap();
    let mut ticks = 0;
    while world.log.lines().is_empty() {
        run(&mut world, 1, Pad::default());
        ticks += 1;
        assert!(ticks < 200, "the moth never arrived");
    }
    assert_eq!(world.log.lines(), ["Moth got there"]);
    assert_eq!(world.objects.find("Lantern"), None);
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
fn a_bounce_above_one_throws_nothing_higher_than_it_fell_from() {
    let mut world = World::empty(0);
    let floor = world.objects.add("Floor");
    world.place.set(floor, Place::at(vec2!(0, -1)));
    world.collider.set(floor, Collider { size: vec2!(20, 2), ..Collider::default() });
    let ball = world.objects.add("Ball");
    world.place.set(ball, Place::at(vec2!(0, 3)));
    world.collider.set(ball, Collider { form: lindworm::Form::Round, ..Collider::default() });
    world.body.set(ball, Body { gravity: fx!(20), bounce: fx!(7), ..Body::default() });
    let mut highest = fx!(0);
    for _ in 0..600 {
        run(&mut world, 1, Pad::default());
        highest = highest.max(world.place[ball].position.y);
    }
    // A little more than the start at 3, because the pushes are a little soft.
    assert!(highest < fx!(4), "{highest}");
}

#[test]
fn a_scene_keeps_what_the_game_does_not_know() {
    let text = NIGHT.replace("  moth\n", "  wasp\n    sting 4\n  moth\n    wings 2\n");
    let scene = Scene::parse(&text).unwrap();
    assert_eq!(scene.write(), text);
    let (world, issues) = World::load(1, &scene);
    let found: Vec<_> = issues.iter().map(|i| (i.component.as_str(), i.field.as_str())).collect();
    assert_eq!(found, [("wasp", ""), ("moth", "wings")]);
    let moth = world.objects.find("Moth").unwrap();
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
    assert!(end.game().objects.find("Spark").is_some());
    assert_eq!(play(history.recording()).unwrap().last(), Some(&end.hash()));
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

#[test]
fn a_restart_begins_the_scene_again() {
    let mut world = world(NIGHT);
    let hold = Pad::new([Button::Space].into_iter(), [0, 0]);
    run(&mut world, 200, hold);
    assert!(world.objects.find("Spark").is_some());
    assert!(world.objects.find("Lantern").is_none(), "the moth got there");
    let random = world.random.clone();
    world.restart();
    run(&mut world, 1, hold);
    assert!(world.objects.find("Spark").is_none());
    assert!(world.objects.find("Lantern").is_some());
    assert_eq!((world.tick, world.random == random), (201, true));
    assert!(world.keys.held(Button::Space), "what is held down is not pressed again");
    run(&mut world, 1, hold);
    assert_eq!(world.tick, 202);
    assert!(world.objects.find("Lantern").is_some(), "it only starts again once");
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
    assert!(world.objects.find("Lantern").is_none(), "its place is free again");
    world.restart();
    run(&mut world, 1, hold);
    let lantern = world.objects.find("Lantern").unwrap();
    assert!(old.contains(&lantern), "objects of the scene keep their IDs");
    world.objects.remove(lantern);
    run(&mut world, 1, hold);
    for _ in 0..20 {
        let added = world.objects.add("New");
        assert!(!old.contains(&added), "{added:?} was used before the restart");
    }
}

const LANTERN: &str = "lindworm-scene 1

picture lantern.png
  columns 3
  rows 2
  smooth true
  animation glow
    frames 1 3
    speed 10
  animation go out
    frames 4 5
    speed 10
    repeat false

object 00000001 Lantern
  place
  sprite
    picture lantern.png
  animation
    frames glow
";

const WITH_SETTINGS: &str = "lindworm-scene 1

game title Night

game full_screen true

game smooth_edges false

game smooth_pictures true

game background 102030

game gravity 3

object 00000001 Moth
  place
  body
  sprite
    picture moth.png

object 00000002 Stone
  place
  body
    gravity 9

object 00000003 View
  place
  camera

scene cave

object 00000001 Bat
  body
";

#[test]
fn a_scene_starts_with_the_settings_of_the_game() {
    let scene = Scene::parse(WITH_SETTINGS).unwrap();
    assert_eq!(scene.write(), WITH_SETTINGS);
    let (mut world, issues) = World::load(1, &scene);
    assert_eq!(issues, []);
    assert_eq!(world.game_settings().title, "Night");
    let gravity = |world: &World, name: &str| {
        let id = world.objects.find(name).unwrap();
        world.body[id].gravity
    };
    assert_eq!(gravity(&world, "Moth"), fx!(3));
    assert_eq!(gravity(&world, "Stone"), fx!(9), "its own value counts");
    let new = world.objects.add("New");
    world.body.set(new, Body::default());
    assert_eq!(world.body[new].gravity, Body::default().gravity, "rules know what they add");

    let picture = world.picture();
    assert_eq!((picture.background, picture.hard_edges), (Color::hex(0x10_20_30), true));
    let Look::Sprite(frame) = &picture.items[0].look else { panic!("no sprite") };
    assert!(frame.smooth);

    // A level that is opened later is the same, and so is a new round.
    world.open_level("cave");
    run(&mut world, 1, Pad::default());
    assert_eq!(gravity(&world, "Bat"), fx!(3));
    world.restart();
    run(&mut world, 1, Pad::default());
    assert_eq!(gravity(&world, "Moth"), fx!(3));
}

#[test]
fn the_player_starts_with_the_settings_of_the_game_and_can_change_them() {
    let scene = Scene::parse(WITH_SETTINGS).unwrap();
    let mut world = World::new(1, &scene);
    assert!(world.settings.full_screen && !world.settings.smooth_edges);
    let game = scene.game.clone();
    assert_eq!(world.blocks().chosen().lines(&game), Vec::<String>::new());
    world.settings.full_screen = false;
    world.settings.smooth_edges = true;
    let chosen = world.blocks().chosen();
    assert_eq!(chosen.lines(&game), ["setting 0 full_screen", "setting 1 smooth_edges"]);
    assert!(!world.picture().hard_edges);

    // The next start brings the choices back.
    let again = Scene::parse(&Scene { chosen, ..scene }.write()).unwrap();
    let world = World::new(1, &again);
    assert!(!world.settings.full_screen && world.settings.smooth_edges);
}

#[test]
fn a_picture_with_a_word_about_smoothness_does_not_follow_the_game() {
    let text = WITH_SETTINGS.replacen("object", "picture moth.png\n  smooth false\n\nobject", 1);
    let world = World::new(1, &Scene::parse(&text).unwrap());
    let Look::Sprite(frame) = &world.picture().items[0].look else { panic!("no sprite") };
    assert!(!frame.smooth);
}

#[test]
fn a_world_without_a_camera_has_the_background_of_the_game() {
    let background = Color::hex(0x10_20_30);
    let mut scene = Scene::default();
    scene.set_game(GameSettings { background, ..GameSettings::default() });
    assert_eq!(World::new(1, &scene).picture().background, background);
}

#[test]
fn animations_go_on_by_themselves() {
    let scene = Scene::parse(LANTERN).unwrap();
    assert_eq!(scene.write(), LANTERN);
    let (mut world, issues) = World::load(1, &scene);
    assert_eq!(issues, []);
    let id = world.objects.from_scene(1).unwrap();
    assert_eq!(world.sprite[id].frame, 1, "it is there before the first tick");
    let mut frames = Vec::new();
    for _ in 0..24 {
        run(&mut world, 1, Pad::default());
        frames.push(world.sprite[id].frame);
    }
    for (number, frame) in [1, 2, 3, 1].into_iter().enumerate() {
        assert_eq!(frames[number * 6..][..6], [frame; 6], "{frames:?}");
    }

    world.animation[id].play("go out");
    run(&mut world, 3, Pad::default());
    assert_eq!(world.sprite[id].frame, 4);
    // Asking for the same again does not start it over.
    world.animation[id].play("go out");
    run(&mut world, 8, Pad::default());
    assert_eq!(world.sprite[id].frame, 5);
    assert!(!world.animation[id].is_over());
    run(&mut world, 8, Pad::default());
    assert_eq!(world.sprite[id].frame, 5, "it stays at the last frame");
    assert!(world.animation[id].is_over());
    world.animation[id].start_over();
    run(&mut world, 1, Pad::default());
    assert_eq!((world.sprite[id].frame, world.animation[id].is_over()), (4, false));

    let look = world.picture().items[0].look.clone();
    let Look::Sprite(frame) = look else { panic!("{look:?}") };
    assert_eq!((frame.columns, frame.rows, frame.smooth), (3, 2, true));
}

#[test]
fn animations_lose_no_time() {
    for (speed, last, rounds) in [(8, 3, 20), (60, 3, 150), (30, 1, 150), (7, 2, 23), (60, 1, 300)]
    {
        let glow = format!("frames 0 {last}\n    speed {speed}");
        let scene = Scene::parse(&LANTERN.replace("frames 1 3\n    speed 10", &glow)).unwrap();
        let (mut world, _) = World::load(1, &scene);
        let id = world.objects.from_scene(1).unwrap();
        let mut frames = Vec::new();
        // The first tick after ten seconds begins the next round.
        for _ in 0..=600 {
            run(&mut world, 1, Pad::default());
            frames.push(world.sprite[id].frame);
        }
        let done = frames.windows(2).filter(|pair| pair[0] == last && pair[1] == 0).count();
        assert_eq!(done, rounds, "{speed} per second, {last} is the last");
    }

    // Four frames in half a second.
    let once = LANTERN.replace("frames 4 5\n    speed 10", "frames 0 3\n    speed 8");
    let once = once.replace("frames glow", "frames go out");
    let (mut world, _) = World::load(1, &Scene::parse(&once).unwrap());
    let id = world.objects.from_scene(1).unwrap();
    run(&mut world, 29, Pad::default());
    assert!(!world.animation[id].is_over());
    run(&mut world, 1, Pad::default());
    assert!(world.animation[id].is_over());
}

#[test]
fn animations_can_do_without_names() {
    let (mut world, _) = World::load(1, &Scene::parse(LANTERN).unwrap());
    let id = world.objects.from_scene(1).unwrap();
    let mut shown = |animation: Animation| {
        world.animation.set(id, animation);
        let mut frames = Vec::new();
        for _ in 0..60 {
            run(&mut world, 1, Pad::default());
            frames.push(world.sprite[id].frame);
        }
        frames.dedup();
        (frames, world.animation[id].is_over())
    };
    let all = Animation { speed: fx!(2), ..Animation::default() };
    assert_eq!(shown(all).0[..8], [0, 1, 2, 3, 4, 5, 0, 1]);
    assert_eq!(shown(Animation::of(2..=3)).0[..4], [2, 3, 2, 3]);
    assert_eq!(shown(Animation::of("2-3")).0[..4], [2, 3, 2, 3]);
    // The inspector and the rules can ask for nonsense.
    let backwards =
        Animation { frames: Frames::Range(9, 2), speed: fx!(-5), ..Animation::default() };
    assert_eq!(shown(backwards).0, [9]);
    assert!(!shown(Animation { speed: Fx::MAX, ..Animation::of(i32::MIN..=i32::MAX) }).1);
    assert_eq!(shown(Animation::of("glwo")), (vec![0], true), "nothing waits for it forever");
    assert_eq!(Frames::from("+2-+3"), Frames::Named("+2-+3".to_owned()));
}

#[test]
fn a_restart_shows_the_first_frame_at_once() {
    let (mut world, _) = World::load(1, &Scene::parse(LANTERN).unwrap());
    run(&mut world, 9, Pad::default());
    world.restart();
    run(&mut world, 1, Pad::default());
    let id = world.objects.from_scene(1).unwrap();
    assert_eq!((world.sprite[id].frame, world.animation[id].time), (1, fx!(0)));
}

#[test]
fn the_scene_can_only_name_animations_of_the_picture() {
    let scene = Scene::parse(&LANTERN.replace("frames glow", "frames glwo")).unwrap();
    let (_, issues) = World::load(1, &scene);
    let issues: Vec<_> = issues.iter().map(|issue| (issue.object, &*issue.problem)).collect();
    assert_eq!(issues, [(1, "`glwo` is not an animation of lantern.png")]);
}

#[test]
fn damaged_pictures_are_refused() {
    for (old, new, line) in [
        ("columns 3", "columns 0", 4),
        ("rows 2", "rows many", 5),
        ("smooth true", "smooth maybe", 6),
        ("animation glow", "animation 1st", 7),
        ("animation go out", "animation glow", 10),
        ("frames 1 3", "frames 1", 8),
        ("speed 10", "speed -10", 9),
        ("smooth true", "    speed 10", 6),
    ] {
        let error = Scene::parse(&LANTERN.replacen(old, new, 1)).unwrap_err();
        assert_eq!(error.line, line, "{new}: {error}");
    }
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

#[test]
fn a_circle_that_rules_make_of_parents_ends() {
    let mut world = World::empty(0);
    let [a, b, c] = ["A", "B", "C"].map(|name| world.objects.add(name));
    for (inner, outer) in [(a, b), (b, a), (c, a)] {
        world.objects.get_mut(inner).unwrap().parent = Some(outer);
    }
    // As many steps as there are objects.
    assert_eq!(world.objects.parents(c).collect::<Vec<_>>(), [a, b, a]);
}

#[test]
fn a_picture_can_say_that_it_is_sharp_when_small() {
    let text = "lindworm-scene 1\n\npicture far.png\n  sharp_when_small true\n";
    let scene = Scene::parse(text).unwrap();
    assert!(scene.sheets[0].sharp_when_small);
    assert_eq!(scene.write(), text);
}
