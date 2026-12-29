//! Maps with solid tiles, and what moves over them.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Cell, Collider, EntityId, Form, Fx, Game, Pad, Paint, Place, Points, Project,
    Scene, Sheet, Tick, Tile, TileForm, Tiles, Touch, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
}

/// Every form is one tile, and the letters below stand for them.
const LETTERS: [(char, &str); 9] = [
    ('#', "full"),
    ('_', "bottom"),
    ('/', "bottom-right"),
    ('\\', "bottom-left"),
    ('1', "bottom-right-low"),
    ('2', "bottom-right-high"),
    ('7', "top-right"),
    ('F', "top-left"),
    ('^', "top"),
];

fn sheet() -> Sheet {
    let forms = LETTERS.iter().zip(0..);
    let forms = forms.map(|((_, name), number)| (number, TileForm::named(name).unwrap()));
    Sheet { columns: 8, rows: 8, forms: forms.collect(), ..Sheet::new("land.png") }
}

/// A world with a map that is drawn from top to bottom. The lower left cell is 0, 0.
fn world(rows: &[&str]) -> (World, EntityId) {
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

fn step(world: &mut World) {
    let number = world.tick;
    for system in World::SYSTEMS {
        (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
    }
}

fn run(world: &mut World, ticks: u32) {
    (0..ticks).for_each(|_| step(world));
}

fn loose(world: &mut World, position: Vec2, form: Form, size: Vec2) -> EntityId {
    let id = world.objects.add("Loose");
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider { form, size, friction: Fx::ZERO, ..Collider::default() });
    world.body.set(id, Body::default());
    id
}

#[track_caller]
fn assert_close(value: Fx, expected: Fx, by: Fx) {
    assert!((value - expected).abs() <= by, "{value} should be close to {expected}");
}

/// A wall one tile wide. The ball gets four units further in each tick.
#[test]
fn what_is_very_fast_does_not_fly_through_a_wall_of_tiles() {
    let rows = ["..........#", "..........#", "..........#"];
    let (mut world, _) = world(&rows);
    let ball = loose(&mut world, vec2!(0.5, 1.5), Form::Round, vec2!(0.5, 0.5));
    let velocity = vec2!(250, 0);
    world.body.set(ball, Body { velocity, gravity: Fx::ZERO, ..Body::default() });
    for _ in 0..20 {
        step(&mut world);
        assert!(world.place[ball].position.x < fx!(10), "{:?}", world.place[ball].position);
    }
}

/// A rule moves a wall of tiles almost its own width in each tick, and the wall takes the box along.
#[test]
fn a_map_that_moves_fast_pushes_what_is_in_its_way() {
    let (mut world, map) = world(&["#"]);
    world.place[map].position = vec2!(-6, 0);
    let ball = loose(&mut world, vec2!(0, 0.5), Form::Box, vec2!(1, 1));
    world.body.set(ball, Body { gravity: Fx::ZERO, ..Body::default() });
    run(&mut world, 1);
    for _ in 0..12 {
        world.place[map].position.x += fx!(0.9);
        step(&mut world);
        // The wall ends a unit to the right of where its object is, the box half a unit
        // to the left of its middle.
        let gap = world.place[ball].position.x - world.place[map].position.x - fx!(1.5);
        assert!(gap > fx!(-0.1), "the wall is {} inside of the box", -gap);
    }
    assert!(world.place[ball].position.x > fx!(4));
}

/// The tiles deep inside of a block have no surface that could push anything out.
#[test]
fn what_is_deep_inside_of_a_wall_is_left_alone() {
    let (mut world, _) = world(&["#########"; 9]);
    let inside = loose(&mut world, vec2!(4.5, 4.5), Form::Box, vec2!(0.2, 0.2));
    world.body.set(inside, Body { gravity: Fx::ZERO, ..Body::default() });
    run(&mut world, 3);
    assert_eq!(world.place[inside].position, vec2!(4.5, 4.5));
    assert_eq!(world.touches.iter().count(), 0);
}

/// Whatever slides over a floor of tiles moves as if it were a single large box.
#[test]
fn nothing_gets_caught_where_tiles_meet() {
    for form in [Form::Box, Form::Round, Form::Capsule, Form::Triangle, Form::Hexagon] {
        for speed in [fx!(0.7), fx!(6), fx!(25), fx!(60)] {
            for upright in [true, false] {
                let (mut world, _) = world(&["#".repeat(120).as_str()]);
                let id = loose(&mut world, vec2!(2.3, 1.45), form, vec2!(0.9, 0.9));
                world.body[id].upright = upright;
                run(&mut world, 30);
                let start = world.place[id].position;
                world.body[id].velocity = Vec2::new(speed, Fx::ZERO);
                for tick in 1..=90 {
                    step(&mut world);
                    let position = world.place[id].position;
                    let way = speed * Fx::ratio(tick, 60);
                    let text = format!("{form:?} {speed} {upright} tick {tick}: {position:?}");
                    assert!((position.x - start.x - way).abs() < fx!(0.02), "{text}");
                    assert!((position.y - start.y).abs() < fx!(0.003), "{text}");
                }
                let turned = world.place[id].angle;
                assert!(form == Form::Round || turned == Angle::default(), "{turned:?}");
            }
        }
    }
}

/// The same along a wall, seen from above, while something pushes against it.
#[test]
fn walls_can_be_followed() {
    let (mut world, _) = world(&["#"; 60]);
    for (form, x) in [(Form::Box, fx!(1.5)), (Form::Round, fx!(-0.5))] {
        let id = loose(&mut world, Vec2::new(x, fx!(2)), form, vec2!(0.96, 0.96));
        world.body[id].gravity = Fx::ZERO;
        world.body[id].upright = true;
        let into_the_wall = if x > Fx::ZERO { fx!(-3) } else { fx!(3) };
        for _ in 0..240 {
            world.body[id].velocity = Vec2::new(into_the_wall, fx!(8));
            step(&mut world);
        }
        let position = world.place[id].position;
        assert_close(position.y, fx!(34), fx!(0.1));
        assert_close(position.x, x, fx!(0.05));
    }
}

/// How far something round stays away from a point of a map, if it is pressed toward it
/// from the direction `out`. It is 0.8 wide there, and 1.2 long along `out` if it is a
/// capsule. Both directions are as the map sees them.
fn pressed(rows: &[&str], place: &Place, point: Vec2, out: Vec2, form: Form) -> Fx {
    let (mut world, map) = world(rows);
    world.place[map] = place.clone();
    let (point, out) = (place.point(point), out.turned_by(place.angle));
    let id = loose(&mut world, point + out * fx!(1.5), form, vec2!(0.8, 0.8));
    if form == Form::Capsule {
        world.collider[id].size.x = fx!(1.2);
        world.place[id].angle = out.angle();
    }
    world.body[id].gravity = Fx::ZERO;
    world.body[id].upright = true;
    // Not for long, because it can slide off where a slope begins.
    for _ in 0..40 {
        world.body[id].velocity = -out * fx!(3);
        step(&mut world);
    }
    (world.place[id].position - point).dot(out)
}

/// Exactly between two tiles, neither of them may leave it to the other one.
#[test]
fn round_things_do_not_fall_through_where_tiles_meet() {
    let hill: &[&str] = &["   /##\\ ", " 12####", "########"];
    let up = vec2!(0, 1);
    let cases: [(&[&str], Vec2, Vec2, Vec2); 6] = [
        (&["########"], vec2!(3, 1), up, vec2!(1, 1)),
        // The size of a tile cannot be written exactly.
        (&["########"], vec2!(3, 1), up, vec2!(0.7, 1.3)),
        (&["#"; 8], vec2!(0, 3), vec2!(-1, 0), vec2!(1, 1)),
        // From one half of a gentle slope to the other.
        (hill, vec2!(2, 1.5), vec2!(-1, 2).normalized_or(up), vec2!(1, 1)),
        // From a floor to a slope, at both ends of it.
        (hill, vec2!(4, 3), up, vec2!(1, 1)),
        (hill, vec2!(6, 3), up, vec2!(1, 1)),
    ];
    for (rows, point, out, scale) in cases {
        for turn in [0, 30, 45, 90, 180] {
            let place = Place { angle: Angle::degrees(turn), scale, ..Place::at(vec2!(2, -5)) };
            for (form, reach) in [(Form::Round, fx!(0.4)), (Form::Capsule, fx!(0.6))] {
                let distance = pressed(rows, &place, point, out, form);
                assert!(
                    (distance - reach).abs() < fx!(0.005),
                    "CASE {rows:?} {point:?} {turn} {form:?}: distance {distance} != reach {reach}"
                );
            }
        }
    }
}

/// Up a slope, over the top and down again, at the speed that something walks with.
#[test]
fn a_hill_can_be_walked_over() {
    let hills: [&[&str]; 2] = [
        &["   /##\\   ", "  /####\\  ", "##########"],
        &["    12##\\ ", "  12#####\\", "##########"],
    ];
    for hill in hills {
        for form in [Form::Box, Form::Round, Form::Capsule, Form::Hexagon] {
            let (mut world, _) = world(hill);
            let id = loose(&mut world, vec2!(1, 1.4), form, vec2!(0.8, 0.8));
            world.body[id].upright = true;
            let mut highest = Fx::ZERO;
            let mut ticks = 0;
            while world.place[id].position.x < fx!(9) {
                ticks += 1;
                assert!(ticks < 300, "{form:?} got stuck at {:?}", world.place[id].position);
                let velocity = &mut world.body[id].velocity;
                velocity.x += (fx!(5) - velocity.x) * fx!(0.4);
                step(&mut world);
                highest = highest.max(world.place[id].position.y);
            }
            assert!((fx!(3.35)..fx!(3.9)).contains(&highest), "{form:?} was at {highest}");
        }
    }
}

/// The same corner twice, once with tiles and once with ordinary colliders.
#[test]
fn tiles_hold_things_like_colliders_do() {
    let (mut world, _) = world(&["#   ", "#   ", "####"]);
    for (position, size) in [(vec2!(102, 0.5), vec2!(4, 1)), (vec2!(100.5, 2), vec2!(1, 2))] {
        let wall = world.objects.add("Wall");
        world.place.set(wall, Place::at(position));
        world.collider.set(wall, Collider { size, friction: Fx::ZERO, ..Collider::default() });
    }
    let boxes = [vec2!(2.5, 1.6), vec2!(102.5, 1.6)]
        .map(|position| loose(&mut world, position, Form::Box, vec2!(1.8, 1)));
    for tick in 0..240 {
        for id in boxes {
            // It leans on the wall, lets go, and comes back.
            let speed = if tick % 80 < 50 { fx!(-4) } else { fx!(1) };
            let velocity = &mut world.body[id].velocity;
            velocity.x += (speed - velocity.x) * fx!(0.2);
        }
        step(&mut world);
        let [tiles, colliders] = boxes.map(|id| world.place[id].position);
        assert_close(tiles.x + fx!(100), colliders.x, fx!(0.001));
        assert_close(tiles.y, colliders.y, fx!(0.001));
        let [tiles, colliders] = boxes.map(|id| world.touches.of(id).count());
        assert_eq!(tiles, colliders, "tick {tick}");
    }
}

/// Something light under something heavy is pushed into the floor a little. It must not
/// matter that its ends are in other tiles than the rest of it.
#[test]
fn a_floor_of_tiles_carries_as_much_as_one_large_box() {
    for form in [Form::Box, Form::Capsule] {
        // The ends of the bar are inside of tiles, and then exactly between two.
        for x in [fx!(6.5), fx!(7)] {
            let (mut world, map) = world(&["#".repeat(14).as_str()]);
            world.tiles[map].friction = fx!(0.5);
            let floor = world.objects.add("Floor");
            world.place.set(floor, Place::at(vec2!(107, 0.5)));
            world.collider.set(floor, Collider { size: vec2!(14, 1), ..Collider::default() });
            let bars = [x, x + fx!(100)].map(|x| {
                let bar = loose(&mut world, Vec2::new(x, fx!(1.15)), form, vec2!(2, 0.3));
                let load = loose(&mut world, Vec2::new(x, fx!(4)), Form::Box, vec2!(1, 1));
                world.body[bar].weight = fx!(0.1);
                world.body[load].weight = fx!(20);
                for id in [bar, load] {
                    world.collider[id].friction = fx!(0.5);
                }
                bar
            });
            run(&mut world, 300);
            let [on_tiles, on_box] = bars.map(|bar| world.place[bar].position.y);
            assert!(on_tiles > on_box - fx!(0.005), "{form:?} at {x}: {on_tiles}, not {on_box}");
        }
    }
}

/// The contacts with one tile do not stand for those with another one, though the same
/// sides meet there.
#[test]
fn a_bridge_lies_still_on_two_pillars() {
    for form in [Form::Box, Form::Capsule, Form::Hexagon, Form::Ramp, Form::Triangle] {
        let (mut world, _) = world(&["#   #"]);
        let id = loose(&mut world, vec2!(2.5, 1.45), form, vec2!(9, 0.8));
        run(&mut world, 60);
        for tick in 0..240 {
            step(&mut world);
            let Place { position, angle, .. } = world.place[id];
            let tilt = angle.direction().y.abs();
            assert!(tilt < fx!(0.001), "{form:?} is turned by {angle:?} in tick {tick}");
            assert_close(position.y, fx!(1.4), fx!(0.002));
        }
    }
}

#[test]
fn a_landing_is_one_touch_and_a_corner_two() {
    let (mut world, map) = world(&["#   ", "#   ", "####"]);
    let id = loose(&mut world, vec2!(2.5, 1.9), Form::Box, vec2!(1.8, 1));
    let mut landings = 0;
    for _ in 0..60 {
        step(&mut world);
        landings += world.touches.of(id).filter(|touch| touch.is_new).count();
    }
    assert_eq!(landings, 1);
    let touch = *world.touches.between(id, map).unwrap();
    assert_eq!((touch.away, touch.cell), (vec2!(0, 1), Some(Cell::new(1, 0))));
    for _ in 0..30 {
        world.body[id].velocity.x = fx!(-4);
        step(&mut world);
    }
    let mut ways: Vec<Vec2> = world.touches.of(id).map(|touch| touch.away).collect();
    ways.sort_by_key(|way| (way.x, way.y));
    assert_eq!(ways, [vec2!(0, 1), vec2!(1, 0)]);
    assert_eq!(world.touches.of(map).count(), 2);
}

#[test]
fn every_touch_of_an_object_is_found() {
    let (mut world, map) = world(&["#      #", "#      #", "########"]);
    // These cannot move, and reach into each other.
    for x in 1..=3 {
        let wall = loose(&mut world, Vec2::new(Fx::int(x), fx!(3)), Form::Box, vec2!(1.2, 1));
        world.body.remove(wall);
    }
    for x in 2..=12 {
        loose(&mut world, Vec2::new(Fx::ratio(x, 2), fx!(2)), Form::Round, vec2!(0.7, 0.7));
    }
    run(&mut world, 90);
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).collect();
    for id in &ids {
        let all: Vec<&Touch> = world.touches.iter().filter(|touch| touch.object == *id).collect();
        assert_eq!(world.touches.of(*id).collect::<Vec<_>>(), all);
    }
    assert!(world.touches.of(map).count() > 5);
    assert_eq!(world.touches.of(ids[2]).count(), 2, "a wall between two others");
}

/// Boxes and balls of many sizes fly around in a closed room with slopes and pillars.
#[test]
fn nothing_leaves_a_closed_room() {
    let room = [
        "################",
        "#F    ^^      7#",
        "#              #",
        "#     #        #",
        "#   _ #   12   #",
        "#        ####  #",
        "#  /\\          #",
        "#  ##       /  #",
        "#\\        12#  #",
        "################",
    ];
    for turn in [0, 30] {
        let (mut world, map) = world(&room);
        world.place[map].angle = Angle::degrees(turn);
        let mut all = Vec::new();
        for _ in 0..16 {
            let number = |world: &mut World, low, high| world.random.between(low, high);
            let inner = Vec2::new(
                number(&mut world, fx!(7.5), fx!(14)),
                number(&mut world, fx!(6), fx!(8)),
            );
            let size = number(&mut world, fx!(0.3), fx!(0.9));
            let form =
                if number(&mut world, fx!(0), fx!(1)) > fx!(0.5) { Form::Box } else { Form::Round };
            let position = world.place[map].point(inner);
            let id = loose(&mut world, position, form, Vec2::new(size, size));
            world.body[id].bounce = fx!(0.9);
            all.push(id);
        }
        for tick in 0..900 {
            if tick % 60 == 0 {
                for id in &all {
                    let kick = |random: &mut lindworm::Rng| random.between(fx!(-35), fx!(35));
                    world.body[*id].velocity =
                        Vec2::new(kick(&mut world.random), kick(&mut world.random));
                }
            }
            step(&mut world);
            for id in &all {
                let inner = world.place[map].inner_point(world.place[*id].position);
                let is_inside =
                    (fx!(1)..fx!(15)).contains(&inner.x) && (fx!(1)..fx!(9)).contains(&inner.y);
                assert!(is_inside, "turned {turn}, tick {tick}: {inner:?}");
            }
        }
        // Without the bouncing, all of them come to rest, also in a pile on a slope.
        world.tiles[map].friction = fx!(0.5);
        for id in &all {
            world.body[*id].bounce = Fx::ZERO;
            world.collider[*id].friction = fx!(0.5);
        }
        run(&mut world, 480);
        for id in &all {
            let speed = world.body[*id].velocity.length();
            assert!(speed < fx!(0.3), "turned {turn}: {speed} at {:?}", world.place[*id].position);
        }
    }
}

/// A map can have a body too, such as a raft.
#[test]
fn a_map_with_a_body_falls_and_carries() {
    let (mut world, raft) = world(&["#  #", "####"]);
    world.place[raft].position = vec2!(-2, 3);
    world.body.set(raft, Body { upright: true, weight: fx!(5), ..Body::default() });
    let floor = world.objects.add("Floor");
    world.place.set(floor, Place::at(vec2!(0, -1)));
    world.collider.set(floor, Collider { size: vec2!(20, 2), ..Collider::default() });
    let rider = loose(&mut world, vec2!(0, 5), Form::Box, vec2!(0.8, 0.8));
    run(&mut world, 180);
    assert_close(world.place[raft].position.y, fx!(0), fx!(0.03));
    assert_close(world.place[rider].position.y, fx!(1.4), fx!(0.03));
    world.body[raft].velocity.x = fx!(5);
    run(&mut world, 60);
    let way = world.place[rider].position.x - world.place[raft].position.x;
    assert!((fx!(1.3)..fx!(2.7)).contains(&way), "it stays between the walls: {way}");
    assert!(world.place[raft].position.x > fx!(1));
}

#[test]
fn rules_can_open_a_floor() {
    let (mut world, map) = world(&["###", "###"]);
    let id = loose(&mut world, vec2!(1.5, 2.45), Form::Round, vec2!(0.9, 0.9));
    run(&mut world, 60);
    let below = world.cell_at(map, world.place[id].position - vec2!(0, 1));
    assert_eq!(below, Cell::new(1, 1));
    assert_eq!(world.cell_center(map, below), vec2!(1.5, 1.5));
    assert_eq!(world.tile(map, below), Some(Tile::new(0)));
    world.set_tile(map, below, None);
    world.set_tile(map, below.beside(0, -1), Paint::Nothing);
    run(&mut world, 60);
    assert!(world.place[id].position.y < fx!(-1));
}

/// What is drawn, what holds things, and what rules ask for are the same cells.
#[test]
fn a_map_with_a_collider_that_is_not_solid_stops_nothing() {
    let (mut world, map) = world(&["#####", "#####"]);
    let id = loose(&mut world, vec2!(2.5, 4), Form::Box, vec2!(1, 1));
    // Somewhere else, so that only the tiles are in the way.
    let points = [vec2!(50, 50), vec2!(51, 50), vec2!(50, 51)];
    let form = Collider { form: Form::Free, points: Points::new(points), ..Collider::default() };
    world.collider.set(map, Collider { solid: false, ..form });
    let mut touched = false;
    for _ in 0..90 {
        step(&mut world);
        touched |= world.touches.between(id, map).is_some();
    }
    assert!(world.place[id].position.y < fx!(-1), "it fell through");
    assert!(touched, "and rules noticed it");
}

#[test]
fn a_map_is_never_mirrored() {
    for (outer, inner) in [(vec2!(1, 1), vec2!(-2, 1)), (vec2!(-1, -1), vec2!(2, 1))] {
        let (mut world, map) = world(&["##"]);
        let around = world.objects.add("Around");
        world.place.set(around, Place { scale: outer, ..Place::default() });
        world.objects.get_mut(map).unwrap().parent = Some(around);
        world.place[map].scale = inner;
        let id = loose(&mut world, vec2!(3, 1.6), Form::Box, vec2!(0.9, 0.9));
        run(&mut world, 60);
        assert_close(world.place[id].position.y, fx!(1.45), fx!(0.01));
        let cell = world.touches.of(id).next().unwrap().cell.unwrap();
        assert_eq!(cell, Cell::new(1, 0));
        assert_eq!(world.cell_center(map, cell), vec2!(3, 0.5));
        assert_eq!(world.cell_at(map, vec2!(3, 0.5)), cell);
        let picture = world.picture();
        let drawn = picture.items.iter().find(|item| item.object == map).unwrap();
        assert_eq!((drawn.center, drawn.half), (Vec2::ZERO, vec2!(1, 0.5)));
    }
}

/// The way the manual shows: from the middle of what hit it, a little against `away`.
#[test]
fn a_touch_tells_which_tile_it_was() {
    let starts = [(vec2!(0.5, 1.5), vec2!(22, 0)), (vec2!(6.5, 1.3), vec2!(-22, 0))];
    for ((start, velocity), wanted) in starts.into_iter().zip([Cell::new(3, 1), Cell::new(4, 1)]) {
        let (mut world, map) = world(&["........", "...##...", "........"]);
        let bullet = loose(&mut world, start, Form::Round, vec2!(0.4, 0.4));
        world.body[bullet] = Body { velocity, gravity: Fx::ZERO, ..Body::default() };
        for _ in 0..30 {
            step(&mut world);
            let hit = world.touches.of(bullet).next();
            if let Some(hit) = hit {
                let inside = world.place[bullet].position - hit.away * fx!(0.5);
                assert_eq!((hit.other, world.cell_at(map, inside)), (map, wanted));
                world.set_tile(map, wanted, None);
                break;
            }
        }
        assert_eq!(world.tiles[map].cells.get(wanted), None, "nothing was hit");
    }
}

/// Several maps with the same tiles, but other pictures, sizes and turns, in one tick.
#[test]
fn several_maps_hold_things_as_each_does_alone() {
    // The same number is another form in the second picture.
    let mut other = sheet();
    other.picture = "other.png".into();
    other.forms.insert(0, TileForm::named("bottom").unwrap());
    // Where each map starts, its picture, the size of its tiles and its turn in degrees.
    let cases = [
        (0, "land.png", 1, 0),
        (30, "other.png", 1, 0),
        (60, "land.png", 2, 0),
        (90, "land.png", 1, 9),
    ];
    let rest = |wanted: &[(i32, &str, i32, i32)]| -> Vec<(Vec2, Angle)> {
        let scene = Scene { sheets: vec![sheet(), other.clone()], ..Scene::default() };
        let (mut world, _) = World::load(0, &scene);
        let mut boxes = Vec::new();
        for &(x, picture, size, turn) in wanted {
            let start = Vec2::new(Fx::int(x), Fx::ZERO);
            let map = world.objects.add("Map");
            let place = Place { angle: Angle::degrees(turn), ..Place::at(start) };
            world.place.set(map, place);
            let mut tiles = Tiles { picture: picture.into(), ..Tiles::default() };
            tiles.size = Vec2::new(Fx::int(size), Fx::int(size));
            for x in 0..6 {
                tiles.cells.set(Cell::new(x, 0), Some(Tile::new(0)));
            }
            world.tiles.set(map, tiles);
            boxes.push(loose(&mut world, start + vec2!(2.5, 3), Form::Box, vec2!(0.9, 0.9)));
        }
        run(&mut world, 90);
        boxes.iter().map(|id| (world.place[*id].position, world.place[*id].angle)).collect()
    };
    let together = rest(&cases);
    let alone: Vec<_> = cases.iter().flat_map(|case| rest(&[*case])).collect();
    assert_eq!(together, alone);
    assert!(together[0].0.y != together[1].0.y, "the pictures make a difference");
}

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_with_a_map_repeat_exactly() {
    let text = "lindworm-scene 1

picture land.png
  columns 8
  rows 8
  solid full 0
  solid bottom-right 1
  solid bottom-left 2

object 00000001 Map
  place
    angle 5
  tiles
    picture land.png
    cells
      0 4 0 .*10 0
      0 3 0 .*10 0
      0 2 0 .*3 1 2 .*5 0
      0 1 0 .*2 1 0*2 2 .*4 0
      0 0 0*12

object 00000002 Ball
  place
    position 4 6
  collider
    form Round
  body
    bounce 0.8

object 00000003 Box
  place
    position 5.5 8
    angle 20
  collider
  body
    weight 3
    velocity 2 0
";
    let scene = Scene::parse(text).unwrap();
    assert_eq!(scene.write(), text);
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    for _ in 0..600 {
        history.push(&[Pad::default()]).unwrap();
    }
    let end = history.at(600);
    assert_eq!(end.hash(), 0x7cb1_f7f8_c5fc_f1a6, "{:#x}", end.hash());
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

/// The nearest side is covered by another tile, so there is no way out through it.
#[test]
fn a_ball_inside_of_a_floor_leaves_it_at_the_top() {
    let (mut world, _) = world(&["###", "###"]);
    let id = loose(&mut world, vec2!(1.5, 1.2), Form::Round, vec2!(0.5, 0.5));
    run(&mut world, 120);
    assert_close(world.place[id].position.y, fx!(2.25), fx!(0.03));
}

/// A box exactly as wide as a tile, standing on the floor of a map.
fn tile_sized(rows: &[&str], at: Vec2) -> (World, EntityId) {
    let (mut world, _) = world(rows);
    let id = loose(&mut world, at, Form::Box, vec2!(1, 1));
    world.body[id].upright = true;
    run(&mut world, 10);
    (world, id)
}

#[test]
fn a_tile_sized_box_jumps_up_beside_a_wall_that_begins_above_it() {
    for rows in [&["..#..", ".....", "#####"], &["#....", ".....", "#####"]] {
        let (mut world, id) = tile_sized(rows, vec2!(1.5, 1.5));
        world.body[id].velocity = vec2!(0, 8);
        run(&mut world, 15);
        let position = world.place[id].position;
        assert!(position.y > fx!(2.5), "{rows:?}: it rose only to {position:?}");
        assert_close(position.x, fx!(1.5), fx!(0.001));
    }
}

#[test]
fn a_tile_sized_box_walks_through_a_tunnel_as_high_as_it_is() {
    let (mut world, id) = tile_sized(&["..####..", "........", "########"], vec2!(0.5, 1.5));
    for _ in 0..90 {
        world.body[id].velocity.x = fx!(4);
        step(&mut world);
    }
    let position = world.place[id].position;
    assert!(position.x > fx!(6), "it stopped at {position:?}");
}

#[test]
fn a_tile_sized_box_falls_down_a_shaft_as_wide_as_it_is() {
    let (mut world, id) = tile_sized(&["...", "#.#", "#.#", "#.#", "###"], vec2!(1.5, 4.5));
    run(&mut world, 60);
    assert_close(world.place[id].position.y, fx!(1.5), fx!(0.01));
}

/// A removed map is remembered as widely as its whole chunks, but waking goes by the seal,
/// and the seal hashes only tiles. One that sleeps by the empty cells of a map stays asleep
/// when the map is gone: inside the room of its chunks, outside the area of its tiles.
#[test]
fn a_map_gone_wakes_no_one_by_its_empty_cells() {
    let (mut world, map) = world(&["#"]);
    // Far from the one tile at 0, 0, but inside the chunk it sits in (16 by 16 cells).
    let far = loose(&mut world, Vec2::new(fx!(10), fx!(0.5)), Form::Box, vec2!(1, 1));
    world.body[far].gravity = fx!(0);
    run(&mut world, 120);
    assert!(world.touches.is_asleep(far), "nothing happens, so it sleeps");
    world.objects.remove(map);
    run(&mut world, 30);
    assert!(world.touches.is_asleep(far), "the empty cells hold no tile that its seal could miss");
    assert_eq!(world.place[far].position, Vec2::new(fx!(10), fx!(0.5)), "it did not move");
}
