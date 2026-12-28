//! What is hidden, in front, far away or moving, and the ways that trails and lines take.

extern crate lindworm_world as lindworm;

use std::sync::Arc;

use lindworm::{
    Bend, Button, Camera, Dot, EntityId, Fx, Game, Item, Look, Pad, Particles, Picture, Place,
    Project, Scene, Shape, Swap, Tick, Trail, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_independent, check_rollback};
use lindworm_world::RandomPlayer;

/// Keys move the hero, and Space removes the comet.
fn fly(world: &mut World) {
    let way = world.keys.direction();
    if let Some(hero) = world.objects.find("Hero") {
        world.place[hero].position += way;
    }
    if world.keys.pressed(Button::Space)
        && let Some(comet) = world.objects.find("Comet")
    {
        world.objects.remove(comet);
    }
}

lindworm::project! {
    components {}
    systems { fly }
}

struct Run {
    world: World,
    tick: u32,
}

impl Run {
    fn of(objects: &str) -> Run {
        let scene = Scene::parse(&format!("lindworm-scene 1\n{objects}")).unwrap();
        let (world, issues) = World::load(1, &scene);
        assert_eq!(issues, []);
        Run { world, tick: 0 }
    }

    fn step(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let tick = Tick { number: self.tick, inputs: &[Pad::default()] };
            World::SYSTEMS.iter().for_each(|system| (system.run)(&mut self.world, &tick));
            self.tick += 1;
        }
    }

    fn find(&self, name: &str) -> EntityId {
        self.world.objects.find(name).unwrap()
    }

    fn items(&self) -> Vec<Item> {
        self.world.picture().items
    }

    /// The names of everything that is drawn, from the back to the front.
    fn drawn(&self) -> Vec<String> {
        let name = |item: &Item| self.world.objects.name(item.object).to_owned();
        self.items().iter().map(name).collect()
    }

    fn item(&self, name: &str) -> Item {
        let id = self.find(name);
        self.items().into_iter().find(|item| item.object == id).unwrap()
    }

    /// Where each ribbon goes.
    fn ribbons(&self) -> Vec<Vec<Bend>> {
        let bends = self.items().into_iter().filter_map(|item| match item.look {
            Look::Ribbon(ribbon) => Some(ribbon.bends),
            _ => None,
        });
        bends.collect()
    }
}

/// A box with the lines that are given for its component `drawing`.
fn block(number: u32, name: &str, inside: Option<u32>, at: &str, drawing: &str) -> String {
    let inside = inside.map_or(String::new(), |parent| format!("  in {parent:08}\n"));
    let place = format!("  place\n    position {at}\n");
    format!("\nobject {number:08} {name}\n{inside}{place}  shape\n{drawing}")
}

const BY_HEIGHT: &str = "  drawing\n    by_height true\n";

#[test]
fn what_stays_visible_takes_all_that_is_inside_along() {
    let marked = "  drawing\n    stays_visible true\n";
    let objects = [
        block(1, "Unit", None, "0 0", marked),
        block(2, "Flag", Some(1), "1 0", ""),
        block(3, "Rock", None, "2 0", ""),
    ];
    let run = Run::of(&objects.concat());
    let stays = ["Unit", "Flag", "Rock"].map(|name| run.item(name).stays);
    assert_eq!(stays, [true, true, false]);
}

#[test]
fn what_is_hidden_takes_all_that_is_inside_along() {
    let hidden = "  drawing\n    hidden true\n";
    let mut run = Run::of(
        &[
            block(1, "Tent", None, "0 0", hidden),
            block(2, "Lamp", Some(1), "1 0", ""),
            block(3, "Tree", None, "3 0", ""),
        ]
        .concat(),
    );
    assert_eq!(run.drawn(), ["Tree"]);
    let tent = run.find("Tent");
    run.world.drawing[tent].hidden = false;
    assert_eq!(run.drawn(), ["Tent", "Lamp", "Tree"]);
}

#[test]
fn an_order_lifts_all_that_is_inside() {
    let front = "    order 1\n  drawing\n    order 5\n";
    let run = Run::of(
        &[
            block(1, "Cart", None, "0 0", front),
            block(2, "Wheel", Some(1), "0 0", "    order -2\n"),
            block(3, "Wall", None, "0 0", "    order 2\n"),
            block(4, "Roof", None, "0 0", "    order 6\n"),
        ]
        .concat(),
    );
    assert_eq!(run.drawn(), ["Wall", "Wheel", "Cart", "Roof"]);
}

#[test]
fn whoever_stands_further_down_is_in_front() {
    let foot = format!("{BY_HEIGHT}    foot 3\n");
    let mut run = Run::of(
        &[
            block(1, "Hero", None, "0 1", BY_HEIGHT),
            block(2, "Tree", None, "0 3", &foot),
            // It stays with its trunk, although it is far up, and on top of it.
            block(3, "Crown", Some(2), "0 4", "    order 1\n"),
            block(4, "Rock", None, "0 2", BY_HEIGHT),
            block(5, "Floor", None, "0 -9", ""),
        ]
        .concat(),
    );
    assert_eq!(run.drawn(), ["Floor", "Rock", "Hero", "Tree", "Crown"]);
    let hero = run.find("Hero");
    run.world.place[hero].position.y = fx!(-1);
    assert_eq!(run.drawn(), ["Floor", "Rock", "Tree", "Crown", "Hero"]);
}

#[test]
fn what_is_sorted_by_height_inside_of_something_else_keeps_its_own_order() {
    let run = Run::of(
        &[
            block(1, "Cart", None, "0 0", BY_HEIGHT),
            block(2, "Crown", Some(4), "0 1", "    order 1\n"),
            block(3, "Tree", Some(1), "0 1", BY_HEIGHT),
            block(4, "Bush", Some(1), "0 0", BY_HEIGHT),
            block(5, "Leaf", Some(4), "0 9", ""),
        ]
        .concat(),
    );
    assert_eq!(run.drawn(), ["Cart", "Tree", "Bush", "Leaf", "Crown"]);
}

/// A camera, and a hill in a layer.
fn layer(backdrop: &str) -> Run {
    let camera = "\nobject 00000001 Camera\n  place\n  camera\n";
    let layer = format!("\nobject 00000002 Layer\n  place\n  backdrop\n{backdrop}");
    Run::of(&[camera, &layer, &block(3, "Hill", Some(2), "4 1", "")].concat())
}

#[test]
fn a_layer_goes_by_at_its_own_speed() {
    let mut run = layer("    scroll 0.25 1\n");
    let hill = |run: &Run| run.item("Hill").center;
    assert_eq!(hill(&run), vec2!(4, 1), "where it is in the scene");
    let camera = run.find("Camera");
    run.world.place[camera].position = vec2!(8, 8);
    // The camera went 8 units, and passed 2 of the layer.
    assert_eq!(hill(&run) - vec2!(8, 8), vec2!(2, -7));
    let hill = run.find("Hill");
    let place = run.world.objects.place(&run.world.place, hill);
    assert_eq!(place.position, vec2!(4, 1), "nothing changes for the rules");
}

#[test]
fn a_layer_drifts_and_begins_again() {
    let mut run = layer("    scroll 1 1\n    repeat 6 0\n    drift 3 0\n");
    run.step(60);
    let hill = run.item("Hill");
    assert_eq!((hill.center, hill.repeat), (vec2!(7, 1), vec2!(6, 0)));
    run.step(60);
    // It is as far as one round, which looks the same as none.
    assert_eq!(run.item("Hill").center, vec2!(4, 1));
}

/// Something with a trail that flies one unit to the right in every tick.
fn comet(trail: Trail) -> (Run, EntityId) {
    let mut run = Run::of("");
    let id = run.world.objects.add("Comet");
    run.world.place.set(id, lindworm::Place::default());
    run.world.trail.set(id, trail);
    (run, id)
}

fn fly_on(run: &mut Run, id: EntityId, ticks: u32) {
    for _ in 0..ticks {
        run.world.place[id].position.x += Fx::ONE;
        run.step(1);
    }
}

#[test]
fn a_trail_is_as_long_as_the_way_of_its_life() {
    let (mut run, id) = comet(Trail { life: fx!(0.1), width: fx!(0.5), ..Trail::default() });
    fly_on(&mut run, id, 30);
    let [bends] = &run.ribbons()[..] else { panic!("there is one trail") };
    let places: Vec<i32> = bends.iter().map(|bend| bend.at.x.floor()).collect();
    assert_eq!(places, [24, 25, 26, 27, 28, 29, 30]);
    let (end, start) = (bends[0], bends[6]);
    assert_eq!((start.half, start.part), (fx!(0.25), Fx::ZERO));
    assert_eq!((end.half, end.part), (Fx::ZERO, Fx::ONE));
}

#[test]
fn a_trail_fades_where_something_stands_still_and_after_it_is_gone() {
    let (mut run, id) = comet(Trail { life: fx!(0.1), ..Trail::default() });
    fly_on(&mut run, id, 10);
    let mut still = Run { world: run.world.clone(), tick: run.tick };
    still.step(5);
    let length = |run: &Run| {
        let ribbons = run.ribbons();
        ribbons.first().map_or(Fx::ZERO, |bends| bends[bends.len() - 1].at.x - bends[0].at.x)
    };
    assert_eq!((length(&run), length(&still)), (fx!(6), fx!(1)));
    run.world.objects.remove(id);
    run.step(3);
    assert_eq!(length(&run), fx!(3), "it goes on without its object");
    run.step(10);
    assert_eq!(run.ribbons().len(), 0);
}

#[test]
fn a_trail_that_was_cleared_begins_where_the_object_is_now() {
    let (mut run, id) = comet(Trail::default());
    fly_on(&mut run, id, 5);
    run.world.trail[id].clear();
    run.world.place[id].position = vec2!(100, 0);
    run.step(1);
    fly_on(&mut run, id, 1);
    let [bends] = &run.ribbons()[..] else { panic!("there is one trail") };
    assert_eq!(bends[0].at, vec2!(100, 0));
}

#[test]
fn a_trail_that_is_on_again_begins_another_piece() {
    let (mut run, id) = comet(Trail::default());
    fly_on(&mut run, id, 3);
    run.world.trail[id].on = false;
    fly_on(&mut run, id, 4);
    run.world.trail[id].on = true;
    // It also begins where it stands still.
    run.step(3);
    fly_on(&mut run, id, 2);
    let [bends] = &run.ribbons()[..] else { panic!("there is one trail") };
    let bends: Vec<_> = bends.iter().map(|bend| (bend.at.x.floor(), bend.starts)).collect();
    let (on, starts) = (false, true);
    let expected = [(1, starts), (2, on), (3, on), (7, starts), (7, on), (8, on), (9, on)];
    assert_eq!(bends, expected);
}

fn ways(run: &Run) -> Vec<Vec<Vec2>> {
    let ways = run.ribbons().into_iter();
    ways.map(|bends| bends.into_iter().map(|bend| bend.at).collect()).collect()
}

#[test]
fn a_line_goes_through_its_points() {
    let line = |more: &str| {
        let place = "  place\n    position 1 1\n    angle 90\n";
        let points = "  line\n    points 0 0, 2 0, 2 1\n";
        Run::of(&format!("\nobject 00000001 Path\n{place}{points}{more}"))
    };
    let open = [vec2!(1, 1), vec2!(1, 3), vec2!(0, 3)];
    assert_eq!(ways(&line("")), [open.to_vec()]);
    let closed = [&open[..], &[vec2!(1, 1)]].concat();
    assert_eq!(ways(&line("    closed true\n")), [closed]);
}

#[test]
fn a_line_follows_the_object_that_it_goes_to() {
    let mut run = Run::of(
        &[
            "\nobject 00000001 Winch\n  place\n  line\n    to 00000002\n",
            &block(2, "Hook", None, "3 -4", ""),
        ]
        .concat(),
    );
    assert_eq!(ways(&run), [[vec2!(0, 0), vec2!(3, -4)]]);
    let hook = run.find("Hook");
    run.world.place[hook].position = vec2!(5, 5);
    assert_eq!(ways(&run), [[vec2!(0, 0), vec2!(5, 5)]]);
    run.world.objects.remove(hook);
    run.step(1);
    assert_eq!(ways(&run), [[]; 0], "a rope to nothing is not there");
}

const WATER: &str = "
object 00000001 Lake
  place
  tiles
    picture water.png
    cells 0 0 0

picture water.png
  columns 8
  rows 4
  moving 0-1 frames 4 step 8 speed 6
";

#[test]
fn moving_tiles_show_their_frames_in_turn() {
    let mut run = Run::of(WATER);
    let mut shown = Vec::new();
    for _ in 0..5 {
        let Look::Tiles(map) = run.item("Lake").look else { panic!("it is a map") };
        shown.push(map.swaps.first().map_or(0, |Swap { by, .. }| *by));
        run.step(10);
    }
    assert_eq!(shown, [0, 8, 16, 24, 0]);
}

/// A tower of three tiles on each of its two rows, with somebody between the rows.
#[test]
fn rows_of_a_map_stand_by_themselves() {
    let map = |by_row: &str, grid: &str| {
        [
            "\nobject 00000001 Walls\n  place\n  tiles\n    picture wall.png\n",
            by_row,
            "    cells\n      0 2 0*2\n      0 0 0*2\n",
            BY_HEIGHT,
            &block(2, "Hero", None, "0.5 1.4", BY_HEIGHT),
            &block(3, "Ghost", None, "0.5 9", BY_HEIGHT),
            "\npicture wall.png\n",
            grid,
        ]
        .concat()
    };
    let drawn = |run: &Run| {
        let rows = run.world.picture().items.into_iter().map(|item| match item.look {
            Look::TileRow(height) => format!("row {height}"),
            Look::Tiles(_) => "map".to_owned(),
            _ => run.world.objects.get(item.object).unwrap().name.clone(),
        });
        rows.collect::<Vec<_>>()
    };
    let rows = "    by_row true\n";
    assert_eq!(drawn(&Run::of(&map("", ""))), ["Ghost", "Hero", "map"], "as one thing");
    let run = Run::of(&map(rows, ""));
    assert_eq!(drawn(&run), ["Ghost", "row 10", "row 6", "Hero", "row 2", "map"]);
    // The middles of diamonds are at 1, 0.5, 0 and -0.5, and the hero stands above all of them.
    let run = Run::of(&map(rows, "  grid isometric\n"));
    let found = drawn(&run);
    assert_eq!(found[..2], ["Ghost", "Hero"]);
    assert!(found.contains(&"row 4".to_owned()) && found.contains(&"row -2".to_owned()));
}

/// A camera that shows thousands of cells from top to bottom has less than a pixel for each,
/// on any screen. The map is then drawn as a chart behind its furthest row, and the other rows
/// would draw nothing.
#[test]
fn a_map_that_is_only_a_chart_lists_only_its_furthest_row() {
    let rows = |height: i32| {
        let text = [
            "\nobject 00000001 Walls\n  place\n  tiles\n    picture wall.png\n",
            "    by_row true\n    cells\n      0 2 0*2\n      0 1 0*2\n      0 0 0*2\n",
            BY_HEIGHT,
            "\nobject 00000002 Eye\n  place\n  camera\n",
            &format!("    height {height}\n"),
        ]
        .concat();
        let run = Run::of(&text);
        let items = run.world.pictures_in(0).remove(0).items;
        let heights = items.into_iter().filter_map(|item| match item.look {
            Look::TileRow(height) => Some(height),
            _ => None,
        });
        heights.collect::<Vec<i64>>()
    };
    let near = rows(10);
    assert!(near.len() > 1, "{near:?}");
    let far = rows(5000);
    assert_eq!(far, [*near.iter().max().unwrap()], "of {near:?}");
}

/// All of it at once, in every order that chance finds.
#[test]
fn the_same_run_gives_the_same_pictures() {
    let comet = "  drawing\n    by_height true\n  trail\n";
    let main = [
        WATER,
        &block(2, "Hero", None, "0 0", &format!("{comet}    life 1\n")),
        &block(3, "Comet", Some(2), "1 0", "  trail\n  line\n    to 00000001\n"),
        "\nobject 00000004 Sky\n  place\n  backdrop\n    drift 1 0.3\n    repeat 5 0\n",
        &block(5, "Cloud", Some(4), "0 0", ""),
    ];
    // What belongs to pictures comes after the objects.
    let (objects, sheet) = main[0].split_once("\npicture water.png\n  columns").unwrap();
    let text = format!(
        "lindworm-scene 1\n{objects}\n{}\npicture water.png\n  columns{sheet}",
        main[1..].concat()
    );
    let scene = Scene::parse(&text).unwrap();
    let mut chance = RandomPlayer::new(5, &scene.actions);
    let mut recording = Recording::<World>::new(1, &scene);
    (0..300).for_each(|_| recording.push(&[chance.press()]));
    check_rollback(&recording, 8).unwrap();
    check_independent(&recording).unwrap();
}

#[test]
fn particles_and_a_trail_both_go_on_without_their_object() {
    let (mut run, id) = comet(Trail { life: fx!(1), ..Trail::default() });
    let particles = Particles { burst: 3, life: fx!(1), ..Particles::default() };
    run.world.particles.set(id, particles);
    fly_on(&mut run, id, 10);
    run.world.objects.remove(id);
    run.step(2);
    let looks = run.items();
    let count = |is_it: fn(&Look) -> bool| looks.iter().filter(|item| is_it(&item.look)).count();
    assert_eq!(count(|look| matches!(look, Look::Ribbon(_))), 1);
    assert_eq!(count(|look| matches!(look, Look::Particles(_))), 1);
}

/// A comet with a trail and smoke that is inside of something with these lines.
fn comet_in(around: &str) -> (Run, EntityId) {
    let around = format!("\nobject 00000001 Around\n  place\n{around}");
    let mut run = Run::of(&(around + &block(2, "Comet", Some(1), "0 0", "")));
    let id = run.find("Comet");
    run.world.trail.set(id, Trail { life: fx!(1), ..Trail::default() });
    let smoke = Particles { burst: 3, life: fx!(1), ..Particles::default() };
    run.world.particles.set(id, smoke);
    fly_on(&mut run, id, 10);
    (run, id)
}

#[test]
fn nothing_appears_when_something_hidden_is_removed() {
    let (mut run, id) = comet_in("  drawing\n    hidden true\n");
    assert_eq!(run.items().len(), 0);
    run.world.objects.remove(id);
    run.step(2);
    assert_eq!(run.items().len(), 0);
}

#[test]
fn what_is_left_of_something_stays_in_its_layer() {
    let around = "  drawing\n    order 5\n  backdrop\n    scroll 0 0\n    drift 6 0\n";
    for is_whole in [false, true] {
        let (mut run, id) = comet_in(around);
        let camera = run.world.objects.add("Camera");
        run.world.place.set(camera, Place::default());
        run.world.camera.set(camera, Camera::default());
        let wall = run.world.objects.add("Wall");
        run.world.place.set(wall, Place::default());
        run.world.shape.set(wall, Shape { order: 3, ..Shape::default() });
        run.world.place[camera].position = vec2!(50, 0);
        // The oldest place that both know.
        let end = |run: &Run| run.ribbons()[0][0].at;
        let mut before = Run { world: run.world.clone(), tick: run.tick };
        before.step(3);
        run.world.objects.remove(if is_whole { run.find("Around") } else { id });
        run.step(3);
        assert_eq!(end(&run), end(&before), "it is where it would be anyway");
        let is_wall = |item: &Item| item.object == wall;
        assert_eq!(run.items().iter().position(is_wall), Some(0), "and still in front");
        run.step(90);
        assert!(run.world.picture().items.iter().all(is_wall), "it fades");
    }
}

/// The window leaves out particles that nobody can see.
#[test]
fn particles_in_a_layer_are_seen_wherever_the_camera_is() {
    for layer in ["    scroll 0 0\n", "    repeat 20 0\n"] {
        let (mut run, _) = comet_in(&format!("  backdrop\n{layer}"));
        let camera = run.world.objects.add("Camera");
        run.world.place.set(camera, Place::default());
        run.world.camera.set(camera, Camera::default());
        run.world.place[camera].position = vec2!(500, 0);
        run.step(1);
        let dots = |picture: Picture| -> Vec<Dot> {
            let looks = picture.items.into_iter().map(|item| item.look);
            let dots = looks.flat_map(|look| match look {
                Look::Particles(swarm) => swarm.dots,
                _ => Vec::new(),
            });
            dots.collect()
        };
        let all = dots(run.world.picture());
        assert!(!all.is_empty());
        assert_eq!(dots(run.world.pictures_in(0).remove(0)), all, "{layer}");
    }
}

/// What players choose only changes what they see.
#[test]
fn a_part_of_all_particles_is_spread_evenly_and_stays() {
    let (mut run, id) = comet(Trail::default());
    let particles = Particles { burst: 200, life: fx!(5), ..Particles::default() };
    run.world.particles.set(id, particles);
    run.step(2);
    let numbers = |run: &mut Run, part: Fx| -> Vec<u32> {
        run.world.settings.particles = part;
        let looks = run.items().into_iter().map(|item| item.look);
        let swarm = looks.filter_map(|look| match look {
            Look::Particles(swarm) => Some(swarm),
            _ => None,
        });
        swarm.flat_map(|swarm| swarm.dots).map(|dot| dot.number).collect()
    };
    let (all, half) = (numbers(&mut run, fx!(1)), numbers(&mut run, fx!(0.5)));
    assert_eq!(all.len(), 200);
    assert!((98..=102).contains(&half.len()), "{}", half.len());
    let first = half.iter().filter(|number| **number < all[100]).count();
    assert!((48..=52).contains(&first), "{first} of the first hundred");
    assert_eq!(numbers(&mut run, fx!(0)), []);
    run.step(1);
    assert_eq!(numbers(&mut run, fx!(0.5)), half, "none of them blinks");
}

#[test]
fn players_choose_how_much_shines_and_shakes() {
    let mut run = Run::of("object 00000001 Camera\n  place\n  camera\n    bloom 0.6\n");
    let still = run.world.picture();
    let camera = run.find("Camera");
    run.world.camera[camera].shake(fx!(2));
    run.world.settings.bloom = fx!(0.5);
    let far = |run: &mut Run, shake: Fx| {
        run.world.settings.shake = shake;
        run.world.picture().center - still.center
    };
    let (whole, half) = (far(&mut run, fx!(1)), far(&mut run, fx!(0.5)));
    assert_ne!(whole, Vec2::ZERO);
    assert!((half * fx!(2) - whole).is_within(fx!(0.001), Vec2::ZERO), "{half:?} of {whole:?}");
    assert_eq!(far(&mut run, fx!(0)), Vec2::ZERO);
    assert_eq!((still.bloom, run.world.picture().bloom), (fx!(0.6), fx!(0.3)));
}

#[test]
fn a_picture_for_a_window_holds_only_the_chunks_that_it_can_see() {
    let mut run = Run::of(WATER);
    let lake = run.find("Lake");
    for x in [-5_000, 7, 5_000] {
        run.world.tiles[lake].cells.set(lindworm::Cell::new(x, 0), Some(lindworm::Tile::new(1)));
    }
    let chunks = |pictures: Vec<lindworm::Picture>| {
        let maps = pictures.into_iter().flat_map(|picture| picture.items);
        let found = maps.filter_map(|item| match item.look {
            Look::Tiles(map) => Some(map.cells.count_chunks()),
            _ => None,
        });
        found.sum::<u32>()
    };
    // All of it, such as for the view of the editor, and then only what a window shows.
    assert_eq!(chunks(vec![run.world.picture()]), 3);
    assert_eq!(chunks(run.world.pictures_in(0)), 1);
}

#[test]
fn a_map_in_a_layer_is_cut_where_the_layer_is_looked_at() {
    let camera = "\nobject 00000002 Camera\n  place\n    position 1000 0\n  camera\n";
    let layer = "\nobject 00000003 Layer\n  place\n  backdrop\n    scroll 0.5 0.5\n";
    let map = WATER.split_once("\npicture").unwrap().0;
    let lake = map.split_once('\n').unwrap().1.replace("Lake\n", "Lake\n  in 00000003\n");
    let mut run = Run::of(&[camera, layer, &lake].concat());
    let id = run.find("Lake");
    // Half of the way to the camera, where half the speed puts it on the screen.
    run.world.tiles[id].cells.set(lindworm::Cell::new(500, 0), Some(lindworm::Tile::new(1)));
    run.world.tiles[id].cells.set(lindworm::Cell::new(1000, 0), Some(lindworm::Tile::new(1)));
    let items = run.world.pictures_in(0).remove(0).items;
    let Some(Look::Tiles(map)) = items.into_iter().map(|item| item.look).next() else {
        panic!("the map is seen")
    };
    let tiles = map.cells.iter().map(|(cell, _)| cell.x).collect::<Vec<_>>();
    assert_eq!(tiles, [500]);
}

/// So that making a picture does not ask for memory for every item of it.
#[test]
fn items_that_show_the_same_share_its_name_and_corners() {
    use lindworm::{Form, Sprite};

    let mut world = World::empty(0);
    for number in 0..3 {
        let id = world.objects.add("Thing");
        // The last one is mirrored.
        let scale = if number == 2 { vec2!(-1, 1) } else { vec2!(1, 1) };
        world.place.set(id, Place { scale, ..Place::default() });
        world.sprite.set(id, Sprite { picture: "a.png".into(), ..Sprite::default() });
        world.shape.set(id, Shape { form: Form::Ramp, ..Shape::default() });
    }
    let (mut names, mut corners) = (Vec::new(), Vec::new());
    for item in world.picture().items {
        match item.look {
            Look::Sprite(frame) => names.push(frame.picture),
            Look::Shape { corners: own, .. } => corners.push(own),
            _ => {}
        }
    }
    let shared = |one: &Arc<str>, other: &Arc<str>| Arc::ptr_eq(one, other);
    assert!(shared(&names[0], &names[1]) && shared(&names[0], &names[2]));
    assert!(Arc::ptr_eq(&corners[0], &corners[1]));
    assert!(corners[0] != corners[2], "mirrored corners are others");
}
