//! The world goes on for about a billion units in every direction, and everything works near
//! its end exactly as it does in the middle.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, Cell, EntityId, Fx, Game, Grid, Pad, Place, Project, Scene, Sheet, Tick, Tile, TileForm,
    Tiles, Vec2, fx, vec2,
};

lindworm::project! {
    components {}
    systems {
        lindworm::physics,
    }
}

/// A turned floor, a lift with a platform, a seesaw, a chain, a form with dents, and bodies that
/// fall on all of them. One of them is fast.
const SCENE: &str = "lindworm-scene 1

object 00000001 Floor
  place
    position 0 -4
    angle 3
  collider
    size 30 1

object 00000002 Lift
  place
    position -4 0
  collider
    size 4 0.5
    one_way true
  tween
    move_by 6 3
    plays BackAndForth
    seconds 1.5

object 00000003 Seesaw
  place
    position 4 -1
  collider
    size 6 0.4
  body
  hinge
    spring 0.5

object 00000004 Swing
  place
    position -3 6
  collider
    size 0.5 3
  body
    spin 200
  hinge
    at 0 1.5

object 00000005 Weight
  in 00000004
  place
    position 0 -2
  collider
    form Round
  body
    weight 5
  hinge
    to 00000004
    at 0 0.5

object 00000006 Rock
  place
    position 5 3
    angle 20
  collider
    form Free
    points -1 -1, 1 -1, 1 1, 0 0, -1 1
  body
    weight 3

object 00000007 Ball
  place
    position 2 2
  collider
    form Round
  body
    bounce 0.8

object 00000008 Bullet
  place
    position -8 -1
  collider
    size 0.3 0.3
    form Hexagon
  body
    velocity 60 -8

object 00000009 Box
  place
    position -4 2
  collider
  body
";

/// The scene, further to the right and further up. Its map has some walls and a slope.
fn world(grid: Grid, further: Vec2, cells: impl Fn(&World, EntityId) -> [i32; 2]) -> World {
    let mut scene = Scene::parse(SCENE).unwrap();
    let forms = [(0, TileForm::named("full").unwrap()), (1, TileForm::named("bottom").unwrap())];
    let sheet = Sheet {
        columns: 8,
        rows: 8,
        forms: forms.into_iter().collect(),
        grid,
        ..Sheet::new("land.png")
    };
    scene.sheets.push(sheet);
    let (mut world, issues) = World::load(0, &scene);
    assert_eq!(issues, []);
    let outermost: Vec<EntityId> =
        world.objects.iter().filter(|(_, it)| it.parent.is_none()).map(|(id, _)| id).collect();
    for id in outermost {
        world.place[id].position += further;
    }
    let map = world.objects.add("Map");
    world.tiles.set(map, Tiles { picture: "land.png".into(), ..Tiles::default() });
    world.place.set(map, Place::default());
    let [right, up] = cells(&world, map);
    // What the cells do not reach by themselves, their object does.
    let own =
        world.cell_center(map, Cell::new(right, up)) - world.cell_center(map, Cell::new(0, 0));
    world.place[map].position = further - own;
    for x in -9..9 {
        for y in [-3, -2, 7] {
            let tile = if (x + y) % 5 == 0 { None } else { Some(Tile::new((x & 1) * (y & 1))) };
            world.tiles[map].cells.set(Cell::new(right + x, up + y), tile);
        }
    }
    world
}

/// Everything that rules can see, as if the scene were in the middle.
type Seen =
    (Vec<(Vec2, Angle, Option<(Vec2, Fx)>)>, Vec<EntityId>, Vec<(EntityId, Vec2, Vec2, Fx)>);

fn seen(world: &World, further: Vec2) -> Seen {
    let of = |id: EntityId, place: &Place| {
        let position = match world.objects.get(id).unwrap().parent {
            None => place.position - further,
            Some(_) => place.position,
        };
        (position, place.angle, world.body.get(id).map(|body| (body.velocity, body.spin)))
    };
    // The map is where its cells are not.
    let places = world.place.iter().filter(|(id, _)| !world.tiles.has(*id));
    let places = places.map(|(id, place)| of(id, place)).collect();
    let near = world.near(further + vec2!(1, 0), fx!(4));
    let line = world.on_line(further + vec2!(-9, 7), further + vec2!(9, -6));
    let line = line.iter().map(|hit| (hit.object, hit.at - further, hit.away, hit.distance));
    (places, near, line.collect())
}

fn compare(grid: Grid, further: Vec2, cells: impl Fn(&World, EntityId) -> [i32; 2]) {
    let mut middle = world(grid, Vec2::ZERO, |_, _| [0, 0]);
    let mut far = world(grid, further, cells);
    for number in 0..240 {
        assert_eq!(seen(&middle, Vec2::ZERO), seen(&far, further), "{grid:?} {further:?} {number}");
        for world in [&mut middle, &mut far] {
            for system in World::SYSTEMS {
                (system.run)(world, &Tick { number, inputs: &[Pad::default()] });
            }
        }
    }
}

const ENDS: [Vec2; 3] =
    [vec2!(999999000, 999999000), vec2!(-999999000, 123456789), vec2!(40000, -70000)];

#[test]
fn everything_moves_far_away_as_it_does_in_the_middle() {
    for grid in Grid::ALL {
        for further in ENDS {
            compare(grid, further, |_, _| [0, 0]);
        }
    }
}

/// The same with a map in the middle that reaches so far. Its cells are moved by whole chunks,
/// because where these begin decides which of two tiles comes first.
#[test]
fn cells_far_away_are_as_solid_as_others() {
    for grid in Grid::ALL {
        for cells in [[499_999_904, -499_999_904], [-70_000, 70_000]] {
            let further = |world: &World, map| {
                let [right, up] = cells;
                world.cell_center(map, Cell::new(right, up))
                    - world.cell_center(map, Cell::new(0, 0))
            };
            let plain = world(grid, Vec2::ZERO, |_, _| [0, 0]);
            let map = plain.tiles.iter().next().unwrap().0;
            compare(grid, further(&plain, map), |_, _| cells);
        }
    }
}
