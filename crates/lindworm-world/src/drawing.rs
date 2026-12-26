//! How an object is drawn together with everything inside of it.

use core::cmp::Reverse;

use lindworm_sim::{EntityId, Fx, Table, Vec2};

use crate::{AnyTable, Blocks, Component, Objects, Overlay, Place, TICKS_PER_SECOND};

/// Hides an object or changes what it is in front of, together with everything inside of it.
#[derive(Component, Debug)]
pub struct Drawing {
    /// Shows nothing of it. Everything else goes on: it still moves and touches things, and
    /// its rules run. In a menu, it cannot be chosen, and takes no room in a stack.
    pub hidden: bool,
    /// Added to the order of the object and of everything inside of it.
    pub order: i32,
    /// Is in front of what stands further up, and behind what stands further down, as in games
    /// that are seen from above at an angle. This goes for all things that have it and the
    /// same order.
    pub by_height: bool,
    /// How far below its middle it stands on the ground.
    pub foot: Fx,
}

/// A layer of the background or the foreground, with everything inside of it. It goes by
/// slower or faster than the world.
#[derive(Component, Debug)]
pub struct Backdrop {
    /// How fast it goes by when the camera moves, to the sides and up or down. 1 is as fast as
    /// the world, less is further away, more is closer, and 0 stays on the screen.
    #[default(0.5, 0.5)]
    pub scroll: Vec2,
    /// After how many units it begins again, to the sides and up or down. With 0 it is only
    /// there once.
    pub repeat: Vec2,
    /// How far it moves by itself, in units per second, such as clouds.
    pub drift: Vec2,
    /// For how many ticks it has been moving.
    #[hidden]
    pub age: u32,
}

/// What decides which of two things is on top, from what matters most to what matters least.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    /// Overlays lie over the world, and one with all of it over the other.
    overlay: Option<(i32, u32)>,
    order: i32,
    /// Where the thing stands, and which one it is. What is not sorted by height comes first.
    height: Option<(Reverse<Fx>, EntityId)>,
    /// The order of its parts among each other.
    inner: i32,
    object: EntityId,
}

impl Rank {
    /// `overlay` is what says how far on top the overlay around it is.
    pub(crate) fn in_overlay(self, overlay: Option<(i32, u32)>) -> Rank {
        Rank { overlay, ..self }
    }
}

/// Finds out how things are drawn that can be inside of others.
pub(crate) struct Ranking<'a> {
    objects: &'a Objects,
    place: &'a Table<Place>,
    drawing: &'a Table<Drawing>,
    blocks: &'a Blocks<'a>,
}

impl<'a> Ranking<'a> {
    pub(crate) fn of(blocks: &'a Blocks<'a>) -> Ranking<'a> {
        let Blocks { objects, place, drawing, .. } = *blocks;
        Ranking { objects, place, drawing, blocks }
    }

    /// `order` is that of the shape, the sprite or whatever it is.
    pub(crate) fn rank(&self, object: EntityId, order: i32) -> Rank {
        let plain = Rank { overlay: None, order, height: None, inner: 0, object };
        if self.drawing.is_empty() {
            return plain;
        }
        let around = core::iter::once(object).chain(self.objects.parents(object));
        let mut rank = plain;
        for (id, drawing) in around.filter_map(|id| Some((id, self.drawing.get(id)?))) {
            if drawing.by_height {
                // From here on, all of it is one thing, which has the order of its own look.
                rank.inner = rank.order;
                rank.order = self.own_order(id);
                rank.height = Some((Reverse(self.ground(id, drawing.foot)), id));
            }
            rank.order = rank.order.saturating_add(drawing.order);
        }
        rank
    }

    /// The order of what the object itself draws, or 0 if it only has others inside.
    fn own_order(&self, id: EntityId) -> i32 {
        let Blocks { shape, sprite, tiles, text, particles, trail, line, .. } = *self.blocks;
        let own = sprite.get(id).map(|it| it.order);
        let own = own.or_else(|| shape.get(id).map(|it| it.order));
        let own = own.or_else(|| tiles.get(id).map(|it| it.order));
        let own = own.or_else(|| text.get(id).map(|it| it.order));
        let own = own.or_else(|| particles.get(id).map(|it| it.order));
        let own = own.or_else(|| line.get(id).map(|it| it.order));
        own.or_else(|| trail.get(id).map(|it| it.order)).unwrap_or(0)
    }

    /// How high up in the world something stands. Its foot does not turn with it.
    fn ground(&self, id: EntityId, foot: Fx) -> Fx {
        let place = self.objects.place(self.place, id);
        place.position.y.saturating_sub(foot.saturating_mul(place.scale.y.max(-Fx::MAX).abs()))
    }
}

/// Where a backdrop is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Moved {
    /// How far it is from its place.
    pub way: Vec2,
    pub repeat: Vec2,
}

/// How the backdrop around an object moves it, if the middle of the view is at `center`.
pub(crate) fn backdrop_around(blocks: &Blocks, id: EntityId, center: Vec2) -> Option<Moved> {
    if blocks.backdrop.is_empty() {
        return None;
    }
    let mut around = core::iter::once(id).chain(blocks.objects.parents(id));
    let (id, backdrop) = around.find_map(|id| Some((id, blocks.backdrop.get(id)?)))?;
    let at = blocks.objects.place(blocks.place, id).position;
    let length = |repeat: Fx| repeat.max(Fx::ZERO);
    let repeat = Vec2::new(length(backdrop.repeat.x), length(backdrop.repeat.y));
    let way = |center: Fx, at: Fx, scroll: Fx, drift: Fx, repeat: Fx| {
        let behind = center.saturating_sub(at).saturating_mul(Fx::ONE.saturating_sub(scroll));
        behind.saturating_add(drifted(drift, backdrop.age, repeat))
    };
    let Backdrop { scroll, drift, .. } = backdrop;
    let x = way(center.x, at.x, scroll.x, drift.x, repeat.x);
    let y = way(center.y, at.y, scroll.y, drift.y, repeat.y);
    Some(Moved { way: Vec2::new(x, y), repeat })
}

/// How far something came in this many ticks. If it repeats, whole rounds are left out.
fn drifted(drift: Fx, ticks: u32, repeat: Fx) -> Fx {
    let way = i64::from(drift.raw()) * i64::from(ticks) / i64::from(TICKS_PER_SECOND);
    let way = if repeat > Fx::ZERO { way % i64::from(repeat.raw()) } else { way };
    Fx::from_raw(way.clamp(Fx::MIN.raw().into(), Fx::MAX.raw().into()) as i32)
}

/// Runs at the end of every tick. In a pause, only those in menus go on.
pub fn drift(
    backdrops: &mut Table<Backdrop>,
    objects: &Objects,
    overlay: &Table<Overlay>,
    is_paused: bool,
) {
    for (id, backdrop) in backdrops.iter_mut().filter(|(_, it)| it.drift != Vec2::ZERO) {
        let mut around = core::iter::once(id).chain(objects.parents(id));
        if !is_paused || around.any(|id| overlay.has(id)) {
            backdrop.age = backdrop.age.saturating_add(1);
        }
    }
}
