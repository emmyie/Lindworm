//! Particles, tweens and transitions.

extern crate lindworm_world as lindworm;

use lindworm::{
    Angle, AreaForm, Button, Camera, Color, Does, Dot, Ease, EntityId, Follower, Form, Fx, Game,
    Lifetime, Look, Overlay, Pad, Particles, Pathfinder, Picture, Pin, Place, Plays, Project,
    PushButton, Rail, Rng, Rope, Scene, Shape, Side, Stack, Swarm, Tick, Trail, Transition, Tween,
    Vec2, fx, vec2,
};
use lindworm_run::peers::check_wrong_guesses;
use lindworm_run::{Recording, check_independent, check_rebuild, check_rollback, play};

/// Space changes the level behind a transition, and Tab pauses the game. With Enter, a rule adds a
/// menu, and with Q it lets something burst.
fn keys(world: &mut World) {
    if world.keys.pressed(Button::Enter) {
        world.add_scene("menu", Vec2::ZERO);
    }
    if world.keys.pressed(Button::Q) {
        let id = world.objects.find("Crate").unwrap();
        world.particles[id].throw(20);
        world.objects.remove(id);
    }
    if world.keys.pressed(Button::Space) {
        world.open_level_with("two", "circle");
    }
    if world.keys.pressed(Button::Tab) {
        if world.is_paused() { world.resume() } else { world.pause() }
    }
}

fn count(world: &mut World) {
    if let Some(id) = world.objects.find("Counter") {
        world.place[id].position.x += Fx::ONE;
    }
}

/// Everything at once, in every order that chance finds. Only in a scene that asks for it.
fn chaos(world: &mut World) {
    if world.objects.find("Chaos").is_none() {
        return;
    }
    let ids: Vec<EntityId> = world.objects.iter().map(|(id, _)| id).collect();
    let id = world.objects.add("junk");
    let x = world.random.between(fx!(-6), fx!(6));
    world.place.set(id, Place::at(Vec2::new(x, Fx::ONE)));
    let (follows, removes) = (world.random.below(4) == 0, world.random.below(3) > 0);
    let particles = Particles { life: fx!(0.4), burst: 3, follows, ..Particles::default() };
    world.particles.set(id, particles);
    let (seconds, ease, move_by) = (fx!(0.3), Ease::Bounce, vec2!(1, 4));
    world.tween.set(id, Tween { seconds, ease, removes, move_by, ..Tween::default() });
    let chosen = world.random.below(ids.len() as u32);
    let (other, _) = ids.into_iter().zip(0..).find(|(_, place)| *place == chosen).unwrap();
    match world.random.below(40) {
        0..15 if world.objects.name(other) == "junk" => world.objects.remove(other),
        15 => world.open_level("one"),
        16 => {
            world.open_level_with("two", "circle");
        }
        17 => world.restart(),
        _ => {}
    }
}

lindworm::project! {
    components {}
    always { keys }
    systems { count, chaos, lindworm::physics }
}

const CIRCLE: &str = "lindworm-scene 1

object 00000001 Circle
  place
  overlay
    pauses true
  transition
    closes 0.5
    opens 0.25
    stays 0.1

object 00000002 Darkness
  in 00000001
  place
  shape
  tween
    ease Linear
    move_by 10 0
    plays Backwards
    seconds 0.5
";

const MENU: &str = "lindworm-scene 1

object 00000001 Menu
  place
  overlay

object 00000002 Star
  in 00000001
  place
    position 4 2
  particles
    burst 10
    rate 0
    size 1
    speed 0
    vary 0
";

fn scene(main: &str) -> Scene {
    let mut scene = Scene::parse(&format!("lindworm-scene 1\n{main}")).unwrap();
    let level = |name: &str| format!("lindworm-scene 1\n\nobject 00000001 In {name}\n  place\n");
    for name in ["one", "two", "three"] {
        scene.others.push((name.to_owned(), Scene::parse(&level(name)).unwrap()));
    }
    scene.others.push(("circle".to_owned(), Scene::parse(CIRCLE).unwrap()));
    let sudden = CIRCLE.replace("opens 0.25", "opens 0").replace("pauses true", "pauses false");
    scene.others.push(("sudden".to_owned(), Scene::parse(&sudden).unwrap()));
    scene.others.push(("menu".to_owned(), Scene::parse(MENU).unwrap()));
    scene.level = Some("one".to_owned());
    scene
}

/// A game whose world a test can change between two ticks.
struct Run {
    world: World,
    tick: u32,
}

impl Run {
    fn press(&mut self, key: Button) {
        self.step_with(self.world.press(&[key], Vec2::ZERO));
    }

    fn step_with(&mut self, pad: Pad) {
        for system in World::SYSTEMS {
            (system.run)(&mut self.world, &Tick { number: self.tick, inputs: &[pad] });
        }
        self.tick += 1;
    }
}

fn start(main: &str) -> Run {
    Run { world: World::new(1, &scene(main)), tick: 0 }
}

fn step(run: &mut Run, ticks: u32) {
    (0..ticks).for_each(|_| run.step_with(Pad::default()));
}

/// A world with one object that has these particles, after some ticks.
fn emitting(particles: Particles, ticks: u32) -> (Run, EntityId) {
    let mut run = start("");
    let world = &mut run.world;
    let id = world.objects.add("Emitter");
    world.place.set(id, Place::default());
    world.particles.set(id, particles);
    step(&mut run, ticks);
    (run, id)
}

fn add_inside(world: &mut World, parent: EntityId, name: &str) -> EntityId {
    let id = world.objects.add(name);
    world.objects.get_mut(id).unwrap().parent = Some(parent);
    id
}

fn pad(held: Option<Button>) -> Pad {
    Pad::new(held.into_iter(), [0, 0])
}

/// Those that all fly to the right, and are all the same.
fn plain() -> Particles {
    let (vary, spread) = (Fx::ZERO, Fx::ZERO);
    Particles { vary, spread, rate: Fx::ZERO, ..Particles::default() }
}

fn dots(world: &World) -> Vec<Dot> {
    dots_of(world.picture())
}

fn dots_of(picture: Picture) -> Vec<Dot> {
    let items = picture.items.into_iter();
    let swarms = items.filter_map(|item| match item.look {
        Look::Particles(swarm) => Some(swarm.dots),
        _ => None,
    });
    swarms.flatten().collect()
}

/// What a rule or a scene did to the place of an object in the first tick.
fn tweening(tween: Tween, ticks: u32) -> (Run, EntityId) {
    let mut run = start("");
    let world = &mut run.world;
    let id = world.objects.add("Thing");
    world.place.set(id, Place::at(vec2!(1, 2)));
    world.shape.set(id, Shape::default());
    world.tween.set(id, tween);
    step(&mut run, ticks);
    (run, id)
}

fn color_of(world: &World, id: EntityId) -> Color {
    let items = world.picture().items;
    items.iter().find(|item| item.object == id).unwrap().color
}

#[test]
fn the_rate_never_gets_out_of_step() {
    for rate in [fx!(7), fx!(0.5), fx!(133)] {
        let particles = Particles { rate, life: fx!(10), ..plain() };
        let (run, id) = emitting(particles, 8 * 60);
        assert_eq!(run.world.particles[id].count(), (rate * Fx::int(8)).floor() as u32, "{rate}");
    }
}

#[test]
fn a_burst_and_an_end() {
    let particles = Particles { burst: 10, rate: fx!(20), seconds: fx!(1), ..plain() };
    let (mut run, id) = emitting(particles, 1);
    assert_eq!(run.world.particles[id].count(), 10);
    step(&mut run, 58);
    assert_eq!(run.world.particles[id].count(), 29);
    assert!(!run.world.particles[id].is_over());
    step(&mut run, 30);
    let count = run.world.particles[id].count();
    assert!((9..=11).contains(&count), "{count} of the last half second");
    step(&mut run, 40);
    assert_eq!(run.world.particles[id].count(), 0);
    assert!(run.world.particles[id].is_over());
}

#[test]
fn a_rule_can_throw_more_and_turn_them_off() {
    let (mut run, id) = emitting(Particles { on: false, burst: 10, ..plain() }, 3);
    assert!(run.world.particles[id].is_over());
    run.world.particles[id].throw(5);
    assert!(!run.world.particles[id].is_over(), "they are only thrown in the next tick");
    step(&mut run, 1);
    assert_eq!(run.world.particles[id].count(), 5);
}

#[test]
fn a_lifetime_of_nothing_waits_for_the_last_particle() {
    let (mut run, id) = emitting(Particles { burst: 3, ..plain() }, 0);
    run.world.lifetime.set(id, Lifetime::of(Fx::ZERO));
    step(&mut run, 59);
    assert!(run.world.objects.get(id).is_some());
    step(&mut run, 4);
    assert!(run.world.objects.get(id).is_none());
}

#[test]
fn a_swarm_has_the_corners_of_its_form() {
    // The corners are shared between all swarms of a form, so they must be exactly the ones
    // that the form has, as a shape of it would get them without a mirror.
    let one = Vec2::new(Fx::ONE, Fx::ONE);
    let forms = [
        Form::Box,
        Form::Round,
        Form::Capsule,
        Form::Triangle,
        Form::Ramp,
        Form::Diamond,
        Form::Hexagon,
        Form::Free,
    ];
    for form in forms {
        let (run, id) = emitting(Particles { form, ..plain() }, 0);
        let swarm = Swarm::of(&run.world.blocks(), id).unwrap();
        let expected = form.outline(one, &lindworm::Points::default(), one).corners;
        assert_eq!(swarm.corners.as_ref(), expected.as_slice(), "{form:?}");
    }
}

#[test]
fn swarms_of_one_form_share_their_corners() {
    let (mut run, _) = emitting(Particles { form: Form::Triangle, ..plain() }, 0);
    let second = run.world.objects.add("Emitter");
    run.world.place.set(second, Place::default());
    run.world.particles.set(second, Particles { form: Form::Triangle, ..plain() });
    let picture = run.world.picture();
    let corners = picture.items.iter().filter_map(|item| match &item.look {
        Look::Particles(swarm) => Some(&swarm.corners),
        _ => None,
    });
    let mut corners = corners;
    let (a, b) = (corners.next().unwrap(), corners.next().unwrap());
    assert!(std::sync::Arc::ptr_eq(a, b), "the corners are not shared");
}

#[test]
fn they_fly_where_the_object_points_and_fall_down() {
    let particles = Particles { burst: 1, speed: fx!(6), gravity: fx!(4), ..plain() };
    let (mut run, id) = emitting(particles, 0);
    run.world.place[id].angle = lindworm::Angle::degrees(90);
    step(&mut run, 31);
    // Half a second: 6 / 2 up, and 4 / 2 * 0.25 down.
    let dots = dots(&run.world);
    assert!(dots[0].center.is_within(fx!(0.05), vec2!(0, 2.5)), "{:?}", dots[0].center);
}

#[test]
fn drag_stops_them() {
    let (run, _) = emitting(Particles { burst: 1, life: fx!(5), drag: fx!(4), ..plain() }, 240);
    // The way until something stops is its speed divided by its drag.
    let dots = dots(&run.world);
    assert!(dots[0].center.is_within(fx!(0.05), vec2!(1, 0)), "{:?}", dots[0].center);
}

#[test]
fn pull_brings_them_back_to_the_middle() {
    let area = vec2!(4, 4);
    let particles = Particles {
        burst: 20,
        area,
        area_form: AreaForm::Ring,
        speed: Fx::ZERO,
        pull: fx!(1),
        ..plain()
    };
    let (mut run, _) = emitting(particles, 1);
    let far = |world: &World| dots(world).iter().map(|dot| dot.center.length()).max().unwrap();
    assert!(far(&run.world) > fx!(1.9));
    step(&mut run, 58);
    assert!(far(&run.world) < fx!(0.1));
}

#[test]
fn they_stay_in_their_area_and_fly_away_from_its_middle() {
    for form in [AreaForm::Circle, AreaForm::Box, AreaForm::Ring] {
        let particles =
            Particles { burst: 200, area: vec2!(4, 2), area_form: form, outward: true, ..plain() };
        let (mut run, _) = emitting(particles, 1);
        let before = dots(&run.world);
        for Dot { center, .. } in &before {
            assert!(center.x.abs() <= fx!(2.01) && center.y.abs() <= fx!(1.01), "{center:?}");
        }
        step(&mut run, 30);
        let is_further = |(old, new): (&Dot, &Dot)| new.center.length() > old.center.length();
        assert!(before.iter().zip(&dots(&run.world)).all(is_further), "{form:?}");
    }
}

#[test]
fn colors_and_sizes_go_from_the_start_over_the_middle_to_the_end() {
    let [color, middle_color, end_color] = [0xFF0000, 0x00FF00, 0x0000FF].map(Color::hex);
    let (size, end_size) = (fx!(2), fx!(1));
    let particles =
        Particles { burst: 1, color, middle_color, end_color, size, end_size, ..plain() };
    let (mut run, _) = emitting(particles, 1);
    let look = |run: &Run| (dots(&run.world)[0].color, dots(&run.world)[0].half.x);
    assert_eq!(look(&run), (color, fx!(1)));
    step(&mut run, 30);
    assert_eq!(look(&run), (middle_color, fx!(0.75)));
    step(&mut run, 29);
    let (last, half) = look(&run);
    assert!(last.0[2] > 0xF0 && last.0[1] < 0x10 && half < fx!(0.52), "{last:?} {half}");
}

#[test]
fn a_trail_has_no_gaps_and_a_jump_leaves_none() {
    let particles = Particles { rate: fx!(240), speed: Fx::ZERO, ..plain() };
    let (mut run, id) = emitting(particles.clone(), 1);
    run.world.place[id].position.x += fx!(4);
    step(&mut run, 1);
    let at: Vec<Fx> = dots(&run.world).iter().skip(4).map(|dot| dot.center.x).collect();
    assert_eq!(at, [fx!(1), fx!(2), fx!(3), fx!(4)]);
    run.world.place[id].position.x += fx!(40);
    step(&mut run, 1);
    assert!(dots(&run.world).iter().skip(8).all(|dot| dot.center.x == fx!(44)));
}

#[test]
fn they_stay_behind_or_follow() {
    for follows in [false, true] {
        let particles = Particles { burst: 1, speed: Fx::ZERO, follows, ..plain() };
        let (mut run, id) = emitting(particles, 1);
        run.world.place[id].position = vec2!(0, 9);
        step(&mut run, 1);
        let at = if follows { vec2!(0, 9) } else { Vec2::ZERO };
        assert_eq!(dots(&run.world)[0].center, at);
    }
}

#[test]
fn smoke_goes_on_without_its_rocket_but_not_in_the_next_level() {
    let burst = |follows| Particles { burst: 5, follows, ..plain() };
    let (mut run, id) = emitting(burst(false), 10);
    let before = dots(&run.world);
    run.world.objects.remove(id);
    step(&mut run, 1);
    let after = dots(&run.world);
    assert_eq!(after.len(), 5);
    assert!(after[0].center.x > before[0].center.x);
    step(&mut run, 60);
    assert!(dots(&run.world).is_empty());

    let (mut run, id) = emitting(burst(true), 10);
    run.world.objects.remove(id);
    step(&mut run, 1);
    assert!(dots(&run.world).is_empty(), "nothing is left that they could follow");

    let (mut run, id) = emitting(burst(false), 10);
    run.world.objects.remove(id);
    run.world.open_level("two");
    step(&mut run, 1);
    assert!(dots(&run.world).is_empty(), "they belong to the old level");
}

#[test]
fn a_pause_stops_the_world_but_not_a_menu() {
    let particles = Particles { rate: fx!(60), ..plain() };
    let (mut run, id) = emitting(particles.clone(), 5);
    let world = &mut run.world;
    let menu = world.objects.add("Menu");
    world.place.set(menu, Place::default());
    world.overlay.set(menu, Overlay::default());
    let inside = add_inside(world, menu, "Sparks");
    world.place.set(inside, Place::default());
    world.particles.set(inside, particles);
    for id in [id, inside] {
        world.tween.set(id, Tween { move_by: vec2!(0, 6), ..Tween::default() });
    }
    world.pause();
    step(&mut run, 1);
    let state = |run: &Run, id| (run.world.particles[id].count(), run.world.place[id].position);
    let (outer, inner) = (state(&run, id), state(&run, inside));
    step(&mut run, 20);
    assert_eq!(state(&run, id), outer);
    assert_eq!(state(&run, inside).0, inner.0 + 20);
    assert!(state(&run, inside).1.y > inner.1.y);
}

#[test]
fn rain_already_falls_in_the_first_picture() {
    let rain = "\nobject 00000001 Rain\n  place\n  particles\n    ahead true\n    rate 60\n";
    let run = start(rain);
    let count = dots(&run.world).len();
    assert!((40..=60).contains(&count), "{count}");
}

#[test]
fn no_two_bursts_are_the_same_and_the_rules_keep_their_random_numbers() {
    let burst = Particles { burst: 5, ..Particles::default() };
    let (mut run, id) = emitting(burst.clone(), 1);
    let first = dots(&run.world);
    run.world.objects.remove(id);
    step(&mut run, 70);
    let world = &mut run.world;
    let id = world.objects.add("Again");
    world.place.set(id, Place::default());
    world.particles.set(id, burst);
    step(&mut run, 1);
    let second = dots(&run.world);
    assert!(first.iter().zip(&second).all(|(one, other)| one.angle != other.angle
        || one.center != other.center
        || one.half != other.half));

    let mut without = start("");
    step(&mut without, 72);
    assert_eq!(run.world.random.below(1 << 30), without.world.random.below(1 << 30));
}

/// Someone may write anything into a scene. It must look strange and not crash.
#[test]
fn no_value_is_too_large() {
    let mut random = Rng::new(1, 0);
    let mut any = |least: Fx| {
        let values = [Fx::MIN, Fx::MAX, Fx::ZERO, Fx::ONE, fx!(-1), fx!(300), fx!(0.001)];
        let chosen = random.below(7);
        let (value, _) = values.into_iter().zip(0..).find(|(_, place)| *place == chosen).unwrap();
        value.max(least)
    };
    let mut switches = Rng::new(2, 0);
    for _ in 0..400 {
        let mut flip = || switches.below(2) == 0;
        let low = Fx::MIN;
        let particles = Particles {
            on: flip(),
            // As many as fit into memory can come at the same time.
            rate: any(low).min(fx!(32767)),
            burst: any(low).floor().min(32_767),
            seconds: any(low),
            life: any(low),
            vary: any(low),
            area: Vec2::new(any(low), any(low)),
            area_form: if flip() { AreaForm::Box } else { AreaForm::Circle },
            speed: any(low),
            spread: any(low),
            outward: flip(),
            gravity: any(low),
            drag: any(low),
            sway: any(low),
            swirl: any(low),
            pull: any(low),
            follows: flip(),
            form: if flip() { Form::Hexagon } else { Form::Round },
            size: any(low),
            end_size: any(low),
            stretch: any(low),
            spin: any(low),
            glow: any(low),
            ..Particles::default()
        };
        let (mut run, id) = emitting(particles, 0);
        let world = &mut run.world;
        world.place[id].position = Vec2::new(any(low), any(low));
        world.place[id].scale = Vec2::new(any(low), any(low));
        world.shape.set(id, Shape::default());
        world.tween.set(
            id,
            Tween {
                seconds: any(low),
                delay: any(low),
                plays: if flip() { Plays::Loop } else { Plays::BackAndForth },
                ease: if flip() { Ease::Elastic } else { Ease::Back },
                move_by: Vec2::new(any(low), any(low)),
                turn_by: any(low),
                grow_to: Vec2::new(any(low), any(low)),
                opacity: any(low),
                border_by: any(low),
                ..Tween::default()
            },
        );
        let through = world.objects.add("Transition");
        let transition = Transition {
            closes: any(low),
            stays: any(low),
            opens: any(low),
            ..Transition::default()
        };
        world.transition.set(through, transition);
        world.rail.set(
            id,
            Rail {
                at: Vec2::new(any(low), any(low)),
                direction: any(low),
                spring: any(low),
                limited: flip(),
                lowest: any(low),
                highest: any(low),
                motor_speed: any(low),
                motor_force: any(low),
                breaks_at: any(low),
                ..Rail::default()
            },
        );

        world.camera.set(
            id,
            Camera {
                height: any(low).max(fx!(0.001)),
                bloom: any(low),
                delay: any(low),
                follow: Some(through),
                ..Camera::default()
            },
        );
        world.pathfinder.set(
            id,
            Pathfinder {
                speed: any(low),
                stops_at: any(low),
                grip: any(low),
                width: any(low).max(fx!(0.001)),
                jump: any(low),
                ..Pathfinder::default()
            },
        );
        world
            .follower
            .set(id, Follower { speed: any(low), start: any(low), ..Follower::default() });
        world
            .trail
            .set(id, Trail { life: any(low), width: any(low).max(fx!(0.001)), ..Trail::default() });
        for _ in 0..5 {
            step(&mut run, 1);
            run.world.picture();
        }
    }
}

/// A rope longer than numbers can say is held at the most pieces and does not end the run.
/// Ends far apart ask for the same, without a length written down.
#[test]
fn a_rope_too_long_for_numbers_is_held() {
    let mut run = start("");
    let id = run.world.objects.add("Rope");
    run.world.place.set(id, Place::default());
    run.world.rope.set(id, Rope { length: Fx::MAX, ..Rope::default() });
    let far = run.world.objects.add("Far");
    run.world.place.set(far, Place::at(Vec2::new(fx!(1000000000), fx!(-1000000000))));
    run.world.rope[id].to = Some(far);
    for _ in 0..2 {
        step(&mut run, 1);
        run.world.picture();
    }
    assert!(run.world.objects.get(id).is_some(), "the rope came off");
}

/// A loose rope between the furthest places looks strange and does not end the run.
/// No tick is stepped, so that no cord exists and the ends are what is drawn.
#[test]
fn a_loose_rope_at_the_furthest_places_is_held() {
    let mut run = start("");
    let id = run.world.objects.add("Rope");
    run.world.place.set(id, Place::default());
    run.world.rope.set(
        id,
        Rope {
            loose: true,
            length: Fx::MAX,
            there: Vec2::new(Fx::MAX, Fx::MAX),
            ..Rope::default()
        },
    );
    for _ in 0..2 {
        run.world.picture();
    }
    assert!(run.world.objects.get(id).is_some(), "the rope came off");
}

#[test]
fn every_way_of_moving_begins_and_ends_in_its_place() {
    let all =
        [Ease::Linear, Ease::In, Ease::Out, Ease::InOut, Ease::Back, Ease::Bounce, Ease::Elastic];
    for ease in all {
        let ends = [fx!(-1), Fx::ZERO, Fx::ONE, fx!(5)].map(|part| ease.at(part));
        assert_eq!(ends, [Fx::ZERO, Fx::ZERO, Fx::ONE, Fx::ONE], "{ease:?}");
        let mut before = Fx::ZERO;
        for part in 0..=1000 {
            let now = ease.at(Fx::ratio(part, 1000));
            assert!((now - before).abs() < fx!(0.02), "{ease:?} jumps at {part}");
            assert!((fx!(-0.01)..fx!(1.45)).contains(&now), "{ease:?} is at {now}");
            before = now;
        }
    }
    let middle = |ease: Ease| ease.at(fx!(0.25));
    assert!(middle(Ease::In) < middle(Ease::Linear) && middle(Ease::Linear) < middle(Ease::Out));
}

#[test]
fn a_tween_ends_exactly_where_it_should() {
    let tween = Tween {
        seconds: fx!(0.7),
        delay: fx!(0.5),
        move_by: vec2!(3.25, -1.75),
        turn_by: fx!(90),
        grow_to: vec2!(2, 0.5),
        border_by: fx!(0.25),
        ..Tween::default()
    };
    let (mut run, id) = tweening(tween, 30);
    assert_eq!(run.world.place[id], Place::at(vec2!(1, 2)), "it waits at first");
    step(&mut run, 41);
    assert!(!run.world.tween[id].is_over());
    for _ in 0..2 {
        step(&mut run, 1);
        let world = &run.world;
        assert!(world.tween[id].is_over());
        assert_eq!(world.place[id].position, vec2!(4.25, 0.25));
        assert_eq!(world.place[id].angle, lindworm::Angle::degrees(90));
        assert_eq!(world.place[id].scale, vec2!(2, 0.5));
        assert_eq!(world.shape[id].border, fx!(0.25));
    }
}

#[test]
fn rules_can_move_the_same_object() {
    let tween = Tween { move_by: vec2!(0, 5), ..Tween::default() };
    let (mut run, id) = tweening(tween, 0);
    for _ in 0..60 {
        run.world.place[id].position.x += fx!(0.5);
        step(&mut run, 1);
    }
    assert_eq!(run.world.place[id].position, vec2!(31, 7));
}

#[test]
fn a_tween_that_starts_over_goes_back_to_the_beginning() {
    let tween = Tween {
        seconds: fx!(0.5),
        plays: Plays::Backwards,
        move_by: vec2!(0, 5),
        turn_by: fx!(90),
        grow_to: vec2!(2, 2),
        border_by: fx!(0.3),
        ..Tween::default()
    };
    let (mut run, id) = tweening(tween, 0);
    let look = |world: &World| (world.place[id].clone(), world.shape[id].border);
    let first = look(&run.world);
    // Again and again in the middle of it, which may not add up.
    for ticks in [10, 3, 0, 17, 30, 40] {
        run.world.tween[id].start_over();
        assert!(!run.world.tween[id].is_over());
        step(&mut run, ticks);
    }
    assert!(run.world.tween[id].is_over());
    assert_eq!(look(&run.world), first);
    // A new tween begins wherever the object is.
    run.world.place[id].position = vec2!(3, 0);
    let tween = Tween { seconds: fx!(0.1), move_by: vec2!(0, 5), ..Tween::default() };
    run.world.tween.set(id, tween);
    step(&mut run, 6);
    assert_eq!(run.world.place[id].position, vec2!(3, 5));
}

#[test]
fn it_can_go_backwards_and_again_and_again() {
    let tween = |plays| {
        let (ease, move_by) = (Ease::Linear, vec2!(6, 0));
        Tween { plays, ease, move_by, ..Tween::default() }
    };
    let ways = [
        (Plays::Once, [1, 4, 7, 7]),
        (Plays::Backwards, [7, 4, 1, 1]),
        (Plays::Loop, [1, 4, 1, 4]),
        (Plays::BackAndForth, [1, 4, 7, 4]),
    ];
    for (plays, wanted) in ways {
        let mut run = start("");
        let world = &mut run.world;
        let id = world.objects.add("Thing");
        world.place.set(id, Place::at(vec2!(1, 0)));
        world.tween.set(id, tween(plays));
        // As if the object had come at the end of the last tick.
        let mut found = Vec::new();
        step(&mut run, 1);
        found.push(run.world.place[id].position.x);
        step(&mut run, 29);
        found.push(run.world.place[id].position.x);
        step(&mut run, 30);
        found.push(run.world.place[id].position.x);
        step(&mut run, 30);
        found.push(run.world.place[id].position.x);
        let is_right = found.iter().zip(wanted).all(|(found, x)| {
            let first = fx!(0.11);
            (*found - Fx::int(x)).abs() <= first
        });
        assert!(is_right, "{plays:?}: {found:?}");
    }
}

#[test]
fn what_appears_is_not_seen_in_its_place_before() {
    let main = "\nobject 00000001 Sign\n  place\n  shape\n  tween\n    move_by 0 9\n    \
                opacity 0\n    plays Backwards\n";
    let mut run = start(main);
    let world = &run.world;
    let id = world.objects.find("Sign").unwrap();
    assert_eq!(world.place[id].position, vec2!(0, 9));
    assert_eq!(color_of(world, id).0[3], 0);
    step(&mut run, 60);
    assert_eq!(run.world.place[id].position, Vec2::ZERO);
    assert_eq!(color_of(&run.world, id).0[3], 0xFF);
}

#[test]
fn a_menu_that_a_button_opens_is_not_seen_in_its_place_before() {
    let main = "\nobject 00000001 Menu\n  place\n  overlay\n\nobject 00000002 Go\n  in 00000001\n  \
                place\n  shape\n  button\n    does Open\n    scene circle\n";
    let mut run = start(main);
    step(&mut run, 1);
    run.press(Button::Enter);
    // The scene is shown right after this tick.
    let id = run.world.objects.find("Darkness").unwrap();
    assert_eq!(run.world.place[id].position, vec2!(10, 0));
}

#[test]
fn a_tween_colors_and_fades_all_that_is_inside() {
    let tween = Tween { opacity: fx!(0.5), color: Color::hex(0xFF0000), ..Tween::default() };
    let (mut run, id) = tweening(tween, 0);
    let world = &mut run.world;
    let inner = add_inside(world, id, "Inside");
    world.place.set(inner, Place::default());
    let color = Color::hex(0x00FF00).with_opacity(fx!(0.5));
    world.shape.set(inner, Shape { color, ..Shape::default() });
    step(&mut run, 60);
    let Color([red, green, _, opacity]) = color_of(&run.world, inner);
    assert_eq!((red, green), (0xFF, 0));
    assert!((0x3E..=0x41).contains(&opacity), "half of a half: {opacity:x}");
    assert_eq!(run.world.shape[inner].color, color, "what rules see stays as it is");
}

#[test]
fn a_tween_can_take_its_object_away() {
    let (mut run, id) = tweening(Tween { removes: true, ..Tween::default() }, 59);
    assert!(run.world.objects.get(id).is_some());
    step(&mut run, 1);
    assert!(run.world.objects.get(id).is_none());
}

/// Where the darkness of the transition is: 10 where it starts, and 0 when it covers all.
fn darkness(world: &World) -> Option<Fx> {
    Some(world.place[world.objects.find("Darkness")?].position.x)
}

#[test]
fn a_transition_covers_the_screen_while_the_level_changes() {
    let mut run = start("\nobject 00000001 Counter\n  place\n");
    step(&mut run, 3);
    let counter = |run: &Run| {
        let world = &run.world;
        world.place[world.objects.find("Counter").unwrap()].position.x
    };
    let level = |run: &Run| run.world.level().unwrap().to_owned();
    run.press(Button::Space);
    let stopped = counter(&run);
    assert!(darkness(&run.world).unwrap() > fx!(9));
    step(&mut run, 28);
    assert!(darkness(&run.world).unwrap() > Fx::ZERO);
    step(&mut run, 1);
    for _ in 0..6 {
        assert_eq!((darkness(&run.world), level(&run).as_str()), (Some(Fx::ZERO), "one"));
        assert_eq!(counter(&run), stopped, "the game waits");
        step(&mut run, 1);
    }
    assert_eq!(level(&run), "two");
    assert!(run.world.objects.find("In one").is_none());
    assert!(run.world.objects.find("In two").is_some());
    step(&mut run, 7);
    let half = darkness(&run.world).unwrap();
    assert!((fx!(4)..fx!(6)).contains(&half), "it opens in half the time: {half}");
    assert!(counter(&run) > stopped, "the game goes on");
    step(&mut run, 8);
    assert_eq!(darkness(&run.world), None);
    assert!(run.world.transition.ids().is_empty());
}

#[test]
fn the_last_wish_counts_while_the_screen_closes() {
    let mut run = start("");
    run.world.open_level_with("two", "circle");
    step(&mut run, 5);
    let id = run.world.open_level_with("three", "circle");
    assert_eq!(run.world.transition.ids(), [id]);
    step(&mut run, 60);
    assert_eq!(run.world.level(), Some("three"));

    // While it opens, another one closes over it.
    run.world.open_level_with("one", "circle");
    step(&mut run, 38);
    run.world.open_level_with("two", "circle");
    assert_eq!(run.world.transition.ids().len(), 2);
    step(&mut run, 70);
    assert_eq!(run.world.level(), Some("two"));
    assert!(run.world.transition.ids().is_empty());
}

#[test]
fn a_button_can_open_a_level_behind_a_transition() {
    let main = "
object 00000001 Menu
  place
  overlay

object 00000002 Go
  in 00000001
  place
  shape
  button
    does OpenLevel
    scene two
    through circle
";
    let mut run = start(main);
    step(&mut run, 1);
    run.press(Button::Enter);
    assert_eq!(run.world.level(), Some("one"));
    let transition = run.world.transition.ids();
    assert_eq!(transition.len(), 1);
    assert!(run.world.overlay[transition[0]].layer > 0, "it lies over the menu");
    step(&mut run, 60);
    assert_eq!(run.world.level(), Some("two"));
}

#[test]
fn escape_does_not_close_a_transition() {
    let mut run = start("");
    let world = &mut run.world;
    let transition = world.open_level_with("two", "circle");
    // Only what has a button reacts to keys.
    let skip = add_inside(world, transition, "Skip");
    world.place.set(skip, Place::default());
    world.shape.set(skip, Shape::default());
    world.button.set(skip, PushButton::default());
    for _ in 0..5 {
        step(&mut run, 1);
        run.press(Button::Escape);
    }
    assert!(run.world.objects.get(transition).is_some());
    step(&mut run, 60);
    assert_eq!(run.world.level(), Some("two"));
}

#[test]
#[should_panic(expected = "there is no scene called `cave`")]
fn a_missing_level_is_noticed_at_once() {
    start("").world.open_level_with("cave", "circle");
}

#[test]
#[should_panic(expected = "`two` has no transition")]
fn a_scene_without_a_transition_is_noticed_at_once() {
    start("").world.open_level_with("one", "two");
}

#[test]
fn going_back_and_wrong_guesses_change_nothing() {
    let scene = scene("\nobject 00000001 Chaos\n");
    let mut recording = Recording::<World>::new(1, &scene);
    let mut random = Rng::new(3, 0);
    for _ in 0..600 {
        let next = match random.below(30) {
            0 => pad(Some(Button::Space)),
            1 | 2 => pad(Some(Button::Tab)),
            _ => pad(None),
        };
        recording.push(&[next]);
    }
    check_rollback(&recording, 5).unwrap();
    check_rebuild(&recording, 7).unwrap();
    check_independent(&recording).unwrap();
    check_wrong_guesses(&recording, 1..=8).unwrap();
}

/// All that a game of version 0.1.9 could have, from before there were effects. The hash is
/// what that version calculated.
#[test]
fn a_game_without_effects_keeps_its_hashes() {
    const OLD: &str = "lindworm-scene 1

object 00000001 Camera
  place
  camera
    height 12

object 00000002 Box
  place
  shape
    color ff0000
  sprite
    picture box.png
  body

object 00000003 Words
  place
  text
    text Hello

object 00000004 Menu
  place
  overlay

object 00000005 Go
  in 00000004
  place
  shape
  button
    does Close
";
    let end = |scene: &str| {
        let mut scene = Scene::parse(scene).unwrap();
        scene.others.push(("circle".to_owned(), Scene::parse(CIRCLE).unwrap()));
        let sudden = CIRCLE.replace("opens 0.25", "opens 0").replace("pauses true", "pauses false");
        scene.others.push(("sudden".to_owned(), Scene::parse(&sudden).unwrap()));
        scene.others.push(("menu".to_owned(), Scene::parse(MENU).unwrap()));
        let mut recording = Recording::<World>::new(1, &scene);
        (0..60).for_each(|_| recording.push(&[Pad::default()]));
        *play(&recording).unwrap().last().unwrap()
    };
    let old = end(OLD);
    assert_eq!(old, 0xbcdf136e5cbf000a);
    // What is used does count.
    let used = [
        ("color ff0000", "color ff0000\n    glow 0.5"),
        ("picture box.png", "glow 0.5\n    picture box.png"),
        ("text Hello", "glow 0.5\n    text Hello"),
        ("height 12", "bloom 0.4\n    height 12"),
        ("does Close", "does Close\n    through circle"),
        ("  body", "  body\n  particles"),
        ("  body", "  body\n  tween"),
        ("  body", "  body\n  transition"),
    ];
    for (before, after) in used {
        assert_ne!(end(&OLD.replace(before, after)), old, "{after}");
    }
}

#[test]
fn an_effect_of_several_objects_goes_when_the_last_of_them_is_over() {
    let mut run = start("");
    let world = &mut run.world;
    let outer = world.objects.add("Explosion");
    world.place.set(outer, Place::default());
    world.lifetime.set(outer, Lifetime::of(Fx::ZERO));
    for (name, life) in [("Sparks", fx!(0.2)), ("Smoke", fx!(0.5))] {
        let id = add_inside(world, outer, name);
        world.place.set(id, Place::default());
        world.particles.set(id, Particles { burst: 3, life, ..plain() });
    }
    step(&mut run, 29);
    assert!(run.world.objects.get(outer).is_some());
    step(&mut run, 3);
    assert!(run.world.objects.get(outer).is_none());
}

/// A camera, and a menu with a star in it that throws particles. A menu is 20 units high and the
/// view 10, so everything in it is half as large.
fn starry(particles: Particles) -> (Run, EntityId, EntityId) {
    let mut run = start("");
    let camera = run.world.objects.add("Camera");
    run.world.place.set(camera, Place::default());
    run.world.camera.set(camera, Camera::default());
    let menu = run.world.objects.add("Menu");
    run.world.overlay.set(menu, Overlay::default());
    let star = add_inside(&mut run.world, menu, "Star");
    run.world.place.set(star, Place::at(vec2!(4, 2)));
    run.world.particles.set(star, particles);
    (run, camera, star)
}

fn is_close(one: Vec2, other: Vec2) -> bool {
    (one - other).length() < fx!(0.05)
}

#[test]
fn particles_of_a_menu_stay_there_while_the_camera_moves_and_shakes() {
    let still = Particles { rate: fx!(20), speed: Fx::ZERO, ..plain() };
    let (mut run, camera, _) = starry(still);
    for _ in 0..30 {
        run.world.place[camera].position.x += fx!(0.5);
        step(&mut run, 1);
    }
    let middle = run.world.place[camera].position;
    let all = dots(&run.world);
    assert!(all.len() > 2);
    assert!(all.iter().all(|dot| is_close(dot.center, middle + vec2!(2, 1))), "{all:?}");

    run.world.shake_camera(fx!(2));
    step(&mut run, 1);
    let shaken = run.world.picture().center;
    assert!(!is_close(shaken, middle));
    let all = dots(&run.world);
    assert!(all.iter().all(|dot| is_close(dot.center, shaken + vec2!(2, 1))), "{all:?}");
}

#[test]
fn a_menu_that_a_rule_adds_throws_its_particles_where_it_is() {
    let mut run = start("");
    let camera = run.world.objects.add("Camera");
    run.world.place.set(camera, Place::at(vec2!(50, 0)));
    run.world.camera.set(camera, Camera::default());
    run.press(Button::Enter);
    let all = dots(&run.world);
    assert_eq!(all.len(), 10);
    assert!(all.iter().all(|dot| is_close(dot.center, vec2!(52, 1))), "{all:?}");
    assert!(all.iter().all(|dot| dot.half.x < fx!(0.26)), "{all:?}");
}

#[test]
fn particles_of_a_menu_go_with_it_even_if_it_closes_at_once() {
    let mut run = start(MENU.trim_start_matches("lindworm-scene 1\n"));
    assert_eq!(dots(&run.world).len(), 10);
    let menu = run.world.objects.find("Menu").unwrap();
    run.world.objects.remove(menu);
    step(&mut run, 1);
    assert_eq!(dots(&run.world), []);
}

#[test]
fn particles_that_are_turned_on_later_begin_then() {
    let later = Particles { on: false, rate: fx!(60), burst: 10, seconds: Fx::ONE, ..plain() };
    let (mut run, id) = emitting(Particles { life: fx!(9), ..later }, 180);
    assert_eq!(dots(&run.world), []);
    run.world.particles[id].on = true;
    step(&mut run, 120);
    assert_eq!(dots(&run.world).len(), 70);
    // Once more.
    run.world.particles[id].on = false;
    step(&mut run, 1);
    run.world.particles[id].on = true;
    step(&mut run, 120);
    assert_eq!(dots(&run.world).len(), 140);
}

#[test]
fn rain_that_already_falls_goes_on_for_as_long_as_it_should() {
    let life = fx!(2);
    let rain = Particles { rate: fx!(60), ahead: true, life, seconds: life, ..plain() };
    let (mut run, _) = emitting(rain, 119);
    assert_eq!(dots(&run.world).len(), 120);
    step(&mut run, 60);
    let left = dots(&run.world).len();
    assert!((59..=61).contains(&left), "{left}");
}

#[test]
fn what_has_faded_away_does_not_light_up_when_its_object_goes() {
    let white = Color::WHITE;
    let colors = Particles { color: white, middle_color: white, end_color: white, ..plain() };
    let smoke = Particles { rate: fx!(60), ..colors };
    let (mut run, _) = emitting(smoke, 1);
    let outer = run.world.objects.add("Rocket");
    let id = run.world.objects.find("Emitter").unwrap();
    run.world.objects.get_mut(id).unwrap().parent = Some(outer);
    let fades = Tween { seconds: fx!(0.5), opacity: fx!(0.2), removes: true, ..Tween::default() };
    run.world.tween.set(outer, fades);
    let mut last = 255;
    for _ in 0..50 {
        step(&mut run, 1);
        let solid = dots(&run.world).iter().map(|dot| dot.color.0[3]).max().unwrap();
        assert!(solid <= last, "from {last} to {solid} in tick {}", run.tick);
        last = solid;
    }
    assert!(run.world.objects.get(id).is_none());
}

#[test]
fn a_rule_can_throw_particles_and_remove_the_object_at_once() {
    let mut run = start("");
    let around = run.world.objects.add("Room");
    run.world.place.set(around, Place::at(vec2!(3, 0)));
    let id = add_inside(&mut run.world, around, "Crate");
    run.world.place.set(id, Place::at(vec2!(0, 2)));
    let still = Particles { rate: Fx::ZERO, speed: Fx::ZERO, ..plain() };
    run.world.particles.set(id, still);
    step(&mut run, 5);
    run.press(Button::Q);
    let all = dots(&run.world);
    assert_eq!(all.len(), 20);
    assert!(all.iter().all(|dot| is_close(dot.center, vec2!(3, 2))), "{all:?}");
}

#[test]
fn rules_can_turn_around_and_resize_what_a_tween_makes_larger() {
    let grows = Tween { grow_to: vec2!(1.5, 1.5), border_by: fx!(0.5), ..Tween::default() };
    let (mut run, id) = tweening(Tween { seconds: fx!(0.5), ..grows }, 10);
    run.world.shape.set(id, Shape::default());
    // Whether a rule looks at the scale or not.
    let before = run.world.place[id].scale;
    run.world.place[id].scale.x = -before.x;
    step(&mut run, 1);
    let now = run.world.place[id].scale;
    assert_eq!(now.x, -now.y);
    assert!(now.y > before.y && now.y < fx!(1.5), "{now:?}");
    run.world.place[id].scale.x = Fx::ONE;
    step(&mut run, 1);
    let now = run.world.place[id].scale;
    assert_eq!(now.x, now.y);

    step(&mut run, 60);
    assert_eq!(run.world.place[id].scale, vec2!(1.5, 1.5));
    run.world.place[id].scale = vec2!(2, 4);
    run.world.shape[id].border = Fx::ONE;
    step(&mut run, 5);
    assert_eq!(run.world.place[id].scale, vec2!(3, 6));
    assert_eq!(run.world.shape[id].border, fx!(1.5));
}

/// An overlay with a stack of two buttons, and a pin at the top.
fn menu() -> (Run, [EntityId; 5]) {
    let mut run = start("");
    let world = &mut run.world;
    let menu = world.objects.add("Menu");
    world.overlay.set(menu, Overlay { height: fx!(10), ..Overlay::default() });
    let stack = add_inside(world, menu, "Stack");
    world.place.set(stack, Place::default());
    world.stack.set(stack, Stack::default());
    let mut button = |y: Fx| {
        let id = add_inside(world, stack, "Button");
        world.place.set(id, Place::at(Vec2::new(Fx::ZERO, y)));
        world.shape.set(id, Shape { size: vec2!(4, 1), ..Shape::default() });
        world.button.set(id, PushButton { grows: fx!(0.1), ..PushButton::default() });
        id
    };
    let (first, second) = (button(Fx::ONE), button(-Fx::ONE));
    let title = add_inside(world, menu, "Title");
    world.place.set(title, Place::default());
    world.shape.set(title, Shape::default());
    world.pin.set(title, Pin { to: Side::Top, ..Pin::default() });
    (run, [menu, stack, first, second, title])
}

#[test]
fn a_button_that_pops_up_gets_as_large_as_it_should() {
    let (mut run, [_, _, first, second, _]) = menu();
    let pops = Tween { plays: Plays::Backwards, grow_to: Vec2::ZERO, ..Tween::default() };
    for id in [first, second] {
        run.world.tween.set(id, Tween { ease: Ease::Back, ..pops.clone() });
    }
    step(&mut run, 5);
    let below = run.world.place[second].position;
    step(&mut run, 60);
    // The first one is chosen, so it is a little larger.
    assert_eq!(run.world.place[first].scale, vec2!(1.1, 1.1));
    assert_eq!(run.world.place[second].scale, vec2!(1, 1));
    // Nothing else moves aside for it.
    assert_eq!(run.world.place[second].position, below);
}

#[test]
fn tweens_move_what_a_menu_puts_in_its_place() {
    let slides = Tween { ease: Ease::Linear, move_by: vec2!(4, 0), ..Tween::default() };
    let (mut still, all) = menu();
    step(&mut still, 30);
    for id in all {
        let (mut run, _) = menu();
        run.world.tween.set(id, slides.clone());
        step(&mut run, 30);
        let place = |run: &Run, id| run.world.objects.place(run.world.blocks().place, id).position;
        let moved = place(&run, id) - place(&still, id);
        assert!(is_close(moved, vec2!(2, 0)), "{}: {moved:?}", run.world.objects.name(id));
    }
    // The outermost object can also turn and grow, with all that is inside.
    let (mut run, [menu, ..]) = menu();
    let turns = Tween { turn_by: fx!(90), grow_to: vec2!(3, 3), ..slides };
    run.world.tween.set(menu, turns);
    step(&mut run, 60);
    let place = run.world.place[menu].clone();
    assert_eq!(place.scale, vec2!(3, 3));
    assert_eq!(place.angle, Angle::degrees(90));
}

#[test]
fn a_transition_can_open_at_once() {
    let mut run = start("");
    run.world.open_level_with("two", "sudden");
    step(&mut run, 15);
    let halfway = darkness(&run.world).unwrap();
    assert!((fx!(4)..fx!(6)).contains(&halfway), "{halfway}");
    step(&mut run, 16);
    assert_eq!(darkness(&run.world), Some(Fx::ZERO), "it covers the screen");
    step(&mut run, 30);
    assert_eq!(run.world.level(), Some("two"));
    assert_eq!(darkness(&run.world), None);
}

#[test]
fn a_transition_ends_a_pause_like_every_other_way_to_open_a_level() {
    let mut run = start("");
    run.press(Button::Tab);
    step(&mut run, 1);
    assert!(run.world.is_paused());
    run.world.open_level_with("two", "circle");
    step(&mut run, 90);
    assert_eq!(run.world.level(), Some("two"));
    assert!(!run.world.is_paused());
}

#[test]
fn the_last_level_counts_with_and_without_a_transition() {
    let mut run = start("");
    run.world.open_level_with("two", "sudden");
    step(&mut run, 10);
    run.world.open_level("three");
    step(&mut run, 1);
    assert_eq!(run.world.level(), Some("three"));
    step(&mut run, 100);
    assert_eq!(run.world.level(), Some("three"));

    run.world.open_level("one");
    run.world.open_level_with("two", "sudden");
    step(&mut run, 10);
    assert_eq!(run.world.level(), Some("three"));
    step(&mut run, 100);
    assert_eq!(run.world.level(), Some("two"));
}

#[test]
fn a_level_that_is_opened_when_the_screen_is_just_covered_counts() {
    // In every tick around the one in which the transition opens its own level.
    for ticks in 30..42 {
        let mut run = start("");
        run.world.open_level_with("two", "sudden");
        step(&mut run, ticks);
        run.world.open_level("three");
        step(&mut run, 100);
        assert_eq!(run.world.level(), Some("three"), "after {ticks} ticks");
    }
    let mut run = start("");
    let id = run.world.open_level_with("two", "sudden");
    let transition = &mut run.world.transition[id];
    (transition.closes, transition.stays) = (Fx::ZERO, Fx::ZERO);
    run.world.open_level("three");
    step(&mut run, 100);
    assert_eq!(run.world.level(), Some("three"));
}

#[test]
fn a_game_that_a_menu_pauses_stands_still_until_the_next_level() {
    let position =
        |run: &Run| run.world.objects.find("Counter").map(|id| run.world.place[id].position.x);
    for is_button in [false, true] {
        let (mut run, [menu, _, first, ..]) = menu();
        let counter = run.world.objects.add("Counter");
        run.world.place.set(counter, Place::default());
        run.world.overlay[menu].pauses = true;
        let button = &mut run.world.button[first];
        (button.does, button.scene, button.through) =
            (Does::OpenLevel, "two".into(), "circle".into());
        step(&mut run, 5);
        let before = position(&run).unwrap();
        if is_button {
            run.press(Button::Enter);
        } else {
            run.world.open_level_with("two", "circle");
        }
        step(&mut run, 30);
        assert_eq!(run.world.level(), Some("one"));
        assert_eq!(position(&run), Some(before), "with a button: {is_button}");
        step(&mut run, 60);
        assert_eq!(run.world.level(), Some("two"));
        assert!(!run.world.is_paused());
    }
}

#[test]
fn a_tween_that_begins_on_a_chosen_button_does_not_make_it_larger() {
    let (mut run, [_, _, first, second, _]) = menu();
    let scale = |run: &Run, id| run.world.place[id].scale;
    for _ in 0..3 {
        step(&mut run, 30);
        assert_eq!(scale(&run, first), vec2!(1.1, 1.1));
        let jumps = Tween { move_by: vec2!(0, 1), plays: Plays::Backwards, ..Tween::default() };
        run.world.tween.set(first, jumps);
        step(&mut run, 90);
        assert_eq!(scale(&run, first), vec2!(1.1, 1.1));
    }
    run.world.overlay.iter_mut().for_each(|(_, overlay)| overlay.chosen = Some(second));
    step(&mut run, 60);
    assert_eq!([scale(&run, first), scale(&run, second)], [vec2!(1, 1), vec2!(1.1, 1.1)]);
}

/// How much of a screen with this width by height something dark covers, in hundredths. It
/// looks at places on a grid, also at the edges and in the corners.
fn darkness_on(world: &World, wide: Fx) -> i32 {
    let id = world.objects.find("Darkness").unwrap();
    let (place, shape) = (world.objects.place(world.blocks().place, id), &world.shape[id]);
    // The view of a camera is 20 units high, or as wide as that in a window of 16 by 9.
    let high = Fx::int(10) * (fx!(16) / fx!(9) / wide).max(Fx::ONE);
    let is_seen = shape.form == Form::Round || color_of(world, id).0[3] > 0;
    if !is_seen {
        return 0;
    }
    assert_eq!(place.scale, vec2!(1, 1), "the camera is as high as the overlay");
    let half = shape.size * fx!(0.5);
    let is_dark = |at: Vec2| {
        let away = at - place.position;
        match shape.form {
            // Its border goes to the inside.
            Form::Round => (half.x - shape.border..=half.x).contains(&away.length()),
            _ => away.x.abs() <= half.x && away.y.abs() <= half.y,
        }
    };
    let grid = (-10..=10).flat_map(|x| (-10..=10).map(move |y| (x, y)));
    let part = |step: i32| Fx::ratio(step, 10);
    let dark = grid.filter(|(x, y)| is_dark(Vec2::new(high * wide * part(*x), high * part(*y))));
    dark.count() as i32 * 100 / (21 * 21)
}

#[test]
fn ready_made_transitions_cover_every_screen_and_begin_with_nothing() {
    let circle = include_str!("../../lindworm-editor/template/effects/circle.scene");
    let wipe = include_str!("../../lindworm-editor/template/effects/wipe.scene");
    let fade = include_str!("../../lindworm-editor/template/effects/fade.scene");
    let arena = include_str!("../../../games/arena/scenes/parts/circle.scene");
    let covers = [("circle", circle), ("wipe", wipe), ("fade", fade), ("arena", arena)];
    for (name, cover) in covers {
        // From a tall phone to three screens next to each other.
        for wide in [fx!(9) / fx!(21), fx!(1), fx!(16) / fx!(9), fx!(48) / fx!(9)] {
            let camera = "\nobject 00000001 Camera\n  place\n  camera\n    height 20\n";
            let mut scene = scene(camera);
            scene.others.push(("cover".to_owned(), Scene::parse(cover).unwrap()));
            let mut run = Run { world: World::new(1, &scene), tick: 0 };
            // A player who wants small menus still gets a dark screen.
            run.world.settings.interface_size = fx!(0.5);
            let id = run.world.open_level_with("two", "cover");
            let window = (wide * Fx::int(Pad::WINDOW_UNIT.into())).floor() as u16;
            let mut seen = Vec::new();
            while run.world.transition.has(id) {
                run.step_with(Pad::default().with_window(window));
                if let Some(transition) = run.world.transition.get(id) {
                    let is_covered = transition.covered() == Fx::ONE;
                    let id = run.world.objects.find("Darkness").unwrap();
                    assert!(!is_covered || name != "fade" || color_of(&run.world, id).0[3] == 255);
                    seen.push((is_covered, darkness_on(&run.world, wide)));
                }
            }
            let what = format!("{name} on a screen of {wide}: {seen:?}");
            assert!(name == "fade" || seen[0].1 == 0 && seen.last().unwrap().1 <= 5, "{what}");
            assert!(seen.iter().any(|(is_covered, _)| *is_covered), "{what}");
            assert!(seen.iter().all(|(is_covered, dark)| !is_covered || *dark == 100), "{what}");
            // It is not over in a moment on an ordinary screen.
            let moves = seen.iter().filter(|(_, dark)| (1..100).contains(dark)).count();
            assert!(
                name == "fade" || wide > fx!(2) || wide < fx!(1.5) || moves >= 30,
                "{moves} {what}"
            );
        }
    }
}

#[test]
fn an_object_can_have_any_number_of_particles() {
    let many = Particles { rate: fx!(1000), life: fx!(10), vary: Fx::ZERO, ..Particles::default() };
    let ahead = Particles { ahead: true, ..many.clone() };
    let (run, id) = emitting(ahead, 1);
    assert_eq!(run.world.particles[id].count(), 10_000);
    let (mut run, id) = emitting(Particles { burst: 50_000, ..many }, 1);
    run.world.particles[id].throw(100_000);
    step(&mut run, 1);
    assert_eq!(run.world.particles[id].count(), 150_000 + 2 * 1000 / 60);
    // Far more than the editor offers must fit as well, and not be held at a low
    // cap: all of a large throw comes in one tick.
    let (mut run, id) = emitting(
        Particles { rate: Fx::ZERO, life: fx!(10), vary: Fx::ZERO, ..Particles::default() },
        0,
    );
    run.world.particles[id].throw(500_000);
    step(&mut run, 1);
    assert_eq!(run.world.particles[id].count(), 500_000);
}

/// A number too large for one tick is held at the cap and does not end the run.
#[test]
fn too_many_particles_in_a_tick_are_held() {
    let many = Particles {
        rate: Fx::MAX,
        life: fx!(0.02),
        vary: Fx::ZERO,
        seconds: fx!(0.05),
        ..Particles::default()
    };
    let (run, id) = emitting(many, 1);
    let count = run.world.particles[id].count();
    assert!(count <= 1_000_000 + 60, "{count} came in one tick");
    let (mut run, id) = emitting(Particles::default(), 0);
    run.world.particles[id].throw(2_000_000);
    step(&mut run, 1);
    let count = run.world.particles[id].count();
    assert!(count <= 1_000_000 + 60, "{count} came in one throw");
}

/// Often nothing, so that the others have to do it alone. Otherwise a number as the editor
/// offers it, or now and then one that only a rule can set.
fn some(random: &mut Rng, low: i32, high: i32) -> Fx {
    match random.below(20) {
        0..12 => Fx::ZERO,
        12..15 => random.between(Fx::int(-3 * high), Fx::int(3 * high)),
        15 if random.below(20) == 0 => {
            if random.below(2) == 0 {
                Fx::MAX
            } else {
                Fx::MIN
            }
        }
        _ => random.between(Fx::int(low), Fx::int(high)),
    }
}

/// Anything, with everything that moves it.
fn any_particles(random: &mut Rng) -> Particles {
    let mut some = |low, high| some(random, low, high);
    let (area, size, end_size) = (Vec2::new(some(0, 9), some(0, 9)), some(0, 2), some(0, 3));
    let (speed, gravity, drag) = (some(-9, 20), some(-9, 20), some(0, 5));
    let (sway, swirl) = (some(0, 3), some(-300, 300));
    // More often than the others outside of what the editor offers, where they make it larger.
    let (pull, vary) = (some(-3, 3), some(-3, 3));
    let (stretch, spin, spread) = (some(0, 5) * fx!(0.1), some(-90, 90), some(0, 360));
    let life = random.between(fx!(0.5), fx!(3));
    let area_form = match random.below(3) {
        0 => AreaForm::Circle,
        1 => AreaForm::Ring,
        _ => AreaForm::Box,
    };
    let (outward, follows) = (random.below(2) == 0, random.below(3) == 0);
    let (rate, burst) = (fx!(30), 5);
    Particles {
        area,
        area_form,
        burst,
        drag,
        end_size,
        follows,
        gravity,
        life,
        outward,
        pull,
        rate,
        size,
        speed,
        spin,
        spread,
        stretch,
        sway,
        swirl,
        vary,
        ..Particles::default()
    }
}

#[test]
fn no_particle_is_left_out_that_could_be_seen() {
    let mut random = Rng::new(5, 0);
    let (mut left_out, mut shown) = (0, 0);
    for _ in 0..3000 {
        let mut run = start("");
        let world = &mut run.world;
        let height = random.between(fx!(4), fx!(30));
        let camera = world.objects.add("Camera");
        world.place.set(camera, Place::default());
        world.camera.set(camera, Camera { height, ..Camera::default() });
        let id = world.objects.add("Emitter");
        let is_beside = random.below(2) == 0;
        let normal = fx!(16) / fx!(9);
        // From very narrow to very wide. A window can get twice as wide or high before the next
        // picture, so that much is looked at.
        let shape = match random.below(4) {
            0 => normal,
            1 => fx!(0.3),
            2 => fx!(1),
            _ => fx!(4),
        };
        let window = (shape * Fx::int(Pad::WINDOW_UNIT.into())).floor() as u16;
        let window = if shape == normal { 0 } else { window };
        let (x, y) = (height * shape.max(normal), height * (normal / shape).max(Fx::ONE));
        let mut any = |most: i32| random.between(Fx::int(-most), Fx::int(most));
        // Close to the edge, where a mistake can be seen.
        let position = match is_beside {
            true => Vec2::new(x + any(15), y * any(1)),
            false => Vec2::new(x * any(1), y + any(15)),
        };
        let scale = Vec2::new(any(4), any(4));
        let angle = Angle::degrees(any(180).floor());
        world.place.set(id, Place { position, angle, scale });
        world.particles.set(id, any_particles(&mut random));
        step(&mut run, random.below(150) + 1);
        let all = Swarm::of(&run.world.blocks(), id).unwrap().dots;
        assert_eq!(dots(&run.world), all, "without a window there is everything");
        let there = dots_of(run.world.pictures_in(window).remove(0));
        if !there.is_empty() {
            assert_eq!(there, all);
            shown += 1;
            continue;
        }
        left_out += i32::from(!all.is_empty());
        let is_seen = |dot: &Dot| {
            let around = dot.half.x.saturating_add(dot.half.y);
            let is_near = |at: Fx, half: Fx| at.max(-Fx::MAX).abs() <= half.saturating_add(around);
            is_near(dot.center.x, x) && is_near(dot.center.y, y)
        };
        let seen = all.iter().find(|dot| is_seen(dot));
        assert_eq!(seen, None, "of {:?} at {position:?}", run.world.particles[id]);
    }
    assert!(left_out > 150 && shown > 150, "{left_out} {shown}");
}
