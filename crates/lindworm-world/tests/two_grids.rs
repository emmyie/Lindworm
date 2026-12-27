//! A level with maps of two kinds of grid: a world of diamonds, and a mine seen from the side
//! next to it. Walkers on each find their ways on its own grid.

extern crate lindworm_world as lindworm;

use lindworm::{Body, Collider, EntityId, Form, Game, Others, Pad, Pathfinder, Place, Scene, Tick};
use lindworm::{Cell, Fx, Grid, Sheet, Tile, TileForm, Tiles, Vec2, fx, vec2};

lindworm::project! {
    components {}
    systems { lindworm::physics }
}

/// Where the lower left corner of the mine is.
const MINE: Vec2 = vec2!(300, -100);
const SIZE: Fx = Fx::ratio(3, 5);

/// A world with a picture of squares and one of diamonds, and no maps yet.
fn empty() -> World {
    let forms = |grid, picture: &str| {
        let forms = [(0, TileForm::FULL)].into_iter().collect();
        Sheet { forms, grid, ..Sheet::new(picture) }
    };
    let sheets = vec![forms(Grid::Square, "rock.png"), forms(Grid::Isometric, "snow.png")];
    World::load(0, &Scene { sheets, ..Scene::default() }).0
}

fn add_map(world: &mut World, picture: &str, at: Vec2, size: Vec2, walls: &[Cell]) -> EntityId {
    let map = world.objects.add("Map");
    world.place.set(map, Place::at(at));
    let mut tiles = Tiles { picture: picture.into(), size, ..Tiles::default() };
    for cell in walls {
        tiles.cells.set(*cell, Some(Tile::new(0)));
    }
    world.tiles.set(map, tiles);
    map
}

/// Diamonds with a floor everywhere that is walked on, and a wall across it.
fn add_snow(world: &mut World) -> EntityId {
    let mut walls: Vec<Cell> = (-6..14).map(|y| Cell::new(8, y)).collect();
    // The corners, so that the whole world is as large as the box around its tiles.
    walls.extend([Cell::new(-8, -8), Cell::new(20, 20)]);
    add_map(world, "snow.png", Vec2::ZERO, vec2!(1, 0.5), &walls)
}

/// A floor, and a ledge of this height on its right.
fn add_mine(world: &mut World, high: i32) -> EntityId {
    let mut walls: Vec<Cell> = (0..16).map(|x| Cell::new(x, 0)).collect();
    walls.extend((9..16).flat_map(|x| (1..=high).map(move |y| Cell::new(x, y))));
    walls.push(Cell::new(0, 8));
    add_map(world, "rock.png", MINE, vec2!(1, 1), &walls)
}

fn add_walker(world: &mut World, at: Vec2, jump: Fx, gravity: Fx) -> EntityId {
    let id = world.objects.add("Walker");
    world.place.set(id, Place::at(at));
    let size = Vec2::new(SIZE, SIZE);
    world.collider.set(id, Collider { form: Form::Box, size, ..Collider::default() });
    world.body.set(id, Body { gravity, upright: true, ..Body::default() });
    let others = Others::Passes;
    let walker = Pathfinder { speed: Fx::int(4), jump, others, ..Pathfinder::default() };
    world.pathfinder.set(id, walker);
    id
}

/// Where a miner stands in a column of the mine, on top of so many cells.
fn in_the_mine(column: i32, on: i32) -> Vec2 {
    MINE + Vec2::new(Fx::int(column) + fx!(0.5), Fx::int(on) + SIZE * fx!(0.5))
}

fn run(world: &mut World, ticks: u32) {
    for number in world.tick..world.tick + ticks {
        for system in World::SYSTEMS {
            (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
        }
    }
}

#[test]
fn a_miner_jumps_and_a_walker_on_diamonds_goes_around_in_the_same_level() {
    let mut world = empty();
    let snow = add_snow(&mut world);
    add_mine(&mut world, 2);
    let [from, goal] =
        [Cell::new(4, 4), Cell::new(12, 4)].map(|cell| world.cell_center(snow, cell));
    let soldier = add_walker(&mut world, from, Fx::ZERO, Fx::ZERO);
    let miner = add_walker(&mut world, in_the_mine(2, 1), fx!(3), fx!(20));
    world.pathfinder[soldier].go_to(goal);
    world.pathfinder[miner].go_to(in_the_mine(12, 3));

    for _ in 0..900 {
        run(&mut world, 1);
        let cell = world.cell_at(snow, world.place[soldier].position);
        assert!(world.tiles[snow].cells.get(cell).is_none(), "through the wall at {cell:?}");
    }

    let at = world.place[miner].position;
    assert!(world.pathfinder[miner].is_there(), "the miner is at {at:?}");
    assert!(at.is_within(fx!(0.7), in_the_mine(12, 3)), "the miner is at {at:?}");
    let at = world.place[soldier].position;
    assert!(world.pathfinder[soldier].is_there(), "the soldier is at {at:?}");
    assert!(at.is_within(fx!(0.7), goal), "the soldier is at {at:?}");
}

#[test]
fn a_change_in_the_mine_changes_the_ways_there() {
    let mut world = empty();
    add_snow(&mut world);
    let mine = add_mine(&mut world, 4);
    let miner = add_walker(&mut world, in_the_mine(2, 1), fx!(2), fx!(20));
    world.pathfinder[miner].go_to(in_the_mine(12, 5));
    run(&mut world, 600);
    assert!(world.pathfinder[miner].is_stuck(), "a ledge of 4 is too high for a jump of 2");

    // Two steps up to it, where the miner stands now.
    world.place[miner].position = in_the_mine(2, 1);
    for (column, high) in [(5, 1), (6, 1), (7, 1), (7, 2), (8, 1), (8, 2), (8, 3)] {
        world.set_tile(mine, Cell::new(column, high), 0);
    }
    world.pathfinder[miner].rest();
    run(&mut world, 1);
    world.pathfinder[miner].go_to(in_the_mine(12, 5));
    run(&mut world, 900);

    let at = world.place[miner].position;
    assert!(world.pathfinder[miner].is_there(), "the miner is at {at:?}");
}

#[test]
fn a_jumper_needs_no_map_of_squares_in_a_world_of_diamonds() {
    let mut world = empty();
    add_snow(&mut world);
    for (name, at, size) in [
        ("Floor", MINE + vec2!(8, 0.5), vec2!(16, 1)),
        ("Ledge", MINE + vec2!(12.5, 2), vec2!(7, 2)),
    ] {
        let block = world.objects.add(name);
        world.place.set(block, Place::at(at));
        world.collider.set(block, Collider { size, ..Collider::default() });
    }
    let miner = add_walker(&mut world, in_the_mine(2, 1), fx!(3), fx!(20));
    world.pathfinder[miner].go_to(in_the_mine(12, 3));
    run(&mut world, 900);
    let at = world.place[miner].position;
    assert!(world.pathfinder[miner].is_there(), "the miner is at {at:?}");
    assert!(at.is_within(fx!(0.7), in_the_mine(12, 3)), "the miner is at {at:?}");
}
