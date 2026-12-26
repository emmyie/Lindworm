//! Maps whose cells are hexagons or diamonds, and what moves over them.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Body, Cell, Collider, EntityId, Form, Fx, Game, Grid, Pad, Place, Project, Scene, Sheet,
    Tick, Tile, TileForm, Tiles, Vec2, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
}

/// A world with a map whose cells are all solid. Every form is one tile.
fn world(grid: Grid, size: Vec2, cells: impl Iterator<Item = Cell>) -> (World, EntityId) {
    let forms = (0..).zip(TileForm::all()).collect();
    let sheet = Sheet { grid, columns: 8, rows: 8, forms, ..Sheet::new("land.png") };
    let (mut world, _) = World::load(0, &Scene { sheets: vec![sheet], ..Scene::default() });
    let map = world.objects.add("Map");
    world.place.set(map, Place::default());
    let mut tiles =
        Tiles { picture: "land.png".into(), size, friction: Fx::ZERO, ..Tiles::default() };
    cells.for_each(|cell| tiles.cells.set(cell, Some(Tile::new(0))));
    world.tiles.set(map, tiles);
    (world, map)
}

fn area(low: [i32; 2], high: [i32; 2]) -> impl Iterator<Item = Cell> {
    (low[1]..=high[1]).flat_map(move |y| (low[0]..=high[0]).map(move |x| Cell::new(x, y)))
}

fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        let number = world.tick;
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

fn loose(world: &mut World, position: Vec2, form: Form, size: Vec2) -> EntityId {
    let id = world.objects.add("Loose");
    world.place.set(id, Place::at(position));
    world.collider.set(id, Collider { form, size, friction: Fx::ZERO, ..Collider::default() });
    world.body.set(id, Body::default());
    id
}

#[track_caller]
fn assert_close(value: Vec2, expected: Vec2, by: Fx) {
    let far = value - expected;
    assert!(far.x.abs() <= by && far.y.abs() <= by, "{value:?} should be close to {expected:?}");
}

/// Hexagons with sides of the same length.
const POINTED: Vec2 = Vec2::new(Fx::ONE, Fx::ratio(11547, 10000));
const FLAT: Vec2 = Vec2::new(Fx::ratio(11547, 10000), Fx::ONE);

fn size_of(grid: Grid) -> Vec2 {
    match grid {
        Grid::Square => vec2!(1, 1),
        Grid::HexagonRows => POINTED,
        Grid::HexagonColumns => FLAT,
        Grid::Isometric | Grid::IsometricRows => vec2!(2, 1),
    }
}

#[test]
fn rules_find_the_cells_of_every_grid() {
    for grid in Grid::ALL {
        let (mut world, map) = world(grid, size_of(grid), area([-3, -3], [3, 3]));
        world.place[map] =
            Place { position: vec2!(3, -2), angle: Angle::degrees(30), scale: vec2!(2, 0.5) };
        for cell in area([-9, -9], [9, 9]) {
            let center = world.cell_center(map, cell);
            assert_eq!(world.cell_at(map, center), cell, "{grid:?}");
            let beside = world.cells_beside(map, cell);
            assert_eq!(beside.len(), if grid.is_hexagon() { 6 } else { 4 });
            assert!(beside.iter().all(|other| world.cell_distance(map, cell, *other) == 1));
        }
        world.tiles[map].size = Vec2::ZERO;
        assert_eq!(world.cell_at(map, vec2!(9, 9)), Cell::new(0, 0), "nothing to divide by");
    }
}

#[test]
fn the_first_cells_are_where_the_manual_says() {
    let center = |grid: Grid, size: Vec2, x: i32, y: i32| {
        let (world, map) = world(grid, size, area([0, 0], [0, 0]));
        world.cell_center(map, Cell::new(x, y))
    };
    let isometric = |x, y| center(Grid::Isometric, vec2!(2, 1), x, y);
    assert_eq!(isometric(0, 0), vec2!(1, 0));
    assert_eq!(isometric(1, 0), vec2!(2, -0.5), "to the right and down");
    assert_eq!(isometric(0, 1), vec2!(2, 0.5), "to the right and up");
    let staggered = |x, y| center(Grid::IsometricRows, vec2!(2, 1), x, y);
    assert_eq!([staggered(0, 0), staggered(1, 0)], [vec2!(1, 0.5), vec2!(3, 0.5)]);
    assert_eq!([staggered(0, 1), staggered(0, 2)], [vec2!(2, 1), vec2!(1, 1.5)]);
    let rows = |x, y| center(Grid::HexagonRows, vec2!(1, 1), x, y);
    assert_eq!([rows(0, 0), rows(0, 1)], [vec2!(0.5, 0.5), vec2!(1, 1.25)]);
    let columns = |x, y| center(Grid::HexagonColumns, vec2!(1, 1), x, y);
    assert_eq!([columns(0, 0), columns(1, 0)], [vec2!(0.5, 0.5), vec2!(1.25, 1)]);
}

/// Whatever falls into it stays inside, also what is fast, small or turned.
#[test]
fn a_box_of_any_cells_holds_everything() {
    const WIDTH: Fx = Fx::int(24);
    let forms = [Form::Box, Form::Round, Form::Capsule, Form::Triangle, Form::Hexagon];
    for grid in Grid::ALL {
        let size = size_of(grid);
        let is_wall = |cell: &Cell| {
            let middle = grid.middle(*cell).map(|at| Fx::ratio(at as i32, 4));
            let (x, y) = (middle[0] * size.x, middle[1] * size.y);
            let is_beside = !(Fx::ZERO..WIDTH).contains(&x);
            (fx!(-3)..WIDTH + fx!(3)).contains(&x)
                && (fx!(-3)..fx!(20)).contains(&y)
                && (y < Fx::ZERO || is_beside)
        };
        let (mut world, _) = world(grid, size, area([-50, -50], [50, 50]).filter(is_wall));
        let mut things = Vec::new();
        for (form, place) in forms.iter().cycle().zip(0..15) {
            let at = Vec2::new(fx!(3) + fx!(1.2) * Fx::int(place), fx!(5));
            let small = if place % 2 == 0 { fx!(0.3) } else { fx!(0.8) };
            let id = loose(&mut world, at, *form, Vec2::new(small, small));
            world.place[id].angle = Angle::degrees(place * 23);
            world.body[id].velocity = Vec2::new(Fx::int(5 * place - 35), Fx::int(-9 * place));
            things.push(id);
        }
        run(&mut world, 240);
        for id in things {
            let at = world.place[id].position;
            // The dents between two cells are less deep than one.
            let is_inside = (-size.x..WIDTH + size.x).contains(&at.x) && at.y > -size.y;
            assert!(is_inside, "{grid:?} {at:?} {:?}", world.collider[id].form);
        }
    }
}

/// The flat tops of hexagons in columns, and a slope of diamonds.
#[test]
fn things_lie_and_slide_on_the_sides_of_cells() {
    let (mut hexagons, map) = world(Grid::HexagonColumns, FLAT, area([0, 0], [4, 0]));
    let middle = hexagons.cell_center(map, Cell::new(2, 0));
    let id = loose(&mut hexagons, middle + vec2!(0, 1), Form::Box, vec2!(0.4, 0.4));
    run(&mut hexagons, 120);
    assert_close(hexagons.place[id].position, middle + vec2!(0, 0.7), fx!(0.01));

    // Along `x`, a row of diamonds has one straight side that goes down.
    let (mut diamonds, map) = world(Grid::Isometric, vec2!(2, 1), area([0, 0], [40, 0]));
    let start = diamonds.cell_center(map, Cell::new(3, 0));
    let id = loose(&mut diamonds, start + vec2!(0.2, 0.8), Form::Round, vec2!(0.4, 0.4));
    let mut last = diamonds.place[id].position;
    run(&mut diamonds, 40);
    for tick in 0..60 {
        let speed = diamonds.body[id].velocity;
        // Nothing holds it up where two of them meet.
        assert!((speed.y * fx!(2) + speed.x).abs() < fx!(0.05), "{tick}: {speed:?}");
        let now = diamonds.place[id].position;
        assert!(now.x > last.x, "{tick}: {now:?}");
        last = now;
        run(&mut diamonds, 1);
    }
}

/// Walls seen from above, that something is pushed along.
#[test]
fn walls_of_diamonds_can_be_followed() {
    for grid in [Grid::Isometric, Grid::IsometricRows] {
        let wall: Vec<Cell> = (0..60).map(|at| grid.beside(Cell::default(), [at, 0])).collect();
        for form in [Form::Box, Form::Round] {
            let (mut world, map) = world(grid, vec2!(2, 1), wall.iter().copied());
            let start = world.cell_center(map, wall[2]) + vec2!(0.35, 0.7);
            let id = loose(&mut world, start, form, vec2!(0.5, 0.5));
            // It lies with a side along the wall.
            world.place[id].angle = vec2!(2, -1).angle();
            world.body[id] = Body { gravity: Fx::ZERO, upright: true, ..Body::default() };
            let along = vec2!(2, -1).normalized_or(Vec2::ZERO);
            let mut places = Vec::new();
            for _ in 0..300 {
                world.body[id].velocity = along * fx!(6) + vec2!(-1, -2);
                run(&mut world, 1);
                places.push(world.place[id].position);
            }
            let way = places[299] - places[59];
            assert_close(way, along * fx!(24), fx!(0.02));
        }
    }
}

/// What a line hits, compared with going through all cells.
#[test]
#[expect(clippy::float_arithmetic, clippy::disallowed_types, reason = "to compare with")]
fn a_line_ends_at_the_first_cell_in_its_way() {
    let mut random = lindworm::Rng::new(8, 0);
    for grid in Grid::ALL {
        let size = size_of(grid);
        let mut hits = 0;
        for round in 0..150 {
            let cells: Vec<Cell> =
                area([-12, -12], [12, 12]).filter(|_| random.below(12) == 0).collect();
            let (mut world, map) = world(grid, size, cells.iter().copied());
            world.place[map].position = vec2!(1, 2);
            let mut at = || Fx::ratio(random.below(4000) as i32 - 2000, 100);
            let (from, to) = (Vec2::new(at(), at()), Vec2::new(at(), at()));
            let found = world.on_line(from, to);
            let nearest = cells.iter().filter_map(|cell| {
                let center = float(world.cell_center(map, *cell));
                let corners = grid.sides().iter().map(|([x, y], _)| {
                    let [width, height] = float(size);
                    [
                        center[0] + f64::from(*x) / 4.0 * width,
                        center[1] + f64::from(*y) / 4.0 * height,
                    ]
                });
                let corners: Vec<_> = corners.collect();
                Some((enters(&corners, float(from), float(to))?, *cell))
            });
            let nearest = nearest.min_by(|a, b| a.0.total_cmp(&b.0));
            // Whether it only just touches a corner is decided by the last digits.
            let Some((distance, cell)) = nearest else {
                assert!(found.is_empty(), "{grid:?} {round} {found:?}");
                continue;
            };
            let hit = found.first().unwrap_or_else(|| panic!("{grid:?} {round} {cell:?}"));
            let own = f64::from(hit.distance.raw()) / 65536.0;
            assert!((own - distance).abs() < 0.01, "{grid:?} {round}: {own} and {distance}");
            hits += 1;
        }
        assert!(hits > 50, "{grid:?}: {hits}");
    }
}

#[expect(clippy::float_arithmetic, clippy::disallowed_types, reason = "to compare with")]
fn float(at: Vec2) -> [f64; 2] {
    [at.x, at.y].map(|at| f64::from(at.raw()) / 65536.0)
}

/// How far it is to where a line gets into a form that goes around counterclockwise.
#[expect(clippy::float_arithmetic, clippy::disallowed_types, reason = "to compare with")]
fn enters(corners: &[[f64; 2]], from: [f64; 2], to: [f64; 2]) -> Option<f64> {
    let way = [to[0] - from[0], to[1] - from[1]];
    let length = way[0].hypot(way[1]);
    let (mut first, mut last) = (0.0_f64, 1.0_f64);
    for (start, end) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        let outward = [end[1] - start[1], start[0] - end[0]];
        let height = (from[0] - start[0]) * outward[0] + (from[1] - start[1]) * outward[1];
        let speed = way[0] * outward[0] + way[1] * outward[1];
        if speed < 0.0 {
            first = first.max(-height / speed);
        } else if speed > 0.0 {
            last = last.min(-height / speed);
        } else if height > 0.0 {
            return None;
        }
    }
    (first < last).then_some(first * length)
}

/// The hash is the same number on every platform, as this also runs in WebAssembly.
#[test]
fn runs_with_hexagons_and_diamonds_repeat_exactly() {
    let text = "lindworm-scene 1

picture hexagons.png
  columns 4
  grid hexagon-rows
  ground 0 0 32 36
  solid full 0
  solid platform 1

picture diamonds.png
  columns 4
  grid isometric
  solid full 0
  solid bottom-right 1

object 00000001 Honeycomb
  place
  tiles
    picture hexagons.png
    size 1 1.1547
    cells
      -6 1 1*3 .*9 0
      -6 0 0*14
      -5 -1 0*12

object 00000002 Hill
  place
    position -14 -3
    angle 5
  tiles
    picture diamonds.png
    size 2 1
    cells
      0 1 0 1t1 1ft1 0*9
      0 0 0*16

object 00000003 Ball
  place
    position -2 6
  collider
    form Round
  body
    bounce 0.8
    velocity -2 0

object 00000004 Box
  place
    position -9 5
    angle 20
  collider
  body
    weight 3
    velocity 4 0
";
    let scene = Scene::parse(text).unwrap();
    assert_eq!(scene.write(), text);
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    for _ in 0..600 {
        history.push(&[Pad::default()]).unwrap();
    }
    let end = history.at(600);
    assert_eq!(end.hash(), 0x1f7f_82ae_837d_fd2e, "{:#x}", end.hash());
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}
