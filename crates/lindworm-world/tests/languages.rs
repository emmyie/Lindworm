//! A game in several languages. Rules must never notice which one is shown.

extern crate lindworm_world as lindworm;

use lindworm::{Button, Look, Pad, Project, Scene, Sim, StateHash, StateHasher, Vec2, with_values};

/// Counts, and says something new as soon as all letters are there.
fn count(world: &mut World) {
    let tick = world.tick;
    for (_, text) in world.text.iter_mut() {
        if text.text.starts_with("Wave") {
            text.say_with("Wave {wave}", &[("wave", &(tick / 10))]);
        }
        if text.text == "Look out" && text.is_over() {
            world.log.write(format!("over at {tick}"));
        }
    }
}

lindworm::project! {
    components {}
    systems { count }
}

const GAME: &str = "lindworm-scene 1

object 00000001 Counter
  place
  text
    text Wave

object 00000002 Warning
  place
  text
    text Look out
    speed 10

object 00000003 Menu
  place
  overlay

object 00000004 Language
  in 00000003
  place
  shape
    size 6 2
  picker
    label Language
    label_text 00000005
    sets Language
    value_text 00000006

object 00000005 Label
  place
  text

object 00000006 Value
  place
  text

object 00000007 Name
  in 00000003
  place
    position 0 -3
  shape
    size 6 2
  entry
    text Language
    value_text 00000008

object 00000008 Written
  place
  text
";

const DUTCH: &str = "lindworm-language 1

text Language
  as Taal

text Look out
  as Kijk goed uit!

text Wave {wave}
  as {wave}e golf
";

fn scene(language: &str) -> Scene {
    let scene = Scene::parse(GAME).unwrap();
    let mut scene =
        scene.with_languages(&[("de", "lindworm-language 1\n"), ("nl", DUTCH)]).unwrap();
    scene.chosen.settings.language = language.to_owned();
    scene
}

fn hash(value: &impl StateHash) -> u64 {
    let mut hasher = StateHasher::new();
    value.hash_into(&mut hasher);
    hasher.finish()
}

/// What is on the screen, in the order of the objects, with only the letters that are there.
fn shown(sim: &Sim<World>) -> Vec<String> {
    let mut items = sim.game().picture().items;
    items.sort_by_key(|item| item.object);
    let texts = items.into_iter().filter_map(|item| match item.look {
        Look::Text(text) => {
            let words = sim.game().blocks().scenes.in_language(&text.text, "").into_owned();
            let words = words.replace("{wave=", "").replace('}', "");
            Some(words.chars().take(text.shown.map_or(99, |shown| shown as _)).collect())
        }
        _ => None,
    });
    texts.collect()
}

#[test]
fn everything_is_shown_in_the_language_of_the_player() {
    let mut sim = Sim::<World>::new(1, &scene("nl"));
    assert_eq!(shown(&sim)[2..4], ["Taal", "< Nederlands >"], "also before the first tick");
    for _ in 0..25 {
        sim.step(&[Pad::default()]);
    }
    // Four of 8 letters are there, which are 7 of 14.
    let words = ["2e golf", "Kijk go", "Taal", "< Nederlands >", "Language"];
    assert_eq!(shown(&sim), words, "what the player typed stays as it is");
}

#[test]
fn a_picker_offers_every_language_and_changes_it() {
    let mut sim = Sim::<World>::new(1, &scene(""));
    let press = |sim: &mut Sim<World>, buttons: &[Button]| {
        let pad = sim.game().press(buttons, Vec2::ZERO);
        sim.step(&[pad]);
        sim.step(&[Pad::default()]);
    };
    press(&mut sim, &[]);
    assert_eq!(shown(&sim)[2..4], ["Language", "< English >"]);
    for (code, label, name) in [
        ("de", "Language", "< Deutsch >"),
        ("nl", "Taal", "< Nederlands >"),
        ("en", "Language", "< English >"),
    ] {
        press(&mut sim, &[Button::Right]);
        assert_eq!(sim.game().settings.language, code);
        assert_eq!(shown(&sim)[2..4], [label, name]);
    }
}

#[test]
fn rules_and_hashes_are_the_same_in_every_language() {
    let run = |scene: &Scene| {
        let mut sim = Sim::<World>::new(1, scene);
        let mut found = Vec::new();
        for _ in 0..90 {
            sim.step(&[Pad::default()]);
            let mut world = sim.game().clone();
            // The choice itself is a setting, which rules can read, and the menu shows it.
            world.settings.language.clear();
            world.picker.ids().into_iter().for_each(|id| world.picker[id].picked = 0);
            for (_, text) in world.text.iter_mut().filter(|(_, text)| text.text.starts_with('<')) {
                text.text.clear();
            }
            found.push((world.log.lines().to_vec(), hash(&world)));
        }
        found
    };
    let english = run(&scene(""));
    assert!(english.iter().any(|(log, _)| log == &["over at 50"]));
    assert_eq!(run(&scene("nl")), english);

    // Without a language, a game keeps the hashes that it had before there were any.
    let mut settings = lindworm::Settings::default();
    let before = hash(&settings);
    settings.language = "nl".to_owned();
    assert_ne!(hash(&settings), before);
}

#[test]
fn a_run_contains_the_languages() {
    let mut start = scene("nl");
    start.languages[1].texts.get_mut("Language").unwrap().must_check = true;
    assert_eq!(Scene::parse(&start.write()).unwrap(), start);
}

#[test]
fn a_text_can_be_asked_for_with_values_before_there_are_any() {
    let text = with_values("Wave {wave} of {all}", &[("wave", &3)]);
    assert_eq!(scene("nl").in_language(&text, ""), "Wave {wave=3} of {all}");
}
