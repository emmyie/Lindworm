//! What an interface stands on: overlays, and what puts things in their place.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, hash_fields};

use crate::{Choice, Color, Component, SoundFile, Timer};

/// Holds everything inside of it in front of the camera, such as a menu or a health bar.
/// It has the same size on the screen, no matter how much of the world the camera shows.
/// It is the outermost object of its scene.
///
/// The one with the highest layer that has something to choose gets the keys.
#[derive(Component, Debug)]
pub struct Overlay {
    /// How much of it fits on the screen from top to bottom.
    #[default(20)]
    #[range(5..=50)]
    pub height: Fx,
    /// Overlays with a higher number lie over the others, with everything in them.
    #[range(0..=10)]
    pub layer: i32,
    /// Whether the game is paused as long as it is there.
    pub pauses: bool,
    /// Whether the key to go back closes it.
    #[default(true)]
    pub closes: bool,
    /// When something else is chosen, or a slider moves.
    pub move_sound: SoundFile,
    /// When a button is pressed.
    pub press_sound: SoundFile,
    /// Follows the size of the interface that the player chose.
    #[default(true)]
    pub resizes: bool,
    /// Who can use it, from 1 on. It lies in the part of the window that this player has. With
    /// 0, it is for everybody and lies over the whole window.
    #[range(0..=4)]
    #[later]
    pub player: i32,
    /// The text that shows the hint of whatever is chosen.
    pub hint_text: Option<EntityId>,
    /// What is chosen. At first, it is the highest one if nothing else is said here.
    pub chosen: Option<EntityId>,
    /// What the mouse went down on, for as long as it is down.
    #[hidden]
    pub grabbed: Option<EntityId>,
    /// Whether a direction is held, and when it counts again.
    #[hidden]
    pub is_held: bool,
    #[hidden]
    pub again: Timer,
    /// It goes at the end of this tick.
    #[hidden]
    pub is_closing: bool,
    /// One more than that of all overlays that were there when it was opened.
    #[hidden]
    pub opened: u32,
    /// The entry that its letters are for, if it is a keyboard on the screen.
    #[hidden]
    pub writes: Option<EntityId>,
}

/// Which edge or corner something holds on to.
#[derive(Choice, Default, Debug)]
pub enum Side {
    #[default]
    Middle,
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Side {
    /// 1 for right and up, -1 for left and down, 0 for the middle.
    pub fn way(self) -> [Fx; 2] {
        let (x, y) = match self {
            Side::Middle => (0, 0),
            Side::Top => (0, 1),
            Side::Bottom => (0, -1),
            Side::Left => (-1, 0),
            Side::Right => (1, 0),
            Side::TopLeft => (-1, 1),
            Side::TopRight => (1, 1),
            Side::BottomLeft => (-1, -1),
            Side::BottomRight => (1, -1),
        };
        [Fx::int(x), Fx::int(y)]
    }
}

/// Holds on to an edge of the screen, whatever shape the window has. Inside of an object
/// with a shape or a sprite, it holds on to the edge of that.
#[derive(Component, Debug)]
pub struct Pin {
    pub to: Side,
    /// How far it is away from there, to the inside. Along an edge and in the middle, it
    /// goes to the right and up.
    pub away: Vec2,
}

/// Puts everything inside of it next to or below each other, such as the buttons of a menu.
/// They come in the order in which they are placed in the scene, and what rules add comes
/// after them. Something with a [`Pin`] is left out, and holds on to its edge.
///
/// It knows how large shapes, sprites and other stacks are. The place for a text is as wide
/// as its `width`, because rules never know how wide its letters are.
#[derive(Component, Debug)]
pub struct Stack {
    /// How many are next to each other before the next line begins. With 1, each has a line
    /// of its own. With 0, all of them are in one line.
    #[default(1)]
    #[range(0..=10)]
    pub columns: i32,
    /// The space between them.
    #[default(0.3)]
    #[range(0..=5)]
    pub gap: Fx,
    /// Which part of it stays at the place of the object when it gets larger. If the object
    /// has a shape or a sprite, everything holds on to this edge of that.
    pub holds: Side,
    /// The space between its edge and what is inside.
    #[range(0..=5)]
    pub room: Fx,
    /// Its own shape or sprite gets as large as everything inside, to all sides.
    pub fits: bool,
    /// How much of it can be seen, from top to bottom, or from left to right if it is one
    /// line. The rest scrolls. With 0, all of it can be seen.
    #[range(0..=30)]
    pub shows: Fx,
    /// The object that shows how far it has scrolled. It moves inside of the object around
    /// it, and the mouse can drag it.
    pub thumb: Option<EntityId>,
    /// What is inside, in its order.
    #[hidden]
    pub items: Vec<EntityId>,
    /// How much of it can be seen, and how large all of it is.
    #[hidden]
    pub seen: Vec2,
    #[hidden]
    pub all: Vec2,
    /// The middle of what can be seen, as measured from the place of the object.
    #[hidden]
    pub middle: Vec2,
    /// How far it should be scrolled, and how far it is by now.
    #[hidden]
    pub scrolled: Fx,
    #[hidden]
    pub glided: Fx,
}

/// Shows only one of the objects inside of it, such as the pages of a menu with tabs.
#[derive(Component, Debug)]
pub struct Pages {
    /// The object that is shown. Without one, it is the first.
    pub shown: Option<EntityId>,
}

/// Shows how much there is of something, such as health. It works in an overlay and in the
/// world.
#[derive(Component, Debug)]
pub struct Bar {
    #[default(1)]
    pub value: Fx,
    /// The value with which it is full.
    #[default(1)]
    pub most: Fx,
    /// The object inside of it that fills it.
    pub fill: Option<EntityId>,
    /// Another one behind that, which follows more slowly. It shows how much is lost.
    pub rest: Option<EntityId>,
    /// The edge where it begins.
    #[default(Side::Left)]
    pub from: Side,
    /// The space between its edge and what fills it.
    #[range(0..=1)]
    pub room: Fx,
    /// Glides to a new value instead of jumping there.
    #[default(true)]
    pub glides: bool,
    /// The text that shows the value.
    pub value_text: Option<EntityId>,
    /// Shows 3 of 4 as 75 %, and not as 3 / 4.
    pub percent: bool,
    /// How full it and the one behind it look, from 0 to 1. Nothing at first.
    #[hidden]
    pub full: Option<Vec2>,
}

impl Bar {
    /// How full it is, from 0 to 1.
    pub fn part(&self) -> Fx {
        if self.most <= Fx::ZERO {
            return Fx::ZERO;
        }
        self.value.saturating_div(self.most).clamp(Fx::ZERO, Fx::ONE)
    }
}

/// How something that can be chosen looks right now. It glides from one look to the next.
#[derive(Clone, Copy, Default, Debug)]
pub struct Liveliness {
    /// From 0 to 1: how much it looks chosen.
    pub glow: Fx,
    /// From 0 to 1: how much it looks pressed.
    pub sink: Fx,
    /// The scale and the color that it had at first.
    pub first: Option<(Vec2, Color)>,
}

impl lindworm_sim::StateHash for Liveliness {
    fn hash_into(&self, hasher: &mut lindworm_sim::StateHasher) {
        let Liveliness { glow, sink, first } = self;
        glow.hash_into(hasher);
        sink.hash_into(hasher);
        let first = first.map(|(scale, color)| First { scale, color });
        first.hash_into(hasher);
    }
}

struct First {
    scale: Vec2,
    color: Color,
}
hash_fields!(First { scale, color });
