//! What carries, what can be jumped through, what meets what, and what is on a line.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Cell, Collider, Ease, EntityId, Form, Fx, Game, Hinge, Layers, Pad, Place, Plays,
    Points, Project, Rng, Scene, Sheet, Tick, Tile, TileForm, Tiles, Tween, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rebuild, check_rollback};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
}

const BOX: Vec2 = vec2!(1, 1);

fn step(world: &mut World) {
    let number = world.tick;
    for system in World::SYSTEMS {
        (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
    }
}

fn run(world: &mut World, ticks: u32) {
    (0..ticks).for_each(|_| step(world));
}

fn fixed(world: &mut World, name: &str, position: Vec2, size: Vec2) -> EntityId {
    let id = world.objects.add(name);
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider { size, ..Collider::default() });
    id
}

fn loose(world: &mut World, name: &str, position: Vec2) -> EntityId {
    let id = fixed(world, name, position, BOX);
    world.body.set(id, Body { upright: true, ..Body::default() });
    id
}

/// Something that goes there and back again.
fn moving(way: Vec2, seconds: Fx) -> Tween {
    let (plays, ease) = (Plays::BackAndForth, Ease::InOut);
    Tween { move_by: way, seconds, plays, ease, ..Tween::default() }
}

#[track_caller]
fn assert_close(value: Fx, expected: Fx, by: Fx) {
    assert!((value - expected).abs() <= by, "{value} should be close to {expected}");
}

fn is_on(world: &World, id: EntityId, floor: EntityId) -> bool {
    world.touches.between(id, floor).is_some_and(|touch| touch.away.y > fx!(0.7))
}

#[test]
fn a_lift_carries_what_stands_on_it() {
    for way in [vec2!(6, 0), vec2!(0, 4), vec2!(-5, 3)] {
        let mut world = World::empty(0);
        let lift = fixed(&mut world, "Lift", Vec2::ZERO, vec2!(3, 1));
        world.tween.set(lift, moving(way, fx!(4)));
        let lower = loose(&mut world, "Lower", vec2!(0.5, 1));
        let upper = loose(&mut world, "Upper", vec2!(0.5, 2));
        let mut fastest = fx!(0);
        for tick in 0..600 {
            step(&mut world);
            // Both are where the lift is, and not where it was a tick ago.
            for (id, height) in [(lower, 1), (upper, 2)] {
                let seen = world.place[id].position - world.place[lift].position;
                assert_close(seen.x, fx!(0.5), fx!(0.02));
                assert_close(seen.y, Fx::int(height), fx!(0.02));
            }
            assert!(is_on(&world, lower, lift), "{way:?}, tick {tick}");
            fastest = fastest.max(world.velocity_of(lift).length());
        }
        assert_close(fastest, way.length() * fx!(0.75), fx!(0.1));
    }
}

#[test]
fn a_wall_that_moves_pushes_things_along() {
    let mut world = World::empty(0);
    fixed(&mut world, "Floor", vec2!(0, -1), vec2!(40, 1));
    let wall = fixed(&mut world, "Wall", vec2!(-3, 0), BOX);
    let once = Tween { plays: Plays::Once, ..moving(vec2!(6, 0), fx!(1)) };
    world.tween.set(wall, once);
    let id = loose(&mut world, "Box", Vec2::ZERO);
    run(&mut world, 120);
    assert_close(world.place[wall].position.x, fx!(3), fx!(0));
    assert!(world.place[id].position.x >= fx!(3.98), "{}", world.place[id].position.x);
    assert_eq!(world.velocity_of(wall), Vec2::ZERO, "it has arrived");
}

/// Parts of a lift that are objects of their own, and those further inside.
#[test]
fn everything_inside_of_a_lift_carries_too() {
    let mut world = World::empty(0);
    let lift = world.objects.add("Lift");
    world.place.set(lift, Place::default());
    world.tween.set(lift, moving(vec2!(4, 2), fx!(3)));
    let floor = fixed(&mut world, "Floor", vec2!(1, 0), vec2!(3, 1));
    world.objects.get_mut(floor).unwrap().parent = Some(lift);
    let id = loose(&mut world, "Box", vec2!(1, 1));
    run(&mut world, 180);
    assert!(is_on(&world, id, floor));
    assert_close(world.place[id].position.x, fx!(5), fx!(0.02));
    assert_close(world.place[id].position.y, fx!(3), fx!(0.02));
}

#[test]
fn the_ground_is_what_is_solid_and_points_up_the_most() {
    let mut world = World::empty(0);
    let floor = fixed(&mut world, "Floor", Vec2::ZERO, vec2!(8, 1));
    let wall = fixed(&mut world, "Wall", vec2!(1, 1), vec2!(1, 3));
    let coin = fixed(&mut world, "Coin", vec2!(0, 0.9), vec2!(1, 1));
    world.collider[coin].solid = false;
    let id = loose(&mut world, "Box", vec2!(0, 1));
    world.body[id].velocity.x = fx!(2);
    run(&mut world, 5);
    let touched: Vec<EntityId> = world.touches.of(id).map(|touch| touch.other).collect();
    assert!([floor, wall, coin].iter().all(|other| touched.contains(other)), "{touched:?}");
    assert_eq!(world.ground_under(id).map(|touch| touch.other), Some(floor));
    // A ghost stands on nothing, and nothing stands on the ceiling.
    assert_eq!((world.ground_under(coin), world.ground_under(floor)), (None, None));
    world.collider[floor].solid = false;
    step(&mut world);
    assert_eq!(world.ground_under(id), None);
}

#[test]
fn a_wheel_that_a_tween_turns_moves_what_lies_on_it() {
    let mut world = World::empty(0);
    let wheel = fixed(&mut world, "Wheel", Vec2::ZERO, vec2!(4, 4));
    world.collider[wheel].form = Form::Round;
    let turn = Tween { turn_by: fx!(-90), ease: Ease::Linear, ..Tween::default() };
    world.tween.set(wheel, turn);
    let id = loose(&mut world, "Box", vec2!(0, 2.5));
    run(&mut world, 30);
    // An eighth of the way around is 1.57 long.
    assert_close(world.place[id].position.x, fx!(1.2), fx!(0.4));
}

#[test]
fn what_a_rule_puts_somewhere_else_throws_nothing_away() {
    let mut world = World::empty(0);
    let floor = fixed(&mut world, "Floor", Vec2::ZERO, vec2!(4, 1));
    let id = loose(&mut world, "Box", vec2!(0, 1));
    run(&mut world, 30);
    world.place[floor].position.x += fx!(1.5);
    step(&mut world);
    assert_eq!((world.velocity_of(floor), world.body[id].velocity.x), (Vec2::ZERO, fx!(0)));
    // A short way is a movement.
    world.place[floor].position.x -= fx!(0.5);
    step(&mut world);
    assert_close(world.velocity_of(floor).x, fx!(-30), fx!(0.01));
}

/// A world with a platform whose top is at 2, and a floor at 0.
fn with_platform() -> (World, EntityId) {
    let mut world = World::empty(0);
    fixed(&mut world, "Floor", vec2!(0, -0.5), vec2!(20, 1));
    let platform = fixed(&mut world, "Platform", vec2!(0, 1.75), vec2!(4, 0.5));
    world.collider[platform].one_way = true;
    (world, platform)
}

#[test]
fn a_platform_lets_things_up_and_holds_them_there() {
    for form in [Form::Box, Form::Round, Form::Capsule] {
        for speed in [10, 13, 20, 40] {
            let (mut world, platform) = with_platform();
            let id = loose(&mut world, "Jumping", vec2!(0, 0.5));
            world.collider[id].form = form;
            world.body[id].velocity.y = Fx::int(speed);
            let mut last = world.place[id].position.y;
            let mut has_turned = false;
            for tick in 0..400 {
                step(&mut world);
                let now = world.place[id].position.y;
                has_turned |= now < last;
                assert!(has_turned || now > last, "{form:?} {speed}: held up in tick {tick}");
                last = now;
            }
            assert!(is_on(&world, id, platform), "{form:?} {speed}");
            assert_close(last, fx!(2.5), fx!(0.01));
        }
    }
}

#[test]
fn a_jump_that_is_too_low_falls_back_through() {
    let (mut world, platform) = with_platform();
    let id = loose(&mut world, "Jumping", vec2!(0, 0.5));
    // This is 1.8 high, so half of it is in the platform at the top.
    world.body[id].velocity.y = fx!(8.5);
    for _ in 0..120 {
        step(&mut world);
        assert!(world.touches.between(id, platform).is_none(), "it touches nothing on its way");
    }
    assert_close(world.place[id].position.y, fx!(0.5), fx!(0.01));
}

#[test]
fn what_falls_through_gets_down_from_one_platform_at_a_time() {
    let (mut world, platform) = with_platform();
    let id = loose(&mut world, "Box", vec2!(0, 2.5));
    run(&mut world, 60);
    assert!(is_on(&world, id, platform));
    world.body[id].falls_through = true;
    run(&mut world, 6);
    // It is in the platform now, and does not get stuck.
    world.body[id].falls_through = false;
    run(&mut world, 60);
    assert_close(world.place[id].position.y, fx!(0.5), fx!(0.01));
}

#[test]
fn a_platform_that_rises_takes_along_what_was_above_it() {
    let (mut world, platform) = with_platform();
    world.tween.set(platform, moving(vec2!(0, 5), fx!(3)));
    let above = loose(&mut world, "Above", vec2!(-1, 2.5));
    let below = loose(&mut world, "Below", vec2!(1, 0.5));
    for _ in 0..600 {
        step(&mut world);
        assert!(world.touches.between(below, platform).is_none());
    }
    let top = world.place[platform].position.y + fx!(0.25);
    assert_close(world.place[above].position.y, top + fx!(0.5), fx!(0.02));
    assert_close(world.place[below].position.y, fx!(0.5), fx!(0.01));
}

const LETTERS: [(char, &str); 6] = [
    ('#', "full"),
    ('/', "bottom-right"),
    ('=', "platform"),
    ('r', "platform-right"),
    ('l', "platform-left"),
    ('_', "bottom"),
];

fn sheet() -> Sheet {
    let forms = LETTERS.iter().zip(0..);
    let forms = forms.map(|((_, name), number)| (number, TileForm::named(name).unwrap()));
    Sheet { columns: 8, rows: 8, forms: forms.collect(), ..Sheet::new("land.png") }
}

/// A world with a map that is drawn from top to bottom. The lower left cell is 0, 0.
fn with_map(rows: &[&str]) -> (World, EntityId) {
    let (mut world, _) = World::load(0, &Scene { sheets: vec![sheet()], ..Scene::default() });
    let map = world.objects.add("Map");
    world.place.set(map, Place::default());
    let mut tiles = Tiles { picture: "land.png".into(), friction: Fx::ZERO, ..Tiles::default() };
    for (row, y) in rows.iter().rev().zip(0..) {
        for (letter, x) in row.chars().zip(0..) {
            let number = LETTERS.iter().zip(0..).find(|((other, _), _)| *other == letter);
            tiles.cells.set(Cell::new(x, y), number.map(|(_, number)| Tile::new(number)));
        }
    }
    world.tiles.set(map, tiles);
    (world, map)
}

fn walker(world: &mut World, position: Vec2, form: Form) -> EntityId {
    let id = loose(world, "Walker", position);
    world.collider.set(
        id,
        Collider { form, size: vec2!(0.8, 0.9), friction: Fx::ZERO, ..Collider::default() },
    );
    id
}

#[test]
fn platforms_of_tiles_work_like_others() {
    let rows = ["#          #", "#          #", "#   ====   #", "#          #", "############"];
    for form in [Form::Box, Form::Capsule, Form::Round] {
        let (mut world, map) = with_map(&rows);
        let id = walker(&mut world, vec2!(6, 1.45), form);
        run(&mut world, 5);
        world.body[id].velocity.y = fx!(11);
        run(&mut world, 120);
        assert!(is_on(&world, id, map));
        assert_close(world.place[id].position.y, fx!(3.45), fx!(0.02));
        // It walks over the seams without a jerk, and falls off at the end.
        for _ in 0..60 {
            world.body[id].velocity.x = fx!(3);
            step(&mut world);
            let Vec2 { x, y } = world.place[id].position;
            assert!(x > fx!(7.9) || (y - fx!(3.45)).abs() < fx!(0.02), "{form:?} {x} {y}");
        }
        world.body[id].velocity.x = fx!(0);
        run(&mut world, 60);
        assert_close(world.place[id].position.y, fx!(1.45), fx!(0.02));
    }
}

/// While something passes through a platform, a wall next to it is a wall as if the platform
/// were not there. Once it stands on top, the two are one floor.
#[test]
fn a_platform_next_to_a_wall_covers_it_only_from_above() {
    let rows = ["#     ", "#==   ", "#     ", "#     ", "######"];
    let (mut world, map) = with_map(&rows);
    let id = walker(&mut world, vec2!(1.45, 1.45), Form::Capsule);
    run(&mut world, 5);
    world.body[id].velocity.y = fx!(11.5);
    for _ in 0..90 {
        world.body[id].velocity.x = fx!(-5);
        step(&mut world);
        assert!(world.place[id].position.x > fx!(1.38), "it never gets into the wall");
    }
    assert!(is_on(&world, id, map));
    assert_close(world.place[id].position.y, fx!(4.45), fx!(0.02));

    let (mut world, _) = with_map(&["      ", "=##== ", "      "]);
    let id = walker(&mut world, vec2!(0.45, 2.45), Form::Box);
    run(&mut world, 5);
    for _ in 0..80 {
        world.body[id].velocity.x = fx!(3);
        step(&mut world);
        assert_close(world.place[id].position.y, fx!(2.45), fx!(0.02));
        assert_close(world.body[id].velocity.x, fx!(3), fx!(0.05));
    }
}

#[test]
fn slopes_of_platforms_can_be_climbed_and_jumped_through() {
    let rows = ["     r==l   ", "    r    l  ", "############"];
    for form in [Form::Capsule, Form::Round] {
        let (mut world, map) = with_map(&rows);
        let id = walker(&mut world, vec2!(2, 1.45), form);
        run(&mut world, 5);
        let mut highest = fx!(0);
        for _ in 0..70 {
            world.body[id].velocity.x = fx!(4);
            step(&mut world);
            highest = highest.max(world.place[id].position.y);
        }
        assert!(highest > fx!(3.4), "{form:?} got up to {highest}");

        world.place[id].position = vec2!(5.5, 1.45);
        world.body[id].velocity = vec2!(0, 0);
        run(&mut world, 5);
        assert_close(world.place[id].position.y, fx!(1.45), fx!(0.02));
        world.body[id].velocity.y = fx!(12);
        let lands = (0..80).any(|_| {
            step(&mut world);
            let touch = world.touches.between(id, map);
            touch.and_then(|touch| touch.cell).is_some_and(|cell| cell.y == 2)
        });
        assert!(lands, "{form:?} comes down on the slope");
    }
}

#[test]
fn a_map_moves_and_carries_as_well() {
    let (mut world, map) = with_map(&["     ", "#===#"]);
    world.tween.set(map, moving(vec2!(0, 4), fx!(2)));
    let id = walker(&mut world, vec2!(2.5, 1.45), Form::Capsule);
    for _ in 0..500 {
        step(&mut world);
        assert!(is_on(&world, id, map), "tick {}", world.tick);
    }
}

#[test]
fn colliders_only_meet_what_both_look_for() {
    let touches = |layers: [&str; 2], meets: [&str; 2]| {
        let mut world = World::empty(0);
        let floor = fixed(&mut world, "Floor", Vec2::ZERO, vec2!(4, 1));
        let id = loose(&mut world, "Box", vec2!(0, 1));
        for ((id, layers), meets) in [floor, id].into_iter().zip(layers).zip(meets) {
            world.collider[id].layers = Layers::from(layers);
            world.collider[id].meets = Layers::from(meets);
        }
        run(&mut world, 20);
        let is_held = is_on(&world, id, floor);
        assert_eq!(is_held, world.place[id].position.y > fx!(0.9));
        assert_eq!(world.touches.of(id).count(), u32::from(is_held) as _);
        is_held
    };
    assert!(touches(["", ""], ["", ""]));
    assert!(touches(["floor", "player"], ["player", "floor, wall"]));
    assert!(!touches(["floor", "ghost"], ["", "player"]));
    assert!(!touches(["", "player"], ["ghost", ""]));

    // Maps have the same two lists.
    for (meets, is_held) in [("wall", true), ("player", false)] {
        let (mut world, map) = with_map(&["#####"]);
        world.tiles[map].layers = "wall".into();
        let id = walker(&mut world, vec2!(2.5, 1.45), Form::Box);
        world.collider[id].meets = meets.into();
        run(&mut world, 20);
        assert_eq!(is_on(&world, id, map), is_held);
        assert!(world.is_in_layer(map, "wall") && !world.is_in_layer(id, "wall"));
    }
}

#[test]
fn a_line_finds_what_it_crosses_in_order() {
    let mut world = World::empty(0);
    let far = fixed(&mut world, "Far", vec2!(6, 0), vec2!(1, 1));
    let near = fixed(&mut world, "Near", vec2!(3, 0.2), vec2!(1, 1));
    world.collider[near].form = Form::Round;
    let coin = fixed(&mut world, "Coin", vec2!(4.5, 0), vec2!(1, 1));
    world.collider[coin].solid = false;
    fixed(&mut world, "Aside", vec2!(3, 2), vec2!(1, 1));
    let hits = world.on_line(Vec2::ZERO, vec2!(9, 0));
    assert_eq!(hits.iter().map(|hit| hit.object).collect::<Vec<_>>(), [near, coin, far]);
    assert_eq!(hits.iter().map(|hit| hit.is_solid).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!((hits[2].at, hits[2].away), (vec2!(5.5, 0), vec2!(-1, 0)));
    assert_eq!(hits[2].distance, fx!(5.5));
    // The circle is hit below its middle, 0.2 aside.
    assert_close(hits[0].at.x, fx!(2.5417), fx!(0.001));
    assert_close(hits[0].away.y, fx!(-0.4), fx!(0.001));

    assert_eq!(world.on_line(Vec2::ZERO, vec2!(5, 0)).len(), 2, "it ends before the last one");
    assert_eq!(world.on_line(Vec2::ZERO, Vec2::ZERO), []);
    let inside = world.on_line(vec2!(6, 0), vec2!(7, 0));
    assert_eq!((inside[0].distance, inside[0].away), (fx!(0), Vec2::ZERO));
}

#[test]
fn a_line_finds_the_first_tile_of_a_map_also_if_it_is_turned() {
    let (mut world, map) = with_map(&["#    =  ", "# /  =  ", "########"]);
    let hit = |world: &World, from, to| {
        let hits = world.on_line(from, to);
        hits.first().map(|hit| (hit.cell.unwrap(), hit.at, hit.away))
    };
    let left = hit(&world, vec2!(4.5, 1.25), vec2!(-9, 1.25)).unwrap();
    assert_eq!(left, (Cell::new(2, 1), vec2!(3, 1.25), vec2!(1, 0)));
    let down = hit(&world, vec2!(2.25, 2.5), vec2!(2.25, -5)).unwrap();
    assert_eq!((down.0, down.1), (Cell::new(2, 1), vec2!(2.25, 1.25)));
    assert_close(down.2.y, fx!(0.7071), fx!(0.001));
    // Platforms are only there from above.
    assert_eq!(hit(&world, vec2!(4.5, 1.5), vec2!(9, 1.5)), None);
    let above = hit(&world, vec2!(5.5, 3.5), vec2!(5.5, 0)).unwrap();
    assert_eq!(above, (Cell::new(5, 2), vec2!(5.5, 3), vec2!(0, 1)));
    assert_eq!(hit(&world, vec2!(1.5, 9), vec2!(30, 9)), None, "above everything");
    assert_eq!(hit(&world, vec2!(1.5, 9), vec2!(30000, 9)), None);

    // Tiles can be of any size.
    world.tiles[map].size = vec2!(2, 0.5);
    let wide = hit(&world, vec2!(9, 0.625), vec2!(5.5, 0.625)).unwrap();
    assert_eq!(wide, (Cell::new(2, 1), vec2!(6, 0.625), vec2!(1, 0)));
    world.tiles[map].size = vec2!(1, 1);

    world.place[map].angle = Angle::degrees(90);
    let turned = hit(&world, vec2!(-1.25, 4.5), vec2!(-1.25, -9)).unwrap();
    assert_eq!(turned.0, Cell::new(2, 1));
    assert_close(turned.1.y, fx!(3), fx!(0.001));
}

/// A line that goes on in very small steps finds the same, if only later.
#[test]
fn lines_find_what_a_walk_along_them_finds() {
    let mut random = Rng::new(3, 0);
    let mut world = World::empty(0);
    let forms = [Form::Box, Form::Round, Form::Capsule, Form::Triangle, Form::Ramp, Form::Free];
    for (form, number) in forms.into_iter().cycle().take(90).zip(0..) {
        let mut side = |most: i32| random.between(Fx::int(-most), Fx::int(most));
        let position = Vec2::new(side(12), side(12));
        let size = Vec2::new(side(2).abs() + fx!(0.1), side(2).abs() + fx!(0.1));
        let angle = Angle::from_raw(side(30_000).floor() as u16);
        let id = fixed(&mut world, "Thing", position, size);
        world.place[id].angle = angle;
        let points = [vec2!(-1, -1), vec2!(1, -1), vec2!(1, 1), vec2!(0, 0), vec2!(-1, 1)];
        let points = if form == Form::Free { Points::new(points) } else { Points::default() };
        world.collider.set(id, Collider { form, size, points, ..Collider::default() });
        world.collider[id].solid = number % 7 != 0;
    }
    let mut found = 0;
    for _ in 0..150 {
        let mut point = || {
            let mut side = || random.between(Fx::int(-14), Fx::int(14));
            Vec2::new(side(), side())
        };
        let (from, to) = (point(), point());
        let hits = world.on_line(from, to);
        found += hits.len();
        const STEPS: i32 = 150;
        for number in 0..=STEPS {
            let at = from + (to - from) * Fx::ratio(number, STEPS);
            let done = (at - from).length();
            for id in world.near(at, Fx::ZERO) {
                let hit = hits.iter().find(|hit| hit.object == id);
                let hit = hit.unwrap_or_else(|| panic!("nothing from {from:?} to {to:?}"));
                assert!(hit.distance <= done + fx!(0.01), "{} at {done}", hit.distance);
            }
        }
        for hit in &hits {
            assert!(world.near(hit.at, fx!(0.01)).contains(&hit.object), "{hit:?} is not there");
        }
        assert!(hits.is_sorted_by_key(|hit| hit.distance));
    }
    assert!(found > 200, "{found}");
}

#[test]
fn what_hangs_on_a_lift_goes_along() {
    let mut world = World::empty(0);
    let lift = fixed(&mut world, "Lift", Vec2::ZERO, BOX);
    world.tween.set(lift, moving(vec2!(5, 0), fx!(2)));
    let lamp = loose(&mut world, "Lamp", vec2!(0, -2));
    world.body[lamp].upright = false;
    world.hinge.set(lamp, Hinge { to: Some(lift), at: vec2!(0, 2), ..Hinge::default() });
    run(&mut world, 120);
    let point = world.place[lamp].point(vec2!(0, 2));
    assert_close(point.x, fx!(5), fx!(0.1));
    assert_close(point.y, fx!(0), fx!(0.1));
}

const SCENE: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -3
  collider
    size 30 1

object 00000002 Lift
  place
    position -4 0
  collider
    size 4 0.5
    one_way true
    layers platform
  tween
    move_by 6 3
    plays BackAndForth
    seconds 1.5

object 00000003 Box
  place
    position -4 2
  body
  collider

object 00000004 Ball
  place
    position -3 4
  body
  collider
    form Round
    meets platform

object 00000005 Wheel
  place
    position 5 -1
  collider
    size 3 3
    form Hexagon
  tween
    turn_by 360
    plays Loop
    ease Linear
    seconds 2

object 00000006 Crate
  place
    position 5 2
  body
  collider
";

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_with_lifts_repeat_exactly() {
    let scene = Scene::parse(SCENE).unwrap();
    let mut history = History::<World>::new(0, &scene);
    for _ in 0..600 {
        history.push(&[Pad::default()]).unwrap();
    }
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
    check_rebuild(history.recording(), 7).unwrap();
    let end = history.at(600);
    assert_eq!(end.hash(), 0xdc5b_879f_0098_d001, "{:#x}", end.hash());
}
