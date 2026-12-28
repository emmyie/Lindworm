//! What most games need every day: things that go by themselves, a camera that follows,
//! a pause, and lines that show what is going on.

extern crate lindworm_world as lindworm;

use lindworm::{
    Actions, Button, Color, Fx, Game, Key, Lifetime, MarkForm, Pad, Place, Project, Scene, Sim,
    Tick, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_independent, check_rollback};

const RED: Color = Color::hex(0xFF0000);

fn menu(world: &mut World) {
    if world.keys.pressed(Button::Escape) {
        if world.is_paused() { world.resume() } else { world.pause() }
    }
    if world.keys.pressed(Button::R) {
        world.restart();
    }
    if world.keys.pressed(Button::Enter) {
        world.open_level("cave");
    }
    if world.keys.pressed(Button::Q) {
        world.objects.remove(world.objects.find("Stone").unwrap());
    }
}

fn walk(world: &mut World) {
    let hero = world.objects.find("Hero").unwrap();
    world.place[hero].position.x += Fx::ONE;
    world.debug.line(Vec2::ZERO, world.place[hero].position, RED);
    world.debug.text(Vec2::ZERO, format!("tick {}", world.tick), RED);
    if world.keys.pressed(Button::Space) {
        world.shake_camera(fx!(0.5));
    }
    if world.keys.pressed(Button::F) {
        let camera = world.camera.ids()[0];
        world.camera[camera].follow = Some(hero);
    }
}

lindworm::project! {
    components {}
    always {
        menu,
    }
    systems {
        walk,
        lindworm::physics,
    }
}

const GAME: &str = "lindworm-scene 1

object 00000001 Camera
  place
  camera
    height 10

object 00000002 Hero
  place

object 00000003 Stone
  place
  body

object 00000004 Fire
  sound
    file fire.ogg
    play Loop

object 00000005 Music
  sound
    file theme.ogg
    play Music

picture smoke.png
  columns 3
  animation rise
    frames 0 2
    speed 60
    repeat false

scene cave

object 00000001 Bat
  place
";

fn start() -> Sim<World> {
    let scene = Scene::parse(GAME).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    Sim::new(1, &scene)
}

fn press(sim: &mut Sim<World>, keys: &[Button]) {
    sim.step(&[Pad::new(keys.iter().copied(), [0, 0])]);
}

/// The same for a world that was changed by hand.
fn run_a_tick(world: &mut World) {
    run_a_tick_with(world, Pad::default());
}

fn run_a_tick_with(world: &mut World, pad: Pad) {
    for system in World::SYSTEMS {
        (system.run)(world, &Tick { number: world.tick, inputs: &[pad] });
    }
}

fn x_of(sim: &Sim<World>, name: &str) -> Fx {
    let world = sim.game();
    let id = world.objects.find(name).unwrap();
    world.objects.place(&world.place, id).position.x
}

fn heard(sim: &Sim<World>) -> Vec<String> {
    sim.game().soundscape().going.into_iter().map(|going| going.heard.file).collect()
}

#[test]
fn objects_go_when_their_time_is_over() {
    let (mut world, _) = World::load(1, &Scene::parse(GAME).unwrap());
    let bubble = world.objects.add("Bubble");
    world.lifetime.set(bubble, Lifetime::of(fx!(0.05)));
    let inside = world.objects.add("Inside");
    world.objects.get_mut(inside).unwrap().parent = Some(bubble);
    let smoke = world.objects.add("Smoke");
    world.lifetime.set(smoke, Lifetime::of(Fx::ZERO));
    world.sprite.set(smoke, lindworm::Sprite { picture: "smoke.png".into(), ..Default::default() });
    world.animation.set(smoke, lindworm::Animation::of("rise"));
    let forever = world.objects.add("Forever");
    world.lifetime.set(forever, Lifetime::of(Fx::ZERO));

    let mut there = Vec::new();
    for _ in 0..5 {
        run_a_tick(&mut world);
        there.push([bubble, inside, smoke, forever].map(|id| world.objects.get(id).is_some()));
    }
    let frames_and_time = [true, true, true, true];
    assert_eq!(
        there,
        [
            frames_and_time,
            frames_and_time,
            // Three ticks are over. The last of the three frames is shown in this one.
            [false, false, true, true],
            [false, false, false, true],
            [false, false, false, true],
        ]
    );
}

#[test]
fn a_bot_that_presses_a_key_does_all_that_is_on_it() {
    let text = "lindworm-actions 1

button use
  E
  PadX

button menu_press
  E
  PadA

direction walk
  W A S D
";
    let actions = Actions::parse(text).unwrap();
    let (mut world, _) = World::load(1, &Scene { actions, ..Scene::parse(GAME).unwrap() });
    let mut held = |keys: &[Key]| {
        let pad = world.press_keys(keys, Vec2::ZERO);
        run_a_tick_with(&mut world, pad);
        let [used, chosen] = ["use", "menu_press"].map(|name| world.keys.held(name));
        (used, chosen, world.keys.direction_of("walk"), world.keys.held(Button::E))
    };
    assert_eq!(held(&[Key::E]), (true, true, Vec2::ZERO, true));
    assert_eq!(held(&[Key::PadA]), (false, true, Vec2::ZERO, false));
    assert_eq!(held(&[Key::W]), (false, false, vec2!(0, 1), false));
    assert_eq!(held(&[]), (false, false, Vec2::ZERO, false));
}

#[test]
fn a_bot_that_presses_shift_presses_its_left_one() {
    let actions = Actions::parse("lindworm-actions 1\n\nbutton duck\n  LeftShift\n").unwrap();
    let (mut world, _) = World::load(1, &Scene { actions, ..Scene::parse(GAME).unwrap() });
    let pad = world.press_keys(&[Key::Shift], Vec2::ZERO);
    run_a_tick_with(&mut world, pad);
    assert!(world.keys.held("duck") && world.keys.held(Button::Shift));
}

#[test]
fn a_camera_follows_and_stops_at_the_edge() {
    let mut sim = start();
    for _ in 0..5 {
        press(&mut sim, &[]);
    }
    assert_eq!(sim.game().picture().center, Vec2::ZERO);
    press(&mut sim, &[Button::F]);
    assert_eq!(x_of(&sim, "Camera"), fx!(6), "it starts right there");
    for _ in 0..200 {
        press(&mut sim, &[]);
    }
    let behind = x_of(&sim, "Hero") - x_of(&sim, "Camera");
    // One unit in every tick, and 0.2 seconds behind.
    assert!((behind - fx!(12)).abs() < fx!(0.1), "{behind}");
    assert_eq!(sim.game().picture().center.x, x_of(&sim, "Camera"));

    let mut world = sim.game().clone();
    let camera = world.camera.ids()[0];
    // The window is 16 by 9 at 0, and else this many units wide for each 1024 of height.
    let mut look_at = |area: Vec2, center: Vec2, window: u16| {
        (world.camera[camera].area, world.camera[camera].area_center) = (area, center);
        world.camera[camera].delay = Fx::ZERO;
        run_a_tick_with(&mut world, Pad::default().with_window(window));
        world.picture().center
    };
    let half_view = fx!(5) * Fx::ratio(16, 9);
    assert_eq!(look_at(vec2!(100, 0), vec2!(10, 0), 0).x, fx!(60) - half_view);
    let small = look_at(vec2!(10, 8), vec2!(10, 3), 0);
    assert_eq!(small, vec2!(10, 3), "the area is smaller than the view");
    // Three screens next to each other see 32 by 9, so the camera stops further in.
    let wide = look_at(vec2!(100, 0), vec2!(10, 0), 3641).x;
    assert!((wide - (fx!(60) - half_view * fx!(2))).abs() < fx!(0.01), "{wide}");
    // A window as high as it is wide sees more above and below.
    let square = look_at(vec2!(0, 100), vec2!(0, -100), 1024).y;
    assert!((square - (fx!(-50) - half_view)).abs() < fx!(0.01), "{square}");
}

#[test]
fn a_rule_can_know_where_a_camera_will_be() {
    let mut sim = start();
    press(&mut sim, &[]);
    let mut world = sim.game().clone();
    let camera = world.camera.ids()[0];
    let hero = world.objects.find("Hero").unwrap();
    world.camera[camera].follow = Some(hero);
    for step in 1..5 {
        // A rule of this game walks the hero one further in every tick. It is asked as
        // after that rule.
        let at = fx!(3) * Fx::int(step);
        world.place[hero].position.x = at + Fx::ONE;
        let ahead = world.next_camera_position(camera);
        world.place[hero].position.x = at;
        run_a_tick(&mut world);
        assert_eq!(world.place[camera].position, ahead, "step {step}");
    }
    assert!(world.place[camera].position.x < fx!(12), "it is behind, and on its way");
    world.camera[camera].follow = None;
    assert_eq!(world.next_camera_position(camera), world.place[camera].position);
}

#[test]
fn a_camera_inside_of_something_follows_as_well() {
    let mut sim = start();
    press(&mut sim, &[]);
    let mut world = sim.game().clone();
    let (camera, stone) = (world.camera.ids()[0], world.objects.find("Stone").unwrap());
    world.objects.get_mut(camera).unwrap().parent = Some(stone);
    let turned = lindworm::Angle::degrees(90);
    world.place.set(stone, Place { angle: turned, ..Place::at(vec2!(-30, 4)) });
    world.camera[camera].follow = world.objects.find("Hero");
    run_a_tick(&mut world);
    let way = world.picture().center - vec2!(2, 0);
    assert!(way.is_within(fx!(0.01), Vec2::ZERO), "{way:?}");
}

#[test]
fn a_shake_moves_the_picture_and_not_the_mouse() {
    let mut sim = start();
    press(&mut sim, &[Button::Space]);
    let far = |sim: &Sim<World>| sim.game().picture().center.length();
    assert!(far(&sim) > fx!(0.3) && far(&sim) < fx!(0.5), "{}", far(&sim));
    assert_eq!(sim.game().mouse(), Vec2::ZERO);
    for _ in 0..60 {
        press(&mut sim, &[]);
    }
    assert_eq!(far(&sim), Fx::ZERO);
}

#[test]
fn what_is_inside_of_the_camera_does_not_shake() {
    let points = "object 00000006 Panel
  in 00000001
  place
    position 4 3

object 00000007 Points
  in 00000006
  place
    position 0 1
  text
    text 12

picture smoke.png";
    let scene = Scene::parse(&GAME.replace("picture smoke.png", points)).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    let mut sim = Sim::new(1, &scene);
    press(&mut sim, &[]);
    let on_screen = |sim: &Sim<World>| {
        let picture = sim.game().picture();
        let points = sim.game().objects.find("Points").unwrap();
        let item = picture.items.iter().find(|item| item.object == points).unwrap();
        item.center - picture.center
    };
    assert_eq!(on_screen(&sim), vec2!(4, 4));
    press(&mut sim, &[Button::Space]);
    assert_ne!(sim.game().picture().center, Vec2::ZERO, "it shakes");
    assert_eq!(on_screen(&sim), vec2!(4, 4));
}

#[test]
fn a_pause_stops_everything_but_the_menu() {
    let mut sim = start();
    press(&mut sim, &[]);
    press(&mut sim, &[Button::Escape]);
    assert_eq!(x_of(&sim, "Hero"), fx!(2), "the tick is still finished");
    assert!(sim.game().is_paused());
    let height = |sim: &Sim<World>| {
        let world = sim.game();
        world.place[world.objects.find("Stone").unwrap()].position.y
    };
    let before = height(&sim);
    assert_eq!(heard(&sim), ["fire.ogg", "theme.ogg"]);
    for _ in 0..10 {
        press(&mut sim, &[]);
    }
    assert_eq!((x_of(&sim, "Hero"), height(&sim)), (fx!(2), before));
    assert_eq!(heard(&sim), ["theme.ogg"]);
    assert_eq!(sim.game().tick, 12);

    press(&mut sim, &[Button::Escape]);
    press(&mut sim, &[]);
    assert_eq!(x_of(&sim, "Hero"), fx!(3));
    assert!(height(&sim) < before);
    assert_eq!(heard(&sim), ["fire.ogg", "theme.ogg"]);
}

/// The systems in the list `always` are like all others in this.
#[test]
fn what_the_menu_removes_never_reaches_the_next_system() {
    let (mut world, _) = World::load(1, &Scene::parse(GAME).unwrap());
    let stone = world.objects.find("Stone").unwrap();
    let pad = Pad::new([Button::Q].into_iter(), [0, 0]);
    let last = World::SYSTEMS.iter().position(|system| system.name == "menu").unwrap();
    for system in &World::SYSTEMS[..=last] {
        assert!(world.body.has(stone), "before {}", system.name);
        (system.run)(&mut world, &Tick { number: 0, inputs: &[pad] });
    }
    assert!(world.objects.get(stone).is_none() && !world.body.has(stone));
}

#[test]
fn a_new_start_and_a_new_level_end_the_pause() {
    for key in [Button::R, Button::Enter] {
        let mut sim = start();
        press(&mut sim, &[Button::Escape]);
        press(&mut sim, &[]);
        press(&mut sim, &[key]);
        let before = x_of(&sim, "Hero");
        press(&mut sim, &[]);
        assert_eq!(x_of(&sim, "Hero"), before + Fx::ONE, "{key:?}");
    }
}

#[test]
fn lines_stay_for_one_tick() {
    let mut sim = start();
    press(&mut sim, &[]);
    press(&mut sim, &[]);
    let marks = sim.game().picture().marks;
    let forms: Vec<MarkForm> = marks.into_iter().map(|mark| mark.form).collect();
    let line = MarkForm::Line { from: Vec2::ZERO, to: vec2!(2, 0) };
    let text = MarkForm::Text { center: Vec2::ZERO, text: "tick 2".to_owned() };
    assert_eq!(forms, [line, text]);
    press(&mut sim, &[Button::Escape]);
    press(&mut sim, &[]);
    assert_eq!(sim.game().picture().marks, []);
}

#[test]
fn going_back_and_repeating_changes_nothing() {
    let mut recording = Recording::<World>::new(1, &Scene::parse(GAME).unwrap());
    let keys = [(3, Button::Space), (9, Button::F), (20, Button::Escape), (30, Button::Space)];
    let more = [(40, Button::Escape), (50, Button::Enter), (60, Button::Escape), (70, Button::R)];
    for tick in 0..90 {
        let held = keys.iter().chain(&more).filter(|(at, _)| *at == tick).map(|(_, key)| *key);
        recording.push(&[Pad::new(held, [0, 0])]);
    }
    check_rollback(&recording, 8).unwrap();
    check_independent(&recording).unwrap();
}
