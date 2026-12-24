use alloc::string::String;

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::{Choice, Color, Component};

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
        self.position + multiply(inner, self.scale).turned_by(self.angle)
    }

    /// The opposite of what [`Place::point`] does to a distance. A place without
    /// a size has no inside, so nothing moves there.
    pub fn inner_distance(&self, outer: Vec2) -> Vec2 {
        let turned = outer.turned_by(-self.angle);
        let divide = |value: Fx, by: Fx| if by == Fx::ZERO { Fx::ZERO } else { value / by };
        Vec2::new(divide(turned.x, self.scale.x), divide(turned.y, self.scale.y))
    }
}

fn multiply(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x * b.x, a.y * b.y)
}

/// The outline of a shape or a collider.
#[derive(Choice, Default, Debug)]
pub enum Form {
    #[default]
    Box,
    /// A circle, or a pill if the width and the height differ.
    Round,
}

/// Draws a box or a circle.
#[derive(Component, Debug)]
pub struct Shape {
    pub form: Form,
    /// Width and height.
    #[default(1, 1)]
    pub size: Vec2,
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
    /// Shapes with a higher number are drawn on top.
    pub order: i32,
}

/// Writes text.
#[derive(Component, Debug)]
pub struct Text {
    #[default("Text")]
    pub text: String,
    /// The height of a line.
    #[default(1)]
    #[range(0..=4)]
    pub size: Fx,
    pub color: Color,
    /// Texts with a higher number are drawn on top.
    #[default(10)]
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
}

/// Notices when the object touches others that have a collider.
#[derive(Component, Debug)]
pub struct Collider {
    pub form: Form,
    /// Width and height. A round collider uses the larger one for both.
    #[default(1, 1)]
    pub size: Vec2,
    /// Whether bodies are stopped by it. If not, touches are only noticed.
    #[default(true)]
    pub solid: bool,
    /// How well it grips what it touches. At 0, everything slides off.
    #[default(0.5)]
    #[range(0..=1)]
    pub friction: Fx,
}

/// Holds the object at one point, so that it can only turn around it, such as a
/// seesaw, a door or a wheel. The object needs a body.
#[derive(Component, Debug)]
pub struct Hinge {
    /// What it hangs on. Without anything, it hangs on the background. The two do
    /// not stop each other.
    pub to: Option<EntityId>,
    /// The point that is held, seen from the middle of the object.
    pub at: Vec2,
    /// How strongly it turns back to the angle it had at the start, in swings per
    /// second. At 0 it turns freely.
    #[range(0..=5)]
    pub spring: Fx,
}

/// What the player sees. The view is centered on the object. Only the first
/// camera is used.
#[derive(Component, Debug)]
pub struct Camera {
    /// How much of the world fits on the screen from top to bottom.
    #[default(10)]
    #[range(1..=50)]
    pub height: Fx,
    #[default(0x14161B)]
    pub background: Color,
}
