//! Several people at one computer: their keys, their parts of the window and their menus.

extern crate lindworm_world as lindworm;

use lindworm::{
    Button, Color, Component, Pad, Pads, Picture, Project, Scene, Sim, Sound, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_independent, check_rebuild, check_rollback};

/// Belongs to a player.
#[derive(Component)]
struct Hero {
    #[default(1)]
    player: i32,
}

/// Every action has a letter of its own.
fn begin(world: &mut World) {
    if world.keys.pressed(Button::Q) {
        world.keys.join_up_to(4);
    }
    if world.keys.pressed(Button::X) {
        world.keys.send_away(2);
    }
    if world.keys.pressed(Button::Digit1) {
        world.debug.line(vec2!(0, 0), vec2!(1, 1), Color::WHITE);
    }
    for player in world.keys.joined() {
        world.log.write(format!("{player} joined"));
    }
    for player in world.keys.players() {
        if let Some(name) = world.pressed_button_of(player) {
            let text = format!("{player} pressed {name}");
            world.log.write(text);
        }
    }
}

fn walk(world: &mut World) {
    for (id, hero) in world.hero.iter() {
        let keys = world.keys.of(hero.player);
        if keys.pressed(Button::D) {
            world.place[id].position.x += fx!(1);
        }
        if keys.pressed(Button::E) {
            world.sounds.play_at(Sound::of("hit.wav"), world.place[id].position);
        }
    }
}

lindworm::project! {
    components { hero: Hero }
    always { begin }
    systems { walk }
}

/// Two heroes with a camera each and a mark in it, and a map of all of it in a corner. Both players have a menu of their own.
const GAME: &str = "lindworm-scene 1

object 00000001 One
  place
    position 0 0
  shape
  hero

object 00000002 Eye
  in 00000001
  place
  camera
    height 10
    player 1

object 00000003 Mark
  in 00000002
  place
    position 0 4
  shape

object 00000004 Two
  place
    position 100 0
  shape
  hero
    player 2

object 00000005 Other eye
  in 00000004
  place
  camera
    height 20
    player 2

object 00000007 Other mark
  in 00000005
  place
    position 0 4
  shape

object 00000006 Map
  place
    position 50 0
  camera
    height 200
    part 0.25 0.25
    side TopRight

object 00000010 Menu
  place
  overlay
    player 1

object 00000011 Ready
  in 00000010
  place
    position 0 4
  shape
    size 6 2
  button

object 00000012 Wait
  in 00000010
  place
    position 0 -4
  shape
    size 6 2
  button

object 00000020 Other menu
  place
  overlay
    player 2

object 00000021 Go
  in 00000020
  place
    position 0 4
  shape
    size 6 2
  button

object 00000022 Stay
  in 00000020
  place
    position 0 -4
  shape
    size 6 2
  button

object 00000030 Score
  place
  overlay

object 00000031 Points
  in 00000030
  place
  text
    text 7
";

/// Four people at one computer who do what a test says.
struct Table {
    sim: Sim<World>,
}

impl Table {
    fn new() -> Table {
        Table::with(GAME)
    }

    fn with(scene: &str) -> Table {
        let scene = Scene::parse(scene).unwrap();
        assert_eq!(lindworm::check::<World>(&scene), []);
        Table { sim: Sim::new(1, &scene) }
    }

    /// With two players who are there and do nothing.
    fn for_two() -> Table {
        let mut table = Table::new();
        table.step(key(Button::Q));
        table.step(nothing(2));
        table
    }

    fn step(&mut self, pads: impl Into<Pads>) -> Vec<String> {
        self.sim.step(&pads.into());
        self.world().log.lines().to_vec()
    }

    fn world(&self) -> &World {
        self.sim.game()
    }

    fn x_of(&self, name: &str) -> i32 {
        let id = self.world().objects.find(name).unwrap();
        self.world().place[id].position.x.floor()
    }

    /// The names of all that each picture shows.
    fn shown(&self) -> Vec<Vec<&str>> {
        // So wide that nothing is left out because it is far away.
        self.shown_in(u16::MAX)
    }

    fn shown_in(&self, window: u16) -> Vec<Vec<&str>> {
        let world = self.world();
        let names = |picture: Picture| {
            let mut names: Vec<&str> =
                picture.items.iter().map(|item| world.objects.name(item.object)).collect();
            names.sort();
            names
        };
        world.pictures_in(window).into_iter().map(names).collect()
    }
}

fn key(button: Button) -> Pad {
    Pad::new([button].into_iter(), [0, 0])
}

fn nothing(players: i32) -> Pads {
    Pads::of_players((0..players).map(|_| Pad::default()))
}

/// Player 1 presses one key, and player 2 another one.
fn both(one: Option<Button>, two: Option<Button>) -> Pads {
    Pads::of_players([one, two].map(|button| Pad::new(button.into_iter(), [0, 0])))
}

#[test]
fn each_hero_follows_its_own_player() {
    let mut table = Table::new();
    table.step(both(Some(Button::D), Some(Button::D)));
    assert_eq!((table.x_of("One"), table.x_of("Two")), (1, 100), "only one can play");
    table.step(key(Button::Q));
    assert_eq!(table.step(both(None, Some(Button::D))), ["2 joined"]);
    assert_eq!((table.x_of("One"), table.x_of("Two")), (1, 101), "it also counts as a key");
    table.step(both(Some(Button::D), None));
    assert_eq!((table.x_of("One"), table.x_of("Two")), (2, 101));

    table.step(both(None, Some(Button::X)));
    assert_eq!(table.world().keys.sent_away(), [2]);
    // Whoever is left has everything again.
    table.step(key(Button::D));
    assert_eq!((table.x_of("One"), table.x_of("Two")), (3, 101));
}

#[test]
fn the_window_is_shared_by_those_who_are_there() {
    let mut table = Table::new();
    table.step(Pad::default());
    let alone = table.shown();
    assert_eq!(alone.len(), 3, "the world, the map and the overlays: {alone:?}");
    assert_eq!(alone[0], ["Mark", "One", "Two"], "nobody has the other camera");
    assert_eq!(alone[1], ["One", "Two"], "the mark is only for the camera around it");
    assert_eq!(alone[2], ["Points", "Ready", "Wait"], "nobody has the other menu");

    let mut table = Table::for_two();
    let shown = table.shown();
    assert_eq!(
        shown[..3],
        [vec!["Mark", "One", "Two"], vec!["One", "Other mark", "Two"], vec!["One", "Two"]]
    );
    let menus = [vec!["Ready", "Wait"], vec!["Go", "Stay"], vec!["Points"]];
    assert_eq!(shown[3..], menus);
    // Also in a usual window, because menus are where the camera of their player is.
    assert_eq!(table.shown_in(0)[3..], menus);

    table.step(both(Some(Button::Digit1), None));
    let pictures = table.world().pictures_in(0);
    let of = |picture: &Picture| {
        let Picture { part, player, center, height, is_clear, marks, .. } = picture;
        assert_eq!(marks.is_empty(), *is_clear, "only the world has debug lines");
        ((part.from, part.to), *player, center.x.floor(), height.floor(), *is_clear)
    };
    let seen: Vec<_> = pictures.iter().map(of).collect();
    let (left, right) = ((vec2!(0, 0), vec2!(0.5, 1)), (vec2!(0.5, 0), vec2!(1, 1)));
    assert_eq!(seen[..2], [(left, 1, 0, 10, false), (right, 2, 100, 20, false)]);
    assert_eq!(seen[2], ((vec2!(0.75, 0.75), vec2!(1, 1)), 0, 50, 200, false));
    assert_eq!(seen[3..5], [(left, 1, 0, 10, true), (right, 2, 100, 20, true)]);
    assert_eq!(seen[5], ((vec2!(0, 0), vec2!(1, 1)), 0, 0, 10, true));
}

/// Everything in a menu is as large in its part of the window as it would be in all of it.
#[test]
fn a_menu_lies_in_the_part_of_its_player() {
    let table = Table::for_two();
    let place = |name: &str| {
        let world = table.world();
        world.objects.place(&world.place, world.objects.find(name).unwrap())
    };
    // Those that are not chosen, because what is chosen grows.
    let (wait, stay) = (place("Wait"), place("Stay"));
    assert_eq!((wait.position, wait.scale.x), (vec2!(0, -2), fx!(0.5)));
    assert_eq!((stay.position, stay.scale.x), (vec2!(100, -4), fx!(1)));
}

#[test]
fn everybody_steers_their_own_menu() {
    let mut table = Table::for_two();
    // The first arrow only shows what is chosen.
    table.step(both(Some(Button::Down), Some(Button::Down)));
    table.step(nothing(2));
    table.step(both(None, Some(Button::Down)));
    table.step(nothing(2));
    let lines = table.step(both(Some(Button::Enter), Some(Button::Enter)));
    let pressed = |name: &str| lines.iter().any(|line| line == name);
    let is_one = pressed("1 pressed Ready") && pressed("2 pressed Stay");
    let is_other = pressed("1 pressed Wait") && pressed("2 pressed Go");
    assert!(is_one || is_other, "{lines:?}");

    // One for everybody that is higher up takes the keys from both.
    let over = "object 00000040 Pause\n  place\n  overlay\n    layer 5\n\n\
                object 00000041 Resume\n  in 00000040\n  place\n  shape\n  button\n";
    let mut table = Table::with(&format!("{GAME}\n{over}"));
    table.step(key(Button::Q));
    table.step(nothing(2));
    table.step(both(None, Some(Button::Enter)));
    table.step(nothing(2));
    let lines = table.step(both(Some(Button::Enter), None));
    assert!(lines.iter().all(|line| !line.contains("pressed")), "{lines:?}");
    let ids = table.world().button.ids();
    let named = |id| table.world().objects.name(id);
    let chosen = table.world().overlay.iter().filter_map(|(_, overlay)| overlay.chosen);
    assert_eq!(chosen.map(named).collect::<Vec<_>>(), ["Resume"], "of {}", ids.len());
}

#[test]
fn the_mouse_is_in_one_part_of_the_window() {
    let mut table = Table::for_two();
    let unit = Pad::MOUSE_UNIT;
    // At the middle of the right half. The left edge of the window is at -16/9.
    let quarter = unit / 9 * 8;
    let pads = |x: i16| Pads::of_players([Pad::new([].into_iter(), [x, 0]), Pad::default()]);
    let x_of = |at: Vec2| (at.x + fx!(0.5)).floor();
    table.step(pads(quarter));
    let world = table.world();
    assert_eq!(x_of(world.mouse()), 100, "what player 2 sees there");
    let beside = x_of(world.mouse_of(1));
    assert!(beside > 9, "out of the part of player 1, to the right: {beside}");
    let edge = x_of(world.mouse_of(2));
    assert_eq!(edge, 82, "they have no mouse, so it is in the middle of the window");
    table.step(pads(-quarter));
    assert_eq!(x_of(table.world().mouse()), 0);
    assert_eq!(x_of(table.world().mouse_of(1)), 0);

    // A bot finds the button in the part of player 2.
    for name in ["Stay", "Go"] {
        let click = |table: &Table| {
            nothing(1).with_player(2, table.world().click(name).expect("it is there"))
        };
        table.step(click(&table));
        let lines = table.step(click(&table));
        assert_eq!(lines, [format!("2 pressed {name}")]);
    }
}

/// The map does not hear anything.
#[test]
fn a_sound_is_heard_by_whoever_is_closest() {
    let mut table = Table::for_two();
    table.step(both(None, Some(Button::E)));
    let heard = &table.world().soundscape().played[0];
    let (way, reach) = heard.place.expect("it is somewhere");
    assert_eq!((way, reach), (Vec2::ZERO, fx!(30)), "player 2 stands there");
}

#[test]
fn many_can_play() {
    let mut table = Table::new();
    table.step(key(Button::Q));
    table.step(nothing(4));
    assert_eq!(table.world().keys.players(), [1, 2, 3, 4]);
    table.step(nothing(9));
    assert_eq!(table.world().keys.players(), [1, 2, 3, 4], "there are only four places");
}

#[test]
fn runs_of_several_players_can_be_repeated() {
    let scene = Scene::parse(GAME).unwrap();
    let mut recording = Recording::<World>::new(5, &scene);
    let mut player = lindworm_world::RandomPlayer::new(5, &scene.actions);
    recording.push(&Pads::from(key(Button::Q)));
    for _ in 0..600 {
        recording.push(&player.press_for(4));
    }
    let has = |is_right: fn(&[Pad]) -> bool| recording.ticks().any(is_right);
    assert!(has(|pads| pads.len() == 1) && has(|pads| pads.len() > 3), "they come and go");
    check_rollback(&recording, 5).unwrap();
    check_independent(&recording).unwrap();
    check_rebuild(&recording, 7).unwrap();
}
