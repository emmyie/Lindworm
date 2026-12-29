//! Ways around walls, compared with a plain search over every cell.

extern crate lindworm_world as lindworm;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use lindworm::{
    AtEnd, Body, Collider, EntityId, Follower, Form, Game, Layers, Others, Pad, Pathfinder, Place,
    Rail, Rng, StateHash, Tick, Track,
};
use lindworm::{
    Cell, Fx, Grid, MOST_ASKED, RouteEnd, Scene, Sheet, Tile, TileForm, Tiles, Vec2, fx, vec2,
};
use lindworm_run::Recording;

lindworm::project! {
    components {}
    systems { lindworm::physics }
}

fn below(random: &mut Rng, limit: i32) -> i32 {
    random.below(limit as u32) as i32
}

fn scene(grid: Grid) -> Scene {
    let forms = [(0, TileForm::FULL)].into_iter().collect();
    let land = Sheet { forms, grid, ..Sheet::new("land.png") };
    Scene { sheets: vec![land], ..Scene::default() }
}

/// A world with one map of walls.
struct Land {
    world: World,
    map: EntityId,
    walls: BTreeSet<Cell>,
    grid: Grid,
    wide: i32,
    tall: i32,
}

impl Land {
    fn new(grid: Grid, wide: i32, tall: i32, walls: BTreeSet<Cell>) -> Land {
        let mut world = Recording::<World>::new(0, &scene(grid)).first_state().game().clone();
        let map = world.objects.add("Map");
        world.place.set(map, Place::default());
        let mut tiles = Tiles { picture: "land.png".into(), ..Tiles::default() };
        for cell in &walls {
            tiles.cells.set(*cell, Some(Tile::new(0)));
        }
        world.tiles.set(map, tiles);
        Land { world, map, walls, grid, wide, tall }
    }

    fn set(&mut self, cell: Cell, is_wall: bool) {
        if is_wall {
            self.walls.insert(cell);
        } else {
            self.walls.remove(&cell);
        }
        self.world.tiles[self.map].cells.set(cell, is_wall.then(|| Tile::new(0)));
    }

    fn middle(&self, cell: Cell) -> Vec2 {
        let [x, y] = self.grid.middle(cell);
        let part = |at: i64| Fx::ratio(at as i32, 4);
        Vec2::new(part(x), part(y))
    }

    fn is_free(&self, cell: Cell) -> bool {
        !self.walls.contains(&cell)
    }

    fn free_cell(&self, random: &mut Rng) -> Cell {
        loop {
            let cell = Cell::new(below(random, self.wide), below(random, self.tall));
            if self.is_free(cell) {
                return cell;
            }
        }
    }

    /// The neighbors that one can step to, with what the step counts.
    fn steps(&self, cell: Cell) -> Vec<(Cell, u32)> {
        let mut found = Vec::new();
        if self.grid.is_hexagon() {
            found.extend(self.grid.neighbors(cell).map(|next| (next, 10)));
        } else {
            for [right, up] in
                [[1, 0], [0, 1], [-1, 0], [0, -1], [1, 1], [-1, 1], [-1, -1], [1, -1]]
            {
                let is_corner = right != 0 && up != 0;
                let cuts = is_corner
                    && (!self.is_free(self.grid.beside(cell, [right, 0]))
                        || !self.is_free(self.grid.beside(cell, [0, up])));
                if !cuts {
                    let next = self.grid.beside(cell, [right, up]);
                    found.push((next, if is_corner { 14 } else { 10 }));
                }
            }
        }
        // There is a little room around the map, because the walls do not end it.
        let room = |cell: &Cell| {
            (-2..self.wide + 2).contains(&cell.x) && (-2..self.tall + 2).contains(&cell.y)
        };
        found.retain(|(next, _)| room(next) && self.is_free(*next));
        found
    }

    /// The length of the shortest way, in tenths of a cell.
    fn shortest(&self, from: Cell, to: Cell) -> Option<u32> {
        let mut known = BTreeMap::from([(from, 0_u32)]);
        let mut open = BinaryHeap::from([Reverse((0_u32, from))]);
        while let Some(Reverse((far, cell))) = open.pop() {
            if cell == to {
                return Some(far);
            }
            if known[&cell] < far {
                continue;
            }
            for (next, cost) in self.steps(cell) {
                if known.get(&next).is_none_or(|old| far + cost < *old) {
                    known.insert(next, far + cost);
                    open.push(Reverse((far + cost, next)));
                }
            }
        }
        None
    }

    /// Whether a straight line between two places stays out of all walls.
    fn is_clear(&self, from: Vec2, to: Vec2) -> bool {
        let way = to - from;
        let steps = (way.length().floor() + 1) * 16;
        (0..=steps).all(|step| {
            let part = Fx::ratio(step, steps);
            let at = from + Vec2::new(way.x * part, way.y * part);
            self.is_free(self.grid.cell_at(at))
        })
    }

    /// Asks for a way from one cell to another, and checks it. Returns how long it is next to the
    /// shortest one, in thousandths.
    fn check(&mut self, from: Cell, to: Cell) -> Option<i64> {
        let (start, goal) = (self.middle(from), self.middle(to));
        let route = self.world.route(start, goal, fx!(0.5));
        let shortest = self.shortest(from, to);
        let Some(shortest) = shortest else {
            assert_eq!(route.end, RouteEnd::NoWay, "nothing leads from {from:?} to {to:?}");
            return None;
        };
        assert_eq!(route.end, RouteEnd::Goal, "there is a way from {from:?} to {to:?}");
        assert_eq!(route.points.last(), Some(&goal));
        let mut at = start;
        for point in &route.points {
            assert!(
                self.is_clear(at, *point),
                "through a wall: {at:?} to {point:?}, {from:?} {to:?}"
            );
            at = *point;
        }
        // Lengths have 16 bits of fraction, and the shortest one is in tenths.
        let shortest = i64::from(shortest.max(10)) * (1 << 16);
        Some(route.length(start).raw() * 10_000 / shortest)
    }
}

fn scattered(wide: i32, tall: i32, percent: i32, seed: u64) -> BTreeSet<Cell> {
    let mut random = Rng::new(seed, 0);
    let cells = (0..tall).flat_map(|y| (0..wide).map(move |x| Cell::new(x, y)));
    cells.filter(|_| below(&mut random, 100) < percent).collect()
}

/// Rooms of 20 x 20 cells with doors in most walls, so that some can not be reached.
fn rooms(wide: i32, tall: i32, seed: u64) -> BTreeSet<Cell> {
    let mut random = Rng::new(seed, 0);
    let mut walls: BTreeSet<Cell> = (0..tall)
        .flat_map(|y| (0..wide).map(move |x| Cell::new(x, y)))
        .filter(|cell| cell.x % 20 == 0 || cell.y % 20 == 0)
        .collect();
    for row in 0..tall / 20 {
        for column in 0..wide / 20 {
            for (x, y) in [(20, 0), (0, 20)] {
                if below(&mut random, 10) < 6 {
                    let at = 2 + below(&mut random, 15);
                    for place in 0..2 {
                        let (right, up) = if x > 0 { (20, at + place) } else { (at + place, y) };
                        walls.remove(&Cell::new(column * 20 + right, row * 20 + up));
                    }
                }
            }
        }
    }
    walls
}

/// Asks for many ways, and says how long they are on average and at most, next to the shortest.
fn many(land: &mut Land, count: u32, seed: u64) -> [i64; 2] {
    let mut random = Rng::new(seed, 1);
    let mut all = Vec::new();
    for _ in 0..count {
        let (from, to) = (land.free_cell(&mut random), land.free_cell(&mut random));
        all.extend(land.check(from, to));
    }
    assert!(all.len() * 4 > count as _, "too few ways to tell anything: {}", all.len());
    let average = all.iter().sum::<i64>() / all.len() as i64;
    let worst = all.iter().copied().fold(0, i64::max);
    println!(
        "{} ways, {average} thousandths of the shortest on average, {worst} at most",
        all.len()
    );
    [average, worst]
}

#[test]
fn ways_between_scattered_walls_are_found() {
    let mut land = Land::new(Grid::Square, 200, 150, scattered(200, 150, 25, 1));
    let [average, worst] = many(&mut land, 150, 2);
    assert!(average < 1120, "{average}");
    assert!(worst < 1800, "{worst}");
}

/// Wide enough for two levels of blocks above the chunks.
#[test]
fn ways_across_many_rooms_are_found() {
    let mut land = Land::new(Grid::Square, 1100, 140, rooms(1100, 140, 3));
    let [average, worst] = many(&mut land, 60, 4);
    assert!(average < 1200, "{average}");
    assert!(worst < 1900, "{worst}");
}

#[test]
fn ways_over_hexagons_are_found() {
    let mut land = Land::new(Grid::HexagonRows, 150, 120, scattered(150, 120, 22, 5));
    let [average, worst] = many(&mut land, 80, 6);
    assert!(average < 1150, "{average}");
    assert!(worst < 1800, "{worst}");
}

#[test]
fn ways_over_diamonds_are_found() {
    let grid = Grid::Isometric;
    let mut land = Land::new(grid, 120, 120, rooms(120, 120, 7));
    let mut random = Rng::new(8, 0);
    for _ in 0..40 {
        let (from, to) = (land.free_cell(&mut random), land.free_cell(&mut random));
        let (start, goal) = (land.middle(from), land.middle(to));
        let route = land.world.route(start, goal, fx!(0.3));
        assert_eq!(
            route.end == RouteEnd::Goal,
            land.shortest(from, to).is_some(),
            "{from:?} {to:?}"
        );
        let mut at = start;
        for point in &route.points {
            assert!(land.is_clear(at, *point), "through a wall: {at:?} {point:?}");
            at = *point;
        }
    }
}

/// What was found before a wall changed does not stay, and a world that has looked before
/// finds the same as one that has not.
fn changed_walls_as_if_new(grid: Grid) {
    let (wide, tall) = (600, 100);
    let mut old = Land::new(grid, wide, tall, rooms(wide, tall, 9));
    let mut random = Rng::new(10, 0);
    for round in 0..25 {
        for _ in 0..12 {
            let cell = Cell::new(below(&mut random, wide), below(&mut random, tall));
            let is_wall = !old.is_free(cell);
            old.set(cell, !is_wall);
        }
        // Sometimes a whole wall across the land, and sometimes a hole in one.
        let column = 20 * (1 + below(&mut random, wide / 20 - 1));
        for y in 0..tall {
            old.set(Cell::new(column, y), round % 3 != 0 || y % 20 > 2);
        }
        let mut new = Land::new(grid, wide, tall, old.walls.clone());
        for _ in 0..6 {
            let (from, to) = (old.free_cell(&mut random), old.free_cell(&mut random));
            let (start, goal) = (old.middle(from), old.middle(to));
            let kept = old.world.route(start, goal, fx!(0.5));
            let fresh = new.world.route(start, goal, fx!(0.5));
            assert_eq!(kept, fresh, "round {round}, {from:?} to {to:?}");
            old.check(from, to);
        }
    }
}

#[test]
fn a_changed_wall_changes_the_ways_as_if_they_were_new() {
    changed_walls_as_if_new(Grid::Square);
}

#[test]
fn a_changed_wall_changes_the_ways_over_hexagons_as_if_they_were_new() {
    changed_walls_as_if_new(Grid::HexagonRows);
}

#[test]
fn a_wide_walker_takes_the_wide_door() {
    let mut walls = BTreeSet::new();
    // Much longer than what is looked at, so that the way around it is never the shorter one.
    for y in -60..90 {
        // A door of one cell at 5, and one of three at 20.
        if y != 5 && !(19..22).contains(&y) {
            walls.insert(Cell::new(15, y));
        }
    }
    let mut land = Land::new(Grid::Square, 30, 30, walls);
    let (start, goal) = (vec2!(5.5, 5.5), vec2!(25.5, 5.5));
    let small = land.world.route(start, goal, fx!(0.8));
    assert_eq!(small.points, [goal]);
    let big = land.world.route(start, goal, fx!(1.8));
    assert!(big.points.iter().any(|point| point.y > fx!(19)), "{big:?}");
    let huge = land.world.route(start, goal, fx!(4.5));
    assert!(huge.points.iter().any(|point| point.y > fx!(90) || point.y < fx!(-60)), "{huge:?}");
}

#[test]
fn a_goal_in_a_wall_is_reached_beside_it() {
    let walls = (10..20).flat_map(|x| (10..20).map(move |y| Cell::new(x, y))).collect();
    let mut land = Land::new(Grid::Square, 30, 30, walls);
    let route = land.world.route(vec2!(2.5, 15.5), vec2!(15.5, 15.5), fx!(0.5));
    assert_eq!(route.end, RouteEnd::NearGoal);
    let last = *route.points.last().unwrap();
    assert!((last - vec2!(15.5, 15.5)).length() < fx!(7), "{last:?}");
}

/// A walled land with walkers, run tick by tick.
fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

fn hash(world: &World) -> u64 {
    let mut hasher = lindworm::StateHasher::new();
    world.hash_into(&mut hasher);
    hasher.finish()
}

fn walker(world: &mut World, position: Vec2, size: Fx, walker: Pathfinder) -> EntityId {
    let id = world.objects.add("Pathfinder");
    world.place.set(id, Place::at(position));
    let size = Vec2::new(size, size);
    world.collider.set(id, Collider { form: Form::Round, size, ..Collider::default() });
    world.body.set(id, Body { gravity: Fx::ZERO, ..Body::default() });
    world.pathfinder.set(id, walker);
    id
}

/// A wall from top to bottom with a door at its lower end.
fn walled() -> Land {
    let walls = (0..40).filter(|y| !(2..4).contains(y)).map(|y| Cell::new(20, y)).collect();
    let mut land = Land::new(Grid::Square, 40, 40, walls);
    for x in -1..=40 {
        for (x, y) in [(x, -1), (x, 40), (-1, x), (40, x)] {
            land.set(Cell::new(x, y), true);
        }
    }
    land
}

#[test]
fn a_gate_that_a_motor_holds_closes_the_way() {
    let mut land = walled();
    let goal = vec2!(30.5, 3.0);
    let speed = Fx::int(8);
    let id = walker(
        &mut land.world,
        vec2!(5.5, 3.0),
        fx!(0.6),
        Pathfinder { speed, ..Pathfinder::default() },
    );
    land.world.collider[id].layers = Layers::from("walker");
    // It fills the door. It meets only walkers, so that it can slide past the wall above.
    let gate = land.world.objects.add("Gate");
    land.world.place.set(gate, Place::at(vec2!(20.5, 3.0)));
    let meets = Layers::from("walker");
    land.world.collider.set(gate, Collider { size: vec2!(1, 2), meets, ..Collider::default() });
    land.world.body.set(gate, Body::default());
    let up = Rail { direction: fx!(90), limited: true, highest: fx!(4), ..Rail::default() };
    land.world.rail.set(gate, Rail { motor_force: fx!(50), ..up });

    // Physics would stop it at the gate either way, so the way itself is asked for.
    assert_ne!(land.world.route_of(id, goal).end, RouteEnd::Goal);
    land.world.pathfinder[id].go_to(goal);
    run(&mut land.world, 600);
    let at = land.world.place[id].position;
    assert!(land.world.pathfinder[id].is_stuck() && at.x < fx!(20), "through the gate: {at:?}");

    land.world.rail[gate].motor_speed = fx!(3);
    run(&mut land.world, 600);
    assert_eq!(land.world.route_of(id, vec2!(5.5, 30.5)).end, RouteEnd::Goal);
    let at = land.world.place[id].position;
    assert!(land.world.pathfinder[id].is_there(), "the gate is open, and it is at {at:?}");
    assert!(at.is_within(fx!(0.6), goal), "{at:?}");
}

#[test]
fn a_walker_goes_around_the_wall_and_arrives() {
    let mut land = walled();
    let goal = vec2!(30.5, 30.5);
    let id = walker(
        &mut land.world,
        vec2!(5.5, 30.5),
        fx!(0.6),
        Pathfinder { speed: Fx::int(8), ..Pathfinder::default() },
    );
    land.world.pathfinder[id].go_to(goal);
    let mut lowest = Fx::int(100);
    for _ in 0..800 {
        run(&mut land.world, 1);
        lowest = lowest.min(land.world.place[id].position.y);
    }
    let walker = &land.world.pathfinder[id];
    assert!(walker.is_there(), "at {:?}", land.world.place[id].position);
    assert!((land.world.place[id].position - goal).length() < fx!(0.3));
    assert!(lowest < fx!(4.5), "through the door: {lowest:?}");
    assert_eq!(land.world.body[id].velocity, Vec2::ZERO);
}

#[test]
fn a_walker_without_a_way_says_so() {
    let mut walls = BTreeSet::new();
    for at in 10..=16 {
        walls.extend([Cell::new(at, 10), Cell::new(at, 16), Cell::new(10, at), Cell::new(16, at)]);
    }
    let mut land = Land::new(Grid::Square, 30, 30, walls);
    let id = walker(
        &mut land.world,
        vec2!(2.5, 2.5),
        fx!(0.6),
        Pathfinder { speed: Fx::int(10), ..Pathfinder::default() },
    );
    land.world.pathfinder[id].go_to(vec2!(13.5, 13.5));
    run(&mut land.world, 600);
    assert!(land.world.pathfinder[id].is_stuck());
    assert!((land.world.place[id].position - vec2!(13.5, 13.5)).length() < fx!(8));
}

#[test]
fn a_wall_built_in_the_way_is_walked_around() {
    let mut land = Land::new(Grid::Square, 40, 40, BTreeSet::new());
    let id = walker(
        &mut land.world,
        vec2!(2.5, 20.5),
        fx!(0.6),
        Pathfinder { speed: Fx::int(6), ..Pathfinder::default() },
    );
    land.world.pathfinder[id].go_to(vec2!(35.5, 20.5));
    run(&mut land.world, 90);
    for y in 5..36 {
        land.set(Cell::new(20, y), true);
    }
    run(&mut land.world, 900);
    assert!(land.world.pathfinder[id].is_there(), "at {:?}", land.world.place[id].position);
}

/// Two kinds that the same walls stop share what the ways are searched in, and each has to
/// keep its own up to date.
#[test]
fn walkers_of_other_layers_both_walk_around_a_new_wall() {
    let mut land = Land::new(Grid::Square, 40, 40, BTreeSet::new());
    let speed = Fx::int(6);
    let ids = [(vec2!(2.5, 18.5), "red"), (vec2!(2.5, 22.5), "blue")].map(|(at, layer)| {
        let walks = Pathfinder { speed, ..Pathfinder::default() };
        let id = walker(&mut land.world, at, fx!(0.6), walks);
        land.world.collider[id].layers = Layers::from(layer);
        land.world.pathfinder[id].go_to(at + vec2!(33, 0));
        id
    });
    run(&mut land.world, 90);
    for y in 5..36 {
        land.set(Cell::new(20, y), true);
    }
    run(&mut land.world, 900);
    for id in ids {
        let at = land.world.place[id].position;
        assert!(land.world.pathfinder[id].is_there(), "at {at:?}");
    }
}

#[test]
fn many_walkers_arrive_around_one_place() {
    let mut land = walled();
    let mut ids = Vec::new();
    for x in 0..8 {
        for y in 0..6 {
            let at = Vec2::new(Fx::int(2 + x), Fx::int(28 + y));
            let id = walker(
                &mut land.world,
                at,
                fx!(0.6),
                Pathfinder { speed: Fx::int(6), ..Pathfinder::default() },
            );
            land.world.pathfinder[id].go_to(vec2!(32.5, 32.5));
            ids.push(id);
        }
    }
    run(&mut land.world, 1500);
    let there = ids.iter().filter(|id| land.world.pathfinder[**id].is_there()).count();
    assert!(there >= ids.len() - 2, "{there} of {}", ids.len());
    for (first, one) in ids.iter().enumerate() {
        for other in ids.iter().skip(first + 1) {
            let apart =
                (land.world.place[*one].position - land.world.place[*other].position).length();
            assert!(apart > fx!(0.3), "on top of each other: {apart:?}");
        }
    }
}

#[test]
fn a_walker_follows_an_object() {
    let mut land = Land::new(Grid::Square, 30, 30, BTreeSet::new());
    let prey = land.world.objects.add("Prey");
    land.world.place.set(prey, Place::at(vec2!(20, 5)));
    let id = walker(
        &mut land.world,
        vec2!(2, 5),
        fx!(0.6),
        Pathfinder { speed: Fx::int(8), to: Some(prey), ..Pathfinder::default() },
    );
    run(&mut land.world, 240);
    assert!(land.world.pathfinder[id].is_there());
    land.world.place[prey].position = vec2!(10, 20);
    run(&mut land.world, 240);
    assert!(
        (land.world.place[id].position - vec2!(10, 20)).length() < fx!(1),
        "{:?}",
        land.world.place[id].position
    );
}

#[test]
fn walkers_that_pass_walk_through_each_other() {
    let mut land = Land::new(Grid::Square, 30, 30, BTreeSet::new());
    let pass = |speed| Pathfinder { speed, others: Others::Passes, ..Pathfinder::default() };
    let one = walker(&mut land.world, vec2!(5, 5), fx!(0.8), pass(Fx::int(5)));
    let other = walker(&mut land.world, vec2!(15, 5), fx!(0.8), pass(Fx::int(5)));
    land.world.pathfinder[one].go_to(vec2!(15, 5));
    land.world.pathfinder[other].go_to(vec2!(5, 5));
    run(&mut land.world, 180);
    assert!(land.world.pathfinder[one].is_there() && land.world.pathfinder[other].is_there());
    let at = [one, other].map(|id| land.world.place[id].position);
    assert!(
        (at[0] - vec2!(15, 5)).length() < fx!(0.2) && (at[1] - vec2!(5, 5)).length() < fx!(0.2),
        "{at:?}"
    );
}

#[test]
fn a_follower_goes_along_its_track() {
    let mut land = Land::new(Grid::Square, 30, 30, BTreeSet::new());
    let track = land.world.objects.add("Track");
    land.world.place.set(track, Place::at(vec2!(10, 10)));
    let points = lindworm::Path::new([vec2!(0, 0), vec2!(4, 0), vec2!(4, 3)]);
    land.world.track.set(track, Track { points, closed: false });
    let id = land.world.objects.add("Train");
    land.world.place.set(id, Place::default());
    let follower = Follower {
        track: Some(track),
        speed: Fx::int(1),
        end: AtEnd::TurnsBack,
        ..Follower::default()
    };
    land.world.follower.set(id, follower);
    let at = |land: &Land| land.world.place[id].position;
    run(&mut land.world, 1);
    assert_eq!(at(&land), vec2!(10, 10));
    run(&mut land.world, 120);
    assert!((at(&land) - vec2!(12, 10)).length() < fx!(0.05), "{:?}", at(&land));
    run(&mut land.world, 180);
    assert!((at(&land) - vec2!(14, 11)).length() < fx!(0.05), "{:?}", at(&land));
    // Seven units there, and two on the way back.
    run(&mut land.world, 240);
    assert!((at(&land) - vec2!(14, 11)).length() < fx!(0.05), "{:?}", at(&land));
}

/// The same run on one core and on all of them, and after going back.
#[test]
fn walkers_take_the_same_ways_every_time() {
    let run_one = || {
        let mut land = Land::new(Grid::Square, 120, 120, rooms(120, 120, 11));
        let mut random = Rng::new(12, 0);
        let goals: Vec<Vec2> = (0..3)
            .map(|_| {
                let cell = land.free_cell(&mut random);
                land.middle(cell)
            })
            .collect();
        for number in 0..400 {
            let cell = land.free_cell(&mut random);
            let at = land.middle(cell);
            let id = walker(
                &mut land.world,
                at,
                fx!(0.6),
                Pathfinder { speed: Fx::int(5), ..Pathfinder::default() },
            );
            land.world.pathfinder[id].go_to(goals[number % 3]);
        }
        let mut copy = None;
        for tick in 0..200 {
            if tick == 60 {
                copy = Some(land.world.clone());
            }
            run(&mut land.world, 1);
        }
        let mut copy = copy.unwrap();
        run(&mut copy, 140);
        assert_eq!(hash(&copy), hash(&land.world), "after going back");
        hash(&land.world)
    };
    lindworm_crew::use_cores(1);
    let alone = run_one();
    lindworm_crew::use_cores(8);
    let together = run_one();
    assert_eq!(alone, together);
}

/// Ground costs 1, and the swamp from x 3 to 5 costs 4.
fn price(land: &Land, cell: Cell) -> Option<u32> {
    let is_swamp = (3..=5).contains(&cell.x) && cell.y >= 2;
    land.is_free(cell).then_some(if is_swamp { 4 } else { 1 })
}

#[test]
fn a_way_over_cells_takes_the_cheapest_ground() {
    // Ways stay where the map has tiles, so there are some above and below.
    let walls = (2..9).flat_map(|x| [Cell::new(x, 9), Cell::new(x, 0)]).collect();
    let land = Land::new(Grid::Square, 10, 10, walls);
    let (from, to) = (Cell::new(1, 4), Cell::new(7, 4));
    let way = land.world.cell_route(land.map, from, to, |cell| price(&land, cell)).unwrap();
    // Around the swamp is six steps longer and cheaper than through it.
    assert_eq!(way.len(), 12, "{way:?}");
    assert!(way.iter().all(|cell| price(&land, *cell) == Some(1)));
    assert_eq!(way.last(), Some(&to));
    assert_eq!(land.world.cell_route(land.map, from, from, |_| Some(1)), Some(Vec::new()));
    let closed = |cell: Cell| (cell.x != 4).then_some(1);
    assert_eq!(land.world.cell_route(land.map, from, to, closed), None);
}

#[test]
fn the_cells_in_reach_are_those_that_the_points_pay_for() {
    let land = Land::new(Grid::Square, 10, 10, BTreeSet::new());
    let open = land.world.cells_in_reach(land.map, Cell::new(0, 0), 3, |_| Some(1));
    assert_eq!(open.len(), 24, "also where the map has no tiles: {open:?}");
    assert!(open.contains(&(Cell::new(-2, 1), 3)));
    let swamp = land.world.cells_in_reach(land.map, Cell::new(2, 4), 4, |cell| price(&land, cell));
    assert!(swamp.contains(&(Cell::new(3, 4), 4)));
    assert!(swamp.iter().all(|(cell, _)| cell.x < 4), "{swamp:?}");
    let hexagons = Land::new(Grid::HexagonRows, 10, 10, BTreeSet::new());
    let around = hexagons.world.cells_in_reach(hexagons.map, Cell::new(3, 3), 1, |_| Some(1));
    assert_eq!(around.len(), 6);
}

/// A search that would never end is cut at the bound, rather than searching forever and
/// filling the memory: points without end and a cost that lets every cell in.
#[test]
fn a_search_without_end_is_cut_at_the_bound() {
    let land = Land::new(Grid::Square, 10, 10, BTreeSet::new());
    let reached = land.world.cells_in_reach(land.map, Cell::new(0, 0), u32::MAX, |_| Some(1));
    let count = u32::try_from(reached.len()).unwrap_or(u32::MAX);
    assert_eq!(count, MOST_ASKED - 1, "all but the cell it starts in");
    // A way over an open board far larger than the bound gives up and says there is none.
    let far = Cell::new(2000, 2000);
    let way = land.world.cell_route(land.map, Cell::new(0, 0), far, |_| Some(1));
    assert_eq!(way, None);
}

#[test]
fn a_walker_goes_past_corners_without_touching_them() {
    let mut walls = BTreeSet::new();
    for y in 8..22 {
        walls.extend([Cell::new(15, y), Cell::new(16, y)]);
    }
    let mut land = Land::new(Grid::Square, 30, 30, walls);
    let mut ids = Vec::new();
    // Past the two ends of the wall from several places, with sizes up to a whole cell.
    for (number, size) in [fx!(0.6), fx!(0.9)].into_iter().enumerate() {
        let y = Fx::int(10 + 4 * number as i32) + fx!(0.5);
        let walker_settings =
            Pathfinder { speed: Fx::int(6), others: Others::Passes, ..Pathfinder::default() };
        let id = walker(&mut land.world, Vec2::new(fx!(5.5), y), size, walker_settings);
        land.world.pathfinder[id].go_to(Vec2::new(fx!(25.5), Fx::int(30) - y));
        ids.push(id);
    }
    let mut touched = [0; 2];
    for _ in 0..600 {
        run(&mut land.world, 1);
        for (id, count) in ids.iter().zip(&mut touched) {
            // With the wall, and not with each other.
            let wall =
                land.world.touches.of(*id).any(|touch| !land.world.pathfinder.has(touch.other));
            *count += i32::from(wall);
        }
    }
    assert!(ids.iter().all(|id| land.world.pathfinder[*id].is_there()));
    assert_eq!(touched, [0; 2], "ticks in which they touched the wall");
    assert!(ids.iter().all(|id| land.world.body[*id].spin == Fx::ZERO));
}

/// A rule that pushes a walker, such as a hit, shows, and the walker finds back to its
/// speed. Without a body, there is nothing to push.
#[test]
fn a_push_to_the_body_of_a_walker_wears_off() {
    let mut land = Land::new(Grid::Square, 20, 10, BTreeSet::new());
    let world = &mut land.world;
    let id = world.objects.add("Walker");
    world.place.set(id, Place::at(vec2!(5, 5)));
    world.body.set(id, Body { gravity: Fx::ZERO, ..Body::default() });
    let grip = fx!(0.1);
    world.pathfinder.set(id, Pathfinder { grip, ..Pathfinder::default() });
    world.pathfinder[id].go_to(vec2!(15, 5));
    run(&mut land.world, 60);
    let before = land.world.place[id].position.x;
    land.world.body[id].velocity.x -= fx!(20);
    run(&mut land.world, 5);
    assert!(land.world.place[id].position.x < before - fx!(0.5), "thrown back");
    run(&mut land.world, 90);
    let speed = land.world.body[id].velocity.x;
    assert!(speed > fx!(2.9), "on its way again, not {speed:?}");
}

#[test]
fn a_walker_that_stands_stops_again_after_a_push() {
    for grip in [fx!(1), fx!(0.1)] {
        let mut land = Land::new(Grid::Square, 30, 10, BTreeSet::new());
        let walks = Pathfinder { grip, ..Pathfinder::default() };
        let id = walker(&mut land.world, vec2!(5, 5), fx!(0.8), walks);
        run(&mut land.world, 5);
        land.world.body[id].velocity = vec2!(8, 0);
        run(&mut land.world, 120);
        let speed = land.world.body[id].velocity;
        let at = land.world.place[id].position;
        assert_eq!(speed, Vec2::ZERO, "grip {grip:?}, at {at:?}");
        assert!(at.x < fx!(8), "grip {grip:?} slid to {at:?}");
    }
}

#[test]
fn a_walker_that_stands_in_a_side_view_still_falls() {
    let mut land = Land::new(Grid::Square, 30, 30, BTreeSet::new());
    let id = land.world.objects.add("Walker");
    land.world.place.set(id, Place::at(vec2!(5, 20)));
    land.world.body.set(id, Body::default());
    land.world.pathfinder.set(id, Pathfinder::default());
    run(&mut land.world, 60);
    let at = land.world.place[id].position;
    assert!(at.y < fx!(17), "it floats at {at:?}");
}

/// Someone who runs after an object with a body can not get to its middle. Against it, it
/// is as near as it gets, and does not give up.
#[test]
fn a_walker_that_pushes_against_its_goal_does_not_give_up() {
    let mut land = Land::new(Grid::Square, 20, 10, BTreeSet::new());
    let world = &mut land.world;
    let size = vec2!(1.5, 1.5);
    let [walker, goal] = [("Walker", vec2!(5, 5)), ("Goal", vec2!(9, 5))].map(|(name, at)| {
        let id = world.objects.add(name);
        world.place.set(id, Place::at(at));
        let collider = Collider { form: Form::Round, size, ..Collider::default() };
        world.collider.set(id, collider);
        world.body.set(id, Body { gravity: Fx::ZERO, weight: fx!(100), ..Body::default() });
        id
    });
    world.body[walker].weight = Fx::ONE;
    let chases = Pathfinder { to: Some(goal), ..Pathfinder::default() };
    world.pathfinder.set(walker, chases);
    for _ in 0..600 {
        run(&mut land.world, 1);
        // It stands firm, as with its back to a wall.
        land.world.place[goal].position = vec2!(9, 5);
        land.world.body[goal].velocity = Vec2::ZERO;
        assert!(!land.world.pathfinder[walker].is_stuck(), "at {}", land.world.tick);
    }
}

/// Also a small move of the object that it goes to is followed, after it was there.
#[test]
fn a_walker_follows_its_goal_within_a_cell() {
    let mut land = Land::new(Grid::Square, 20, 10, BTreeSet::new());
    let world = &mut land.world;
    let [walker, goal] =
        [("Walker", vec2!(5.5, 5.5)), ("Goal", vec2!(9.2, 5.2))].map(|(name, at)| {
            let id = world.objects.add(name);
            world.place.set(id, Place::at(at));
            id
        });
    world.pathfinder.set(walker, Pathfinder { to: Some(goal), ..Pathfinder::default() });
    run(&mut land.world, 120);
    assert!(land.world.pathfinder[walker].is_there());
    for to in [vec2!(9.8, 5.7), vec2!(9.3, 5.9)] {
        land.world.place[goal].position = to;
        run(&mut land.world, 60);
        let at = land.world.place[walker].position;
        assert!(at.is_within(fx!(0.15), to), "at {at:?}, the goal at {to:?}");
    }
}
/// Three at a gap of one cell, as they were found in the arena.
#[test]
fn walkers_do_not_wedge_each_other_in_a_narrow_gap() {
    let gap = 10;
    let walls: BTreeSet<Cell> = (0..20).filter(|x| *x != gap).map(|x| Cell::new(x, 6)).collect();
    let mut failed = Vec::new();
    for others in [Others::Avoids, Others::Shoves] {
        for shift in -8..=8 {
            for back in [-4, 0, 4] {
                let mut land = Land::new(Grid::Square, 20, 14, walls.clone());
                let middle = land.middle(Cell::new(gap, 6));
                let below = middle.y - Fx::ratio(19, 20);
                let aside = Fx::ratio(shift, 32);
                let starts = [
                    Vec2::new(middle.x - Fx::ratio(7, 16) + aside, below),
                    Vec2::new(middle.x + Fx::ratio(15, 32) + aside, below),
                    Vec2::new(middle.x + Fx::ratio(back, 32), below - Fx::ratio(7, 8)),
                ];
                let goal = land.world.objects.add("Goal");
                let beyond = Vec2::new(middle.x + fx!(6), middle.y + fx!(5));
                land.world.place.set(goal, Place::at(beyond));
                let walks = Pathfinder {
                    to: Some(goal),
                    speed: fx!(6.5),
                    grip: fx!(0.083),
                    others,
                    ..Pathfinder::default()
                };
                let ids = starts.map(|at| walker(&mut land.world, at, fx!(0.9), walks.clone()));
                run(&mut land.world, 900);
                let through =
                    ids.iter().filter(|id| land.world.place[**id].position.y > middle.y).count();
                if through < 3 {
                    failed.push((others, shift, back, through));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{} of 102 wedged: {failed:?}", failed.len());
}

#[test]
fn two_who_meet_in_a_narrow_corridor_both_get_through() {
    let walls = (5..15).flat_map(|x| [Cell::new(x, 5), Cell::new(x, 7)]).collect();
    for others in [Others::Avoids, Others::Shoves] {
        let mut land = Land::new(Grid::Square, 20, 14, BTreeSet::clone(&walls));
        let [left, right] = [2, 17].map(|x| land.middle(Cell::new(x, 6)));
        let walks = Pathfinder { speed: Fx::int(5), others, ..Pathfinder::default() };
        let one = walker(&mut land.world, left, fx!(0.9), walks.clone());
        let other = walker(&mut land.world, right, fx!(0.9), walks);
        land.world.pathfinder[one].go_to(right);
        land.world.pathfinder[other].go_to(left);
        // Who shoves may be pushed on by the other one afterwards.
        let mut got_there = [false; 2];
        for _ in 0..1800 {
            run(&mut land.world, 1);
            for (got, (id, goal)) in got_there.iter_mut().zip([(one, right), (other, left)]) {
                *got |= land.world.place[id].position.is_within(Fx::ONE, goal);
            }
        }
        let at = [one, other].map(|id| land.world.place[id].position);
        assert_eq!(got_there, [true; 2], "{others:?}: {at:?}");
    }
}

#[test]
fn one_who_stands_in_a_gap_makes_way() {
    // The heavy one can not be pushed, so it has to step aside by itself.
    for weight in [1, 10_000] {
        let walls = (0..20).filter(|x| *x != 10).map(|x| Cell::new(x, 6)).collect();
        let mut land = Land::new(Grid::Square, 20, 14, walls);
        let middle = land.middle(Cell::new(10, 6));
        let walks = Pathfinder { speed: Fx::int(5), ..Pathfinder::default() };
        let stands = walker(&mut land.world, middle, fx!(0.9), walks.clone());
        land.world.body[stands].weight = Fx::int(weight);
        let [from, to] = [2, 11].map(|y| land.middle(Cell::new(10, y)));
        let passes = walker(&mut land.world, from, fx!(0.9), walks);
        land.world.pathfinder[passes].go_to(to);
        run(&mut land.world, 900);
        let at = land.world.place[passes].position;
        let other = land.world.place[stands].position;
        assert!(
            land.world.pathfinder[passes].is_there(),
            "{weight}: at {at:?}, the other {other:?}"
        );
    }
}

#[test]
fn many_walkers_beside_a_closed_off_corner_find_their_way() {
    // A pocket that nothing leads into, over the border of two chunks of the search.
    let mut walls = BTreeSet::new();
    for at in 29..=35 {
        walls.extend([Cell::new(at, 9), Cell::new(at, 15)]);
    }
    for at in 9..=15 {
        walls.extend([Cell::new(29, at), Cell::new(35, at)]);
    }
    let mut land = Land::new(Grid::Square, 64, 32, walls);
    let starts: Vec<Vec2> = (0..20).map(|x| Vec2::new(Fx::int(x) + fx!(2.5), fx!(2.5))).collect();
    let ids: Vec<EntityId> = starts
        .iter()
        .map(|start| {
            let pathfinder = Pathfinder { speed: Fx::int(8), ..Pathfinder::default() };
            let id = walker(&mut land.world, *start, fx!(0.6), pathfinder);
            land.world.pathfinder[id].go_to(vec2!(60.5, 25.5));
            id
        })
        .collect();
    run(&mut land.world, 30);
    for (id, start) in ids.iter().zip(starts) {
        assert!(!land.world.pathfinder[*id].is_stuck());
        assert!((land.world.place[*id].position - start).length() > Fx::ONE);
    }
}

#[test]
fn something_built_in_the_way_of_a_very_long_walk_is_walked_around() {
    let mut land = Land::new(Grid::Square, 30, 30, BTreeSet::new());
    let pathfinder = Pathfinder { speed: Fx::int(8), ..Pathfinder::default() };
    let id = walker(&mut land.world, vec2!(2.5, 2.5), fx!(0.6), pathfinder);
    // Open land all the way, so that it sets off straight there.
    land.world.pathfinder[id].go_to(vec2!(20000.5, 20000.5));
    run(&mut land.world, 10);
    for y in 10..15 {
        for x in 10..15 {
            land.set(Cell::new(x, y), true);
        }
    }
    run(&mut land.world, 400);
    let at = land.world.place[id].position;
    assert!(at.x > Fx::int(25) && at.y > Fx::int(25), "it went on: {at:?}");
}

#[test]
fn a_unit_that_stops_being_a_walker_is_a_wall() {
    let mut land = walled();
    // It stands in the only door.
    let id = walker(&mut land.world, vec2!(20.5, 3.0), fx!(1.8), Pathfinder::default());
    land.world.body.remove(id);
    let way = |world: &mut World| world.route(vec2!(5.5, 20.5), vec2!(35.5, 20.5), fx!(0.5)).end;
    assert_eq!(way(&mut land.world), RouteEnd::Goal);
    land.world.pathfinder.remove(id);
    assert_eq!(way(&mut land.world), RouteEnd::NoWay);
    land.world.pathfinder.set(id, Pathfinder::default());
    assert_eq!(way(&mut land.world), RouteEnd::Goal);
}

#[test]
fn a_wall_on_a_map_with_large_cells_is_all_of_its_cell() {
    let mut land = Land::new(Grid::Square, 40, 40, BTreeSet::from([Cell::new(0, 0)]));
    let large = land.world.objects.add("Large");
    // The first cell goes from 30 to 40, over the border of two chunks of the search.
    land.world.place.set(large, Place::at(vec2!(30, 0)));
    let tiles = Tiles { picture: "land.png".into(), size: vec2!(10, 10), ..Tiles::default() };
    land.world.tiles.set(large, tiles);
    let start = vec2!(2.5, 80.5);
    let points = [vec2!(30.5, 5), vec2!(31, 9), vec2!(36, 5), vec2!(39, 1)];
    for point in points {
        assert_eq!(land.world.route(start, point, fx!(0.5)).end, RouteEnd::Goal);
    }
    // Painted while the game goes on.
    land.world.tiles[large].cells.set(Cell::new(0, 0), Some(Tile::new(0)));
    for point in points {
        let end = land.world.route(start, point, fx!(0.5)).end;
        assert_ne!(end, RouteEnd::Goal, "{point:?} is in the wall");
    }
}
