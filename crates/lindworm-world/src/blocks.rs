use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::layers::Meets;
use crate::{Color, Component, Form, Layers, Points};

/// Where the object is. If the object is inside another one, this is relative
/// to that one.
#[derive(Component, PartialEq, Debug)]
pub struct Place {
    pub position: Vec2,
    pub angle: Angle,
    #[default(1, 1)]
    pub scale: Vec2,
}

impl Place {
    pub fn at(position: Vec2) -> Place {
        Place { position, ..Place::default() }
    }

    // Places are also worked out for drawing, where nothing can report a panic.
    // What would be further away than numbers can say therefore stays at the edge.

    /// Where `inner` is, if it is relative to this place.
    pub fn of(&self, inner: &Place) -> Place {
        Place {
            position: self.point(inner.position),
            angle: self.angle + inner.angle,
            scale: multiply(self.scale, inner.scale),
        }
    }

    /// Where a point is, if it is relative to this place.
    pub fn point(&self, inner: Vec2) -> Vec2 {
        moved(self.position, turned(multiply(inner, self.scale), self.angle))
    }

    /// The reverse of [`Place::point`].
    pub fn inner_point(&self, outer: Vec2) -> Vec2 {
        self.inner_distance(distance(self.position, outer))
    }

    /// The opposite of what [`Place::point`] does to a distance. A place without
    /// a size has no inside, so nothing moves there.
    pub fn inner_distance(&self, outer: Vec2) -> Vec2 {
        let turned = turned(outer, -self.angle);
        let divide =
            |value: Fx, by: Fx| if by == Fx::ZERO { Fx::ZERO } else { value.saturating_div(by) };
        Vec2::new(divide(turned.x, self.scale.x), divide(turned.y, self.scale.y))
    }
}

/// Stops at the edge of what numbers can say.
pub(crate) fn moved(position: Vec2, way: Vec2) -> Vec2 {
    Vec2::new(position.x.saturating_add(way.x), position.y.saturating_add(way.y))
}

/// The way from one position to another. It is cut if it is too long for numbers.
pub(crate) fn distance(from: Vec2, to: Vec2) -> Vec2 {
    Vec2::new(to.x.saturating_sub(from.x), to.y.saturating_sub(from.y))
}

fn multiply(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x.saturating_mul(b.x), a.y.saturating_mul(b.y))
}

/// As [`Vec2::turned_by`], stopping at the edge.
pub(crate) fn turned(vector: Vec2, angle: Angle) -> Vec2 {
    let Vec2 { x, y } = vector;
    let direction = angle.direction();
    Vec2::new(
        x.saturating_mul(direction.x).saturating_sub(y.saturating_mul(direction.y)),
        x.saturating_mul(direction.y).saturating_add(y.saturating_mul(direction.x)),
    )
}

/// Draws a box, a circle or another form in one color.
#[derive(Component, Debug)]
pub struct Shape {
    pub form: Form,
    /// Width and height. A free form has the size that its points give it.
    #[default(1, 1)]
    pub size: Vec2,
    /// What a free form goes around, seen from the place of the object.
    pub points: Points,
    #[default(0xC9CDD6)]
    pub color: Color,
    /// How round the corners of a box are.
    #[range(0..=1)]
    pub corner: Fx,
    /// The width of a line around the shape.
    #[range(0..=1)]
    pub border: Fx,
    #[default(0x23262D)]
    pub border_color: Color,
    /// Adds its color to what is behind it, and lets it shine on what is around it.
    #[range(0..=1)]
    #[later]
    pub glow: Fx,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
}

/// Lets the object move by itself. Together with a collider, solid things stop
/// it, and it falls over if it is not supported.
///
/// Colliders of objects inside of it belong to the body, unless they have one of
/// their own.
///
/// Something that moves further than its own size in one tick can jump through
/// a thin wall.
#[derive(Component, Debug)]
pub struct Body {
    /// Units per second.
    pub velocity: Vec2,
    /// Degrees per second, counterclockwise.
    pub spin: Fx,
    /// How heavy it is. Light things are easy to push by heavy ones, and hardly
    /// push them back.
    #[default(1)]
    #[range(0.1..=20)]
    pub weight: Fx,
    /// How fast it speeds up downward, in units per second, every second. 0 is
    /// for games that are seen from above.
    #[default(20)]
    #[range(0..=60)]
    pub gravity: Fx,
    /// How quickly it loses speed and spin. At 0 it never does.
    #[range(0..=20)]
    pub drag: Fx,
    /// How much speed it keeps when it hits something.
    #[range(0..=1)]
    pub bounce: Fx,
    /// Whether it stays upright when something hits it, such as a person who must
    /// not fall over.
    pub upright: bool,
    /// Whether it falls through platforms that only stop what comes from above. A rule
    /// turns it on for as long as the player wants to get down.
    #[later]
    pub falls_through: bool,
    /// Whether physics may rest it once it lies still, which saves a lot of time. It wakes by
    /// itself when something happens to it.
    #[default(true)]
    #[later]
    pub sleeps: bool,
}

/// Notices when the object touches others that have a collider.
#[derive(Component, Debug)]
pub struct Collider {
    pub form: Form,
    /// Width and height. A round collider uses the larger one for both, and a free one
    /// has the size that its points give it.
    #[default(1, 1)]
    pub size: Vec2,
    /// What a free form goes around, seen from the place of the object. All of its
    /// inside is solid.
    pub points: Points,
    /// Whether bodies are stopped by it. If not, touches are only noticed.
    #[default(true)]
    pub solid: bool,
    /// How well it grips what it touches. At 0, everything slides off.
    #[default(0.5)]
    #[range(0..=1)]
    pub friction: Fx,
    /// Only stops what comes from above, such as a platform that can be jumped through from
    /// below. If the object is turned, above turns with it.
    #[later]
    pub one_way: bool,
    /// What it is, such as `player` or `enemy, flying`. Others can name it in **Meets**.
    #[later]
    pub layers: Layers,
    /// The layers that it touches. Everything else passes through it. Without any, it
    /// touches everything that does not leave it out.
    #[later]
    pub meets: Layers,
    /// Where its middle is, seen from the place of the object and turned with it, such as
    /// `0 -0.5` for the foot of a tree. A body still turns around its object.
    #[later]
    pub offset: Vec2,
}

impl Collider {
    pub(crate) fn meets(&self) -> Meets<'_> {
        Meets { layers: &self.layers, meets: &self.meets }
    }

    /// The place of its middle, turned and scaled as the object is.
    pub(crate) fn placed(&self, place: &Place) -> Place {
        let position = match self.offset == Vec2::ZERO {
            true => place.position,
            false => place.point(self.offset),
        };
        Place { position, ..place.clone() }
    }
}

/// Holds the object at one point, so that it can only turn around it, such as a
/// seesaw, a door or a wheel. The object needs a body.
#[derive(Component, Debug)]
pub struct Hinge {
    /// What it hangs on. Without anything, it hangs on the background.
    pub to: Option<EntityId>,
    /// The point that is held, seen from the middle of the object.
    pub at: Vec2,
    /// How strongly it turns back to the angle it had at the start, in swings per
    /// second. At 0 it turns freely.
    #[range(0..=5)]
    pub spring: Fx,
    /// Whether it only turns between `lowest` and `highest`.
    #[later]
    pub limited: bool,
    /// How far it turns clockwise from where it started, in degrees, such as -90.
    #[later]
    #[range(-180..=0)]
    pub lowest: Fx,
    /// The same counterclockwise.
    #[later]
    #[range(0..=180)]
    pub highest: Fx,
    /// Degrees per second that its motor turns it, counterclockwise.
    #[later]
    #[range(-720..=720)]
    pub motor_speed: Fx,
    /// The force of the motor: with 1, it just lifts a weight of 1 that sits one unit from
    /// the point, against the usual gravity. At 0 there is no motor. With a speed of 0, the
    /// motor holds it still as well as it can, such as a door that does not swing by itself.
    #[later]
    #[range(0..=100)]
    pub motor_force: Fx,
    /// It comes off once it has to hold more than this weight under the usual gravity, and a
    /// sudden jerk counts too. At 0 it never does.
    #[later]
    #[range(0..=100)]
    pub breaks_at: Fx,
    /// Whether the two can hit each other.
    #[later]
    pub collides: bool,
    /// Set by physics once it came off. It holds nothing then.
    #[later]
    #[hidden]
    pub broken: bool,
}

impl Hinge {
    /// Whether it came off, because it had to hold more than `breaks_at`.
    pub fn is_broken(&self) -> bool {
        self.broken
    }
}

/// Holds the object on a line, so that it can only slide along it, and not turn, such as a
/// lift, a drawer, a piston or a sliding door. The object needs a body.
#[derive(Component, Debug)]
pub struct Rail {
    /// What the line belongs to. Without anything, it belongs to the background.
    pub to: Option<EntityId>,
    /// The point of the object that is on the line, seen from its middle.
    pub at: Vec2,
    /// Which way the line goes, in degrees: 0 to the right, 90 upward. It turns with what
    /// it belongs to.
    #[range(-180..=180)]
    pub direction: Fx,
    /// How strongly it slides back to where it started, in swings per second.
    #[range(0..=5)]
    pub spring: Fx,
    /// Whether it only slides between `lowest` and `highest`.
    pub limited: bool,
    /// How far it slides back from where it started, such as -2.
    #[range(-10..=0)]
    pub lowest: Fx,
    /// How far it slides along `direction`.
    #[range(0..=10)]
    pub highest: Fx,
    /// Units per second that its motor moves it along `direction`.
    #[range(-20..=20)]
    pub motor_speed: Fx,
    /// The force of the motor: with 1, it just lifts a weight of 1 against the usual gravity.
    /// At 0 there is no motor.
    #[range(0..=100)]
    pub motor_force: Fx,
    /// It comes off once it has to hold more than this weight sideways under the usual
    /// gravity, and a sudden jerk counts too. At 0 it never does.
    #[range(0..=100)]
    pub breaks_at: Fx,
    /// Whether the two can hit each other.
    pub collides: bool,
    /// Set by physics once it came off. It holds nothing then.
    #[hidden]
    pub broken: bool,
}

impl Rail {
    /// Whether it came off, because it had to hold more than `breaks_at`.
    pub fn is_broken(&self) -> bool {
        self.broken
    }
}

/// A rope from a point of the object to a point of another one, or of the background. It pulls
/// and never pushes, sags, swings, and can tear. Each end that is on a body pulls that body.
#[derive(Component, PartialEq, Debug)]
pub struct Rope {
    /// What the far end is tied to. Without anything, it is tied to the background.
    pub to: Option<EntityId>,
    /// Where it is tied to the object, seen from the middle of the object.
    pub at: Vec2,
    /// Where the far end is: seen from the middle of `to`, or else from where the object is at
    /// the start.
    #[default(0, 3)]
    pub there: Vec2,
    /// The far end hangs free. `there` then only says where the rope lies at the start.
    pub loose: bool,
    /// Things touch it: it lies on floors, bends around corners and can carry somebody. That
    /// takes more time, and each of its points then weighs at least 1/32.
    pub solid: bool,
    /// How long it is. At 0, as long as the way between its ends at the start.
    #[range(0..=50)]
    pub length: Fx,
    /// What the whole rope weighs.
    #[default(1)]
    #[range(0.1..=20)]
    pub weight: Fx,
    #[default(20)]
    #[range(-100..=100)]
    pub gravity: Fx,
    /// How much of its speed it loses to the air in each second.
    #[default(0.25)]
    #[range(0..=10)]
    pub drag: Fx,
    /// It tears once a piece of it has to hold more than this weight under the usual gravity,
    /// and a sudden jerk counts too. At 0 it never does.
    #[range(0..=1000)]
    pub breaks_at: Fx,
    #[default(0.1)]
    #[range(0..=2)]
    pub width: Fx,
    #[default(0xB08A5A)]
    pub color: Color,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
    /// Set by physics once it tore.
    #[hidden]
    pub torn: bool,
}

impl Rope {
    /// Whether it tore, because a piece had to hold more than `breaks_at`, or a rule cut it.
    pub fn is_torn(&self) -> bool {
        self.torn
    }
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::*;

    /// Places as they were worked out before they stopped at the edge. Every result
    /// that fits must be the same, or runs would not repeat.
    #[test]
    fn places_in_range_are_worked_out_as_with_the_operators() {
        let mut random = Rng::new(2, 0);
        for _ in 0..100_000 {
            // Small enough that nothing overflows: up to 100, and scales up to 10.
            let mut number = |most: i32| random.between(Fx::int(-most), Fx::int(most));
            let mut place = |scale| Place {
                position: Vec2::new(number(100), number(100)),
                angle: Angle::from_raw(number(30_000).floor() as u16),
                scale: Vec2::new(number(scale), number(scale)),
            };
            let (outer, inner) = (place(10), place(10));
            let plain = |a: Vec2, b: Vec2| Vec2::new(a.x * b.x, a.y * b.y);
            let point = outer.position + plain(inner.position, outer.scale).turned_by(outer.angle);
            let scale = plain(outer.scale, inner.scale);
            let expected = Place { position: point, angle: outer.angle + inner.angle, scale };
            assert_eq!(outer.of(&inner), expected);

            let distance = inner.position - outer.position;
            let turned = distance.turned_by(-outer.angle);
            if outer.scale.x.abs() > Fx::ONE && outer.scale.y.abs() > Fx::ONE {
                let back = Vec2::new(turned.x / outer.scale.x, turned.y / outer.scale.y);
                assert_eq!(outer.inner_distance(distance), back);
                assert_eq!(outer.inner_point(inner.position), back);
            }
        }
    }

    #[test]
    fn places_stop_at_the_edge() {
        let most = Vec2::new(Fx::MAX, Fx::MIN);
        for angle in [0, 45, 90, 180, 270] {
            let far = Place { position: most, angle: Angle::degrees(angle), scale: most };
            let both = far.of(&far);
            assert_eq!(both.scale, Vec2::new(Fx::MAX, Fx::MAX));
            assert!(both.position.x > Fx::MIN && both.position.y > Fx::MIN);
            far.point(most);
            far.inner_point(-both.position);
            Place { scale: Vec2::new(Fx::from_raw(1), Fx::from_raw(-1)), ..far }
                .inner_distance(most);
        }
    }
}
