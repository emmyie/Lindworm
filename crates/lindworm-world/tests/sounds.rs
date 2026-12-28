//! What there is to hear follows from the state alone, so it is the same whenever a run
//! is repeated.

extern crate lindworm_world as lindworm;

use lindworm::{
    Button, Chosen, Effects, Fx, Pad, Play, Project, Saved, Scene, Settings, Sound, StateHash,
    StateHasher, fx, vec2,
};
use lindworm_run::{History, check_independent, check_rollback};

fn make_noise(world: &mut World) {
    if world.keys.pressed(Button::Space) {
        world.sounds.play("jump.wav");
        world.sounds.play_at(Sound { vary: fx!(0.1), ..Sound::of("hit.wav") }, vec2!(5, 2));
    }
    if world.keys.pressed(Button::E) {
        world.sounds.play_music("fight.ogg");
    }
    if world.keys.pressed(Button::Q) {
        world.sounds.stop_music();
        world.sounds.set_volume("music", fx!(0.5));
        world.sounds.set_volume("all", fx!(0.5));
    }
    if world.keys.pressed(Button::A) {
        world.sounds.play("step1.wav, step2.wav, step3.wav");
    }
    if world.keys.pressed(Button::Enter) {
        world.open_level("cave");
    }
    if world.keys.pressed(Button::R) {
        world.restart();
    }
}

lindworm::project! {
    components {}
    systems {
        make_noise,
    }
}

const GAME: &str = "lindworm-scene 1

object 00000001 Camera
  place
    position 1 0
  camera
    height 10

object 00000002 Band
  sound
    file theme.ogg
    play Music
    volume 0.5

level field

scene cave

object 00000001 Drip
  sound
    file drip.wav

object 00000002 Band
  sound
    file cave.ogg
    play Music

scene field

object 00000001 Stream
  place
    position 3 0
  sound
    file stream.ogg
    play Loop
    reach 4

object 00000002 Bird
  sound
    file bird.wav
";

/// Presses each key at its tick, and returns what is heard in every tick, such as
/// `bird.wav, theme.ogg 3` for a sound that starts and one that goes on since 3 ticks.
fn play(keys: &[(u32, Button)], ticks: u32) -> (Vec<String>, History<World>) {
    let scene = Scene::parse(GAME).unwrap();
    assert_eq!(World::load(1, &scene).1, []);
    let mut history = History::<World>::new(1, &scene);
    let heard = (0..ticks).map(|tick| {
        let held = keys.iter().filter(|(at, _)| *at == tick).map(|(_, key)| *key);
        history.push(&[Pad::new(held, [0, 0])]).unwrap();
        now(&history, tick + 1)
    });
    (heard.collect(), history)
}

fn now(history: &History<World>, tick: u32) -> String {
    let now = history.at(tick).game().soundscape();
    let played = now.played.iter().map(|heard| heard.file.clone());
    let going = now.going.iter().map(|going| format!("{} {}", going.heard.file, going.age));
    played.chain(going).collect::<Vec<_>>().join(", ")
}

#[test]
fn objects_play_once_again_and_again_or_as_music() {
    let (heard, _) = play(&[(2, Button::Enter)], 5);
    assert_eq!(
        heard,
        [
            "bird.wav, stream.ogg 0, theme.ogg 0",
            "stream.ogg 1, theme.ogg 1",
            // The loop is gone with its level. The music goes on until there is other.
            "theme.ogg 2",
            "drip.wav, cave.ogg 0",
            "cave.ogg 1",
        ]
    );
}

#[test]
fn rules_play_sounds_and_music() {
    let keys = [(1, Button::E), (3, Button::E), (4, Button::Space), (5, Button::Q)];
    let (heard, _) = play(&keys, 7);
    let expected = [
        "bird.wav, stream.ogg 0, theme.ogg 0",
        "stream.ogg 1, fight.ogg 0",
        "stream.ogg 2, fight.ogg 1",
        // It does not start over if it is asked for again.
        "stream.ogg 3, fight.ogg 2",
        "jump.wav, hit.wav, stream.ogg 4, fight.ogg 3",
        "stream.ogg 5",
        "stream.ogg 6",
    ];
    assert_eq!(heard, expected);
}

#[test]
fn a_new_round_keeps_volumes_and_music() {
    let keys = [(1, Button::Q), (2, Button::E), (3, Button::R)];
    let (_, history) = play(&keys, 5);
    // The main scene plays its own music again, as loud as the player wants it.
    let music = |tick: u32| {
        let now = history.at(tick).game().soundscape();
        let going = now.going.into_iter().find(|going| going.object.is_none()).unwrap();
        (going.heard.file, going.heard.volume)
    };
    assert_eq!(music(1), ("theme.ogg".to_owned(), fx!(0.5)));
    assert_eq!(music(3), ("fight.ogg".to_owned(), fx!(0.25)));
    assert_eq!(music(5), ("theme.ogg".to_owned(), fx!(0.125)));
}

#[test]
fn a_place_is_seen_from_the_middle_of_the_view() {
    let (_, history) = play(&[(1, Button::Space)], 2);
    let now = history.at(2).game().soundscape();
    let [jump, hit] = now.played.as_slice() else { panic!("{now:?}") };
    assert_eq!((jump.place, jump.pitch), (None, Fx::ONE));
    // Without a reach, it is a little more than what the camera shows.
    assert_eq!(hit.place, Some((vec2!(4, 2), fx!(15))));
    assert!(hit.pitch != Fx::ONE && (hit.pitch - Fx::ONE).abs() <= fx!(0.1), "{}", hit.pitch);
    assert_eq!(now.going[0].heard.place, Some((vec2!(2, 0), fx!(4))));
}

#[test]
fn going_back_and_repeating_sounds_the_same() {
    let keys = [(3, Button::Space), (5, Button::E), (9, Button::Enter), (15, Button::R)];
    let (heard, history) = play(&keys, 30);
    for (tick, heard) in (1..=30).rev().zip(heard.iter().rev()) {
        assert_eq!(now(&history, tick), *heard);
    }
    check_rollback(history.recording(), 8).unwrap();
    check_independent(history.recording()).unwrap();
}

#[test]
fn a_sound_of_a_rule_is_only_heard_once() {
    let sound = Sound { play: Play::Loop, ..Sound::of("engine.wav") };
    let mut sounds = lindworm::Sounds::default();
    sounds.play(sound);
    assert_eq!(sounds.music(), None);
    sounds.play_music("theme.ogg");
    assert_eq!(sounds.music(), Some("theme.ogg"));
}

#[test]
fn a_game_starts_with_what_was_chosen_the_last_time() {
    let volumes = vec![("music".to_owned(), fx!(0.3)), ("my voices".to_owned(), Fx::ZERO)];
    let mut settings = Settings::default();
    settings.set("shake", fx!(0.5));
    let mut saved = Saved::default();
    saved.set("gold", 40_000);
    saved.set_list("heroes", ["the knight", "the mage"]);
    let chosen =
        Chosen { volumes: volumes.clone(), settings: settings.clone(), saved: saved.clone() };
    let scene = Scene { chosen, ..Scene::parse(GAME).unwrap() };
    assert_eq!(Scene::parse(&scene.write()).unwrap(), scene);
    let mut history = History::<World>::new(1, &scene);
    for key in [Button::Up, Button::R, Button::Up] {
        history.push(&[Pad::new([key].into_iter(), [0, 0])]).unwrap();
    }
    let end = history.at(3);
    assert_eq!(end.game().sounds.volumes(), volumes);
    assert_eq!(end.game().settings, settings);
    assert_eq!(end.game().saved, saved);
    let music = &end.game().soundscape().going.pop().unwrap().heard;
    assert_eq!((music.file.as_str(), music.volume), ("theme.ogg", fx!(0.3) * fx!(0.5)));
}

/// A key of the system or the browser can do that, and rules only know their inputs.
#[test]
fn the_setting_follows_when_the_window_was_switched() {
    let mut history = History::<World>::new(1, &Scene::parse(GAME).unwrap());
    let (switched, same) = (Pad::default().with_switched_window(), Pad::default());
    for (tick, (pad, is_full)) in (1..).zip([(switched, true), (same, true), (switched, false)]) {
        history.push(&[pad]).unwrap();
        assert_eq!(history.at(tick).game().settings.full_screen, is_full, "tick {tick}");
    }
}

/// Steps are not the same twice in a row, and all of them are heard sometimes.
#[test]
fn one_of_several_files_is_played_by_chance() {
    let keys: Vec<(u32, Button)> = (1..60).step_by(2).map(|tick| (tick, Button::A)).collect();
    let (heard, history) = play(&keys, 60);
    let steps: Vec<&str> =
        heard.iter().filter_map(|now| now.split(", ").find(|it| it.starts_with("step"))).collect();
    assert_eq!(steps.len(), 30);
    assert!(steps.windows(2).all(|pair| pair[0] != pair[1]), "{steps:?}");
    for file in ["step1.wav", "step2.wav", "step3.wav"] {
        assert!(steps.contains(&file), "{file} is never heard");
    }
    check_rollback(history.recording(), 8).unwrap();
}

#[test]
fn a_loop_with_several_files_stays_with_one_of_them() {
    let mut world = World::empty(1);
    let loops = Sound { play: Play::Loop, vary: fx!(0.1), ..Sound::of("a.ogg, b.ogg, c.ogg") };
    for _ in 0..20 {
        let id = world.objects.add("Wind");
        world.sound.set(id, Sound { age: 1, ..loops.clone() });
    }
    let files = |world: &World| -> Vec<String> {
        world.soundscape().going.into_iter().map(|going| going.heard.file).collect()
    };
    let before = files(&world);
    assert_eq!(before.len(), 20);
    world.sound.iter_mut().for_each(|(_, sound)| sound.vary = Fx::ZERO);
    assert_eq!(files(&world), before);
}

#[test]
fn music_with_several_files_stays_with_one_of_them() {
    let mut sounds = lindworm::Sounds::default();
    sounds.play_music("day.ogg, night.ogg");
    let chosen = sounds.music().unwrap().to_owned();
    assert!(["day.ogg", "night.ogg"].contains(&chosen.as_str()));
    for _ in 0..5 {
        sounds.play_music("day.ogg, night.ogg");
        assert_eq!(sounds.music(), Some(chosen.as_str()));
    }
}

const ROOMS: &str = "lindworm-scene 1

object 00000001 Camera
  place
    position 0 0
  camera
    height 10

object 00000002 Cave
  place
    position 10 0
  acoustics
    size 6 4
    hall 0.5
    hall_size 0.9
    echo 0.25

object 00000003 Well
  place
    position 10 0
  acoustics
    size 1 1
    hall 0.75
    hall_size 0.2
    dull 0.5

object 00000004 Fog
  place
    position -10 0
  acoustics
    size 0 0
    dull 0.25
    group all

object 00000005 Nothing
  place
    position 10 0
  acoustics
    size 2 2
    group music
";

fn hash(world: &World) -> u64 {
    let mut hasher = StateHasher::default();
    world.hash_into(&mut hasher);
    hasher.finish()
}

/// What happens to each group of sounds with the camera at `x`.
fn effects_at(x: i32) -> Vec<(String, Effects)> {
    let scene = Scene::parse(ROOMS).unwrap();
    let (mut world, problems) = World::load(1, &scene);
    assert_eq!(problems, []);
    let camera = world.camera.ids()[0];
    world.place[camera].position.x = Fx::int(x);
    world.soundscape().effects
}

#[test]
fn areas_change_what_is_heard_while_the_view_is_inside() {
    let room = Effects::default();
    let fog = ("all".to_owned(), Effects { dull: fx!(0.25), ..room });
    // Far from everything, only what is everywhere.
    assert_eq!(effects_at(0), std::slice::from_ref(&fog));
    assert_eq!(effects_at(-20), std::slice::from_ref(&fog));
    // Inside the cave, and at its very edge.
    let cave = Effects { hall: fx!(0.5), hall_size: fx!(0.9), echo: fx!(0.25), ..room };
    assert_eq!(effects_at(13), [("effects".to_owned(), cave), fog.clone()]);
    assert_eq!(effects_at(14), std::slice::from_ref(&fog));
    // In the well inside of it, the most of each counts, and the hall of the stronger one.
    let well = Effects { dull: fx!(0.5), hall: fx!(0.75), hall_size: fx!(0.2), ..cave };
    assert_eq!(effects_at(10), [("effects".to_owned(), well), fog]);
}

#[test]
fn rules_change_what_is_heard_and_can_take_it_back() {
    let scene = Scene::parse(ROOMS).unwrap();
    let (mut world, _) = World::load(1, &scene);
    let before = hash(&world);
    let under_water = Effects { dull: fx!(0.8), ..Effects::default() };
    world.sounds.set_effects("music", under_water);
    assert_eq!(world.sounds.effects("music"), under_water);
    assert_ne!(hash(&world), before);
    assert!(world.soundscape().effects.contains(&("music".to_owned(), under_water)));
    // Nothing is left of it, so a game that never asks has the same hashes as before.
    world.sounds.set_effects("music", Effects::default());
    assert_eq!(hash(&world), before);
    assert_eq!(world.sounds.effects("music"), Effects::default());
}
