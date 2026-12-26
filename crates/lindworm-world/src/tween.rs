//! Moves, turns, grows, colors and fades things over time.

use lindworm_sim::{Angle, EntityId, Fx, StateHash, StateHasher, Table, Vec2, fx};

use crate::blocks::{distance, moved};
use crate::{
    Choice, Color, Component, Objects, Overlay, Place, Shape, TICKS_PER_SECOND, Transition,
};

/// How something gets from one value to another. Rules can use it for anything:
///
/// ```
/// # use lindworm_world::{Ease, Fx, fx};
/// # let part = Fx::ONE;
/// let height = fx!(3) * Ease::Bounce.at(part);
/// # assert_eq!(height, fx!(3));
/// ```
#[derive(Choice, Default, Debug)]
pub enum Ease {
    /// At the same speed all the time.
    Linear,
    /// Slowly at first.
    In,
    /// Slowly at the end.
    Out,
    /// Slowly at both ends.
    #[default]
    InOut,
    /// A little too far, and back.
    Back,
    /// Falls onto its goal, and jumps up a few times.
    Bounce,
    /// Swings around its goal, like something on a spring.
    Elastic,
}

impl Ease {
    /// How much of the way is done when this part of the time is over. Both go from 0 to 1,
    /// but `Back` and `Elastic` go past 1 in between.
    pub fn at(self, part: Fx) -> Fx {
        let part = part.clamp(Fx::ZERO, Fx::ONE);
        let left = Fx::ONE - part;
        match self {
            Ease::Linear => part,
            Ease::In => part * part * part,
            Ease::Out => Fx::ONE - left * left * left,
            Ease::InOut if part < fx!(0.5) => part * part * part * Fx::int(4),
            Ease::InOut => Fx::ONE - left * left * left * Fx::int(4),
            Ease::Back => {
                // The usual number, with which it goes a tenth too far.
                let over = fx!(1.70158);
                Fx::ONE - left * left * (left * (over + Fx::ONE) - over)
            }
            Ease::Bounce => bounce(part),
            Ease::Elastic => {
                // Three and a half swings, which get smaller quickly.
                let swing = Angle::from_raw((part * Fx::int(3) + part * HALF).raw() as u16);
                let small = left * left * left;
                Fx::ONE - small * small * swing.cos()
            }
        }
    }
}

const HALF: Fx = Fx::ratio(1, 2);

/// Four parts of the same curve, each lower than the one before.
fn bounce(part: Fx) -> Fx {
    let curve = |from: Fx, height: Fx| {
        let way = part - from;
        way * way * fx!(7.5625) + height
    };
    let quarter = |count: Fx| count / fx!(2.75);
    if part == Fx::ONE {
        Fx::ONE
    } else if part < quarter(fx!(1)) {
        curve(Fx::ZERO, Fx::ZERO)
    } else if part < quarter(fx!(2)) {
        curve(quarter(fx!(1.5)), fx!(0.75))
    } else if part < quarter(fx!(2.5)) {
        curve(quarter(fx!(2.25)), fx!(0.9375))
    } else {
        curve(quarter(fx!(2.625)), fx!(0.984375))
    }
}

/// In which direction a tween goes, and how often.
#[derive(Choice, Default, Debug)]
pub enum Plays {
    /// From how the object is to the values of the tween.
    #[default]
    Once,
    /// From the values of the tween to how the object is, such as something that appears.
    Backwards,
    /// Again and again from the start.
    Loop,
    BackAndForth,
}

/// Moves, turns, grows, colors and fades the object over time. Everything inside of it goes
/// along.
#[derive(Component, Debug)]
pub struct Tween {
    /// How long it takes.
    #[default(1)]
    #[range(0..=10)]
    pub seconds: Fx,
    /// How many seconds it waits at first.
    #[range(0..=10)]
    pub delay: Fx,
    pub plays: Plays,
    pub ease: Ease,
    /// How far it moves.
    pub move_by: Vec2,
    /// How far it turns, in degrees, counterclockwise. 720 is twice around.
    #[range(-720..=720)]
    pub turn_by: Fx,
    /// How many times as large it gets.
    #[default(1, 1)]
    pub grow_to: Vec2,
    /// How solid it gets, from 0 for invisible to 1.
    #[default(1)]
    #[range(0..=1)]
    pub opacity: Fx,
    /// The color that it takes on. The clearer this color is, the less it changes.
    #[default(Color::hexa(0xFFFFFF00))]
    pub color: Color,
    /// How much wider the line around its shape gets.
    pub border_by: Fx,
    /// Whether the object is removed at the end.
    pub removes: bool,
    /// How far it is.
    #[hidden]
    pub state: Tweened,
}

/// What a [`Tween`] has done so far.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Tweened {
    ticks: u32,
    /// From 0 for how the object is to 1 for the values of the tween.
    part: Fx,
    moved: Vec2,
    turned: Angle,
    /// Nothing before the first tick.
    size: Option<Size>,
}

/// How large an object is with a tween and without it, so that rules and menus can change it
/// at the same time.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Size {
    /// The scale and the border without the tween.
    own: (Vec2, Fx),
    /// What was written there last.
    written: (Vec2, Fx),
}

impl Size {
    /// Finds out what the scale and the border are without the tween. If they are not what
    /// was written last, something else has set them.
    fn look(&mut self, scale: Vec2, border: Fx) {
        let own = |now: Fx, written: Fx, own: Fx| {
            if now == written {
                own
            } else if now == written.saturating_mul(-Fx::ONE) {
                // Turned around, such as a player who walks to the other side.
                own.saturating_mul(-Fx::ONE)
            } else {
                now
            }
        };
        let (own_scale, own_border) = self.own;
        let (written, written_border) = self.written;
        self.own.0.x = own(scale.x, written.x, own_scale.x);
        self.own.0.y = own(scale.y, written.y, own_scale.y);
        self.own.1 = if border == written_border { own_border } else { border };
    }
}

impl Tween {
    /// Whether it has come to its end. Something that repeats never does.
    pub fn is_over(&self) -> bool {
        let is_once = matches!(self.plays, Plays::Once | Plays::Backwards);
        is_once && self.state.ticks >= ticks_of(self.delay) + ticks_of(self.seconds)
    }

    /// Plays it again from the beginning. What it has done to the object so far is undone, so
    /// that nothing adds up. To go on from where the object is now, set a new tween.
    pub fn start_over(&mut self) {
        self.state.ticks = 0;
    }

    /// How much of its values it has after this many ticks.
    fn part_at(&self, ticks: u32) -> Fx {
        let ticks = ticks.saturating_sub(ticks_of(self.delay));
        let length = ticks_of(self.seconds).max(1);
        let part = |ticks: u32| self.ease.at(Fx::ratio(ticks as i32, length as i32));
        match self.plays {
            Plays::Once => part(ticks.min(length)),
            Plays::Backwards => Fx::ONE - part(ticks.min(length)),
            Plays::Loop => part(ticks % length),
            Plays::BackAndForth => {
                let ticks = ticks % (length * 2);
                part(if ticks > length { length * 2 - ticks } else { ticks })
            }
        }
    }

    /// How far it has moved the object, for those who put that in its place in every tick.
    pub(crate) fn moved(&self) -> Vec2 {
        self.state.moved
    }

    pub(crate) fn turned(&self) -> Angle {
        self.state.turned
    }

    /// How many times as large the object is now.
    pub(crate) fn grown(&self) -> Vec2 {
        let grown = |to: Fx| {
            let more = to.saturating_sub(Fx::ONE).saturating_mul(self.state.part);
            Fx::ONE.saturating_add(more)
        };
        Vec2::new(grown(self.grow_to.x), grown(self.grow_to.y))
    }

    /// The scale of the object without the tween. Nothing before the first tick.
    pub(crate) fn own_scale(&self) -> Option<Vec2> {
        self.state.size.map(|size| size.own.0)
    }

    /// Notes that a menu made an object of this size a little larger on top. A tween that
    /// begins meanwhile would otherwise take that for the size of the object.
    pub(crate) fn accept(&mut self, own: Vec2, written: Vec2) {
        if let Some(size) = &mut self.state.size {
            (size.own.0, size.written.0) = (own, written);
        }
    }

    /// What it does to a color of the object.
    fn tint(&self, color: &mut Color) {
        let part = self.state.part;
        let opacity = Fx::ratio(color.0[3].into(), 255);
        let own = Fx::ratio(self.color.0[3].into(), 255);
        let solid = Color([self.color.0[0], self.color.0[1], self.color.0[2], color.0[3]]);
        let mixed = color.mix(solid, own * part);
        let left =
            Fx::ONE.saturating_add(self.opacity.saturating_sub(Fx::ONE).saturating_mul(part));
        *color = mixed.with_opacity(opacity * left.clamp(Fx::ZERO, Fx::ONE));
    }
}

fn ticks_of(seconds: Fx) -> u32 {
    let ticks = i64::from(seconds.max(Fx::ZERO).raw()) * i64::from(TICKS_PER_SECOND);
    ((ticks + i64::from(HALF.raw())) / i64::from(Fx::ONE.raw())) as u32
}

/// Changes a color as all tweens around an object want it.
pub(crate) fn tint(tweens: &Table<Tween>, objects: &Objects, id: EntityId, color: &mut Color) {
    for id in core::iter::once(id).chain(objects.parents(id)) {
        if let Some(tween) = tweens.get(id) {
            tween.tint(color);
        }
    }
}

/// What it takes to go on with all tweens.
pub struct Tweening<'a> {
    pub objects: &'a mut Objects,
    pub place: &'a mut Table<Place>,
    pub shape: &'a mut Table<Shape>,
    pub tween: &'a mut Table<Tween>,
    pub overlay: &'a Table<Overlay>,
    pub transition: &'a Table<Transition>,
    pub part: TweenPart,
}

/// Which tweens go on. Each of them does once in a tick.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TweenPart {
    /// Those that have just been added are only put to where they start.
    New,
    /// Those in the world, before the rules and the physics. What stands on a lift would
    /// otherwise always be a tick behind it. In a pause, they stand still.
    World,
    /// Those in menus and transitions, at the end of the tick, when it is known how far these
    /// are. They also go on in a pause.
    Screen,
}

/// Those in a transition go as far as the screen is covered.
pub fn tween_all(world: Tweening) {
    let Tweening { objects, place, shape, tween, overlay, transition, .. } = world;
    let is_beginning = world.part == TweenPart::New;
    for (id, tween) in tween.iter_mut() {
        let around = || core::iter::once(id).chain(objects.parents(id));
        let covering = around().find_map(|id| transition.get(id));
        let is_on_screen = || covering.is_some() || around().any(|id| overlay.has(id));
        let goes_on = match world.part {
            TweenPart::New => tween.state.ticks == 0,
            TweenPart::World => !is_on_screen(),
            TweenPart::Screen => is_on_screen(),
        };
        if !goes_on {
            continue;
        }
        tween.state.ticks = match covering {
            Some(transition) => transition.ticks_for_tweens(),
            None => tween.state.ticks.saturating_add(u32::from(!is_beginning)),
        };
        let part = tween.part_at(tween.state.ticks);
        tween.state.part = part;
        if let Some(place) = place.get_mut(id) {
            let border = shape.get(id).map_or(Fx::ZERO, |shape| shape.border);
            let now = (place.scale, border);
            let mut size = tween.state.size.unwrap_or(Size { own: now, written: now });
            size.look(place.scale, border);
            // Only what is new since the last tick, so that rules can move it too.
            let goal = times(tween.move_by, part);
            place.position = moved(place.position, distance(tween.state.moved, goal));
            tween.state.moved = goal;
            let goal = Angle::from_raw((tween.turn_by.saturating_mul(part).raw() / 360) as u16);
            place.angle = place.angle + goal + -tween.state.turned;
            tween.state.turned = goal;
            let (own, own_border) = size.own;
            let grown = tween.grown();
            place.scale = Vec2::new(own.x.saturating_mul(grown.x), own.y.saturating_mul(grown.y));
            let border = own_border.saturating_add(tween.border_by.saturating_mul(part));
            if let Some(shape) = shape.get_mut(id) {
                shape.border = border;
            }
            size.written = (place.scale, border);
            tween.state.size = Some(size);
        }
        if tween.removes && covering.is_none() && tween.is_over() {
            objects.remove(id);
        }
    }
}

fn times(vector: Vec2, factor: Fx) -> Vec2 {
    Vec2::new(vector.x.saturating_mul(factor), vector.y.saturating_mul(factor))
}

impl StateHash for Tweened {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Tweened { ticks, part, moved, turned, size } = self;
        ticks.hash_into(hasher);
        part.hash_into(hasher);
        moved.hash_into(hasher);
        turned.hash_into(hasher);
        size.is_some().hash_into(hasher);
        if let Some(Size { own, written }) = size {
            for (scale, border) in [own, written] {
                scale.hash_into(hasher);
                border.hash_into(hasher);
            }
        }
    }
}
