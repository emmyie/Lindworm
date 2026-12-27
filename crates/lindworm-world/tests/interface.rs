//! Menus and everything else that stays on the screen, used as a player does it.

extern crate lindworm_world as lindworm;

use lindworm::{
    Actions, Button, EntityId, Entry, Fx, Game, Pad, Picture, Place, Project, Scene, Shape, Sim,
    Text, Tick, Vec2, fx, vec2,
};
use lindworm_run::{Recording, check_independent, check_rebuild, check_rollback};
use lindworm_world::RandomPlayer;

/// Counts what rules notice.
fn notice(world: &mut World) {
    if let Some(name) = world.pressed_button() {
        world.log.write(format!("pressed {name}"));
    }
    if world.keys.pressed(Button::A) || world.keys.pressed(Button::Enter) {
        world.log.write("key");
    }
    if world.entry.iter().any(|(_, entry)| entry.is_done) {
        world.log.write("written");
    }
}

fn go(world: &mut World) {
    if let Some(hero) = world.objects.find("Hero") {
        world.place[hero].position.x += Fx::ONE;
    }
}

lindworm::project! {
    components {}
    always { notice }
    systems { go }
}

/// A menu with three lines, of which the last one is a slider. The camera shows 10 units, so
/// everything in an overlay is half as large in the world.
const MENU: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay
    pauses true

object 00000002 List
  in 00000001
  place
    position 0 2
  stack
    gap 1

object 00000005 Volume
  in 00000002
  place
    position 0 -3
  shape
    size 8 2
  slider
    sets Volume
    step 0.25
    value 1

object 00000003 Resume
  in 00000002
  place
    position 0 3
  shape
    size 6 2
  button
    does Close

object 00000004 More
  in 00000002
  place
  shape
    size 6 2
  button
    does Open
    scene more
";

const MORE: &str = "lindworm-scene 1

object 00000001 More
  place
  overlay
    layer 1

object 00000002 Mode
  in 00000001
  place
  shape
    size 6 2
  picker
    choices Window, Full screen
    sets FullScreen
";

const GAME: &str = "lindworm-scene 1

object 00000001 Camera
  place
    position 100 50
  camera
    height 10

object 00000002 Hero
  place
";

fn scenes(others: &[(&str, &str)]) -> Scene {
    let read = |(name, text): &(&str, &str)| ((*name).to_owned(), Scene::parse(text).unwrap());
    Scene { others: others.iter().map(read).collect(), ..Scene::parse(GAME).unwrap() }
}

/// Someone who plays.
struct Player {
    world: World,
    tick: u32,
    pad: Pad,
}

impl Player {
    fn new(others: &[(&str, &str)]) -> Player {
        let (world, issues) = World::load(1, &scenes(others));
        assert_eq!(issues, []);
        Player { world, tick: 0, pad: Pad::default() }
    }

    /// Someone in front of a scene.
    fn at(scene: &str) -> Player {
        let mut player = Player::new(&[("menu", scene)]);
        player.world.add_scene("menu", Vec2::ZERO);
        player.wait(1);
        player
    }

    fn step(&mut self, pad: Pad) -> Vec<String> {
        self.pad = pad;
        for system in World::SYSTEMS {
            (system.run)(&mut self.world, &Tick { number: self.tick, inputs: &[pad] });
        }
        self.tick += 1;
        self.world.log.lines().to_vec()
    }

    fn wait(&mut self, ticks: u32) {
        (0..ticks).for_each(|_| drop(self.step(self.pad.held_on())));
    }

    /// Presses a key and lets go of it.
    fn press(&mut self, key: Button) -> Vec<String> {
        let log = self.step(self.world.press(&[key], self.mouse()));
        self.step(self.world.press(&[], self.mouse()));
        log
    }

    fn mouse(&self) -> Vec2 {
        self.world.mouse()
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.step(Pad::default().with_letter(Some(letter)));
        }
    }

    fn find(&self, name: &str) -> EntityId {
        self.world.objects.find(name).unwrap_or_else(|| panic!("there is no {name}"))
    }

    fn has(&self, name: &str) -> bool {
        self.world.objects.find(name).is_some()
    }

    fn place(&self, name: &str) -> Place {
        self.world.objects.place(&self.world.place, self.find(name))
    }

    /// Where something is in the object around it.
    fn inner(&self, name: &str) -> [Fx; 2] {
        let Vec2 { x, y } = self.world.place[self.find(name)].position;
        [x, y]
    }

    fn chosen(&self) -> &str {
        let layer = |id: &EntityId| self.world.overlay[*id].layer;
        let top = self.world.overlay.ids().into_iter().max_by_key(layer).unwrap();
        self.world.objects.name(self.world.overlay[top].chosen.unwrap())
    }

    fn text(&self, name: &str) -> &str {
        &self.world.text[self.find(name)].text
    }
}

#[test]
fn a_menu_works_with_keys_alone() {
    let mut player = Player::new(&[("menu", MENU), ("more", MORE)]);
    player.wait(3);
    let walked = player.place("Hero").position.x;
    player.world.add_scene("menu", Vec2::ZERO);
    player.wait(2);
    assert!(player.world.is_paused(), "the overlay asks for it");
    let before = player.place("Hero").position.x;
    player.wait(5);
    assert_eq!((player.place("Hero").position.x, before > walked), (before, true));

    assert_eq!(player.chosen(), "Resume", "the highest one");
    player.press(Button::Down);
    player.press(Button::Down);
    assert_eq!(player.chosen(), "Volume");
    player.press(Button::Left);
    assert_eq!(player.world.sounds.volume("all"), fx!(0.75));
    player.press(Button::Down);
    assert_eq!(player.chosen(), "Resume", "after the last one comes the first");
    player.press(Button::Up);
    player.press(Button::Up);
    assert_eq!(player.press(Button::Enter), ["pressed More", "key"], "rules see it at once");

    // The overlay with the higher layer has the keys, and what it opened stays open.
    assert_eq!(player.chosen(), "Mode");
    player.press(Button::Right);
    assert!(player.world.settings.full_screen);
    player.press(Button::Space);
    assert!(!player.world.settings.full_screen, "after the last choice comes the first");
    player.press(Button::Escape);
    assert!(!player.has("Mode") && player.world.is_paused());
    assert_eq!(player.chosen(), "More");
    player.press(Button::Up);
    player.press(Button::Enter);
    assert!(!player.has("Menu") && !player.world.is_paused());
}

#[test]
fn what_is_off_is_dim_and_cannot_be_chosen() {
    let mut player = Player::at(MENU);
    let resume = player.find("Resume");
    let opacity = |player: &Player| {
        let picture = Picture::new(&player.world.blocks());
        let item = picture.items.into_iter().find(|item| item.object == resume).unwrap();
        item.color.0[3]
    };
    assert_eq!((opacity(&player), player.chosen()), (255, "Resume"));
    player.world.button[resume].off = true;
    player.wait(1);
    assert_eq!((opacity(&player), player.chosen()), (102, "More"));
    assert_eq!(player.world.click("Resume"), None);
}

/// Rules use what is chosen to look something up, also in a menu below another one.
#[test]
fn what_is_gone_is_not_chosen_anymore() {
    let mut player = Player::new(&[("menu", MENU), ("more", MORE)]);
    let menu = player.world.add_scene("menu", Vec2::ZERO);
    player.wait(1);
    let resume = player.find("Resume");
    assert_eq!(player.world.overlay[menu].chosen, Some(resume));
    player.world.add_scene("more", Vec2::ZERO);
    player.wait(1);
    player.world.objects.remove(resume);
    player.wait(1);
    assert_eq!(player.world.overlay[menu].chosen, None);
}

#[test]
fn a_direction_that_is_held_goes_on() {
    let mut player = Player::at(MENU);
    let down = player.world.press(&[Button::Down], Vec2::ZERO);
    let mut changes = Vec::new();
    for tick in 0..34 {
        let before = player.chosen().to_owned();
        player.step(down);
        if player.chosen() != before {
            changes.push(tick);
        }
    }
    assert_eq!(changes, [0, 24, 29], "at once, after 0.4 seconds, and then every 0.08");
}

#[test]
fn a_button_is_pressed_when_the_mouse_is_let_go_over_it() {
    let mut player = Player::new(&[("menu", MENU), ("more", MORE)]);
    player.world.add_scene("menu", Vec2::ZERO);
    player.wait(1);
    let more = player.place("More").position;
    player.step(player.world.press(&[], more));
    assert_eq!(player.chosen(), "More", "the mouse over it chooses it");
    let down = player.world.press(&[Button::MouseLeft], more);
    assert_eq!(player.step(down), [""; 0]);
    let away = more + vec2!(0, 8);
    player.step(player.world.press(&[Button::MouseLeft], away));
    assert_eq!(player.step(player.world.press(&[], away)), [""; 0], "changed their mind");

    // As a bot does it.
    let down = player.world.click("More").unwrap();
    assert_eq!(player.step(down), [""; 0]);
    let up = player.world.click("More").unwrap();
    assert_eq!(player.step(up), ["pressed More"]);
    assert!(player.has("Mode"));
    assert_eq!(player.world.click("Nothing"), None);
}

#[test]
fn a_slider_follows_the_mouse() {
    let mut player = Player::at(MENU);
    let bar = player.place("Volume");
    let at = |x: Fx| bar.point(Vec2 { x, y: Fx::ZERO });
    player.step(player.world.press(&[Button::MouseLeft], at(fx!(-2.1))));
    assert_eq!(player.world.sounds.volume("all"), fx!(0.25), "the closest step");
    // Also when it leaves the bar.
    player.step(player.world.press(&[Button::MouseLeft], at(fx!(50)) + vec2!(0, 3)));
    assert_eq!(player.world.sounds.volume("all"), fx!(1));
    player.step(player.world.press(&[], at(fx!(-4))));
    assert_eq!(player.world.sounds.volume("all"), fx!(1));
}

#[test]
fn a_stack_keeps_the_order_of_the_scene_and_puts_new_ones_last() {
    let mut player = Player::at(MENU);
    let list = player.find("List");
    let places = |player: &Player, names: &[&str]| -> Vec<Fx> {
        names.iter().map(|name| player.inner(name)[1]).collect()
    };
    assert_eq!(places(&player, &["Resume", "More", "Volume"]), [fx!(3), fx!(0), fx!(-3)]);

    add_box(&mut player, list, "First");
    add_box(&mut player, list, "Second");
    player.world.objects.remove(player.find("More"));
    player.wait(1);
    // 2 + 2 + 1 + 1 high, with three gaps of 1.
    let names = ["Resume", "Volume", "First", "Second"];
    assert_eq!(places(&player, &names), [fx!(3.5), fx!(0.5), fx!(-2), fx!(-4)]);
    player.world.stack[list].columns = 0;
    player.wait(1);
    let across: Vec<Fx> = names.iter().map(|name| player.inner(name)[0]).collect();
    // 6 + 8 + 4 + 4 wide.
    assert_eq!(across, [fx!(-9.5), fx!(-1.5), fx!(5.5), fx!(10.5)]);
}

fn add_box(player: &mut Player, list: EntityId, name: &str) {
    let id = player.world.objects.add(name);
    player.world.objects.get_mut(id).unwrap().parent = Some(list);
    player.world.place.set(id, Place::default());
    player.world.shape.set(id, Shape { size: vec2!(4, 1), ..Shape::default() });
}

/// New objects take the slots of removed ones, which can be in any order.
#[test]
fn new_things_in_a_stack_come_in_the_order_in_which_they_were_added() {
    let mut player = Player::at(MENU);
    let list = player.find("List");
    let old = ["A", "B", "C"];
    old.iter().for_each(|name| add_box(&mut player, list, name));
    player.wait(1);
    old.iter().rev().for_each(|name| player.world.objects.remove(player.find(name)));
    player.wait(1);
    let new = ["D", "E", "F"];
    new.iter().for_each(|name| add_box(&mut player, list, name));
    let slots = new.map(|name| player.find(name));
    assert!(!slots.is_sorted(), "this would say nothing about the order: {slots:?}");
    player.wait(1);
    let height = |name: &str| player.inner(name)[1];
    assert!(height("D") > height("E") && height("E") > height("F"));
}

/// Six shapes in a panel, and one that holds on to its edge.
fn grid(stack: &str) -> String {
    let shape = |number: i32| {
        let (x, y) = (number % 3, -(number / 3));
        format!(
            "\nobject 0000001{number} Cell {number}\n  in 00000002\n  place\n    position {x} {y}\n  \
             shape\n    size 2 1\n"
        )
    };
    let cells: String = (0..6).map(shape).collect();
    format!(
        "lindworm-scene 1\n\nobject 00000001 Menu\n  place\n  overlay\n\nobject 00000002 Panel\n  \
         in 00000001\n  place\n  shape\n    size 10 20\n  stack\n    gap 0.5\n    {stack}\n{cells}\n\
         object 00000003 Corner\n  in 00000002\n  place\n  shape\n    size 1 1\n  pin\n    \
         to TopRight\n"
    )
}

#[test]
fn a_grid_fills_a_panel_or_makes_it_fit() {
    let player = Player::at(&grid("columns 3\n    holds Top"));
    assert_eq!(player.inner("Cell 0"), [fx!(-2.5), fx!(9.5)], "it holds on to the top");
    assert_eq!(player.inner("Cell 5"), [fx!(2.5), fx!(8)]);
    assert_eq!(player.inner("Corner"), [fx!(4.5), fx!(9.5)], "what is pinned is left out");

    let player = Player::at(&grid("columns 2\n    fits true\n    room 1"));
    let panel = player.world.shape[player.find("Panel")].size;
    assert_eq!([panel.x, panel.y], [fx!(6.5), fx!(6)]);
    assert_eq!(player.inner("Cell 0"), [fx!(-1.25), fx!(1.5)]);
    assert_eq!(player.inner("Corner"), [fx!(2.75), fx!(2.5)], "the new edge");
}

/// Ten buttons, of which three can be seen, next to a thumb in its track.
fn long_list() -> String {
    let button = |number: i32| {
        format!(
            "\nobject 0000002{number:x} Button {number}\n  in 00000002\n  place\n  shape\n    \
             size 6 2\n  button\n"
        )
    };
    let buttons: String = (0..10).map(button).collect();
    format!(
        "lindworm-scene 1\n\nobject 00000001 Menu\n  place\n  overlay\n\nobject 00000002 List\n  \
         in 00000001\n  place\n  stack\n    gap 0\n    holds Top\n    shows 6\n    thumb 00000004\n\n\
         object 00000003 Track\n  in 00000001\n  place\n    position 5 -3\n  shape\n    size 1 6\n\n\
         object 00000004 Thumb\n  in 00000003\n  place\n  shape\n    size 1 1\n{buttons}"
    )
}

#[test]
fn a_long_list_scrolls_to_what_is_chosen() {
    let mut player = Player::at(&long_list());
    assert_eq!(player.inner("Button 0")[1], fx!(-1));
    (0..4).for_each(|_| drop(player.press(Button::Down)));
    player.wait(60);
    assert_eq!(player.chosen(), "Button 4");
    assert_eq!(player.inner("Button 4")[1], fx!(-5), "just so far that it can be seen");
    let thumb = player.world.shape[player.find("Thumb")].size.y;
    assert!((thumb - fx!(1.8)).abs() < fx!(0.01), "it is as long as the part that is seen");

    // What is cut off can neither be seen nor clicked.
    let picture = player.world.picture();
    let above = player.find("Button 0");
    let item = picture.items.iter().find(|item| item.object == above).unwrap();
    let area = item.area.expect("it is in a list");
    assert!(item.center.y > area.to.y, "{item:?}");
    assert!(player.world.click("Button 0").is_some());
    player.step(player.world.press(&[], player.place("Button 0").position));
    assert_eq!(player.chosen(), "Button 4");

    let over = player.place("Button 4").position;
    player.step(player.world.press(&[], over).with_wheel(1));
    player.wait(60);
    assert_eq!(player.inner("Button 4")[1], fx!(-6.5), "a quarter of what it shows");
    player.step(player.world.press(&[], over).with_wheel(-128));
    player.wait(60);
    assert_eq!(player.inner("Button 9")[1], fx!(-5), "no further than its end");

    // The mouse drags the thumb to the upper end.
    let end = player.place("Track").position + vec2!(0, 1.4);
    player.step(player.world.press(&[Button::MouseLeft], end));
    player.wait(60);
    assert_eq!(player.inner("Button 0")[1], fx!(-1));
    let top = player.inner("Thumb")[1];
    assert!((top - fx!(2.1)).abs() < fx!(0.01), "at the upper end of the track: {top}");
}

/// What was scrolled out lies behind the button below the list, which once followed instead of
/// it. So the last lines could not be reached without a mouse.
#[test]
fn a_long_list_goes_on_to_its_end_before_what_is_below_it() {
    let back = "\nobject 00000030 Back\n  in 00000001\n  place\n    position 0 -7\n  shape\n    \
                size 6 1\n  button\n";
    let mut player = Player::at(&(long_list() + back));
    let numbers = (0..10).map(|number| format!("Button {number}"));
    let mut all: Vec<String> = numbers.chain(["Back".to_owned()]).collect();
    for key in [Button::Down, Button::Up] {
        // Twice, so that it also gets from the end to the start.
        for name in all.iter().chain(&all) {
            assert_eq!(player.chosen(), name, "{key:?}");
            // Sometimes before the list has scrolled all the way.
            player.press(key);
        }
        player.press(if key == Button::Down { Button::Up } else { Button::Down });
        all.reverse();
    }
}

const NAME: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay
    height 10

object 00000002 Name
  in 00000001
  place
  shape
    size 6 1
  entry
    empty Your name
    keyboard keyboard
    most 5
    value_text 00000003

object 00000003 Words
  in 00000002
  place
  text

object 00000004 Done
  in 00000001
  place
    position 0 -3
  shape
    size 6 1
  button
";

const KEYBOARD: &str = "lindworm-scene 1

object 00000001 Keyboard
  place
  overlay
    height 10
    layer 1

object 00000002 Letter
  in 00000001
  place
  shape
  button
    does Type
    label Ab

object 00000003 Back
  in 00000001
  place
    position 3 0
  shape
  button
    does Delete
";

fn writer() -> Player {
    let mut player = Player::new(&[("menu", NAME), ("keyboard", KEYBOARD)]);
    player.world.add_scene("menu", Vec2::ZERO);
    player.wait(1);
    player
}

#[test]
fn a_name_can_be_written() {
    let mut player = writer();
    let name = player.find("Name");
    assert_eq!(player.text("Words"), "Your name");
    player.press(Button::Enter);
    assert!(player.world.keys.is_writing());
    player.write("a{b\n c");
    assert_eq!(player.world.entry[name].text, "ab c", "no marks and no new lines");
    player.write("def");
    player.write(&Entry::DELETE.to_string());
    assert_eq!(player.world.entry[name].text, "ab c", "five fit, and the last one went");
    let words = player.text("Words").to_owned();
    assert!(["ab c|", "ab c "].contains(&words.as_str()), "{words}");

    // `A` is a key that the rules use. The one that ends it is not for them either.
    assert_eq!(player.press(Button::A), [""; 0]);
    let down = player.world.press(&[Button::Down], Vec2::ZERO);
    player.step(down);
    assert_eq!(player.chosen(), "Name");
    assert_eq!(player.press(Button::Enter), ["written"]);
    assert_eq!((player.text("Words"), player.world.keys.is_writing()), ("ab c", false));
    assert_eq!(player.press(Button::A), ["key"]);

    // Escape brings back what was there, and closes nothing.
    player.press(Button::Enter);
    player.write("x");
    player.press(Button::Escape);
    assert_eq!(player.world.entry[name].text, "ab c");
    assert!(player.has("Menu"));

    // A click somewhere else ends it, and also counts there.
    player.press(Button::Enter);
    let down = player.world.click("Done").unwrap();
    assert_eq!(player.step(down), ["written"]);
    let up = player.world.click("Done").unwrap();
    assert_eq!(player.step(up), ["pressed Done"]);
}

#[test]
fn a_controller_writes_with_a_keyboard_on_the_screen() {
    let mut player = writer();
    let name = player.find("Name");
    let press = |player: &mut Player, key: Button| {
        let mut log = player.step(Pad::new([key].into_iter(), [0, 0]).with_controller(true));
        log.extend(player.step(Pad::default().with_controller(true)));
        log
    };
    press(&mut player, Button::Enter);
    assert!(player.has("Keyboard"));
    press(&mut player, Button::Enter);
    press(&mut player, Button::Enter);
    press(&mut player, Button::Right);
    press(&mut player, Button::Enter);
    assert_eq!(player.world.entry[name].text, "AbA");
    assert_eq!(press(&mut player, Button::Escape), ["written"]);
    assert!(!player.has("Keyboard") && player.has("Menu") && !player.world.keys.is_writing());
}

const TABS: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay
    height 10
    hint_text 00000008

object 00000002 Sound tab
  in 00000001
  place
    position 0 4
  shape
  button
    does ShowPage
    hint About sound
    page 00000005

object 00000003 Pages
  in 00000001
  pages

object 00000004 Picture page
  in 00000003

object 00000005 Sound page
  in 00000003

object 00000006 In picture
  in 00000004
  place
  shape
  button

object 00000007 In sound
  in 00000005
  place
  shape
  button

object 00000008 Hint
  in 00000001
  place
  text
";

#[test]
fn only_one_page_is_there_at_a_time() {
    let mut player = Player::at(TABS);
    let is_drawn = |player: &Player, name: &str| {
        let id = player.find(name);
        player.world.picture().items.iter().any(|item| item.object == id)
    };
    assert!(is_drawn(&player, "In picture") && !is_drawn(&player, "In sound"));
    assert_eq!((player.chosen(), player.text("Hint")), ("Sound tab", "About sound"));
    player.press(Button::Down);
    assert_eq!((player.chosen(), player.text("Hint")), ("In picture", ""));
    player.press(Button::Up);
    player.press(Button::Enter);
    assert!(!is_drawn(&player, "In picture") && is_drawn(&player, "In sound"));
    player.press(Button::Down);
    assert_eq!(player.chosen(), "In sound");
    assert_eq!(player.world.click("In picture"), None);
}

const THREE_TABS: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay
    height 10

object 00000002 A tab
  in 00000001
  place
    position -4 4
  shape
  button
    does ShowPage
    page 00000006

object 00000003 B tab
  in 00000001
  place
    position 0 4
  shape
  button
    does ShowPage
    page 00000007

object 00000004 C tab
  in 00000001
  place
    position 4 4
  shape
  button
    does ShowPage
    page 00000008

object 00000005 Pages
  in 00000001
  pages

object 00000006 A page
  in 00000005

object 00000007 B page
  in 00000005

object 00000008 C page
  in 00000005

object 00000009 In A
  in 00000006
  place
  shape
  button

object 0000000a In B
  in 00000007
  place
  shape
  button

object 0000000b In C
  in 00000008
  place
  shape
  button
";

/// Someone in a game with the actions that turn pages, before the menu is there.
fn turning_pages(menu: &str) -> Player {
    let text = "lindworm-actions 1\n\nbutton menu_next_page\n  E\n\nbutton menu_last_page\n  Q\n";
    let actions = Actions::parse(text).unwrap();
    let (world, _) = World::load(1, &Scene { actions, ..scenes(&[("menu", menu)]) });
    Player { world, tick: 0, pad: Pad::default() }
}

/// Does one of those actions, and tells what is chosen then.
fn turn(player: &mut Player, action: &str) -> String {
    let pad = player.world.act(&[action], &[], Vec2::ZERO);
    player.step(pad);
    player.step(Pad::default());
    player.chosen().to_owned()
}

/// Pages without tabs, with buttons of their own that lead on. The last one has nothing.
const WIZARD: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay
    height 10

object 00000002 Pages
  in 00000001
  pages

object 00000003 A page
  in 00000002

object 00000004 B page
  in 00000002

object 00000005 C page
  in 00000002

object 00000006 D page
  in 00000002

object 00000007 Next A
  in 00000003
  place
  shape
  button
    does ShowPage
    page 00000004

object 00000008 Next B
  in 00000004
  place
  shape
  button
    does ShowPage
    page 00000005

object 00000009 Back C
  in 00000005
  place
  shape
  button
    does ShowPage
    page 00000003
";

#[test]
fn buttons_on_the_pages_are_no_tabs() {
    let mut player = turning_pages(WIZARD);
    player.world.add_scene("menu", Vec2::ZERO);
    // One tick shows the first page, and in the next one there is something to choose on it.
    player.wait(2);
    assert_eq!(player.chosen(), "Next A");
    assert_eq!(turn(&mut player, "menu_next_page"), "Next B");
    assert_eq!(turn(&mut player, "menu_next_page"), "Back C");
    // From a page with nothing to choose, there would be no way back.
    assert_eq!(turn(&mut player, "menu_next_page"), "Back C");
    assert_eq!(turn(&mut player, "menu_last_page"), "Next B");
    assert_eq!(turn(&mut player, "menu_last_page"), "Next A");
}

#[test]
fn pages_turn_in_the_order_of_their_tabs_and_not_to_a_locked_one() {
    let mut player = turning_pages(THREE_TABS);
    // What was there before leaves places behind, which new objects take in the other order.
    let gone: Vec<EntityId> = (0..20).map(|_| player.world.objects.add("gone")).collect();
    gone.iter().rev().for_each(|id| player.world.objects.remove(*id));
    player.wait(1);
    player.world.add_scene("menu", Vec2::ZERO);
    player.wait(1);
    assert_eq!(player.chosen(), "A tab");
    assert_eq!(turn(&mut player, "menu_next_page"), "In B");
    assert_eq!(turn(&mut player, "menu_next_page"), "In C");
    assert_eq!(turn(&mut player, "menu_next_page"), "In A");
    assert_eq!(turn(&mut player, "menu_last_page"), "In C");
    assert_eq!(turn(&mut player, "menu_next_page"), "In A");
    // What cannot be clicked cannot be turned to.
    let second = player.find("B tab");
    player.world.button[second].off = true;
    assert_eq!(turn(&mut player, "menu_next_page"), "In C");
}

#[test]
fn a_bar_glides_to_its_value() {
    let bar = |more: &str| {
        format!(
            "lindworm-scene 1\n\nobject 00000001 Health\n  place\n  shape\n    size 5 1\n  bar\n    \
             fill 00000002\n    most 4\n    rest 00000003\n    room 0.5\n    value 4\n    \
             value_text 00000004\n    {more}\n\nobject 00000002 Fill\n  in 00000001\n  place\n  shape\n\n\
             object 00000003 Rest\n  in 00000001\n  place\n  shape\n\n\
             object 00000004 Words\n  in 00000001\n  place\n  text\n"
        )
    };
    // It needs no overlay, and is full at once.
    let mut player = Player::at(&bar("glides true"));
    let health = player.find("Health");
    let width = |player: &Player, name: &str| player.world.shape[player.find(name)].size.x;
    assert_eq!((width(&player, "Fill"), player.inner("Fill")[0]), (fx!(4), fx!(0)));
    player.world.bar[health].value = fx!(1);
    player.wait(3);
    let [fill, rest] = ["Fill", "Rest"].map(|name| width(&player, name));
    assert!(fx!(1) < fill && fill < rest && rest < fx!(4), "{fill} {rest}");
    player.wait(200);
    assert_eq!((width(&player, "Fill"), player.inner("Fill")[0]), (fx!(1), fx!(-1.5)));
    assert_eq!((width(&player, "Rest"), player.text("Words")), (fx!(1), "1 / 4"));

    let mut player = Player::at(&bar("glides false\n    percent true"));
    let health = player.find("Health");
    player.world.bar[health].value = fx!(-7);
    player.wait(1);
    assert_eq!((width(&player, "Fill"), player.text("Words")), (fx!(0), "0 %"));
}

#[test]
fn what_is_pinned_holds_on_to_the_edge_of_every_window() {
    let hearts = "lindworm-scene 1\n\nobject 00000001 Hud\n  place\n  overlay\n\n\
                  object 00000002 Heart\n  in 00000001\n  place\n  shape\n    size 2 2\n  pin\n    \
                  away 1 0.5\n    to TopLeft\n";
    let mut player = Player::at(hearts);
    let edge = |x: Fx, y: Fx| [x + fx!(2), y - fx!(1.5)];
    let is_at = |[x, y]: [Fx; 2], [right, up]: [Fx; 2]| {
        (x - right).abs() < fx!(0.01) && (y - up).abs() < fx!(0.01)
    };
    let normal = Fx::ratio(160, 9);
    assert!(is_at(player.inner("Heart"), edge(-normal, fx!(10))));
    // As wide as it is high, so that more can be seen above and below.
    player.step(Pad::default().with_window(Pad::WINDOW_UNIT));
    assert!(is_at(player.inner("Heart"), edge(-normal, normal)));
    player.step(Pad::default().with_window(2 * Pad::WINDOW_UNIT));
    assert!(is_at(player.inner("Heart"), edge(fx!(-20), fx!(10))));

    // Twice as large, so half as much fits.
    player.world.settings.interface_size = fx!(2);
    player.step(Pad::default().with_window(2 * Pad::WINDOW_UNIT));
    assert!(is_at(player.inner("Heart"), edge(fx!(-10), fx!(5))));
    assert_eq!(player.place("Heart").scale, vec2!(1, 1), "the camera shows half of 20");
    let camera = player.place("Camera").position;
    assert_eq!(player.place("Hud").position, camera);
}

#[test]
fn a_game_without_an_interface_keeps_its_hashes() {
    let parts = |world: &World| {
        let mut names = Vec::new();
        world.hash_parts(&mut |name, _| names.push(name));
        names
    };
    let mut player = Player::new(&[]);
    player.wait(1);
    let without = parts(&player.world);
    assert!(!without.contains(&"overlay") && without.contains(&"the pause"));
    let with = Player::new(&[("menu", MENU)]);
    assert_eq!(parts(&with.world)[..without.len()], without);
    assert!(parts(&with.world).contains(&"overlay"), "from the start, so that the parts stay");
    // Rules can also make one.
    let id = player.world.objects.add("Bar");
    player.world.bar.set(id, Default::default());
    assert!(parts(&player.world).contains(&"bar"));
}

/// Everything at once, with numbers that nobody would choose.
#[test]
fn any_keys_and_any_values_give_the_same_run_again() {
    let wild = MENU.replace(
        "gap 1",
        "columns 2147483647\n    gap -2147483648\n    room 2147483647\n    shows 0.1",
    );
    let menus = [&long_list(), NAME, TABS, MORE, &wild, &grid("columns -5\n    fits true")];
    for (seed, menu) in (1..).zip(menus) {
        let main = format!("{GAME}\nobject 00000009 Copy\n  from menu\n");
        let others = [("menu", menu), ("more", MORE), ("keyboard", KEYBOARD)];
        let scene = Scene { others: scenes(&others).others, ..Scene::parse(&main).unwrap() };
        let mut recording = Recording::<World>::new(seed, &scene);
        let mut player = RandomPlayer::new(seed, &scene.actions);
        (0..900).for_each(|_| recording.push(&[player.press()]));
        check_rollback(&recording, 5).unwrap();
        check_rebuild(&recording, 7).unwrap();
        check_independent(&recording).unwrap();
        let mut sim = Sim::<World>::new(seed, &scene);
        recording.ticks().for_each(|pads| sim.step(pads));
        assert!(sim.game().tick == 900);
    }
}

/// Texts have no size, so they go to the side of their space that they are written from.
#[test]
fn a_text_in_a_stack_begins_at_its_edge() {
    let mut player = Player::at(MENU);
    let list = player.find("List");
    let id = player.world.objects.add("Words");
    player.world.objects.get_mut(id).unwrap().parent = Some(list);
    player.world.place.set(id, Place::default());
    let align = lindworm::Align::Left;
    player.world.text.set(id, Text { align, ..Text::default() });
    player.wait(1);
    assert_eq!(player.inner("Words")[0], fx!(-4), "the slider is 8 wide");
}

/// A row with its words on the left and its bar on the right.
const ROW: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay

object 00000002 Music
  in 00000001
  place
  shape
    size 18 1
  slider
    bar 00000003
    sets Volume
    step 0.25

object 00000003 Bar
  in 00000002
  place
    position 4 0
  shape
    size 8 0.4
";

#[test]
fn a_click_on_the_words_of_a_slider_only_chooses_it() {
    let mut player = Player::at(ROW);
    let row = player.place("Music");
    let volume = |player: &Player| player.world.sounds.volume("all");
    let words = row.point(vec2!(-7, 0));
    player.step(player.world.press(&[Button::MouseLeft], words));
    player.step(player.world.press(&[Button::MouseLeft], row.point(vec2!(-6, 0))));
    player.step(player.world.press(&[], words));
    assert_eq!((player.chosen(), volume(&player)), ("Music", fx!(1)));
    // The bar is thin, so a little above it counts too.
    player.step(player.world.press(&[Button::MouseLeft], row.point(vec2!(4, 0.4))));
    assert_eq!(volume(&player), fx!(0.5));
}

#[test]
fn a_level_can_wait_for_the_player_after_a_menu_that_paused_the_game() {
    let menu = MENU.replace("does Open\n    scene more", "does OpenLevel\n    scene cave");
    let cave = "lindworm-scene 1\n\nobject 00000001 Start\n  place\n  overlay\n    pauses true\n";
    let mut player = Player::new(&[("menu", &menu), ("cave", cave)]);
    player.world.add_scene("menu", Vec2::ZERO);
    player.wait(2);
    assert!(player.world.is_paused());
    player.press(Button::Down);
    player.press(Button::Enter);
    player.wait(2);
    assert_eq!(player.world.level(), Some("cave"));
    assert!(player.world.is_paused(), "its own overlay is there");
    player.world.open_level("menu");
    player.world.objects.remove(player.find("Start"));
    player.wait(2);
    assert!(player.world.is_paused());
    player.press(Button::Escape);
    player.wait(1);
    assert!(!player.world.is_paused());
}

#[test]
fn a_menu_leaves_the_pause_of_a_rule_alone() {
    let mut player = Player::new(&[("menu", MENU), ("more", MORE)]);
    let mut open_and_close = |during: fn(&mut World)| {
        player.world.add_scene("menu", Vec2::ZERO);
        player.wait(2);
        assert!(player.world.is_paused());
        during(&mut player.world);
        player.press(Button::Escape);
        player.wait(2);
        assert!(!player.has("Menu"));
        player.world.is_paused()
    };
    assert!(!open_and_close(|_| {}));
    assert!(open_and_close(World::pause), "a rule paused it meanwhile");
    assert!(open_and_close(|_| {}), "and it was paused before");
    assert!(!open_and_close(World::resume));
}

#[test]
fn a_stack_in_a_stack_takes_its_place_whatever_it_holds_on_to() {
    let menu = |holds: &str| {
        let button = |number: i32, parent: i32, y: i32| {
            format!(
                "\nobject 0000001{number} Button {number}\n  in 0000000{parent}\n  place\n    \
                 position 0 {y}\n  shape\n    size 6 2\n  button\n"
            )
        };
        let buttons = [(1, 2, 9), (2, 3, 2), (3, 3, 1), (4, 2, -9)];
        let buttons: String = buttons.map(|(number, parent, y)| button(number, parent, y)).concat();
        format!(
            "lindworm-scene 1\n\nobject 00000001 Menu\n  place\n  overlay\n\nobject 00000002 List\n  \
             in 00000001\n  place\n  stack\n    gap 0\n    shows 4\n\nobject 00000003 Inner\n  \
             in 00000002\n  place\n  stack\n    gap 0\n    holds {holds}\n{buttons}"
        )
    };
    let heights = |holds: &str| {
        let mut player = Player::at(&menu(holds));
        let height = |player: &Player, number: i32| {
            player.place(&format!("Button {number}")).position.y - fx!(50)
        };
        let first = [1, 2, 3, 4].map(|number| height(&player, number));
        (0..2).for_each(|_| drop(player.press(Button::Down)));
        player.wait(60);
        (first, height(&player, 3))
    };
    // Four of them, 2 high each, and half as large in the world.
    assert_eq!(heights("Middle"), ([fx!(0.5), fx!(-0.5), fx!(-1.5), fx!(-2.5)], fx!(-0.5)));
    assert_eq!(heights("Top"), heights("Middle"));
    assert_eq!(heights("BottomRight"), heights("Middle"));
}

#[test]
fn pages_take_as_much_space_as_what_is_on_the_page() {
    let menu = "lindworm-scene 1\n\nobject 00000001 Menu\n  place\n  overlay\n\n\
                object 00000002 Panel\n  in 00000001\n  place\n  shape\n  stack\n    fits true\n    \
                gap 0\n\nobject 00000003 Pages\n  in 00000002\n  place\n  pages\n\n\
                object 00000004 Page\n  in 00000003\n  place\n  stack\n    gap 0\n    holds Top\n\n\
                object 00000005 One\n  in 00000004\n  place\n  shape\n    size 6 2\n\n\
                object 00000006 Two\n  in 00000004\n  place\n  shape\n    size 6 2\n";
    let player = Player::at(menu);
    assert_eq!(player.world.shape[player.find("Panel")].size, vec2!(6, 4));
    let height = |name: &str| player.place(name).position.y - fx!(50);
    assert_eq!([height("One"), height("Two")], [fx!(0.5), fx!(-0.5)], "inside of the panel");
}

#[test]
fn large_numbers_are_written_in_full() {
    let bar = "lindworm-scene 1\n\nobject 00000001 Health\n  place\n  shape\n  bar\n    most 8000\n    \
               value 5000.5\n    value_text 00000002\n\nobject 00000002 Words\n  in 00000001\n  \
               place\n  text\n";
    let mut player = Player::at(bar);
    assert_eq!(player.text("Words"), "5000.5 / 8000");
    let health = player.find("Health");
    player.world.bar[health].value = fx!(-32000);
    player.wait(1);
    assert_eq!(player.text("Words"), "-32000 / 8000");
}

/// The slot of an object says nothing about when it was added.
#[test]
fn the_menu_that_was_opened_last_is_on_top() {
    let menu = |name: &str| {
        format!(
            "lindworm-scene 1\n\nobject 00000001 {name}\n  place\n  overlay\n\n\
             object 00000003 {name} panel\n  in 00000001\n  place\n  shape\n    order -1\n\n\
             object 00000002 {name} button\n  in 00000001\n  place\n  shape\n    size 6 2\n  \
             button\n    does Open\n    scene third\n"
        )
    };
    let [first, second, third] = ["First", "Second", "Third"].map(menu);
    let scenes = [("first", &*first), ("second", &*second), ("third", &*third)];
    let mut player = Player::new(&scenes);
    let old = [0, 1, 2, 3].map(|_| player.world.objects.add("Bullet"));
    let first = player.world.add_scene("first", Vec2::ZERO);
    player.wait(1);
    old.into_iter().for_each(|bullet| player.world.objects.remove(bullet));
    player.wait(1);
    let second = player.world.add_scene("second", Vec2::ZERO);
    assert!(second < first, "this would say nothing about the order");
    player.wait(1);
    let hero = player.find("Hero");
    player.world.shape.set(hero, Shape { order: 5, ..Shape::default() });
    let picture = player.world.picture();
    let names = picture.items.iter().map(|item| player.world.objects.name(item.object));
    let names: Vec<&str> = names.collect();
    let expected = ["Hero", "First panel", "First button", "Second panel", "Second button"];
    assert_eq!(names, expected, "from the bottom to the top");
    assert_eq!(player.press(Button::Enter), ["pressed Second button", "key"]);
    // A button puts what it opens over its own menu, with everything in it.
    let third = player.find("Third");
    assert_eq!(player.world.overlay[third].layer, 1);
    assert_eq!(player.press(Button::Enter), ["pressed Third button", "key"]);
}

#[test]
fn keys_work_however_close_the_camera_is() {
    let mut player = Player::at(&MENU.replace("overlay\n", "overlay\n    height 50\n"));
    let camera = player.find("Camera");
    player.world.camera[camera].height = fx!(1);
    player.wait(1);
    let mut chosen = vec![player.chosen().to_owned()];
    for _ in 0..3 {
        player.press(Button::Down);
        chosen.push(player.chosen().to_owned());
    }
    assert_eq!(chosen, ["Resume", "More", "Volume", "Resume"]);
}

/// What is hidden leaves no gap, and nobody can get to it.
#[test]
fn a_hidden_line_of_a_menu_is_not_there_for_the_player() {
    let mut player = Player::at(MENU);
    let places = |player: &Player| {
        let place = |name| player.world.place[player.find(name)].position.y;
        [place("Resume"), place("More"), place("Volume")]
    };
    let [first, second, _] = places(&player);
    let resume = player.find("Resume");
    let hidden = lindworm::Drawing { hidden: true, ..lindworm::Drawing::default() };
    player.world.drawing.set(resume, hidden);
    player.wait(1);
    let [_, more, volume] = places(&player);
    assert!(more > second, "the ones below come up, {more} {second}");
    assert_eq!(more - volume, first - second);
    for _ in 0..4 {
        player.press(Button::Down);
        assert_ne!(player.chosen(), "Resume");
    }
    player.world.drawing[resume].hidden = false;
    player.wait(1);
    assert_eq!(places(&player)[0], first, "it still has its turn");
}
