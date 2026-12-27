//! Compares `near` with a look at every collider, while everything changes in between.

use alloc::borrow::ToOwned;
use core::mem::swap;

use lindworm_sim::{Angle, Game, Rng, StateHasher, Tick, fx, vec2};

use super::*;
use crate::physics::{Index, on_line};
use crate::project::remove_gone;
use crate::{Body, Pad, Points, Project, Scene, StateHash};

/// `near` as simply as it can be written, which is also how it once was.
fn plain(blocks: &Blocks, point: Vec2, radius: Fx) -> Vec<EntityId> {
    let (point, radius) = (Fine2::from(point), Fine::from(radius));
    let mut found: Vec<(Fine, EntityId)> = Vec::new();
    for (id, collider) in blocks.collider.iter() {
        let place = blocks.objects.place(blocks.place, id);
        let way = point - place.position.into();
        if way.x.abs().max(way.y.abs()) > radius + reach(collider, &place) {
            continue;
        }
        let parts = still_parts(id, collider, &place);
        let distances = parts.iter().map(|part| distance(part, point));
        if let Some(distance) = distances.min().filter(|distance| *distance <= radius) {
            found.push((distance, id));
        }
    }
    found.sort();
    found.into_iter().map(|(_, id)| id).collect()
}

/// Asks in both ways, and writes into the log whether the index had a part in it.
fn compare(world: &mut World, point: Vec2, radius: Fx) {
    let expected = plain(&world.blocks(), point, radius);
    assert_eq!(world.near(point, radius), expected, "{radius} around {point:?}");

    // Also what is on a line, some of which are short and some of which go through everything.
    let way = Fine2::new(Fine::from(radius) * Fine::ratio(20, 1), Fine::ratio(-7, 1));
    let end = (Fine2::from(point) + way).to_vec();
    let without = Index::default();
    let expected = on_line(&Blocks { index: &without, ..world.blocks() }, point, end);
    assert_eq!(world.on_line(point, end), expected, "from {point:?} to {end:?}");

    let area = once(Area::around(point.into(), radius.into()));
    let has_index = world.__index.maybe_in(area, &world.blocks()).is_some();
    world.log.write(if has_index { "index" } else { "plain" });
}

/// Makes the index now, if there are enough objects for one.
fn make_index(world: &mut World) {
    world.indexed().begin_system();
}

fn below(world: &mut World, limit: u32) -> u32 {
    world.random.below(limit)
}

fn number(world: &mut World, most: Fx) -> Fx {
    world.random.between(-most, most)
}

fn vector(world: &mut World, most: Fx) -> Vec2 {
    Vec2::new(number(world, most), number(world, most))
}

/// Mostly somewhere in the middle, and sometimes at the edge of the world.
fn some_place(world: &mut World) -> Vec2 {
    match below(world, 80) {
        0 => Vec2::new(Fx::MAX, Fx::MIN),
        1 => Vec2::new(Fx::MIN, number(world, Fx::MAX)),
        2 => Vec2::ZERO,
        _ => vector(world, fx!(20)),
    }
}

fn some_scale(world: &mut World) -> Vec2 {
    match below(world, 40) {
        0 => vec2!(0, 1),
        1 if below(world, 2) == 0 => vector(world, Fx::MAX),
        1 => vector(world, fx!(30000)),
        2..12 => vector(world, fx!(3)),
        12..18 => vec2!(-1, 1),
        _ => vec2!(1, 1),
    }
}

fn some_collider(world: &mut World) -> Collider {
    let forms = [
        Form::Box,
        Form::Round,
        Form::Capsule,
        Form::Triangle,
        Form::Ramp,
        Form::Diamond,
        Form::Hexagon,
        Form::Free,
        Form::Free,
    ];
    let form = pick(world, &forms).unwrap_or_default();
    let size = match below(world, 60) {
        0 => vec2!(200, 1),
        1 => Vec2::new(Fx::MAX, Fx::MAX),
        2 => vec2!(0, 1),
        _ => vector(world, fx!(3)),
    };
    let solid = below(world, 2) == 0;
    Collider { form, size, points: some_points(world), solid, ..Collider::default() }
}

/// With dents, away from the object, or none at all.
fn some_points(world: &mut World) -> Points {
    let texts = [
        "-1 -1, 1 -1, 1 -0.5, 0 -0.5, 0 1, 2 2, -1 1.5",
        "3 3, 5 3, 5 5, 4 3.5, 3 5",
        "-3 -3, -5 -3, -5 -5, -4 -3.5, -3 -5",
        "0 0, 4 0, 4 1, 1 1, 1 4, 0 4",
        "-900 0, 900 0, 0 2",
        "",
    ];
    let text = pick(world, &texts).unwrap_or_default();
    Points::parse(text).unwrap()
}

fn pick<T: Clone>(world: &mut World, all: &[T]) -> Option<T> {
    if all.is_empty() {
        return None;
    }
    let place = below(world, all.len() as u32);
    (0..).zip(all).find(|(index, _)| *index == place).map(|(_, one)| one.clone())
}

fn some_object(world: &mut World) -> EntityId {
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).collect();
    pick(world, &ids).unwrap_or_else(|| world.objects.add("first"))
}

/// The one that had the place of an object before it, if it is not the first there.
fn one_before(id: EntityId) -> EntityId {
    EntityId::from_bits(id.to_bits().checked_sub(1 << 32).unwrap_or(id.to_bits()))
}

fn add_one(world: &mut World) -> EntityId {
    let parent = some_object(world);
    let id = world.objects.add("junk");
    if below(world, 20) > 0 {
        let place = Place {
            position: some_place(world),
            angle: Angle::from_raw(below(world, 1 << 16) as u16),
            scale: some_scale(world),
        };
        world.place.set(id, place);
    }
    if below(world, 10) > 0 {
        let collider = some_collider(world);
        world.collider.set(id, collider);
    }
    if below(world, 3) == 0 {
        world.objects.get_mut(id).unwrap().parent = Some(parent);
    } else if below(world, 10) == 0 {
        world.body.set(id, Body::default());
    }
    id
}

/// Puts an object into another one, into itself, into one that is gone, or into none.
fn change_parent(world: &mut World, id: EntityId) {
    let other = some_object(world);
    let parent = match below(world, 12) {
        0 => Some(id),
        1 => Some(one_before(other)),
        2..6 => None,
        _ => Some(other),
    };
    world.objects.get_mut(id).unwrap().parent = parent;
}

/// What rules do in every tick. Returns the object that it was about.
fn change_a_little(world: &mut World) -> EntityId {
    let id = some_object(world);
    let kind = below(world, 14);
    match kind {
        0..4 if world.place.has(id) => world.place[id].position = some_place(world),
        4 if world.place.has(id) => {
            world.place[id].angle = Angle::from_raw(below(world, 1 << 16) as u16);
        }
        5 if world.place.has(id) => world.place[id].scale = some_scale(world),
        6 if world.collider.has(id) => world.collider[id].size = vector(world, fx!(6)),
        7 if world.collider.has(id) => {
            let Collider { form, points, .. } = some_collider(world);
            let collider = world.collider.get_mut(id).unwrap();
            (collider.form, collider.points) = (form, points);
        }
        8 => change_parent(world, id),
        9 => return add_one(world),
        10 => world.objects.remove(id),
        11 => {
            let place = Place::at(some_place(world));
            // Also for one that is gone, which may still have something inside of it.
            let id = if below(world, 2) == 0 { one_before(id) } else { id };
            world.place.set(id, place);
        }
        12 => {
            let collider = some_collider(world);
            world.collider.set(id, collider);
        }
        13 if below(world, 2) == 0 => drop(world.place.remove(id)),
        13 => drop(world.collider.remove(id)),
        _ => {}
    }
    id
}

/// What goes around the notes of single changes. Returns an object that it was about.
fn change_a_lot(world: &mut World) -> EntityId {
    let id = some_object(world);
    let place = some_place(world);
    match below(world, 11) {
        0 => {
            if let Some((_, own)) = world.place.iter_mut().find(|(other, _)| *other == id) {
                own.position = place;
            }
        }
        1 => world.collider.iter_mut().for_each(|(_, collider)| collider.size = vec2!(1, 2)),
        2 => {
            let mut table = world.place.clone();
            table.set(id, Place::at(place));
            world.place = table;
        }
        3 => world.collider = world.collider.clone(),
        4 => world.objects = world.objects.clone(),
        5 => *world = world.clone(),
        6 => world.place.retain(|other| other != id),
        7 => world.collider.retain(|other| other != id),
        8..11 => {
            // Another world with an index of its own.
            let mut other = world.clone();
            make_index(&mut other);
            for _ in 0..5 {
                change_a_little(&mut other);
            }
            match below(world, 3) {
                0 => swap(&mut world.place, &mut other.place),
                1 => swap(&mut world.collider, &mut other.collider),
                _ => swap(&mut world.objects, &mut other.objects),
            }
        }
        _ => {}
    }
    id
}

fn ask(world: &mut World, about: EntityId) {
    let some = some_object(world);
    for id in [about, some] {
        let point = world.objects.place(&world.place, id).position;
        let radius = match below(world, 60) {
            0 => Fx::MAX,
            1 => fx!(-1),
            2..12 => Fx::ZERO,
            _ => number(world, fx!(4)).abs(),
        };
        compare(world, point, radius);
    }
    let point = some_place(world);
    compare(world, point, fx!(2));
}

fn mess(world: &mut World) {
    while world.collider.iter().count() < 250 {
        add_one(world);
    }
    for _ in 0..30 {
        let id = change_a_little(world);
        ask(world, id);
    }
    if below(world, 4) == 0 {
        let id = change_a_lot(world);
        ask(world, id);
    }
    match below(world, 100) {
        0 => world.open_level("a"),
        1 => world.open_level("b"),
        2 => world.restart(),
        3..6 => world.pause(),
        _ => {}
    }
}

fn go_on(world: &mut World) {
    let id = some_object(world);
    ask(world, id);
    if below(world, 3) == 0 {
        world.resume();
    }
}

/// Only asks, and then moves what asked, like most rules.
fn chase(world: &mut World) {
    let ids: Vec<EntityId> = world.collider.ids();
    for id in ids.into_iter().filter(|id| id.index().is_multiple_of(8)) {
        let point = world.objects.place(&world.place, id).position;
        compare(world, point, fx!(3));
        if let Some(place) = world.place.get_mut(id) {
            place.position = place.position * fx!(0.9);
        }
    }
}

lindworm::project! {
    components {}
    always { go_on }
    systems { mess, chase, lindworm::physics }
}

const SCENE: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -2
  collider
    size 30 1

object 00000002 Arm of the floor
  in 00000001
  place
    position 3 1
    angle 30
  collider
    form Capsule
";
const LEVEL: &str = "lindworm-scene 1

object 00000003 Box
  place
    position 1 3
    scale 2 -1
  collider

object 00000004 Lid
  in 00000003
  place
    position 0 1
  collider
    form Ramp
";

fn start(seed: u64) -> World {
    let mut scene = Scene::parse(SCENE).unwrap();
    for name in ["a", "b"] {
        scene.others.push((name.to_owned(), Scene::parse(LEVEL).unwrap()));
    }
    scene.level = Some("a".to_owned());
    let (world, issues) = World::load(seed, &scene);
    assert!(issues.is_empty());
    world
}

fn step(world: &mut World) {
    let tick = Tick { number: world.tick, inputs: &[Pad::default()] };
    World::SYSTEMS.iter().for_each(|system| (system.run)(world, &tick));
}

fn hash(world: &World) -> u64 {
    let mut hasher = StateHasher::default();
    world.hash_into(&mut hasher);
    hasher.finish()
}

fn has_index(world: &World) -> bool {
    let nowhere = once(Area::around(Fine2::ZERO, Fine::ZERO));
    world.__index.maybe_in(nowhere, &world.blocks()).is_some()
}

/// Goes through many ticks, while worlds are copied, brought back and changed from the
/// outside. The rules compare each answer.
#[test]
fn it_finds_the_same_as_a_look_at_every_collider() {
    let (mut with_index, mut all) = (0, 0);
    for seed in 0..2 {
        let mut world = start(seed);
        let mut kept = [world.clone(), world.clone()];
        let mut random = Rng::new(seed, 1);
        for _ in 0..30 {
            step(&mut world);
            let lines = world.log.lines();
            all += lines.len();
            with_index += lines.iter().filter(|line| *line == "index").count();
            let id = change_a_little(&mut world);
            ask(&mut world, id);
            match random.below(16) {
                0 => kept[0] = world.clone(),
                1 => kept[1].clone_from(&world),
                2 => world = kept[0].clone(),
                3 => world.clone_from(&kept[1]),
                // Both have an index then, or had one.
                4 => swap(&mut world, &mut kept[0]),
                _ => {}
            }
        }
    }
    assert!(with_index * 2 > all, "the index is hardly used: {with_index} of {all}");
    assert!(all - with_index > 100, "it is hardly ever missing: {with_index} of {all}");
}

/// An index that is there or not must not change what happens.
#[test]
fn a_run_is_the_same_if_every_tick_starts_without_an_index() {
    let mut world = start(20);
    let mut copied = world.clone();
    let mut with_index = 0;
    for _ in 0..20 {
        step(&mut world);
        copied = copied.clone();
        assert!(!has_index(&copied), "a copy begins without one");
        step(&mut copied);
        // The log says whether there was an index.
        with_index += world.log.lines().iter().filter(|line| *line == "index").count();
        copied.log = world.log.clone();
        assert_eq!(hash(&world), hash(&copied));
    }
    assert!(with_index > 500, "{with_index}");
}

/// A world with many colliders and an index that was just made.
fn crowd(count: u32) -> World {
    let mut world = World::empty(3);
    for _ in 0..count {
        let id = world.objects.add("one");
        let place = Place::at(vector(&mut world, fx!(40)));
        world.place.set(id, place);
        let collider = some_collider(&mut world);
        world.collider.set(id, Collider { size: vec2!(1, 1), ..collider });
    }
    make_index(&mut world);
    world
}

#[test]
fn it_finds_the_same_among_thousands() {
    let mut world = crowd(3000);
    for _ in 0..150 {
        let id = change_a_little(&mut world);
        ask(&mut world, id);
    }
    assert!(has_index(&world));
}

/// Each of these can only be told by what is around the collider, or by its own table.
#[test]
fn it_sees_every_kind_of_change_at_once() {
    let mut world = crowd(100);
    let [outer, middle, inner] = [0; 3].map(|_| world.objects.add("nested"));
    for (id, parent) in [(outer, None), (middle, Some(outer)), (inner, Some(middle))] {
        world.objects.get_mut(id).unwrap().parent = parent;
        world.place.set(id, Place::at(vec2!(0, 100)));
    }
    world.collider.set(inner, Collider::default());
    let is_at = |world: &World, y: i32| {
        assert!(has_index(world));
        let point = Vec2::new(Fx::ZERO, Fx::int(y));
        assert_eq!(world.near(point, fx!(1)), plain(&world.blocks(), point, fx!(1)));
        world.near(point, fx!(1)) == [inner]
    };
    make_index(&mut world);
    assert!(is_at(&world, 300));
    world.place[outer].position = vec2!(0, 200);
    assert!(is_at(&world, 400) && !is_at(&world, 300), "the outermost one moved");
    world.place[outer].scale = vec2!(1, 2);
    assert!(is_at(&world, 600), "it was scaled");

    make_index(&mut world);
    world.objects.get_mut(middle).unwrap().parent = None;
    assert!(is_at(&world, 200), "one around it left");
    make_index(&mut world);
    world.place.remove(middle);
    assert!(is_at(&world, 100), "one around it lost its place");
    make_index(&mut world);
    world.collider[inner].size = vec2!(1, 60);
    assert!(is_at(&world, 125) && !is_at(&world, 135));
    make_index(&mut world);
    world.objects.remove(middle);
    remove_gone(&mut world);
    assert!(!is_at(&world, 100));
}

/// It is not known who changed then, so the index has to look at all of them once.
#[test]
fn it_sees_changes_of_a_whole_table() {
    let mut world = crowd(100);
    let id = world.objects.add("one");
    world.place.set(id, Place::default());
    world.collider.set(id, Collider::default());
    let check = |world: &mut World, y: i32, is_kept: bool, change: fn(&mut World, EntityId)| {
        make_index(world);
        assert!(has_index(world));
        change(world, id);
        let point = Vec2::new(Fx::ZERO, Fx::int(y));
        assert_eq!(world.near(point, fx!(1)), [id]);
        assert_eq!(has_index(world), is_kept);
        make_index(world);
        assert_eq!(world.near(point, fx!(1)), [id]);
        assert!(has_index(world));
    };
    check(&mut world, 100, true, |world, id| {
        world.place.iter_mut().filter(|(other, _)| *other == id).for_each(|(_, place)| {
            place.position = vec2!(0, 100);
        });
    });
    check(&mut world, 120, true, |world, id| {
        world.collider.iter_mut().filter(|(other, _)| *other == id).for_each(|(_, collider)| {
            collider.size = vec2!(1, 60);
        });
    });
    // Another table does not know the index before the next system begins.
    check(&mut world, 220, false, |world, id| {
        world.place = world.place.clone();
        world.place[id].position = vec2!(0, 200);
    });
}

/// The place in the pool of the one that is gone has a new object, with others inside.
#[test]
fn it_finds_what_is_inside_of_something_that_is_gone() {
    let mut world = crowd(100);
    let gone = world.objects.add("gone");
    world.objects.remove(gone);
    remove_gone(&mut world);
    world.place.set(gone, Place::at(vec2!(0, 100)));
    let new = world.objects.add("new");
    assert_eq!(new.index(), gone.index());
    for parent in [new, gone] {
        let id = world.objects.add("inner");
        world.objects.get_mut(id).unwrap().parent = Some(parent);
        world.place.set(id, Place::at(vec2!(0, 100)));
        world.collider.set(id, Collider::default());
    }
    make_index(&mut world);
    compare(&mut world, vec2!(0, 200), fx!(1));
    // Now the place of the one that is gone is lost.
    world.place.set(new, Place::at(vec2!(0, 300)));
    assert!(has_index(&world));
    for point in [vec2!(0, 100), vec2!(0, 200), vec2!(0, 400)] {
        compare(&mut world, point, fx!(1));
    }
    assert_eq!(world.near(vec2!(0, 100), fx!(1)).len(), 1);
}

/// An object inside of itself has a place that depends on how many objects there are.
#[test]
fn it_finds_what_is_inside_of_itself() {
    let mut world = crowd(100);
    let around = world.objects.add("around");
    let inner = world.objects.add("inner");
    world.objects.get_mut(around).unwrap().parent = Some(around);
    world.objects.get_mut(inner).unwrap().parent = Some(around);
    world.place.set(around, Place::at(vec2!(2, 0)));
    world.collider.set(inner, Collider::default());
    make_index(&mut world);
    for _ in 0..10 {
        let point = world.objects.place(&world.place, inner).position;
        assert!(has_index(&world));
        assert!(world.near(point, Fx::ZERO).contains(&inner), "{point:?}");
        compare(&mut world, point, fx!(1));
        world.objects.add("one more");
    }
}

/// The memory is only there for games that ask, and from their first tick on.
#[test]
fn an_index_is_only_kept_for_those_who_ask() {
    let begin_tick = |world: &mut World| {
        world.__index.begin_tick();
        world.indexed().begin_system();
    };
    let has_room = |world: &World| world.__index.has_room();
    let mut world = crowd(200);
    begin_tick(&mut world);
    assert!(has_room(&world), "somebody may ask");
    (0..2000).for_each(|_| begin_tick(&mut world));
    assert!(!has_room(&world), "nobody asked");
    let mut copy = world.clone();
    begin_tick(&mut copy);
    assert!(!has_room(&copy), "a copy has the same rules");
    for world in [&mut world, &mut copy] {
        world.near(Vec2::ZERO, Fx::ONE);
        world.indexed().begin_system();
        assert!(has_room(world), "it is there from the next system on");
    }

    assert!(!has_index(&crowd(20)), "all of them are looked at quickly");
}

/// New objects beyond the room of the index, which only grows between two systems.
#[test]
fn it_finds_what_was_added_after_the_index_was_made() {
    let mut world = crowd(100);
    for number in 0..5000 {
        let id = world.objects.add("new");
        world.place.set(id, Place::at(Vec2::new(Fx::int(number), Fx::ZERO)));
        world.collider.set(id, Collider::default());
        if number % 50 == 0 {
            assert!(world.near(Vec2::new(Fx::int(number), Fx::ZERO), Fx::ONE).contains(&id));
            assert_eq!(has_index(&world), number <= 4096, "{number}");
        }
    }
    make_index(&mut world);
    assert!(has_index(&world));
    compare(&mut world, Vec2::ZERO, fx!(3));
}

#[test]
fn threads_can_ask_at_the_same_time() {
    extern crate std;

    let mut world = crowd(2000);
    for round in 0..20 {
        // The first question of each round has to take over all of this.
        for _ in 0..200 {
            change_a_little(&mut world);
        }
        make_index(&mut world);
        let places: Vec<Vec2> = (0..40).map(|_| some_place(&mut world)).collect();
        let world = &world;
        let ask = || {
            for place in &places {
                let expected = plain(&world.blocks(), *place, fx!(3));
                assert_eq!(world.near(*place, fx!(3)), expected, "{round}");
            }
        };
        std::thread::scope(|scope| {
            for _ in 0..4 {
                // Where no thread can be started, as in WebAssembly, the questions are asked
                // one after the other.
                if std::thread::Builder::new().spawn_scoped(scope, ask).is_err() {
                    ask();
                }
            }
        });
    }
}
