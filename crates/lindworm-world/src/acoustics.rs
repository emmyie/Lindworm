//! How sounds are changed by where they are heard: muffled, in a large room, or with an
//! echo. Rules ask for it, or an area in a scene does. Only the loudspeakers work it
//! out: a run is the same with and without them.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Fx, Vec2, fx, hash_fields};

use crate::view::View;
use crate::{Blocks, Component};

/// What happens to a group of sounds on its way to the ear.
///
/// ```
/// # use lindworm_world::{Effects, Sounds, fx};
/// # let mut sounds = Sounds::default();
/// // As under water.
/// sounds.set_effects("effects", Effects { dull: fx!(0.8), ..Effects::default() });
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Effects {
    /// Muffled, as behind a wall or under water. 1 is the most.
    pub dull: Fx,
    /// How much of a room is heard around it. 1 is the most.
    pub hall: Fx,
    /// How large that room is, which is how long it rings on. 1 is the largest.
    pub hall_size: Fx,
    /// How loud a sound comes back. 1 is the most.
    pub echo: Fx,
    /// How many seconds it takes until it comes back, up to 2.
    pub echo_after: Fx,
}
hash_fields!(Effects { dull, hall, hall_size, echo, echo_after });

impl Default for Effects {
    fn default() -> Effects {
        let [hall_size, echo_after] = [fx!(0.5), fx!(0.3)];
        Effects { dull: Fx::ZERO, hall: Fx::ZERO, hall_size, echo: Fx::ZERO, echo_after }
    }
}

impl Effects {
    /// Whether it changes nothing.
    pub fn is_plain(&self) -> bool {
        self.dull <= Fx::ZERO && self.hall <= Fx::ZERO && self.echo <= Fx::ZERO
    }

    /// Of each effect, the one of the two that is stronger.
    #[must_use]
    pub fn with_most(self, other: Effects) -> Effects {
        let hall = if other.hall > self.hall { other } else { self };
        let echo = if other.echo > self.echo { other } else { self };
        Effects {
            dull: self.dull.max(other.dull),
            hall: hall.hall,
            hall_size: hall.hall_size,
            echo: echo.echo,
            echo_after: echo.echo_after,
        }
    }
}

/// Changes how sounds are heard while the middle of the view is inside of its area: in a
/// cave, a hall, behind a door or under water. Where areas lie over each other, the most
/// of each effect counts.
#[derive(Component, Debug)]
pub struct Acoustics {
    /// How large the area is, around the object. With 0 by 0, it is everywhere, such as for
    /// a pause. The area does not turn with the object.
    #[default(8, 6)]
    pub size: Vec2,
    /// Muffled, as behind a wall or under water. 1 is the most.
    #[range(0..=1)]
    pub dull: Fx,
    /// How much of a room is heard around each sound. 1 is the most.
    #[range(0..=1)]
    pub hall: Fx,
    /// How large that room is, which is how long it rings on.
    #[default(0.5)]
    #[range(0..=1)]
    pub hall_size: Fx,
    /// How loud each sound comes back. 1 is the most.
    #[range(0..=1)]
    pub echo: Fx,
    /// How many seconds it takes until a sound comes back.
    #[default(0.3)]
    #[range(0.05..=2)]
    pub echo_after: Fx,
    /// Which group of sounds it changes. Without a name, it is `effects`, so that music
    /// stays as it is. The group `all` is every sound.
    #[name]
    pub group: String,
}

impl Acoustics {
    fn effects(&self) -> Effects {
        let Acoustics { dull, hall, hall_size, echo, echo_after, .. } = *self;
        Effects { dull, hall, hall_size, echo, echo_after }
    }

    fn group(&self) -> &str {
        if self.group.is_empty() { "effects" } else { &self.group }
    }

    /// Whether a place is inside of the area around `middle`.
    fn covers(&self, middle: Vec2, scale: Vec2, at: Vec2) -> bool {
        if self.size == Vec2::ZERO {
            return true;
        }
        // In raw numbers, so that no place in any world is too far.
        let is_near = |at: Fx, middle: Fx, size: Fx, scale: Fx| {
            let way = at.saturating_sub(middle).raw().unsigned_abs();
            way <= size.saturating_mul(scale).raw().unsigned_abs() / 2
        };
        is_near(at.x, middle.x, self.size.x, scale.x)
            && is_near(at.y, middle.y, self.size.y, scale.y)
    }
}

/// What the rules and the areas want to happen to each group of sounds right now.
pub(crate) fn wanted(blocks: &Blocks, views: &[View]) -> Vec<(String, Effects)> {
    let mut wanted = blocks.sounds.all_effects().to_vec();
    for (id, area) in blocks.acoustics.iter() {
        let place = blocks.objects.place(blocks.place, id);
        let is_in = |view: &View| area.covers(place.position, place.scale, view.center);
        if area.effects().is_plain() || !views.iter().any(is_in) {
            continue;
        }
        match wanted.iter_mut().find(|(group, _)| group == area.group()) {
            Some((_, effects)) => *effects = effects.with_most(area.effects()),
            None => wanted.push((area.group().to_owned(), area.effects())),
        }
    }
    wanted
}
