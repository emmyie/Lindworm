//! What something leaves behind it while it moves, such as the streak of a bullet.

use alloc::vec::Vec;
use core::fmt;

use lindworm_sim::{EntityId, Fx, Vec2, hash_fields};

use crate::interface::Area;
use crate::particles::{Emitting, Left, Spot};
use crate::timer::{LONGEST, ticks_of};
use crate::tween::tint;
use crate::{Color, Component, Place, fx};

/// Draws a ribbon along the way that the object came. It gets narrower and fades towards its
/// end, and stays for as long as it would have if the object is removed.
#[derive(Component, Debug)]
pub struct Trail {
    /// Whether it gets longer. If not, what is there still fades.
    #[default(true)]
    pub on: bool,
    /// How many seconds the way stays there. The trail is as long as the way of that time.
    #[default(0.3)]
    #[range(0..=3)]
    pub life: Fx,
    #[default(0.3)]
    #[range(0..=2)]
    pub width: Fx,
    /// How wide it is at its end.
    #[range(0..=2)]
    pub end_width: Fx,
    #[default(0xFFE08A)]
    pub color: Color,
    /// The color of its end.
    #[default(Color::hexa(0xFF8A3C00))]
    pub end_color: Color,
    /// Adds its color to what is behind it, and lets it shine on what is around it.
    #[range(0..=1)]
    pub glow: Fx,
    /// Whatever has a higher number is drawn on top.
    pub order: i32,
    #[hidden]
    pub way: Way,
}

/// Where an object with a trail was.
#[derive(Clone, Default, PartialEq)]
pub struct Way {
    /// Ticks since the start.
    time: u32,
    owner: Option<EntityId>,
    /// The oldest one first. In a menu, they are seen from there.
    knots: Vec<Knot>,
}
hash_fields!(Way { time, owner, knots });

#[derive(Clone, Copy, PartialEq)]
struct Knot {
    at: Vec2,
    /// As in [`Way::time`].
    born: u32,
    /// How much larger the object was than usual.
    scale: Fx,
    /// Whether the trail was off before, so that nothing leads here.
    starts: bool,
}
hash_fields!(Knot { at, born, scale, starts });

/// A ribbon as it is drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct Ribbon {
    /// From one end to the other.
    pub bends: Vec<Bend>,
    /// The color where [`Bend::part`] is 1. Where it is 0, it is that of the item.
    pub end_color: Color,
    /// Whether it is where something was, and so does not go along with its object.
    pub is_trail: bool,
}

/// A point that a ribbon goes through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bend {
    /// The same in every tick, and higher for those that came later.
    pub number: u32,
    pub at: Vec2,
    /// Half the width.
    pub half: Fx,
    /// How much of the way to the end it is, from 0 to 1.
    pub part: Fx,
    /// Whether another piece begins here, so that nothing is drawn from the bend before to it.
    pub starts: bool,
}

impl Trail {
    /// Forgets the way, for example when a rule puts the object somewhere else.
    pub fn clear(&mut self) {
        self.way.knots.clear();
    }

    fn life(&self) -> u32 {
        // No longer than [LONGEST](crate::timer::LONGEST), as with particles: a life that is
        // out of range would keep a knot for every tick and fill the memory.
        ticks_of(self.life).min(LONGEST)
    }

    /// Goes on by one tick. Nothing if the object is gone.
    fn advance(&mut self, now: Option<&Place>) {
        self.way.time = self.way.time.saturating_add(1);
        let (time, life) = (self.way.time, self.life());
        if let Some(place) = now.filter(|_| self.on) {
            // While it stands still, its last place is always the newest one.
            let knots = &mut self.way.knots;
            let Place { position: at, scale, .. } = *place;
            let starts = knots.last().is_none_or(|last| last.born + 1 < time);
            let stands =
                |one: &Knot, other: &Knot| one.at == other.at && other.at == at && !other.starts;
            if matches!(&knots[..], [.., one, other] if stands(one, other)) {
                knots.pop();
            }
            let scale = scale.x.max(-Fx::MAX).abs().min(scale.y.max(-Fx::MAX).abs());
            knots.push(Knot { at, born: time, scale, starts });
        }
        self.way.knots.retain(|knot| time - knot.born <= life);
    }

    /// `around` is the place of the menu that it belongs to.
    pub(crate) fn ribbon(&self, around: &Place) -> Ribbon {
        let life = i64::from(self.life().max(1));
        let bends = self.way.knots.iter().map(|knot| {
            let part = Fx::from_raw(i64::from(self.way.time - knot.born) * Fx::ONE.raw() / life);
            let end = self.end_width.saturating_sub(self.width).saturating_mul(part);
            let width = self.width.saturating_add(end).max(Fx::ZERO).saturating_mul(knot.scale);
            let (number, starts, half) = (knot.born, knot.starts, width * fx!(0.5));
            Bend { number, at: around.point(knot.at), half, part, starts }
        });
        Ribbon { bends: bends.collect(), end_color: self.end_color, is_trail: true }
    }

    /// A box around all of it. `around` is as in [`Trail::ribbon`].
    pub(crate) fn area(&self, around: &Place) -> Option<Area> {
        let knots = self.way.knots.iter();
        let scale = knots.clone().map(|knot| knot.scale).max()?;
        let width = self.width.max(self.end_width).max(Fx::ZERO).saturating_mul(scale);
        Some(Area::around(knots.map(|knot| around.point(knot.at)))?.wider(width))
    }

    pub(crate) fn owner(&self) -> Option<EntityId> {
        self.way.owner
    }

    /// Whether nothing of it can be seen, also in the next ticks if its object is gone.
    pub(crate) fn is_gone(&self) -> bool {
        self.way.knots.iter().skip(1).all(|knot| knot.starts)
    }
}

/// Runs at the end of every tick. In a pause, only those of menus go on.
pub(crate) fn follow_all(world: &mut Emitting) {
    for (id, trail) in world.trail.iter_mut() {
        let (spot, _) = Spot::of(id, world.objects, world.place, world.overlay);
        if !world.is_paused || spot.is_in_overlay() {
            trail.way.owner = Some(id);
            trail.advance(Some(spot.place()));
        }
    }
    if !world.is_paused {
        for left in &mut world.loose.trails {
            left.it.advance(None);
            left.drift();
        }
        world.loose.trails.retain(|left| !left.it.is_gone());
    }
}

/// Runs right before objects are removed. Their trails stay until they have faded.
pub(crate) fn let_trails_loose(world: &mut Emitting) {
    let is_leaving = world.objects.leaving();
    for (id, trail) in world.trail.iter_all().filter(|(id, _)| is_leaving(*id)) {
        let (spot, _) = Spot::of(id, world.objects, world.place, world.overlay);
        let is_seen = !trail.is_gone() && !spot.is_in_overlay();
        let Some(order) = world.order_around(id).filter(|_| is_seen) else { continue };
        let mut loose = trail.clone();
        loose.order = loose.order.saturating_add(order);
        // Nothing else knows any more how far it had faded.
        for color in [&mut loose.color, &mut loose.end_color] {
            tint(world.tween, world.objects, id, color);
        }
        world.loose.trails.push(Left { it: loose, layer: world.layer_around(id) });
    }
}

/// What the editor shows for it.
impl fmt::Debug for Way {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} points", self.knots.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A life out of range is cut to the longest one, so that the knots cannot fill the
    /// memory; a life within it stays as it is.
    #[test]
    fn a_life_out_of_range_is_cut_to_the_longest() {
        let trail = Trail { life: fx!(1000000), ..Trail::default() };
        assert_eq!(trail.life(), LONGEST);
        let trail = Trail { life: fx!(0.3), ..Trail::default() };
        assert_eq!(trail.life(), ticks_of(fx!(0.3)));
        let trail = Trail { life: fx!(0), ..Trail::default() };
        assert_eq!(trail.life(), 0);
    }
}
