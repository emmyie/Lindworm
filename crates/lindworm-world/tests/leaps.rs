//! Pathfinders in a game that is seen from the side walk, fall, drop through platforms and
//! jump. Each way that is planned has to be walked by the body that planned it.

#![expect(clippy::disallowed_types, reason = "builds maps out of text")]

extern crate lindworm_world as lindworm;

use lindworm::{
    Body, Cell, Collider, EntityId, Fx, Game, Others, Pad, Pathfinder, Place, Rng, RouteEnd, Scene,
    Sheet, Tick, Tile, TileForm, Tiles, Vec2, fx, vec2,
};
use lindworm_crew::use_cores;
use lindworm_sim::{StateHash, StateHasher};

lindworm::project! {
    components {}
    systems { lindworm::physics }
}

/// A world with a map that is drawn from top to bottom: `#` is a wall and `=` a platform. The
/// lower left cell is 0, 0.
fn with_map(rows: &[String]) -> World {
    with_map_at(rows, Cell::new(0, 0))
}

/// The same map, with its lower left cell somewhere else.
fn with_map_at(rows: &[String], corner: Cell) -> World {
    let forms = [(0, TileForm::FULL), (1, TileForm::named("platform").expect("a form"))];
    let forms = forms.into_iter().collect();
    let sheet = Sheet { columns: 8, rows: 8, forms, ..Sheet::new("land.png") };
    let (mut world, _) = World::load(0, &Scene { sheets: vec![sheet], ..Scene::default() });
    let map = world.objects.add("Map");
    world.place.set(map, Place::default());
    let mut tiles = Tiles { picture: "land.png".into(), ..Tiles::default() };
    for (row, y) in rows.iter().rev().zip(0..) {
        for (letter, x) in row.chars().zip(0..) {
            let number = ['#', '='].iter().zip(0..).find(|(other, _)| **other == letter);
            let cell = Cell::new(corner.x + x, corner.y + y);
            tiles.cells.set(cell, number.map(|(_, number)| Tile::new(number)));
        }
    }
    world.tiles.set(map, tiles);
    world
}

/// Where the middle of a walker of this size is when it stands in a cell.
fn standing(cell: Cell, size: Vec2) -> Vec2 {
    let half = |length: Fx| length * fx!(0.5);
    Vec2::new(Fx::int(cell.x) + fx!(0.5), Fx::int(cell.y) + half(size.y))
}

fn add(world: &mut World, cell: Cell, size: Vec2, jump: Fx) -> EntityId {
    let id = world.objects.add("Walker");
    world.place.set(id, Place { position: standing(cell, size), ..Place::default() });
    world.collider.set(id, Collider { size, ..Collider::default() });
    world.body.set(id, Body { upright: true, ..Body::default() });
    let walker =
        Pathfinder { speed: Fx::int(4), jump, others: Others::Passes, ..Pathfinder::default() };
    world.pathfinder.set(id, walker);
    id
}

const SIZE: Vec2 = vec2!(0.8, 0.8);

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

/// Sends a walker from one cell to another, and returns whether it got there.
fn walks(rows: &[String], from: Cell, to: Cell, jump: Fx) -> bool {
    let mut world = with_map(rows);
    let id = add(&mut world, from, SIZE, jump);
    world.pathfinder[id].go_to(standing(to, SIZE));
    run(&mut world, 900);
    let at = world.place[id].position;
    let arrived = world.pathfinder[id].is_there() && at.is_within(fx!(0.6), standing(to, SIZE));
    assert!(arrived || world.pathfinder[id].is_stuck(), "neither there nor stuck: {at:?}");
    arrived
}

fn rows(picture: &[&str]) -> Vec<String> {
    picture.iter().map(|row| (*row).to_owned()).collect()
}

#[test]
fn a_gap_is_jumped_if_it_is_not_too_wide() {
    let pit = |gap: usize| {
        let floor = format!("{}{}{}", "#".repeat(5), " ".repeat(gap), "#".repeat(5));
        let bottom = "#".repeat(10 + gap);
        let open = " ".repeat(10 + gap);
        rows(&[&open, &open, &open, &open, &floor, &floor, &floor, &floor, &bottom])
    };
    let across =
        |gap: i32| walks(&pit(gap as usize), Cell::new(1, 5), Cell::new(7 + gap, 5), fx!(2));
    assert!(across(1));
    assert!(across(2));
    assert!(!across(5), "nothing gets across a gap of 5");
}

#[test]
fn a_ledge_is_jumped_onto_up_to_the_height_of_the_jump() {
    let ledge = |high: usize| {
        let mut map: Vec<String> = vec![" ".repeat(12); 8 - high];
        map.extend(vec![format!("{}{}", " ".repeat(6), "#".repeat(6)); high]);
        map.push("#".repeat(12));
        map
    };
    for high in 1..=2 {
        let up = Cell::new(9, high + 1);
        assert!(walks(&ledge(high as usize), Cell::new(1, 1), up, fx!(2)), "{high} high");
    }
    assert!(!walks(&ledge(3), Cell::new(1, 1), Cell::new(9, 4), fx!(2)));
}

#[test]
fn a_low_ceiling_keeps_it_from_jumping() {
    let map = |above: usize| {
        let mut map: Vec<String> = vec!["#".repeat(14)];
        map.extend(vec![" ".repeat(14); above]);
        map.push("######  ######".to_owned());
        map.push("######  ######".to_owned());
        map.push("######  ######".to_owned());
        map.push("#".repeat(14));
        map
    };
    let across = |above: usize| walks(&map(above), Cell::new(1, 4), Cell::new(12, 4), fx!(2));
    assert!(across(4), "with room to jump");
    assert!(!across(1), "the ceiling is right above its head");
}

#[test]
fn it_drops_through_platforms_and_jumps_up_through_them() {
    let map =
        rows(&["            ", "            ", "   ======   ", "            ", "############"]);
    let [on, under] = [Cell::new(5, 3), Cell::new(5, 1)];
    assert!(walks(&map, on, under, Fx::ZERO), "down through the platform");
    assert!(walks(&map, under, on, fx!(2)), "up through the platform");
}

#[test]
fn it_falls_from_high_ledges_without_jumping() {
    let mut map: Vec<String> = vec![" ".repeat(10); 2];
    map.push("####      ".to_owned());
    map.extend(vec![" ".repeat(10); 7]);
    map.push("#".repeat(10));
    assert!(walks(&map, Cell::new(1, 9), Cell::new(8, 1), Fx::ZERO));
    assert!(!walks(&map, Cell::new(8, 1), Cell::new(1, 9), Fx::ZERO));
}

/// Land of random floors and platforms.
fn scattered(random: &mut Rng, wide: usize, tall: usize) -> Vec<String> {
    let mut map = vec![" ".repeat(wide); tall];
    for row in (2..tall).step_by(2) {
        let mut letters: Vec<char> = map[row].chars().collect();
        let mut x = 0;
        while x < wide {
            let length = 1 + random.below(5) as usize;
            let kind = match random.below(5) {
                0 => '#',
                1 => '=',
                _ => ' ',
            };
            letters.iter_mut().skip(x).take(length).for_each(|letter| *letter = kind);
            x += length;
        }
        map[row] = letters.into_iter().collect();
    }
    map.push("#".repeat(wide));
    map
}

/// The cells that one can stand in.
fn floors(map: &[String]) -> Vec<Cell> {
    let letter = |x: usize, y: usize| map[map.len() - 1 - y].chars().nth(x).unwrap_or(' ');
    let mut found = Vec::new();
    for y in 1..map.len() {
        for x in 0..map[0].len() {
            if letter(x, y) == ' ' && letter(x, y - 1) != ' ' {
                found.push(Cell::new(x as i32, y as i32));
            }
        }
    }
    found
}

/// Sizes, speeds and jumps of walkers, to plan ways for.
const KINDS: [(Vec2, i32, i32); 6] = [
    (SIZE, 4, 2),
    (vec2!(0.6, 1.6), 3, 3),
    (vec2!(1.4, 1.4), 5, 2),
    (SIZE, 2, 1),
    (SIZE, 4, 0),
    (vec2!(1, 1), 8, 4),
];

/// Runs all of them, at the same time where there are threads, which WebAssembly has none
/// of. A build for debugging takes minutes for one after another.
fn at_once<F: FnOnce() + Send>(walks: impl IntoIterator<Item = F>) {
    if cfg!(target_family = "wasm") {
        return walks.into_iter().for_each(|walk| walk());
    }
    std::thread::scope(|scope| {
        for walk in walks {
            scope.spawn(walk);
        }
    });
}

#[test]
fn every_way_that_is_planned_is_walked() {
    at_once((0..).zip(KINDS).map(|(number, (size, speed, jump))| {
        let corner = Cell::new(0, 0);
        move || walk_all_planned(number, corner, size, Fx::int(speed), Fx::int(jump))
    }));
}

#[test]
fn ways_are_walked_left_of_and_below_zero() {
    // Across the borders of the blocks that walls are kept in, on both sides of zero.
    let walks = [(0, Cell::new(-40, -35), SIZE, 4, 2), (5, Cell::new(-12, -6), vec2!(1, 1), 8, 4)];
    at_once(walks.map(|(number, corner, size, speed, jump)| {
        move || walk_all_planned(number, corner, size, Fx::int(speed), Fx::int(jump))
    }));
}

/// How many maps each kind of walker is tried on. Rules run the same in WebAssembly, so a
/// few are enough there, where they take many times as long.
const ROUNDS: u32 = if cfg!(target_family = "wasm") { 20 } else { 200 };

fn walk_all_planned(number: u64, corner: Cell, size: Vec2, speed: Fx, jump: Fx) {
    let mut random = Rng::new(7, number);
    let [mut planned, mut walked] = [0, 0];
    let mut failures = Vec::new();
    for round in 0..ROUNDS {
        let map = scattered(&mut random, 24, 12);
        let floors = floors(&map);
        let pick = |random: &mut Rng| {
            let floor = floors[random.below(floors.len() as u32) as usize];
            Cell::new(corner.x + floor.x, corner.y + floor.y)
        };
        let [from, to] = [pick(&mut random), pick(&mut random)];
        let mut world = with_map_at(&map, corner);
        let id = add(&mut world, from, size, jump);
        world.pathfinder[id].speed = speed;
        run(&mut world, 1);
        let is_room = world.place[id].position.is_within(fx!(0.6), standing(from, size));
        let route = world.route_of(id, standing(to, size));
        // One that does not fit where it starts was pushed away.
        if !is_room || route.end != RouteEnd::Goal {
            continue;
        }
        planned += 1;
        world.pathfinder[id].go_to(standing(to, size));
        // Nearly all are there long before. Going on would take minutes in all.
        for _ in 0..3000 {
            run(&mut world, 1);
            if world.pathfinder[id].is_there() {
                break;
            }
        }
        // It also stays where it arrived.
        run(&mut world, 60);
        let at = world.place[id].position;
        if world.pathfinder[id].is_there() && at.is_within(fx!(0.8), standing(to, size)) {
            walked += 1;
        } else {
            failures.push((round, from, to, at, map.clone()));
        }
    }
    if let Some((round, from, to, at, map)) = failures.first() {
        let picture = map.join("|\n");
        panic!(
            "kind {number}: {walked} of {planned} ways were walked. Round {round} from \
             {from:?} to {to:?} stopped at {at:?} on\n{picture}|"
        );
    }
    std::println!("kind {number}: {planned} ways of {ROUNDS}");
    assert!(planned >= ROUNDS / 10, "kind {number}: only {planned} of {ROUNDS} had a way");
}

/// A floor with a row of open cells above it, and a pit below it.
fn floor_over_a_pit() -> World {
    let open = " ".repeat(16);
    let floor = "#".repeat(16);
    with_map(&[open.clone(), open.clone(), open, floor.clone(), " ".repeat(16), floor])
}

#[test]
fn a_gap_that_opens_on_the_way_is_jumped() {
    let mut world = floor_over_a_pit();
    let id = add(&mut world, Cell::new(1, 3), SIZE, fx!(2));
    world.pathfinder[id].go_to(standing(Cell::new(14, 3), SIZE));
    run(&mut world, 30);
    let (map, mut tiles) =
        world.tiles.iter().map(|(id, tiles)| (id, tiles.clone())).next().unwrap();
    tiles.cells.set(Cell::new(8, 2), None);
    tiles.cells.set(Cell::new(9, 2), None);
    world.tiles.set(map, tiles);
    let mut lowest = Fx::MAX;
    for _ in 0..300 {
        run(&mut world, 1);
        lowest = lowest.min(world.place[id].position.y);
    }
    assert!(world.pathfinder[id].is_there(), "at {:?}", world.place[id].position);
    assert!(lowest > fx!(3), "it did not jump over the gap but went down to {lowest}");
}

#[test]
fn it_stands_still_at_its_goal() {
    let mut world = floor_over_a_pit();
    let id = add(&mut world, Cell::new(1, 3), SIZE, fx!(2));
    world.pathfinder[id].go_to(standing(Cell::new(9, 3), SIZE));
    run(&mut world, 300);
    let position = world.place[id].position;
    run(&mut world, 120);
    assert!(world.pathfinder[id].is_there());
    assert_eq!(world.place[id].position, position);
}

#[test]
fn it_keeps_after_something_that_moves() {
    let map = rows(&[
        "                    ",
        "                    ",
        "                    ",
        "             ####   ",
        "                    ",
        "####################",
    ]);
    let mut world = with_map(&map);
    let id = add(&mut world, Cell::new(1, 1), SIZE, fx!(2));
    // The goal goes along the floor and then up to the ledge, a little in every tick.
    let mut goal = standing(Cell::new(5, 1), SIZE);
    for _ in 0..240 {
        goal.x += fx!(0.05);
        world.pathfinder[id].go_to(goal);
        run(&mut world, 1);
    }
    let behind = goal.x - world.place[id].position.x;
    assert!(behind < fx!(1.5), "it stayed {behind} behind");
    world.pathfinder[id].go_to(standing(Cell::new(15, 3), SIZE));
    run(&mut world, 300);
    assert!(world.pathfinder[id].is_there(), "at {:?}", world.place[id].position);
}

/// Many walkers of one kind, on random land, all sent to the same place.
fn crowd(cores: u32) -> (Vec<u64>, u32) {
    use_cores(cores);
    let mut random = Rng::new(11, 0);
    let map = scattered(&mut random, 48, 16);
    let floors = floors(&map);
    let mut world = with_map(&map);
    let goal = floors[floors.len() / 2];
    let walkers: Vec<EntityId> =
        floors.iter().step_by(3).map(|floor| add(&mut world, *floor, SIZE, fx!(3))).collect();
    for id in &walkers {
        world.pathfinder[*id].go_to(standing(goal, SIZE));
    }
    let hashes = (0..900).map(|_| {
        run(&mut world, 1);
        world.tick += 1;
        let mut hasher = StateHasher::new();
        world.hash_into(&mut hasher);
        hasher.finish()
    });
    let hashes = hashes.collect();
    let there = walkers.iter().filter(|id| world.pathfinder[**id].is_there());
    (hashes, there.count() as u32)
}

#[test]
fn a_crowd_gets_there_and_comes_to_the_same_result_with_any_number_of_cores() {
    let (alone, there) = crowd(1);
    // Far more than walk to one place for it to be searched from there once for all of them.
    assert!(there >= 40, "only {there} got there");
    let (together, _) = crowd(8);
    let first = alone.iter().zip(&together).position(|(a, b)| a != b);
    assert_eq!(first, None, "this tick is the first one that differs");
}

#[test]
fn a_world_that_is_rebuilt_in_the_middle_of_a_way_goes_on_the_same() {
    let map = scattered(&mut Rng::new(11, 0), 48, 16);
    let floors = floors(&map);
    let mut world = with_map(&map);
    let goal = standing(floors[floors.len() / 2], SIZE);
    for floor in floors.iter().step_by(3) {
        let id = add(&mut world, *floor, SIZE, fx!(3));
        world.pathfinder[id].go_to(goal);
    }
    // Some are in the air by now.
    run(&mut world, 75);
    let mut other = world.rebuilt();
    let hash = |world: &World| {
        let mut hasher = StateHasher::new();
        world.hash_into(&mut hasher);
        hasher.finish()
    };
    for tick in 0..300 {
        for world in [&mut world, &mut other] {
            run(world, 1);
            world.tick += 1;
        }
        assert_eq!(hash(&world), hash(&other), "{tick} ticks after it was rebuilt");
    }
}

#[test]
fn a_walker_with_no_speed_stays_where_it_is() {
    let open = " ".repeat(10);
    let floor = "#".repeat(10);
    let mut world = with_map(&rows(&[&open, &open, &open, &floor]));
    let start = standing(Cell::new(1, 1), SIZE);
    for speed in [Fx::ZERO, -Fx::ONE] {
        let id = add(&mut world, Cell::new(1, 1), SIZE, fx!(2));
        world.pathfinder[id].speed = speed;
        world.pathfinder[id].go_to(standing(Cell::new(7, 1), SIZE));
        run(&mut world, 30);
        assert!(world.place[id].position.is_within(fx!(0.1), start));
        world.objects.remove(id);
    }
}

#[test]
fn rules_can_push_and_drop_a_walker_that_has_arrived() {
    let map =
        rows(&["            ", "            ", "   ======   ", "            ", "############"]);
    let mut world = with_map(&map);
    let id = add(&mut world, Cell::new(5, 3), SIZE, fx!(2));
    world.pathfinder[id].go_to(standing(Cell::new(6, 3), SIZE));
    run(&mut world, 300);
    assert!(world.pathfinder[id].is_there());
    world.pathfinder[id].rest();
    // Another one walks meanwhile, so that all of them are looked at.
    let other = add(&mut world, Cell::new(1, 1), SIZE, fx!(2));
    world.pathfinder[other].go_to(standing(Cell::new(11, 1), SIZE));
    // Without grip, a push shows. What it stands on still slows it.
    world.pathfinder[id].grip = Fx::ZERO;
    world.body[id].velocity.x = Fx::int(4);
    run(&mut world, 2);
    assert!(world.body[id].velocity.x > Fx::ONE, "the push is gone");
    world.body[id].velocity.x = Fx::ZERO;
    world.body[id].falls_through = true;
    run(&mut world, 60);
    assert!(world.place[id].position.y < fx!(2), "it is still on the platform");
}
