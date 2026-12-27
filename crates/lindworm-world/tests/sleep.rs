//! Bodies that lie still sleep, wake when something happens to them, and only then.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Cell, Collider, EntityId, Form, Fx, Game, GameSettings, Hinge, Layers, Pad, Place,
    Project, Rng, Scene, Sheet, Tick, Tile, TileForm, TileMotion, Tiles, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_rebuild, check_rollback};

lindworm::project! {
    components {}
    systems { disturb, lindworm::physics }
}

const SMALL: Vec2 = vec2!(1, 1);

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

fn scene() -> Scene {
    let forms = (0..).zip(TileForm::all()).collect();
    let land = Sheet { columns: 8, rows: 8, forms, ..Sheet::new("land.png") };
    let bare = Sheet { columns: 8, rows: 8, ..Sheet::new("bare.png") };
    Scene { sheets: vec![land, bare], ..Scene::default() }
}

/// A world in which nothing is disturbed.
fn empty() -> World {
    let mut world = Recording::<World>::new(0, &scene()).first_state().game().clone();
    world.objects.add("Quiet");
    world
}

fn fixed(world: &mut World, name: &str, position: Vec2, size: Vec2) -> EntityId {
    let id = world.objects.add(name);
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider { size, ..Collider::default() });
    id
}

fn loose(world: &mut World, name: &str, position: Vec2) -> EntityId {
    let id = fixed(world, name, position, SMALL);
    world.body.set(id, Body::default());
    id
}

/// Three boxes on top of each other that sleep, and what they lie on.
struct Pile {
    world: World,
    boxes: [EntityId; 3],
    floor: EntityId,
}

impl Pile {
    fn on(floor: impl Fn(&mut World) -> EntityId) -> Pile {
        let mut world = empty();
        let floor = floor(&mut world);
        let boxes = [fx!(0.5), fx!(1.5), fx!(2.5)];
        let boxes = boxes.map(|y| loose(&mut world, "Box", Vec2::new(Fx::ZERO, y)));
        // Far enough away to have nothing to do with them.
        fixed(&mut world, "Wall", vec2!(5, 2), vec2!(1, 4));
        run(&mut world, 90);
        let pile = Pile { world, boxes, floor };
        assert_eq!(pile.asleep(), [true; 3], "they lie still");
        pile
    }

    fn new() -> Pile {
        Pile::on(|world| fixed(world, "Floor", vec2!(0, -1), vec2!(40, 2)))
    }

    /// On a floor of tiles.
    fn on_map() -> Pile {
        Pile::on(|world| {
            let map = world.objects.add("Map");
            world.place.set(map, Place::default());
            let mut tiles = Tiles { picture: "land.png".into(), ..Tiles::default() };
            for x in -20..20 {
                tiles.cells.set(Cell::new(x, -1), Some(Tile::new(0)));
            }
            world.tiles.set(map, tiles);
            map
        })
    }

    fn asleep(&self) -> [bool; 3] {
        self.boxes.map(|id| self.world.touches.is_asleep(id))
    }
}

#[test]
fn nothing_sleeps_in_a_game_that_says_so() {
    let game = GameSettings { sleeping: false, ..GameSettings::default() };
    let mut world =
        Recording::<World>::new(0, &Scene { game, ..scene() }).first_state().game().clone();
    fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
    let lying = loose(&mut world, "Box", vec2!(0, 0.5));
    run(&mut world, 120);
    assert!(!world.touches.is_asleep(lying));
}

#[test]
fn what_lies_still_falls_asleep_and_still_touches() {
    let Pile { mut world, boxes, floor } = Pile::new();
    let before = boxes.map(|id| world.place[id].clone());
    run(&mut world, 200);
    for (id, before) in boxes.iter().zip(before) {
        assert_eq!(world.place[*id], before);
        assert_eq!((world.body[*id].velocity, world.body[*id].spin), (Vec2::ZERO, Fx::ZERO));
    }
    let [low, middle, high] = boxes;
    let others = |id| world.touches.of(id).map(|touch| touch.other).collect::<Vec<_>>();
    assert_eq!(others(floor), [low]);
    assert_eq!(others(low), [floor, middle]);
    assert_eq!(others(middle), [low, high]);
    assert!(world.touches.iter().all(|touch| !touch.is_new));
    assert_eq!(world.touches.iter().count(), 6);
    assert_eq!(world.touches.between(high, middle).unwrap().away, vec2!(0, 1));
    assert_eq!(world.ground_under(high).unwrap().other, middle);
    assert_eq!(world.near(vec2!(0, 1.5), fx!(0.1)), [middle]);
}

/// All of it is about the lowest box, or about something else that keeps the pile where it is.
#[test]
fn whatever_is_done_to_them_wakes_them_at_once() {
    type Change = fn(&mut World, EntityId, EntityId);
    let changes: [(&str, Change); 27] = [
        ("a speed", |world, id, _| world.body[id].velocity.x = fx!(1)),
        ("a spin", |world, id, _| world.body[id].spin = fx!(10)),
        ("less gravity", |world, id, _| world.body[id].gravity = fx!(1)),
        ("a weight", |world, id, _| world.body[id].weight = fx!(3)),
        ("no sleep", |world, id, _| world.body[id].sleeps = false),
        ("no body", |world, id, _| _ = world.body.remove(id)),
        ("another place", |world, id, _| world.place[id].position.x += fx!(0.1)),
        ("another angle", |world, id, _| world.place[id].angle = Angle::degrees(45)),
        ("a scale", |world, id, _| world.place[id].scale = vec2!(0.5, 0.5)),
        ("no place", |world, id, _| _ = world.place.remove(id)),
        ("another form", |world, id, _| world.collider[id].form = Form::Round),
        ("less grip", |world, id, _| world.collider[id].friction = Fx::ZERO),
        ("no collider", |world, id, _| _ = world.collider.remove(id)),
        ("a layer", |world, id, _| world.collider[id].layers = "box".into()),
        ("it is gone", |world, id, _| world.objects.remove(id)),
        ("a part more", |world, id, _| {
            let part = fixed(world, "Part", vec2!(1, 0), SMALL);
            world.objects.get_mut(part).unwrap().parent = Some(id);
        }),
        ("something around it", |world, id, _| {
            let around = world.objects.add("Around");
            world.place.set(around, Place::at(vec2!(1, 0)));
            world.objects.get_mut(id).unwrap().parent = Some(around);
        }),
        ("a hinge", |world, id, _| {
            world.hinge.set(id, Hinge { at: vec2!(0.5, 0.5), ..Hinge::default() });
        }),
        ("a hinge that leads to it", |world, id, floor| {
            let to = Some(id);
            world.hinge.set(floor, Hinge { to, ..Hinge::default() });
        }),
        ("no floor", |world, _, floor| world.objects.remove(floor)),
        ("a lower floor", |world, _, floor| world.place[floor].position.y -= fx!(0.5)),
        ("a floor without a collider", |world, _, floor| _ = world.collider.remove(floor)),
        ("a floor to fall through", |world, _, floor| world.collider[floor].solid = false),
        ("ice", |world, _, floor| world.collider[floor].friction = Fx::ZERO),
        ("a floor for others", |world, _, floor| world.collider[floor].meets = "bird".into()),
        ("a wall where it is", |world, _, _| _ = fixed(world, "New", vec2!(0.9, 0.5), SMALL)),
        ("a wall that comes", |world, _, _| {
            let walls = world.objects.iter().find(|(_, object)| &*object.name == "Wall");
            let wall = walls.unwrap().0;
            world.place[wall].position.x = fx!(0.9);
        }),
    ];
    for (what, change) in changes {
        let mut pile = Pile::new();
        change(&mut pile.world, pile.boxes[0], pile.floor);
        run(&mut pile.world, 1);
        assert_eq!(pile.asleep(), [false; 3], "{what} wakes all of them");
        // A world that knows nothing about what was before comes to the same result.
        let mut other = Pile::new();
        other.world = other.world.clone();
        change(&mut other.world, other.boxes[0], other.floor);
        run(&mut other.world, 1);
        assert_eq!(other.asleep(), [false; 3], "{what} also wakes them there");
    }
}

#[test]
fn a_change_of_the_tiles_below_wakes_them() {
    type Change = fn(&mut World, EntityId);
    let changes: [(&str, Change); 7] = [
        ("a hole", |world, map| world.tiles[map].cells.set(Cell::new(0, -1), None)),
        ("a slope", |world, map| {
            world.tiles[map].cells.set(Cell::new(0, -1), Some(Tile::new(3)));
        }),
        ("a new tile", |world, map| {
            world.tiles[map].cells.set(Cell::new(0, 0), Some(Tile::new(0)));
        }),
        ("other tiles", |world, map| world.tiles[map].picture = "bare.png".into()),
        ("ice", |world, map| world.tiles[map].friction = Fx::ZERO),
        ("another place", |world, map| world.place[map].position.y -= fx!(1)),
        ("no map", |world, map| world.objects.remove(map)),
    ];
    for (what, change) in changes {
        let mut pile = Pile::on_map();
        change(&mut pile.world, pile.floor);
        run(&mut pile.world, 1);
        assert_eq!(pile.asleep(), [false; 3], "{what} wakes all of them");
    }
}

#[test]
fn nothing_else_wakes_them() {
    type Change = fn(&mut World, EntityId);
    let changes: [(&str, Change); 9] = [
        ("rules that go through all", |world, _| {
            world.place.iter_mut().for_each(|_| {});
            world.body.iter_mut().for_each(|(_, body)| body.velocity.x = Fx::ZERO);
            world.collider.iter_mut().for_each(|_| {});
        }),
        ("a tile somewhere else", |world, map| {
            world.tiles[map].cells.set(Cell::new(3, 0), Some(Tile::new(0)));
        }),
        ("a color", |world, map| world.tiles[map].color = lindworm::Color::hex(0xFF0000)),
        ("a wall somewhere else", |world, _| {
            _ = fixed(world, "New", vec2!(3, 0.5), SMALL);
        }),
        ("a wall that goes", |world, _| {
            let walls = world.objects.iter().find(|(_, object)| &*object.name == "Wall");
            let wall = walls.unwrap().0;
            world.objects.remove(wall);
        }),
        ("something to walk through", |world, _| {
            let id = fixed(world, "Coin", vec2!(0.6, 0.6), SMALL);
            world.collider[id].solid = false;
        }),
        ("a wall for others", |world, _| {
            let id = fixed(world, "Ghost", vec2!(0.6, 0.6), SMALL);
            world.collider[id].meets = Layers::from("ghost");
        }),
        ("a box next to them", |world, _| _ = loose(world, "Box", vec2!(1.02, 0.5))),
        ("a name", |world, map| world.objects.get_mut(map).unwrap().name = "Land".into()),
    ];
    for (what, change) in changes {
        let mut pile = Pile::on_map();
        change(&mut pile.world, pile.floor);
        for _ in 0..60 {
            run(&mut pile.world, 1);
            assert_eq!(pile.asleep(), [true; 3], "{what} is nothing to wake up for");
        }
    }
}

/// Otherwise a bullet would hit a wall in the tick before the box wakes.
#[test]
fn what_is_hit_goes_away_as_if_it_had_been_awake() {
    let after_a_hit = |sleeps: bool| {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
        let hit = loose(&mut world, "Box", vec2!(0, 0.5));
        world.body[hit].sleeps = sleeps;
        run(&mut world, 90);
        assert_eq!(world.touches.is_asleep(hit), sleeps);
        let ball = loose(&mut world, "Ball", vec2!(-3, 0.5));
        world.collider[ball].form = Form::Round;
        let velocity = vec2!(30, 0);
        world.body.set(ball, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
        run(&mut world, 6);
        [hit, ball].map(|id| (world.place[id].position, world.body[id].velocity))
    };
    for ((place, velocity), (own_place, own_velocity)) in
        after_a_hit(true).into_iter().zip(after_a_hit(false))
    {
        assert!(own_velocity.x > fx!(5), "it was hit");
        let difference = [place.x - own_place.x, place.y - own_place.y];
        assert!(difference.iter().all(|by| by.abs() < fx!(0.002)), "{difference:?}");
        let difference = [velocity.x - own_velocity.x, velocity.y - own_velocity.y];
        assert!(difference.iter().all(|by| by.abs() < fx!(0.02)), "{difference:?}");
    }
}

/// A map with these cells, filled with the first tile.
fn map_of(world: &mut World, position: Vec2, cells: &[[i32; 2]]) -> EntityId {
    let map = world.objects.add("Map");
    world.place.set(map, Place::at(position));
    let mut tiles = Tiles { picture: "land.png".into(), ..Tiles::default() };
    for [x, y] in cells {
        tiles.cells.set(Cell::new(*x, *y), Some(Tile::new(0)));
    }
    world.tiles.set(map, tiles);
    map
}

/// A block of tiles with a body, which something fast hits. It goes on as if it had been awake.
#[test]
fn a_map_that_sleeps_wakes_in_the_tick_in_which_it_is_hit() {
    let after_a_hit = |sleeps: bool| {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(60, 2));
        let block = map_of(&mut world, vec2!(-0.5, 0), &[[0, 0]]);
        world.body.set(block, Body { sleeps, ..Body::default() });
        run(&mut world, 90);
        assert_eq!(world.touches.is_asleep(block), sleeps);
        let ball = loose(&mut world, "Ball", vec2!(-6, 0.5));
        world.collider[ball].form = Form::Round;
        let velocity = vec2!(60, 0);
        world.body.set(ball, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
        run(&mut world, 8);
        (world.place[block].position, world.body[block].velocity)
    };
    let ((place, velocity), (own_place, own_velocity)) = (after_a_hit(true), after_a_hit(false));
    assert!(own_velocity.x > fx!(1), "it was hit: {own_velocity:?}");
    let difference = [place.x - own_place.x, place.y - own_place.y];
    assert!(difference.iter().all(|by| by.abs() < fx!(0.01)), "{difference:?}");
    let difference = [velocity.x - own_velocity.x, velocity.y - own_velocity.y];
    assert!(difference.iter().all(|by| by.abs() < fx!(0.1)), "{difference:?}");
}

/// Waking up is not touching again, and neither is starting to move. Rules that play a sound for
/// a new touch stay quiet.
#[test]
fn what_wakes_or_starts_to_move_has_no_new_touches() {
    let mut pile = Pile::new();
    pile.world.body[pile.boxes[2]].velocity.x = fx!(0.2);
    run(&mut pile.world, 1);
    assert_eq!(pile.asleep(), [false; 3]);
    let old: Vec<_> = pile.world.touches.iter().filter(|touch| touch.is_new).collect();
    assert!(old.is_empty(), "{old:?}");
    assert!(pile.world.touches.between(pile.floor, pile.boxes[0]).is_some());

    // Two walls that overlap, and then a rule moves one of them.
    let mut world = empty();
    let one = fixed(&mut world, "One", vec2!(0, 0), SMALL);
    let other = fixed(&mut world, "Other", vec2!(0.5, 0), SMALL);
    run(&mut world, 3);
    world.place[other].position.y += fx!(0.1);
    run(&mut world, 1);
    let touch = world.touches.between(one, other).expect("they still overlap");
    assert!(!touch.is_new);
}

#[test]
fn what_drifts_or_turns_slowly_goes_on() {
    let mut world = empty();
    let [drifting, turning] = [Vec2::ZERO, vec2!(5, 0)].map(|at| loose(&mut world, "Cloud", at));
    let floating = Body { gravity: Fx::ZERO, ..Body::default() };
    world.body.set(drifting, Body { velocity: vec2!(0.02, 0), ..floating.clone() });
    world.body.set(turning, Body { spin: fx!(1), ..floating });
    run(&mut world, 600);
    assert!((world.place[drifting].position.x - fx!(0.2)).abs() < fx!(0.01));
    let turned = world.place[turning].angle.to_string();
    assert!((Fx::parse(&turned).unwrap() - fx!(10)).abs() < fx!(0.1), "{turned}");
    assert!(![drifting, turning].iter().any(|id| world.touches.is_asleep(*id)));
}

/// Nothing else could tell that something about it changed.
#[test]
fn a_body_without_a_collider_wakes_as_well() {
    let mut world = empty();
    let id = loose(&mut world, "Ghost", Vec2::ZERO);
    world.collider.remove(id);
    world.body[id].gravity = Fx::ZERO;
    run(&mut world, 60);
    assert!(world.touches.is_asleep(id));
    world.body[id].velocity.x = fx!(6);
    run(&mut world, 10);
    assert!((world.place[id].position.x - fx!(1)).abs() < fx!(0.01));
}

#[test]
fn some_never_sleep_and_keep_others_awake() {
    for restless in 0..2 {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
        let boxes = [fx!(0.5), fx!(1.5)];
        let boxes = boxes.map(|y| loose(&mut world, "Box", Vec2::new(Fx::ZERO, y)));
        let (_, id) = (0..).zip(boxes).find(|(number, _)| *number == restless).unwrap();
        world.body[id].sleeps = false;
        run(&mut world, 200);
        assert!(!boxes.iter().any(|id| world.touches.is_asleep(*id)));
    }
}

/// It is so slow that it counts as calm, and still pushes along what sleeps.
#[test]
fn what_creeps_wakes_what_it_touches() {
    let mut world = empty();
    let hit = loose(&mut world, "Hit", vec2!(1.1, 0));
    world.body[hit].gravity = Fx::ZERO;
    run(&mut world, 60);
    assert!(world.touches.is_asleep(hit));
    let creeping = loose(&mut world, "Creeping", Vec2::ZERO);
    let velocity = vec2!(0.04, 0);
    let body =
        Body { velocity, gravity: Fx::ZERO, weight: fx!(20), sleeps: false, ..Body::default() };
    world.body.set(creeping, body);
    run(&mut world, 600);
    let x = world.place[hit].position.x;
    assert!((x - fx!(1.4)).abs() < fx!(0.03), "it was pushed to {x}");
}

/// Wherever a touch begins, it is new for one tick, also if both fall asleep in that tick.
#[test]
fn a_touch_is_new_only_once() {
    let mut fell_asleep_at_once = 0;
    for gap in 0..60 {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
        let left = loose(&mut world, "Left", vec2!(0, 0.5));
        let right = loose(&mut world, "Right", Vec2::new(fx!(1) + Fx::ratio(gap, 1500), fx!(0.5)));
        for id in [left, right] {
            world.collider[id].friction = Fx::ZERO;
        }
        world.body[right].velocity.x = fx!(-0.045);
        let mut touched = false;
        for _ in 0..60 {
            run(&mut world, 1);
            let touch = world.touches.between(left, right).copied();
            assert_eq!(touch.is_some_and(|it| it.is_new), touch.is_some() && !touched);
            fell_asleep_at_once +=
                u32::from(touch.is_some_and(|it| it.is_new) && world.touches.is_asleep(left));
            if world.touches.is_asleep(left) {
                // A copy does not know that it was new.
                let mut copy = world.clone();
                run(&mut copy, 1);
                assert!(copy.touches.iter().all(|touch| !touch.is_new));
            }
            touched = touch.is_some();
        }
    }
    assert!(fell_asleep_at_once > 0);
}

/// A pile, a pendulum and some that drift never sleep here, and what wakes far away from them makes
/// no difference.
#[test]
fn whoever_wakes_changes_nothing_for_others() {
    let after = |wakes: bool| {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(200, 2));
        // The sleepers come first, so that they have to get back in front of all others.
        let pile = [fx!(0.5), fx!(1.5), fx!(2.5)];
        let sleepers = pile.map(|y| loose(&mut world, "Sleeper", Vec2::new(Fx::ZERO, y)));
        let swinging = loose(&mut world, "Swinging", vec2!(-20, 5));
        world.body[swinging].drag = fx!(9);
        let hinge = Hinge { at: vec2!(0, 3), ..Hinge::default() };
        world.hinge.set(swinging, hinge.clone());
        let others = pile.map(|y| loose(&mut world, "Box", Vec2::new(fx!(50), y)));
        let hanging = loose(&mut world, "Hanging", vec2!(60, 5));
        world.hinge.set(hanging, Hinge { at: vec2!(1, 3), ..hinge });
        // Each of them needs several ticks for the smallest step that a place can show.
        let drifting = (20..60).map(|speed| {
            let id = loose(&mut world, "Drifting", Vec2::new(Fx::int(50 + speed as i32), fx!(9)));
            let velocity = Vec2::new(Fx::from_raw(speed), Fx::ZERO);
            world.body.set(id, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
            id
        });
        let drifting: Vec<EntityId> = drifting.collect();
        let watched: Vec<EntityId> = others.into_iter().chain([hanging]).chain(drifting).collect();
        watched.iter().for_each(|id| world.body[*id].sleeps = false);
        for tick in 0..400 {
            if tick % 130 == 129 {
                assert!(world.touches.is_asleep(sleepers[0]) && world.touches.is_asleep(swinging));
                if wakes {
                    world.body[sleepers[0]].velocity.x = fx!(0.5);
                    world.body[swinging].velocity.x = fx!(0.5);
                }
            }
            run(&mut world, 1);
        }
        let end = |id: &EntityId| (world.place[*id].position, world.body[*id].velocity);
        watched.iter().map(end).collect::<Vec<_>>()
    };
    assert_eq!(after(true), after(false));
}

/// A box with another body inside of it. Physics moves both on their own.
#[test]
fn a_body_inside_of_another_one_stays_where_it_is() {
    for has_body in [true, false] {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
        let outer = loose(&mut world, "Outer", vec2!(0, 0.5));
        let inner = loose(&mut world, "Inner", vec2!(3, 0));
        world.objects.get_mut(inner).unwrap().parent = Some(outer);
        if !has_body {
            world.body.remove(outer);
        }
        run(&mut world, 60);
        assert!(world.touches.is_asleep(inner));
        // Now, or as soon as it has one.
        world.body.set(outer, Body { velocity: vec2!(6, 0), ..Body::default() });
        run(&mut world, 1);
        let place = world.objects.place(&world.place, inner).position;
        assert!(world.place[outer].position.x > fx!(0.05));
        assert!((place.x - fx!(3)).abs() < fx!(0.01), "it was taken along to {place:?}");
    }
}

#[test]
fn what_loses_its_body_is_a_wall_from_then_on() {
    let Pile { mut world, boxes, floor } = Pile::new();
    world.body.remove(boxes[0]);
    for _ in 0..50 {
        run(&mut world, 1);
        let others: Vec<EntityId> = world.touches.of(floor).map(|touch| touch.other).collect();
        assert_eq!(others, [boxes[0]]);
    }
    assert!(world.touches.is_asleep(boxes[1]), "it lies on the wall");
}

/// Its part belongs to another body then, or to none.
#[test]
fn a_box_wakes_when_it_loses_a_part() {
    type Change = fn(&mut World, EntityId);
    let changes: [Change; 3] = [
        |world, part| world.body.set(part, Body::default()),
        |world, part| world.objects.get_mut(part).unwrap().parent = None,
        |world, part| world.objects.remove(part),
    ];
    for change in changes {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
        let whole = loose(&mut world, "Whole", vec2!(0, 0.5));
        // It would also wake it by touching it.
        let part = fixed(&mut world, "Part", vec2!(3, 0), SMALL);
        world.objects.get_mut(part).unwrap().parent = Some(whole);
        run(&mut world, 90);
        assert!(world.touches.is_asleep(whole));
        change(&mut world, part);
        run(&mut world, 1);
        assert!(!world.touches.is_asleep(whole));
    }
}

/// Two boxes with a gap that is too small to see. Each would wake the other one if it were enough
/// to be close.
#[test]
fn neighbors_let_each_other_sleep() {
    let mut world = empty();
    fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 2));
    let boxes = [fx!(0), fx!(1.01), fx!(2.03)];
    let boxes = boxes.map(|x| loose(&mut world, "Box", Vec2::new(x, fx!(0.5))));
    run(&mut world, 90);
    for _ in 0..200 {
        run(&mut world, 1);
        assert!(boxes.iter().all(|id| world.touches.is_asleep(*id)));
    }
}

/// `sleeps` is whether a box on a lift may sleep before the lift starts. Returns how far it got
/// while the lift went `way` to the right and up.
fn ride(sleeps: bool, way: Fx) -> Fx {
    let mut world = empty();
    let lift = fixed(&mut world, "Lift", vec2!(0, -0.5), vec2!(4, 1));
    let id = loose(&mut world, "Box", vec2!(0, 0.5));
    world.body[id].sleeps = sleeps;
    run(&mut world, 90);
    assert_eq!(world.touches.is_asleep(id), sleeps);
    for _ in 0..120 {
        world.place[lift].position += Vec2::new(way, way) * Fx::ratio(1, 120);
        run(&mut world, 1);
        assert!(!world.touches.is_asleep(id), "a lift keeps it awake");
    }
    let place = world.place[id].position;
    assert!((place.y - fx!(0.5) - way).abs() < fx!(0.05), "{place:?}");
    run(&mut world, 90);
    assert_eq!(world.touches.is_asleep(id), sleeps, "the lift stands still again");
    place.x
}

/// The slow one is slower than what counts as calm.
#[test]
fn a_lift_takes_along_what_slept_on_it() {
    for way in [fx!(2.4), fx!(0.08)] {
        let (slept, awake) = (ride(true, way), ride(false, way));
        assert!(awake > way * fx!(0.8) && (slept - awake).abs() < fx!(0.01), "{slept}, {awake}");
    }
}

/// A pendulum that hangs still, on something without a collider.
#[test]
fn what_hangs_wakes_when_its_anchor_moves() {
    let hanging = || {
        let mut world = empty();
        let anchor = world.objects.add("Anchor");
        world.place.set(anchor, Place::at(vec2!(0, 5)));
        let id = loose(&mut world, "Weight", vec2!(0, 3));
        world.body[id].drag = fx!(5);
        world.hinge.set(id, Hinge { to: Some(anchor), at: vec2!(0, 2), ..Hinge::default() });
        run(&mut world, 90);
        assert!(world.touches.is_asleep(id));
        (world, anchor, id)
    };
    type Change = fn(&mut World, EntityId, EntityId);
    let changes: [(&str, Change); 6] = [
        ("a body of its own", |world, anchor, _| world.body.set(anchor, Body::default())),
        ("moved", |world, anchor, _| world.place[anchor].position.x += fx!(1)),
        ("gone", |world, anchor, _| world.objects.remove(anchor)),
        ("another point", |world, _, id| world.hinge[id].at = vec2!(1, 2)),
        ("no hinge", |world, _, id| _ = world.hinge.remove(id)),
        ("inside of something that moves", |world, anchor, _| {
            let outer = world.objects.add("Outer");
            world.place.set(outer, Place::at(vec2!(1, 0)));
            world.objects.get_mut(anchor).unwrap().parent = Some(outer);
        }),
    ];
    for (what, change) in changes {
        let (mut world, anchor, id) = hanging();
        change(&mut world, anchor, id);
        run(&mut world, 1);
        assert!(!world.touches.is_asleep(id), "{what}");
    }
}

/// Rules that disturb a world in which most things sleep.
fn disturb(world: &mut World) {
    if world.objects.iter().any(|(_, object)| &*object.name == "Quiet") {
        return;
    }
    if world.tick % 150 == 1 && world.tick < 600 {
        fixed(world, "Ground", vec2!(0, -3), vec2!(30, 2));
        (0..12).for_each(|_| add(world));
    }
    // They need time to fall asleep in between.
    if world.random.below(30) > 0 {
        return;
    }
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).collect();
    let (Some(id), Some(other)) =
        (one_of(&mut world.random, &ids), one_of(&mut world.random, &ids))
    else {
        return;
    };
    let by = Vec2::new(world.random.between(fx!(-2), fx!(2)), fx!(0));
    match world.random.below(14) {
        0 => world.objects.remove(id),
        1 => world.objects.get_mut(id).unwrap().parent = Some(other),
        2 => world.objects.get_mut(id).unwrap().parent = None,
        3 => world.hinge.set(id, Hinge { to: Some(other), at: by, ..Hinge::default() }),
        4 => _ = world.hinge.remove(id),
        5 if world.body.has(id) => _ = world.body.remove(id),
        5 if world.collider.has(id) => world.body.set(id, Body::default()),
        6 if world.collider.has(id) => world.collider[id].solid ^= true,
        7 | 8 if world.place.has(id) => world.place[id].position += by,
        9 | 10 if world.body.has(id) => world.body[id].velocity = by + by,
        11 => dig(world),
        12 => world.body.iter_mut().for_each(|_| {}),
        _ => add(world),
    }
}

fn add(world: &mut World) {
    let position =
        Vec2::new(world.random.between(fx!(-9), fx!(9)), world.random.between(fx!(0), fx!(5)));
    let id = match world.random.below(8) {
        0 => fixed(world, "Shelf", position, vec2!(3, 0.5)),
        _ => loose(world, "Box", position),
    };
    world.collider[id].form =
        one_of(&mut world.random, &[Form::Box, Form::Round, Form::Ramp]).unwrap();
    if world.random.below(6) == 0 {
        world.collider[id].solid = false;
        world.body.remove(id);
    }
}

fn dig(world: &mut World) {
    let map = world.tiles.iter().map(|(id, _)| id).next();
    let map = map.unwrap_or_else(|| {
        let map = world.objects.add("Map");
        world.place.set(map, Place::default());
        world.tiles.set(map, Tiles { picture: "land.png".into(), ..Tiles::default() });
        for x in -12..12 {
            world.tiles[map].cells.set(Cell::new(x, -2), Some(Tile::new(0)));
        }
        map
    });
    let cell = Cell::new(world.random.below(24) as i32 - 12, world.random.below(3) as i32 - 3);
    let tile = world.tiles[map].cells.get(cell).is_none().then_some(Tile::new(0));
    world.tiles[map].cells.set(cell, tile);
}

fn one_of<T: Copy>(random: &mut Rng, all: &[T]) -> Option<T> {
    let place = random.below(all.len().max(1) as u32);
    (0..).zip(all).find(|(index, _)| *index == place).map(|(_, one)| *one)
}

fn recording(seed: u64, ticks: u32) -> Recording<World> {
    let mut recording = Recording::new(seed, &scene());
    (0..ticks).for_each(|_| recording.push(&[Pad::default()]));
    recording
}

/// One test for each world, so that they run at the same time.
#[test]
fn who_sleeps_follows_from_the_state_alone() {
    check_rebuild(&recording(1, 700), 1).unwrap();
}

#[test]
fn who_sleeps_follows_from_the_state_alone_in_another_world() {
    check_rebuild(&recording(2, 700), 1).unwrap();
}

#[test]
fn going_back_puts_the_same_ones_to_sleep() {
    check_rollback(&recording(3, 500), 7).unwrap();
}

/// Otherwise the tests above would say nothing.
#[test]
fn enough_sleep_and_wake_in_these_worlds() {
    let (mut asleep, mut awake, mut woken, mut hinged) = (0, 0, 0, 0);
    for seed in 1..4 {
        let recording = recording(seed, 700);
        let mut sim = recording.first_state();
        let mut before = Vec::new();
        for inputs in recording.ticks() {
            sim.step(inputs);
            let world = sim.game();
            let bodies: Vec<EntityId> = world.body.iter().map(|(id, _)| id).collect();
            let now: Vec<EntityId> =
                bodies.iter().copied().filter(|id| world.touches.is_asleep(*id)).collect();
            woken += before.iter().filter(|id| !now.contains(id)).count();
            hinged += now.iter().filter(|id| world.hinge.has(**id)).count();
            asleep += now.len();
            awake += bodies.len() - now.len();
            before = now;
        }
    }
    let counts = (asleep, awake, woken, hinged);
    assert!(asleep > 10_000 && awake > 10_000 && woken > 100 && hinged > 100, "{counts:?}");
}

#[test]
fn a_touch_with_a_map_that_stops_nothing_stays_while_they_sleep() {
    let mut world = empty();
    fixed(&mut world, "Floor", vec2!(0, -1), vec2!(60, 2));
    // A body in water, which only notes who is in it.
    let water = map_of(&mut world, Vec2::ZERO, &[[-1, 0], [0, 0]]);
    world.collider.set(water, Collider { solid: false, ..Collider::default() });
    let lying = loose(&mut world, "Box", vec2!(0, 0.5));
    // And a map that sleeps on the floor, over something that only notes what is in it.
    let block = map_of(&mut world, vec2!(9.5, 0), &[[0, 0]]);
    world.body.set(block, Body::default());
    let sensor = fixed(&mut world, "Sensor", vec2!(10, 0.5), SMALL);
    world.collider[sensor].solid = false;
    let pairs = [(lying, water), (block, sensor)];
    let count = |world: &World, (one, other): (EntityId, EntityId)| {
        world.touches.of(one).filter(|touch| touch.other == other).count()
    };
    run(&mut world, 100);
    assert!(world.touches.is_asleep(lying) && world.touches.is_asleep(block));
    for pair in pairs {
        assert_eq!(count(&world, pair), 1, "{pair:?}");
        assert!(!world.touches.between(pair.0, pair.1).expect("a touch").is_new);
    }
    // A push wakes them, and they touch as before and not anew. A box that lies in two tiles
    // touches them in two directions.
    for id in [lying, block] {
        world.body[id].velocity = vec2!(0.5, 0);
    }
    run(&mut world, 1);
    assert!(!world.touches.is_asleep(lying) && !world.touches.is_asleep(block));
    for (one, other) in pairs {
        let touches: Vec<_> = world.touches.of(one).filter(|touch| touch.other == other).collect();
        let is_twice = touches.iter().enumerate().any(|(number, touch)| {
            touches.iter().skip(number + 1).any(|next| next.away == touch.away)
        });
        assert!(!touches.is_empty() && !is_twice, "{one:?} {other:?}");
        assert!(touches.iter().all(|touch| !touch.is_new), "{one:?} {other:?}");
    }
}

/// A block of tiles with a body hits a box that sleeps. It goes on as if it had been awake.
#[test]
fn what_a_moving_map_hits_wakes_in_the_tick_in_which_it_is_hit() {
    let after_a_hit = |sleeps: bool| {
        let mut world = empty();
        fixed(&mut world, "Floor", vec2!(0, -1), vec2!(60, 2));
        let lying = loose(&mut world, "Box", vec2!(0, 0.5));
        world.body.set(lying, Body { sleeps, ..Body::default() });
        run(&mut world, 90);
        assert_eq!(world.touches.is_asleep(lying), sleeps);
        let block = map_of(&mut world, vec2!(-6, 0), &[[0, 0]]);
        let velocity = vec2!(60, 0);
        world.body.set(block, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
        run(&mut world, 8);
        (world.place[lying].position, world.body[block].velocity)
    };
    let ((place, velocity), (own_place, own_velocity)) = (after_a_hit(true), after_a_hit(false));
    assert!(own_velocity.x < fx!(59), "it hit: {own_velocity:?}");
    let difference = [place.x - own_place.x, place.y - own_place.y];
    assert!(difference.iter().all(|by| by.abs() < fx!(0.01)), "{difference:?}");
    let difference = [velocity.x - own_velocity.x, velocity.y - own_velocity.y];
    assert!(difference.iter().all(|by| by.abs() < fx!(0.1)), "{difference:?}");
}

#[test]
fn a_map_with_moving_tiles_sleeps_as_well() {
    let motion = TileMotion { first: 0, last: 0, frames: 2, step: 1, speed: fx!(5) };
    let mut scene = scene();
    scene.sheets[0].motions.push(motion);
    let mut world = Recording::<World>::new(0, &scene).first_state().game().clone();
    world.objects.add("Quiet");
    fixed(&mut world, "Floor", vec2!(0, -1), vec2!(60, 2));
    let block = map_of(&mut world, vec2!(0, 0), &[[0, 0]]);
    world.body.set(block, Body::default());
    run(&mut world, 90);
    assert!(world.tiles[block].age > 0, "its tiles move");
    assert!(world.place[block].position.y.abs() < fx!(0.01), "it lies on the floor");
    for _ in 0..90 {
        run(&mut world, 1);
        assert!(world.touches.is_asleep(block));
    }
}
