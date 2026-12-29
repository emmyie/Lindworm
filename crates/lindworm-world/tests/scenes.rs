//! Scenes inside of scenes, and levels that change while the game runs.

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Button, Collider, Component, EntityId, Fx, Game, Pad, Place, STEP, Scene, SceneFile,
    check, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback, play};

/// Leads to another level.
#[derive(Component)]
struct Portal {
    leads_to: SceneFile,
    /// What shows where it leads.
    sign: Option<EntityId>,
    #[default(2)]
    width: Fx,
}

/// Is added by the rules, and vanishes soon.
#[derive(Component)]
struct Spark {
    #[default(0.5)]
    seconds: Fx,
}

fn shoot(world: &mut World) {
    if world.keys.pressed(Button::Space) {
        let spark = world.add_scene("spark", vec2!(1, 2));
        world.body[spark].velocity = vec2!(3, 0);
    }
}

fn fade(world: &mut World) {
    for id in world.spark.ids() {
        world.spark[id].seconds -= STEP;
        if world.spark[id].seconds < Fx::ZERO {
            world.objects.remove(id);
        }
    }
}

fn travel(world: &mut World) {
    if world.keys.pressed(Button::Enter) {
        let first = world.portal.iter().next();
        let goal = first.map_or("cave".into(), |(_, portal)| portal.leads_to.clone());
        world.open_level(goal);
    }
    if world.keys.pressed(Button::R) {
        world.restart();
    }
}

lindworm::project! {
    components {
        portal: Portal,
        spark: Spark,
    }
    systems {
        shoot,
        lindworm::physics,
        fade,
        travel,
    }
}

const GAME: &str = "lindworm-scene 1

object 00000001 Camera
  place
  camera

object 00000002 Score
  text

scene cave

object 00000001 Rock
  place
    position 1 1

object 00000002 Way out
  from portal
  place
    position 5 0
  portal
    leads_to field

object 00000003 Way back
  from portal
  in 00000001
  place
    position 0 2
    scale 2 2
  portal
    leads_to cave
    sign 00000001

scene field

object 00000001 Grass
  place

object 00000002 Way back
  from portal
  portal
    leads_to cave

scene portal

object 0000000a Portal
  place
    position 7 7
    angle 90
  shape
    color 112233
  portal
    sign 0000000b
    width 3

object 0000000b Sign
  in 0000000a
  place
    position 0 1

object 0000000c Lamp
  from lamp
  in 0000000b

scene lamp

object 0000000a Lamp
  place
  shape

scene spark

object 0000000a Spark
  spark
  body
    gravity 0
  shape
";

fn world() -> World {
    let scene = Scene::parse(GAME).unwrap();
    assert_eq!(check::<World>(&scene), []);
    World::load(1, &scene).0
}

fn run(world: &mut World, ticks: u32, buttons: &[Button]) {
    let pad = Pad::new(buttons.iter().copied(), [0, 0]);
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &lindworm::Tick { number, inputs: &[pad] });
        }
    }
}

fn named(world: &World, name: &str) -> EntityId {
    world.objects.find(name).unwrap_or_else(|| panic!("no {name}"))
}

fn names(world: &World) -> Vec<&str> {
    world.objects.iter().map(|(_, object)| object.name.as_str()).collect()
}

#[test]
fn scenes_travel_as_one_text() {
    let scene = Scene::parse(GAME).unwrap();
    assert_eq!(scene.write(), GAME);
    let started = GAME.replacen("\nobject", "\nlevel cave\n\nobject", 1);
    let scene = Scene::parse(&started).unwrap();
    assert_eq!((scene.level.as_deref(), scene.write()), (Some("cave"), started));
    let (world, issues) = World::load(1, &scene);
    assert_eq!((world.level(), issues), (Some("cave"), vec![]));

    let lamp = scene.other("lamp").unwrap().write();
    let files = [("lamp", lamp.as_str()), ("main", "not looked at")];
    let gathered = Scene::gather("lindworm-scene 1\n", &files, &[]).unwrap();
    assert_eq!(gathered.others, [("lamp".to_owned(), scene.other("lamp").unwrap().clone())]);
    let error = Scene::gather("lindworm-scene 1\n", &[("lamp", "moth")], &[]).unwrap_err();
    assert_eq!(error, "lamp.scene: line 1: expected `lindworm-scene 1`");
}

/// The level that is open at the start stands in the main scene file, and no
/// `with_*` method puts it back, so `gather` must keep it.
#[test]
fn gather_keeps_the_level_of_the_main_scene() {
    let main = "lindworm-scene 1\n\nlevel cave\n\nobject 00000001 Camera\n  place\n  camera\n";
    let gathered = Scene::gather(main, &[], &[]).unwrap();
    assert_eq!(gathered.level.as_deref(), Some("cave"));
    // Without a level line, there is none.
    let gathered = Scene::gather("lindworm-scene 1\n", &[], &[]).unwrap();
    assert_eq!(gathered.level, None);
    // A level line in another scene does not become the one of the main scene.
    let other = "lindworm-scene 1\n\nlevel field\n\nobject 00000001 Rock\n  place\n";
    let gathered = Scene::gather(main, &[("field", other)], &[]).unwrap();
    assert_eq!(gathered.level.as_deref(), Some("cave"));
    assert_eq!(gathered.other("field").unwrap().level, None);
    // A damaged main scene is reported with its own name.
    let error = Scene::gather("moth", &[], &[]).unwrap_err();
    assert_eq!(error, "main.scene: line 1: expected `lindworm-scene 1`");
}

#[test]
fn every_copy_has_its_own_parts_and_values() {
    let mut world = world();
    run(&mut world, 1, &[Button::Enter]);
    assert_eq!(world.level(), Some("cave"));
    let (out, back) = (named(&world, "Way out"), named(&world, "Way back"));

    let portal = |id: EntityId| &world.portal[id];
    assert_eq!((&*portal(out).leads_to.0, &*portal(back).leads_to.0), ("field", "cave"));
    assert_eq!((portal(out).width, portal(back).width), (fx!(3), fx!(3)), "from the scene");
    assert_eq!(world.shape[out].color, world.shape[back].color);
    // The position is always its own, and other values only if they are given.
    assert_eq!((world.place[out].position, world.place[out].scale), (vec2!(5, 0), vec2!(1, 1)));
    assert_eq!(world.place[out].angle, world.place[back].angle);
    let rock = named(&world, "Rock");
    assert_eq!(world.objects.place(&world.place, back).position, vec2!(1, 3));

    // Each points to its own sign, or to what the scene around it says.
    let sign = portal(out).sign.unwrap();
    assert_eq!(world.objects.get(sign).unwrap().parent, Some(out));
    assert_eq!(portal(back).sign, Some(rock));
    let lamps: Vec<EntityId> =
        world.objects.iter().filter(|(_, o)| o.name == "Lamp").map(|(id, _)| id).collect();
    let around: Vec<_> = lamps.iter().map(|lamp| world.objects.parents(*lamp).nth(1)).collect();
    assert_eq!(around, [Some(out), Some(back)]);

    let origin = |id: EntityId| {
        let object = world.objects.get(id).unwrap();
        (object.scene_id, object.part_of)
    };
    let level = world.objects.level();
    assert_eq!((origin(out), origin(sign)), ((Some(2), level), (Some(0xb), Some(out))));
    assert_eq!(origin(lamps[0]), (Some(0xc), Some(out)), "its scene is the portal");
}

#[test]
fn a_new_level_only_leaves_the_main_scene() {
    let mut world = world();
    run(&mut world, 1, &[Button::Enter]);
    run(&mut world, 1, &[Button::Space]);
    let kept = world.objects.add("Kept");
    world.objects.get_mut(kept).unwrap().parent = Some(named(&world, "Score"));
    world.objects.add("Lost");
    let camera = named(&world, "Camera");
    run(&mut world, 1, &[Button::Enter]);
    let expected = ["Camera", "Score", "Kept", "field", "Grass", "Way back", "Sign", "Lamp"];
    let mut left = names(&world);
    left.sort();
    let mut all = expected;
    all.sort();
    assert_eq!((left, world.level()), (all.to_vec(), Some("field")));
    assert_eq!(named(&world, "Camera"), camera);
    assert_eq!(world.shape.ids().len(), 2, "tables forget what is gone");

    run(&mut world, 1, &[]);
    run(&mut world, 1, &[Button::Enter, Button::R]);
    assert_eq!((names(&world), world.level()), (vec!["Camera", "Score"], None), "the last counts");
}

#[test]
fn rules_can_add_scenes() {
    let mut world = world();
    run(&mut world, 1, &[Button::Space]);
    let spark = named(&world, "Spark");
    assert_eq!(world.objects.get(spark).unwrap().scene_id, None);
    let position = world.place[spark].position;
    assert!(position.y == fx!(2) && position.x > fx!(1), "it flies from there: {position:?}");
    run(&mut world, 60, &[]);
    assert_eq!(world.objects.get(spark), None);

    let portal = world.add_scene("portal", vec2!(0, 0));
    let sign = world.portal[portal].sign.unwrap();
    assert_eq!(world.objects.get(sign).unwrap().part_of, Some(portal));
}

#[test]
fn levels_come_and_go_the_same_way_every_time() {
    let mut history = History::<World>::new(5, &Scene::parse(GAME).unwrap());
    for tick in 0..300 {
        let button = match tick % 40 {
            0 => Some(Button::Enter),
            7 | 21 => Some(Button::Space),
            // At the same time as a snapshot of the history.
            39 if tick > 200 => Some(Button::R),
            _ => None,
        };
        history.push(&[Pad::new(button.into_iter(), [0, 0])]).unwrap();
    }
    let hashes = (0..).zip(play(history.recording()).unwrap());
    for (tick, hash) in hashes.filter(|(tick, _)| [59, 60, 81, 240, 300].contains(tick)) {
        assert_eq!(history.at(tick).hash(), hash);
    }
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

#[test]
fn mistakes_are_reported_and_left_out() {
    let changes = [
        ("from lamp", "from lmap", "portal", 0xc, "there is no scene called `lmap`"),
        ("from lamp", "from portal", "portal", 0xc, "`portal` cannot be inside of itself"),
        (
            "from portal\n  portal",
            "from cave\n  portal",
            "field",
            2,
            "`cave` cannot be placed, because it has 2 objects at the top and not one",
        ),
        ("leads_to field", "leads_to feild", "cave", 2, "there is no scene called `feild`"),
        ("spark\n  body", "sprak\n  body", "spark", 0xa, "the game has no such component"),
    ];
    for (old, new, scene, object, problem) in changes {
        let text = GAME.replacen(old, new, 1);
        assert_ne!(text, GAME);
        let issues = check::<World>(&Scene::parse(&text).unwrap());
        let found = issues.iter().map(|issue| (&*issue.scene, issue.object, &*issue.problem));
        assert!(found.clone().any(|found| found == (scene, object, problem)), "{issues:?}");
    }
}

/// Such as a bad merge leaves behind.
#[test]
fn objects_with_a_parent_that_cannot_be_are_put_outside() {
    const PARTS: &str = "
object 00000021 Below
  in 00000023

object 00000023 Left
  in 00000024

object 00000024 Right
  in 00000023

object 00000025 Alone
  in 00000025
";
    // In a scene that is placed, it would be a second object at the top.
    const LOST: &str = "
object 00000022 Lost
  in 000000ff
";
    let parent = |world: &World, name: &str| {
        let object = world.objects.get(named(world, name)).unwrap();
        object.parent.map(|parent| world.objects.name(parent).to_owned())
    };
    // The text that the parts are put after, and what "outside" then is.
    let places = [
        ("", "", None),
        ("cave", "scene cave\n", Some("cave")),
        ("portal", "scene portal\n", Some("Way out")),
    ];
    for (scene, header, outside) in places {
        let lost = if scene == "portal" { "" } else { LOST };
        let parts = format!("{PARTS}{lost}");
        let mut text = match header {
            "" => GAME.replacen("\nscene cave", &format!("{parts}\nscene cave"), 1),
            _ => GAME.replacen(header, &format!("{header}{parts}"), 1),
        };
        text = text.replacen("\nobject", "\nlevel cave\n\nobject", 1);
        let all = Scene::parse(&text).unwrap();
        let issues = check::<World>(&all);
        let mut found: Vec<(&str, u32, &str)> =
            issues.iter().map(|issue| (&*issue.scene, issue.object, &*issue.problem)).collect();
        found.sort_by_key(|(_, object, _)| *object);
        // A scene that others have a copy of is checked once with each of them.
        found.dedup();
        let itself = "it is inside of itself, through the objects around it";
        let mut expected = vec![(scene, 0x23, itself), (scene, 0x25, itself)];
        if !lost.is_empty() {
            expected
                .insert(0, (scene, 0x22, "there is no object `000000ff` for it to be inside of"));
        }
        assert_eq!(found, expected);

        let (mut world, _) = World::load(1, &all);
        let lost = (!lost.is_empty()).then_some("Lost");
        for name in ["Left", "Alone"].into_iter().chain(lost) {
            assert_eq!(parent(&world, name).as_deref(), outside, "{name} in {scene:?}");
        }
        assert_eq!(parent(&world, "Right").as_deref(), Some("Left"));
        assert_eq!(parent(&world, "Below").as_deref(), Some("Left"));
        run(&mut world, 2, &[]);
    }
}

#[test]
#[should_panic(expected = "there is no scene called `moon`")]
fn a_scene_that_does_not_exist_cannot_be_opened() {
    world().open_level("moon");
}

#[test]
#[should_panic(expected = "`cave` cannot be placed")]
fn a_level_cannot_be_added() {
    world().add_scene("cave", vec2!(0, 0));
}

#[test]
fn values_with_rows_are_written_below_each_other() {
    let text = "lindworm-scene 1

object 00000001 Map
  tiles
    picture land.png
    cells
      0 1 .*3 4
      -2 0 1*9
    order 2
";
    let mut scene = Scene::parse(text).unwrap();
    assert_eq!(scene.write(), text);
    let part = &mut scene.objects[0].parts[0];
    assert_eq!(part.field("cells"), Some("\n0 1 .*3 4\n-2 0 1*9"));

    // Rows that could not be read again stay on one line.
    for value in ["\n", "\n\n0 1 2", "\n 0 1", "\n0 1 ", "0 1\n0 2"] {
        scene.objects[0].parts[0].fields[1].1 = value.to_owned();
        let written = scene.write();
        assert_eq!(written.lines().count(), 7, "{written}");
        assert_eq!(Scene::parse(&written).unwrap(), scene);
    }
    let without_field = "lindworm-scene 1\n\nobject 00000001 Map\n  tiles\n      0 1 2\n";
    assert!(Scene::parse(without_field).is_err());
    let after_a_value = text.replace("    cells\n", "    cells 7\n");
    assert!(Scene::parse(&after_a_value).is_err());
}

#[test]
fn what_rules_added_is_gone_in_a_new_level() {
    let mut world = world();
    run(&mut world, 1, &[Button::Space]);
    assert!(names(&world).contains(&"Spark"));
    run(&mut world, 1, &[Button::Enter]);
    assert!(!names(&world).contains(&"Spark"), "{:?}", names(&world));
}

/// It still belongs to the level that it came from.
#[test]
fn what_a_rule_takes_out_of_a_level_is_gone_with_it() {
    let mut world = world();
    world.open_level("cave");
    run(&mut world, 1, &[]);
    let rock = named(&world, "Rock");
    world.objects.get_mut(rock).unwrap().parent = None;
    world.open_level("field");
    run(&mut world, 1, &[]);
    assert!(!names(&world).contains(&"Rock"), "{:?}", names(&world));
}

/// Two parts of the main scene stay, but in a new level they touch anew.
#[test]
fn a_new_level_begins_without_touches() {
    let mut world = world();
    let [one, other] = ["Score", "Camera"].map(|name| named(&world, name));
    for id in [one, other] {
        world.place.set(id, Place::default());
        world.collider.set(id, Collider { solid: false, ..Collider::default() });
    }
    world.body.set(one, Body { gravity: fx!(0), ..Body::default() });
    run(&mut world, 2, &[]);
    let is_new = |world: &World| world.touches.between(one, other).map(|touch| touch.is_new);
    assert_eq!(is_new(&world), Some(false));
    run(&mut world, 1, &[Button::Enter]);
    assert_eq!(is_new(&world), None);
    run(&mut world, 1, &[]);
    assert_eq!(is_new(&world), Some(true));
}
