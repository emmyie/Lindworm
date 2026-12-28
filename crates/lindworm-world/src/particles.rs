//! Sparks, smoke, fire, rain and all else that is made of many small things.
//!
//! A particle is only stored with what it started with. Where it is and how it looks follows
//! from its age, so the picture works it out, and a snapshot stays small.

use alloc::vec::Vec;
use core::fmt;

use lindworm_sim::{Angle, EntityId, Fx, StateHash, StateHasher, Table, Vec2, fx};

use crate::blocks::{distance, moved, turned};
use crate::drawing::Layer;
use crate::interface::Area;
use crate::picture::length;
use crate::rebuild::Rebuild;
use crate::timer::ticks_of;
use crate::trail::{follow_all, let_trails_loose};
use crate::tween::tint;
use crate::{
    Backdrop, Choice, Color, Component, Drawing, Form, Objects, Overlay, PictureFile, Place, STEP,
    TICKS_PER_SECOND, Trail, Tween,
};

/// Where new particles appear.
#[derive(Choice, Default, Debug)]
pub enum AreaForm {
    #[default]
    Circle,
    Box,
    /// Only on the edge of a circle.
    Ring,
}

/// Throws many small things, such as sparks, smoke, fire or rain. They fly to where the
/// object points, which is to the right unless it is turned.
///
/// For a large effect, such as an explosion, put several objects with particles into one
/// scene.
#[derive(Component, Debug)]
pub struct Particles {
    /// Whether new ones come.
    #[default(true)]
    pub on: bool,
    /// How many come every second.
    #[default(20)]
    #[range(0..=200)]
    pub rate: Fx,
    /// How many come all at once at the start, and whenever a rule turns them on again.
    #[range(0..=200)]
    pub burst: i32,
    /// For how many seconds new ones come, from when they are turned on. With 0 it never ends.
    #[range(0..=10)]
    pub seconds: Fx,
    /// Whether it looks as if it had been going on for long, such as rain in a new level.
    pub ahead: bool,
    /// How many seconds each of them is there.
    #[default(1)]
    #[range(0.1..=10)]
    pub life: Fx,
    /// How different they are. With 0.4, they are up to 40 percent slower, smaller and
    /// shorter there than the other fields say.
    #[default(0.4)]
    #[range(0..=1)]
    pub vary: Fx,
    /// Width and height of the area where they appear. With 0, it is a point.
    pub area: Vec2,
    pub area_form: AreaForm,
    /// Units per second. Below 0 they fly backward.
    #[default(4)]
    #[range(-20..=20)]
    pub speed: Fx,
    /// How far they fly apart, in degrees. At 360 they fly in all directions.
    #[default(360)]
    #[range(0..=360)]
    pub spread: Fx,
    /// Whether they fly away from the middle of the area, wherever the object points.
    pub outward: bool,
    /// How fast they speed up downward, in units per second, every second. Below 0 they
    /// rise.
    #[range(-20..=40)]
    pub gravity: Fx,
    /// How quickly the air slows them down.
    #[range(0..=20)]
    pub drag: Fx,
    /// How far each of them wanders from its way, in units, such as smoke or snow.
    #[range(0..=2)]
    pub sway: Fx,
    /// How fast they circle around the middle, in degrees per second.
    #[range(-360..=360)]
    pub swirl: Fx,
    /// How much of the way back to the middle they are pulled by the end of their life.
    #[range(0..=1)]
    pub pull: Fx,
    /// Whether they move along with the object. Otherwise they stay behind, like smoke.
    pub follows: bool,
    /// Without one, they have a form. If it has several frames, they are shown once.
    pub picture: PictureFile,
    #[default(Form::Round)]
    pub form: Form,
    /// How much of a form fades out toward its edge. At 1, only its middle is solid, as in
    /// smoke.
    #[range(0..=1)]
    pub soft: Fx,
    /// How large they are at the start of their life.
    #[default(0.3)]
    #[range(0..=4)]
    pub size: Fx,
    /// How large they are at the end of it.
    #[range(0..=4)]
    pub end_size: Fx,
    /// Draws them as long as the way that they fly in this many seconds, such as sparks and
    /// rain.
    #[range(0..=0.2)]
    pub stretch: Fx,
    /// How fast they turn, in degrees per second, some to the left and some to the right.
    #[range(0..=720)]
    pub spin: Fx,
    #[default(0xFFE08A)]
    pub color: Color,
    #[default(0xFF8A3C)]
    pub middle_color: Color,
    #[default(Color::hexa(0xC0302000))]
    pub end_color: Color,
    /// Adds their colors to what is behind them, and lets them shine.
    #[range(0..=1)]
    pub glow: Fx,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
    #[hidden]
    pub cloud: Cloud,
}

/// The particles that are there, and what it takes to make the next ones.
#[derive(Clone, Default, PartialEq)]
pub struct Cloud {
    /// Ticks since the start.
    time: u32,
    /// For how many ticks new ones have been coming since they were last turned on.
    on_for: u32,
    /// How many there have been.
    count: u32,
    /// How many a rule wants on top.
    wanted: u32,
    /// The part of the next particle that has already come, in the smallest steps of the
    /// rate for each tick.
    rest: u32,
    /// Makes those of two objects different.
    seed: u32,
    /// The object, also when it is gone.
    owner: Option<EntityId>,
    /// Whether it belongs to a menu, and not to the world. All places in here are then seen
    /// from the menu, because that goes along with the camera.
    is_in_overlay: bool,
    /// Where the object was in the last tick.
    last: Vec2,
    /// The oldest one first.
    specks: Vec<Speck>,
}

/// What a particle started with.
#[derive(Clone, PartialEq)]
struct Speck {
    /// They are counted, and all chance comes from this number.
    number: u32,
    /// When it came, as in [`Cloud::time`].
    born: u32,
    /// How many ticks it is there.
    life: u32,
    /// Where the object was.
    at: Place,
}

/// One particle as it is drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct Dot {
    /// The same in every tick.
    pub number: u32,
    pub center: Vec2,
    pub angle: Angle,
    pub half: Vec2,
    pub color: Color,
    /// How much of its life is over, from 0 to 1.
    pub part: Fx,
}

/// Further than this in one tick, the object did not fly but jumped, and nothing is left on
/// the way.
const JUMP: Fx = Fx::int(5);

/// Never more than this many come in one tick or one throw. A number with too
/// many digits looks strange (fewer come) and does not end the run. A million
/// specks are about 56 MB, so one bad value cannot take down the process.
const MOST_A_TICK: u32 = 1_000_000;
/// Never more than this many are alive at once per emitter, which bounds the
/// memory that one scene value or one rule can take (about 224 MB). Emitters
/// multiply this, so a game that means to flood still can, deliberately.
const MOST_ALIVE: u32 = 4_000_000;

/// No particle lives longer, which is more than nine hours. An object with `ahead` goes through
/// all of its ticks when it is made.
const LONGEST_LIFE: Fx = Fx::int(32_767);
const LONGEST: u32 = LONGEST_LIFE.floor() as u32 * TICKS_PER_SECOND;

/// What a number is drawn for, so that a fast particle is not always a large one too.
#[derive(Clone, Copy)]
enum Chance {
    Life = 1,
    Speed,
    Size,
    Direction,
    Across,
    Up,
    Angle,
    Spin,
    Sway,
    SwayUp,
}

impl Particles {
    /// Throws this many at once, on top of those that come by themselves.
    pub fn throw(&mut self, count: u32) {
        self.cloud.wanted = self.cloud.wanted.saturating_add(count.min(MOST_A_TICK));
    }

    /// Whether no more will come by themselves, and the last one is gone.
    pub fn is_over(&self) -> bool {
        self.cloud.time > 0
            && self.cloud.wanted == 0
            && self.cloud.specks.is_empty()
            && !self.has_more()
    }

    /// How many are there.
    pub fn count(&self) -> u32 {
        u32::try_from(self.cloud.specks.len()).unwrap_or(u32::MAX)
    }

    fn has_more(&self) -> bool {
        let is_in_time = self.seconds <= Fx::ZERO || self.cloud.on_for <= ticks_of(self.seconds);
        self.on && self.rate > Fx::ZERO && is_in_time
    }

    /// Goes on by one tick. `at` is where the object is now.
    fn advance(&mut self, id: EntityId, at: &Spot, tick: u32) {
        let is_first = self.cloud.time == 0;
        self.cloud.begin(id, at, tick);
        let place = &at.place;
        if self.on {
            if self.cloud.on_for == 0 {
                self.throw(self.burst.max(0) as u32);
            }
            self.cloud.on_for = self.cloud.on_for.saturating_add(1);
            if self.ahead && is_first {
                self.run_ahead(place);
            }
        } else {
            self.cloud.on_for = 0;
        }
        self.cloud.time += 1;
        let count = if self.has_more() { self.due() } else { 0 };
        let wanted = core::mem::take(&mut self.cloud.wanted);
        self.add(count.saturating_add(wanted), place);
        self.cloud.forget_old();
        self.cloud.last = place.position;
    }

    /// Throws those that would still be there if it had always gone on.
    fn run_ahead(&mut self, place: &Place) {
        for _ in 0..ticks_of(self.life).min(LONGEST) {
            self.cloud.time += 1;
            let count = self.due();
            self.add(count, place);
        }
        self.cloud.forget_old();
    }

    /// How many come in this tick by themselves. It never gets out of step.
    fn due(&mut self) -> u32 {
        const WHOLE: u64 = Fx::ONE.raw() as u64 * TICKS_PER_SECOND as u64;
        let rest = u64::from(self.cloud.rest) + self.rate.max(Fx::ZERO).raw() as u64;
        self.cloud.rest = (rest % WHOLE) as u32;
        // rest / WHOLE is at most about 36M, so the cast cannot truncate.
        ((rest / WHOLE) as u32).min(MOST_A_TICK)
    }

    fn add(&mut self, count: u32, place: &Place) {
        let mut way = distance(self.cloud.last, place.position);
        if !way.is_within(JUMP, Vec2::ZERO) {
            way = Vec2::ZERO;
        }
        let start = distance(way, place.position);
        for one in 1..=count {
            // Never more than MOST_ALIVE at once, however large the rate or the burst is.
            let alive = u32::try_from(self.cloud.specks.len()).unwrap_or(u32::MAX);
            if alive >= MOST_ALIVE {
                break;
            }
            let number = self.cloud.count;
            self.cloud.count = number.wrapping_add(1);
            // Along the way of this tick, or something fast would leave a trail with gaps.
            let part = Fx::from_raw((i64::from(one) << 16) / i64::from(count));
            let position = moved(start, times(way, part));
            let life = less(self.life, self.vary, self.cloud.chance(number, Chance::Life));
            let (born, life) = (self.cloud.time, ticks_of(life).clamp(1, LONGEST));
            let at = Place { position, ..place.clone() };
            self.cloud.specks.push(Speck { number, born, life, at });
        }
    }

    /// Lets fewer come, so that there are never many more than `most` at the same time.
    fn thin_out(&mut self, most: i64) {
        let life = self.life.min(LONGEST_LIFE);
        let [rate, life] = [self.rate, life].map(|it| i128::from(it.max(Fx::ZERO).raw()));
        let all = ((rate * life) >> 32) + i128::from(self.burst.max(0));
        let most = i128::from(most);
        if all > most {
            // Less than before, so both still fit.
            self.rate = Fx::from_raw((i128::from(self.rate.raw()) * most / all) as i64);
            self.burst = (i128::from(self.burst) * most / all) as i32;
        }
    }

    /// How much memory all of them take.
    pub(crate) fn bytes(&self) -> u64 {
        self.cloud.specks.len() as u64 * size_of::<Speck>() as u64
    }

    /// Whether one of them can be seen in this part of the world. It is sometimes wrong if it
    /// says yes, but never if it says no. This is much less work than to find out where they
    /// are, and most of them are far away on a large map.
    pub(crate) fn can_reach(&self, at: &Spot, area: &Area) -> bool {
        if at.is_in_overlay {
            return true;
        }
        let ages = self.cloud.specks.iter().map(|speck| self.cloud.age(speck));
        let Some(oldest) = ages.max() else { return false };
        let specks = self.cloud.specks.iter();
        let mut places = specks.map(|speck| if self.follows { &at.place } else { &speck.at });
        let scale = |place: &Place| length(place.scale.x).max(length(place.scale.y));
        let largest = places.clone().map(scale).max().unwrap_or(Fx::ONE);
        let area = area.wider(self.farthest(oldest + 1, largest));
        places.any(|place| area.has(place.position))
    }

    /// No particle gets further away from where it began in this many ticks, with its edges.
    /// `scale` is that of its place.
    fn farthest(&self, ticks: u32, scale: Fx) -> Fx {
        let sum = |parts: &[Fx]| parts.iter().fold(Fx::ZERO, |sum, part| sum.saturating_add(*part));
        let time = seconds(ticks.min(LONGEST) + 1);
        // Both only make something smaller, unless a rule sets a number that the editor does not
        // offer.
        let most = |part: Fx| {
            let is_usual = (Fx::ZERO..=Fx::ONE).contains(&part);
            if is_usual { Fx::ONE } else { length(part).saturating_add(Fx::ONE) }
        };
        let (more, outward) = (most(self.vary), most(self.pull));
        let speed = length(self.speed).saturating_mul(more);
        let area = sum(&[length(self.area.x), length(self.area.y)]).saturating_mul(HALF);
        let flown = sum(&[area, speed.saturating_mul(time)]);
        let flown = flown.saturating_mul(outward);
        let sway = length(self.sway);
        let gravity = length(self.gravity);
        let fallen = gravity.saturating_mul(time.saturating_mul(time)).saturating_mul(HALF);
        let size = length(self.size).max(length(self.end_size)).saturating_mul(more);
        let mut far = sum(&[flown, sway.saturating_mul(fx!(3)), size]);
        let mut down = fallen;
        if self.stretch > Fx::ZERO {
            // How fast it can be at the most, from all that moves it. On a circle, 57 degrees are
            // almost as long as the way to its middle.
            let swirl = length(self.swirl).saturating_mul(Fx::ratio(1, 57)).saturating_mul(flown);
            let lives = self.cloud.specks.iter().map(|speck| speck.life);
            let life = seconds(lives.min().unwrap_or(1));
            let inward = length(self.pull).saturating_mul(flown).saturating_div(life);
            let fast = speed.saturating_mul(outward);
            let fast = sum(&[fast, swirl, inward, sway.saturating_mul(fx!(4))]);
            far = far.saturating_add(fast.saturating_mul(self.stretch));
            down = down.saturating_add(gravity.saturating_mul(time).saturating_mul(self.stretch));
        }
        far.saturating_mul(scale).saturating_add(down)
    }

    /// Where all of them are in the world, and how they look. `at` is where the object is
    /// now, and `around` is the place of the menu that it belongs to.
    pub(crate) fn dots(&self, at: &Spot, around: &Place) -> Vec<Dot> {
        let ages = self.cloud.specks.iter().map(|speck| self.cloud.age(speck));
        let Some(oldest) = ages.max() else { return Vec::new() };
        let flight = Flight::new(self, oldest + 1);
        let place = self.follows.then_some(&at.place);
        let dots = self.cloud.specks.iter().map(|speck| self.dot(speck, place, &flight));
        if !at.is_in_overlay {
            return dots.collect();
        }
        let size = |half: Fx, scale: Fx| half.saturating_mul(scale.max(-Fx::MAX).abs());
        let outer = |dot: Dot| Dot {
            center: around.point(dot.center),
            angle: around.angle + dot.angle,
            half: Vec2::new(size(dot.half.x, around.scale.x), size(dot.half.y, around.scale.y)),
            ..dot
        };
        dots.map(outer).collect()
    }

    fn dot(&self, speck: &Speck, place: Option<&Place>, flight: &Flight) -> Dot {
        let place = place.unwrap_or(&speck.at);
        let chance = |what| self.cloud.chance(speck.number, what);
        let age = self.cloud.age(speck);
        let part = Fx::ratio(age as i32, speck.life as i32).min(Fx::ONE);

        let course = self.course(speck);
        let at = |age| self.position(speck, &course, place, (age, flight));
        let mut center = at(age);
        let size = mix(self.size, self.end_size, part);
        let size = less(size, self.vary, chance(Chance::Size)).max(Fx::ZERO);
        let width = |scale: Fx| size.saturating_mul(scale.max(-Fx::MAX).abs()) * HALF;
        let mut half = Vec2::new(width(place.scale.x), width(place.scale.y));
        let mut angle = place.angle;
        if self.spin != Fx::ZERO {
            let fast = (chance(Chance::Spin) - HALF) * Fx::int(2);
            let turned = self.spin.saturating_mul(fast).saturating_mul(seconds(age));
            angle = angle + turn(chance(Chance::Angle) * Fx::int(360)) + turn(turned);
        }
        if self.stretch > Fx::ZERO {
            let (from, to) = (age.saturating_sub(1), age.max(1));
            // One of the two is the age itself.
            let from = if from == age { center } else { at(from) };
            let to = if to == age { center } else { at(to) };
            let way = distance(from, to);
            let ticks = self.stretch.saturating_mul(Fx::int(TICKS_PER_SECOND as i32));
            let behind = times(way, ticks.saturating_mul(HALF));
            if way != Vec2::ZERO {
                angle = way.angle();
                center = distance(behind, center);
                let is_short = behind.is_within(Fx::MAX, Vec2::ZERO);
                let length = if is_short { behind.length() } else { Fx::MAX };
                half.x = half.x.saturating_add(length);
            }
        }
        let color = match part < HALF {
            true => self.color.mix(self.middle_color, part * Fx::int(2)),
            false => self.middle_color.mix(self.end_color, part * Fx::int(2) - Fx::ONE),
        };
        Dot { number: speck.number, center, angle, half, color, part }
    }

    /// What stays the same about the way of a particle, however old it is.
    fn course(&self, speck: &Speck) -> Course {
        let chance = |what| self.cloud.chance(speck.number, what);
        let round = || turn(chance(Chance::Across) * Fx::int(360)).direction();
        let from_middle = match self.area_form {
            _ if self.area == Vec2::ZERO && !self.outward => Vec2::ZERO,
            // The root spreads them evenly.
            AreaForm::Circle => times(round(), root(chance(Chance::Up)) * HALF),
            AreaForm::Ring => times(round(), HALF),
            AreaForm::Box => Vec2::new(chance(Chance::Across) - HALF, chance(Chance::Up) - HALF),
        };
        let start = Vec2::new(
            from_middle.x.saturating_mul(self.area.x),
            from_middle.y.saturating_mul(self.area.y),
        );
        let apart = self.spread.saturating_mul(chance(Chance::Direction) - HALF);
        let ahead = turn(apart).direction();
        let direction = if self.outward { from_middle.normalized_or(ahead) } else { ahead };
        let speed = less(self.speed, self.vary, chance(Chance::Speed));
        Course { start, direction, speed }
    }

    /// Where a particle is in the world at some age.
    fn position(
        &self,
        speck: &Speck,
        course: &Course,
        place: &Place,
        (age, flight): (u32, &Flight),
    ) -> Vec2 {
        let (way, fall) = flight.at(age);
        let way = course.speed.saturating_mul(way);

        let mut at = moved(course.start, times(course.direction, way));
        let life = Fx::ratio(age as i32, speck.life as i32).min(Fx::ONE);
        at = times(at, Fx::ONE.saturating_sub(self.pull.saturating_mul(life)));
        if self.swirl != Fx::ZERO {
            at = turned(at, turn(self.swirl.saturating_mul(seconds(age))));
        }
        if self.sway != Fx::ZERO {
            // Not a full wave in a second, and each at another time.
            let wave = |what, pace: Fx| {
                let start = self.cloud.chance(speck.number, what) * Fx::int(360);
                let now = start.saturating_add(pace.saturating_mul(seconds(age)));
                turn(now).sin() - turn(start).sin()
            };
            let sway = Vec2::new(wave(Chance::Sway, fx!(130)), wave(Chance::SwayUp, fx!(170)));
            at = moved(at, times(sway, self.sway));
        }
        let at = place.point(at);
        // Down is down, wherever the object points.
        Vec2::new(at.x, at.y.saturating_sub(self.gravity.saturating_mul(fall)))
    }
}

impl Cloud {
    fn begin(&mut self, id: EntityId, at: &Spot, tick: u32) {
        if self.time == 0 {
            self.owner = Some(id);
            self.seed = mixed(mixed(id.index()) ^ tick);
            self.last = at.place.position;
        }
        if self.is_in_overlay != at.is_in_overlay {
            // A rule moved the object into a menu or out of one, where no place is the same.
            self.is_in_overlay = at.is_in_overlay;
            self.last = at.place.position;
            self.specks.clear();
        }
    }

    fn age(&self, speck: &Speck) -> u32 {
        self.time.saturating_sub(speck.born)
    }

    fn forget_old(&mut self) {
        let time = self.time;
        self.specks.retain(|speck| time.saturating_sub(speck.born) < speck.life);
    }

    /// From 0 to 1. It is the same in every tick, and never touches the random numbers of
    /// the rules.
    fn chance(&self, number: u32, what: Chance) -> Fx {
        let number = mixed(self.seed ^ number).wrapping_add((what as u32) << 24 | what as u32);
        Fx::from_raw(i64::from(mixed(number) >> 16))
    }
}

/// See [`Particles::course`].
struct Course {
    /// Seen from the object.
    start: Vec2,
    direction: Vec2,
    speed: Fx,
}

/// How far something flies that is one unit per second fast, or falls that gets one faster
/// every second. The air slows both of them down.
struct Flight {
    way: Vec<Fx>,
    fall: Vec<Fx>,
}

impl Flight {
    fn new(particles: &Particles, ticks: u32) -> Flight {
        let kept = (Fx::ONE - particles.drag.clamp(Fx::ZERO, Fx::int(60)) * STEP).max(Fx::ZERO);
        let (mut speed, mut falling) = (Fx::ONE, Fx::ZERO);
        let (mut way, mut fall) = (Vec::new(), Vec::new());
        let (mut flown, mut fallen) = (Fx::ZERO, Fx::ZERO);
        for _ in 0..=ticks {
            way.push(flown);
            fall.push(fallen);
            flown = flown.saturating_add(speed * STEP);
            speed = speed * kept;
            falling = falling.saturating_add(STEP).saturating_mul(kept);
            fallen = fallen.saturating_add(falling * STEP);
        }
        Flight { way, fall }
    }

    #[expect(clippy::disallowed_types, reason = "turns an age into a place in a list")]
    fn at(&self, age: u32) -> (Fx, Fx) {
        (self.way[age as usize], self.fall[age as usize])
    }
}

const HALF: Fx = Fx::ratio(1, 2);

/// Changes every bit of a number if one of them changes. These are the last steps of
/// MurmurHash3.
fn mixed(number: u32) -> u32 {
    let number = (number ^ number >> 16).wrapping_mul(0x85EB_CA6B);
    let number = (number ^ number >> 13).wrapping_mul(0xC2B2_AE35);
    number ^ number >> 16
}

fn seconds(ticks: u32) -> Fx {
    Fx::ratio(ticks as i32, TICKS_PER_SECOND as i32)
}

fn turn(degrees: Fx) -> Angle {
    Angle::from_raw((degrees.raw() / 360) as u16)
}

fn less(value: Fx, vary: Fx, chance: Fx) -> Fx {
    value.saturating_mul(Fx::ONE.saturating_sub(vary.saturating_mul(chance)))
}

fn mix(from: Fx, to: Fx, part: Fx) -> Fx {
    from.saturating_add(to.saturating_sub(from).saturating_mul(part))
}

fn times(vector: Vec2, factor: Fx) -> Vec2 {
    Vec2::new(vector.x.saturating_mul(factor), vector.y.saturating_mul(factor))
}

/// The square root of a number from 0 to 1.
fn root(value: Fx) -> Fx {
    Fx::from_raw((value.max(Fx::ZERO).raw() << 16).isqrt())
}

/// Where an object with particles is: in the world, or as seen from the menu that it belongs
/// to.
pub(crate) struct Spot {
    place: Place,
    is_in_overlay: bool,
}

impl Spot {
    /// Also returns the place of the menu.
    pub(crate) fn of(
        id: EntityId,
        objects: &Objects,
        places: &Table<Place>,
        overlay: &Table<Overlay>,
    ) -> (Spot, Place) {
        let around = core::iter::once(id).chain(objects.parents(id));
        match around.filter(|id| overlay.has(*id)).last() {
            Some(outer) => {
                let place = objects.place_within(places, id, outer);
                (Spot { place, is_in_overlay: true }, objects.place(places, outer))
            }
            None => {
                let place = objects.place(places, id);
                (Spot { place, is_in_overlay: false }, Place::default())
            }
        }
    }

    /// For what has no object any more.
    pub(crate) fn nowhere() -> Spot {
        Spot { place: Place::default(), is_in_overlay: false }
    }

    pub(crate) fn place(&self) -> &Place {
        &self.place
    }

    pub(crate) fn is_in_overlay(&self) -> bool {
        self.is_in_overlay
    }
}

/// What it takes to go on with all particles.
pub struct Emitting<'a> {
    pub objects: &'a Objects,
    pub place: &'a Table<Place>,
    pub overlay: &'a Table<Overlay>,
    pub drawing: &'a Table<Drawing>,
    pub backdrop: &'a Table<Backdrop>,
    pub tween: &'a Table<Tween>,
    pub particles: &'a mut Table<Particles>,
    pub trail: &'a mut Table<Trail>,
    pub loose: &'a mut Loose,
    pub tick: u32,
    pub is_paused: bool,
}

/// Lets those begin that were just added, also in a pause. Otherwise the first picture of a
/// level would have no rain yet.
pub fn begin_all(world: Emitting) {
    for (id, particles) in world.particles.iter_mut().filter(|(_, it)| it.cloud.time == 0) {
        let (spot, _) = Spot::of(id, world.objects, world.place, world.overlay);
        particles.advance(id, &spot, world.tick);
    }
}

/// Runs at the end of every tick. In a pause, only those of menus go on.
pub fn emit(mut world: Emitting) {
    follow_all(&mut world);
    for (id, particles) in world.particles.iter_mut() {
        let (spot, _) = Spot::of(id, world.objects, world.place, world.overlay);
        if !world.is_paused || spot.is_in_overlay {
            particles.advance(id, &spot, world.tick);
        }
    }
    if !world.is_paused {
        for left in &mut world.loose.particles {
            left.it.cloud.time += 1;
            left.it.cloud.forget_old();
            left.drift();
        }
        world.loose.particles.retain(|left| left.it.count() > 0);
    }
}

/// About how many particles of an object are shown while its scene is edited. There is no limit
/// in a game, but a number with a few digits too many must not end the editor.
const MOST_IN_EDITOR: i64 = 100_000;

/// Goes on by one tick in a scene that is edited, where nothing else moves. Those that are
/// off only fly if they are chosen. In a new round, what is over starts again, so that a
/// burst can be seen while someone changes it.
pub fn emit_for_editor(world: Emitting, is_chosen: impl Fn(EntityId) -> bool, is_new_round: bool) {
    for (id, particles) in world.particles.iter_mut() {
        if particles.is_over() && is_new_round {
            particles.cloud = Cloud::default();
        }
        let (is_on, rate, burst) = (particles.on, particles.rate, particles.burst);
        particles.on |= is_chosen(id);
        particles.thin_out(MOST_IN_EDITOR);
        let (spot, _) = Spot::of(id, world.objects, world.place, world.overlay);
        particles.advance(id, &spot, world.tick);
        (particles.on, particles.rate, particles.burst) = (is_on, rate, burst);
    }
}

/// Lets the particles of another copy of the same scene fly on in this one.
pub fn keep_for_editor(before: Emitting, now: Emitting) {
    let origin =
        |objects: &Objects, id| objects.get(id).map(|object| (object.scene_id, object.part_of));
    for (id, particles) in now.particles.iter_mut() {
        if origin(before.objects, id) == origin(now.objects, id)
            && let Some(before) = before.particles.get_mut(id)
        {
            particles.cloud = core::mem::take(&mut before.cloud);
        }
    }
}

/// Particles and trails whose object is gone. They stay, or smoke would vanish together with
/// its rocket.
#[derive(Clone, Default)]
pub struct Loose {
    particles: Vec<Left<Particles>>,
    pub(crate) trails: Vec<Left<Trail>>,
}

/// What an object leaves behind.
#[derive(Clone)]
pub(crate) struct Left<T> {
    pub it: T,
    /// The backdrop that it was in.
    pub layer: Option<Layer>,
}

impl<T> Left<T> {
    /// Goes on by one tick, as the backdrop does or would do.
    pub(crate) fn drift(&mut self) {
        if let Some(layer) = &mut self.layer {
            layer.backdrop.age = layer.backdrop.age.saturating_add(1);
        }
    }
}

impl<T: StateHash> StateHash for Left<T> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.it.hash_into(hasher);
        if let Some(layer) = &self.layer {
            layer.hash_into(hasher);
        }
    }
}

impl Loose {
    /// The object of each, which is gone, and the particles.
    pub(crate) fn particles(&self) -> impl Iterator<Item = (EntityId, &Left<Particles>)> {
        self.particles.iter().filter_map(|left| Some((left.it.cloud.owner?, left)))
    }

    /// The same for the trails.
    pub(crate) fn trails(&self) -> impl Iterator<Item = (EntityId, &Left<Trail>)> {
        self.trails.iter().filter_map(|left| Some((left.it.owner()?, left)))
    }

    pub(crate) fn clear(&mut self) {
        *self = Loose::default();
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty() && self.trails.is_empty()
    }
}

impl Emitting<'_> {
    /// By how much an object is in front because of what it is in. Nothing if it is hidden.
    pub(crate) fn order_around(&self, id: EntityId) -> Option<i32> {
        let around = core::iter::once(id).chain(self.objects.parents(id));
        let mut drawings = around.filter_map(|id| self.drawing.get(id));
        drawings.try_fold(0i32, |order, drawing| {
            (!drawing.hidden).then(|| order.saturating_add(drawing.order))
        })
    }

    pub(crate) fn layer_around(&self, id: EntityId) -> Option<Layer> {
        Layer::around(id, self.objects, self.place, self.backdrop)
    }
}

/// Runs right before objects are removed.
pub fn let_loose(mut world: Emitting) {
    let_trails_loose(&mut world);
    let is_leaving = world.objects.leaving();
    let leaving: Vec<EntityId> =
        world.particles.ids_all().into_iter().filter(|id| is_leaving(*id)).collect();
    for id in leaving {
        let (spot, _) = Spot::of(id, world.objects, world.place, world.overlay);
        let (order, layer) = (world.order_around(id), world.layer_around(id));
        let Some(particles) = world.particles.get_mut(id) else { continue };
        let Some(order) = order.filter(|_| !particles.follows && !spot.is_in_overlay) else {
            continue;
        };
        particles.cloud.begin(id, &spot, world.tick);
        // A rule may have thrown some in this very tick.
        let wanted = core::mem::take(&mut particles.cloud.wanted);
        particles.add(wanted, &spot.place);
        if particles.cloud.specks.is_empty() {
            continue;
        }
        let mut loose = Particles { on: false, ..particles.clone() };
        loose.order = loose.order.saturating_add(order);
        // Nothing else knows any more how far they had faded.
        for color in [&mut loose.color, &mut loose.middle_color, &mut loose.end_color] {
            tint(world.tween, world.objects, id, color);
        }
        world.loose.particles.push(Left { it: loose, layer });
    }
}

impl StateHash for Loose {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Loose { particles, trails } = self;
        particles.hash_into(hasher);
        // These came with 0.2.0. The hashes that games have stored before stay the same.
        if !trails.is_empty() {
            trails.hash_into(hasher);
        }
    }
}

impl Rebuild for Loose {
    fn rebuilt(&self) -> Loose {
        self.clone()
    }
}

impl StateHash for Cloud {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Cloud { time, on_for, count, wanted, rest, seed, .. } = self;
        let Cloud { owner, is_in_overlay, last, specks, .. } = self;
        for number in [time, on_for, count, wanted, rest, seed] {
            number.hash_into(hasher);
        }
        owner.hash_into(hasher);
        is_in_overlay.hash_into(hasher);
        last.hash_into(hasher);
        specks.hash_into(hasher);
    }
}

impl StateHash for Speck {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Speck { number, born, life, at } = self;
        for number in [number, born, life] {
            number.hash_into(hasher);
        }
        at.hash_into(hasher);
    }
}

/// What the editor shows for them.
impl fmt::Debug for Cloud {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} there, {} in all", self.specks.len(), self.count)
    }
}
