//! A check that fails says which part of a world differs, and which object and field.

extern crate lindworm_world as lindworm;

use lindworm::{Color, Game, Scene};
use lindworm_run::part_hashes;

lindworm::project! {
    components {}
    systems {}
}

const SCENE: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -2

object 00000002 Lamp
  place
    position 3 1
  shape
";

fn world() -> World {
    World::load(1, &Scene::parse(SCENE).unwrap()).0
}

/// The names of the parts that differ, and what is told about the first.
fn differences(change: impl FnOnce(&mut World)) -> (Vec<&'static str>, String) {
    let expected = world();
    let mut changed = expected.clone();
    change(&mut changed);
    let both = part_hashes(&changed).into_iter().zip(part_hashes(&expected));
    let differing = both.filter(|(one, other)| one != other).map(|((name, _), _)| name);
    let differing: Vec<&str> = differing.collect();
    let told = differing.first().and_then(|part| changed.describe_difference(&expected, part));
    (differing, told.unwrap_or_default())
}

#[test]
fn a_field_of_an_object_is_named() {
    let (parts, told) = differences(|world| {
        let lamp = world.objects.find("Lamp").unwrap();
        world.place[lamp].position.x = lindworm::fx!(4);
    });
    assert_eq!(parts, ["place"]);
    assert_eq!(
        told,
        "The place of `Lamp` #1.0 has the position `4 1`, and `3 1` in the plain run."
    );
    let (parts, told) = differences(|world| {
        let floor = world.objects.find("Floor").unwrap();
        world.shape.set(floor, lindworm::Shape::default());
        world.shape[floor].color = Color::hex(0);
    });
    assert_eq!(
        (parts, told.as_str()),
        (vec!["shape"], "`Floor` #0.0 has a shape, and none in the plain run.")
    );
}

#[test]
fn what_has_no_table_is_named_too() {
    let (parts, _) = differences(|world| _ = world.random.next_u32());
    assert_eq!(parts, ["random numbers"]);
    let (parts, _) = differences(|world| world.saved.set("gold", 1));
    assert_eq!(parts, ["saved values"]);
    let (parts, _) = differences(|world| world.log.write("hello"));
    assert_eq!(parts, ["log"]);
    let (parts, _) = differences(|world| world.sounds.play("jump.wav"));
    assert_eq!(parts, ["sounds"]);
    let (parts, _) = differences(World::pause);
    assert_eq!(parts, ["the pause"]);
    // Waiting to be removed, with the same objects.
    let (parts, told) = differences(|world| {
        let lamp = world.objects.find("Lamp").unwrap();
        world.objects.remove(lamp);
    });
    assert_eq!(parts, ["objects"]);
    assert!(told.starts_with("The objects are the same, but not which places"), "{told}");
    let (parts, told) = differences(|world| _ = world.objects.add("Bat"));
    assert_eq!(parts, ["objects"]);
    assert_eq!(told, "There are 3 objects, and 2 in the plain run.");
}
