//! How an object is drawn together with everything inside of it.

use alloc::vec::Vec;
use core::cmp::Reverse;

use lindworm_sim::{EntityId, Fx, Table, Vec2, hash_fields};

use crate::interface::Area;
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
    /// Draws it also where it is smaller than a pixel on the screen, as large as a pixel, such
    /// as a unit on a large map that is seen from far up. Everything else that small is left
    /// out. This goes for everything inside of it too.
    pub stays_visible: bool,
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
    height: Height,
    /// The same for what is inside of that thing, from the outside to the inside.
    inner: Vec<(i32, Height)>,
    object: EntityId,
}

/// Where a thing stands, and which one it is. What is not sorted by height comes first.
type Height = Option<(Reverse<Fx>, EntityId)>;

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

    /// `order` is that of the shape, the sprite or whatever it is. If it is only a part of the
    /// object that stands somewhere else, `height` says how high in the world.
    pub(crate) fn rank(&self, object: EntityId, order: i32, height: Option<Fx>) -> Rank {
        let plain = Rank { overlay: None, order, height: None, inner: Vec::new(), object };
        if self.drawing.is_empty() {
            return plain;
        }
        let around = core::iter::once(object).chain(self.objects.parents(object));
        let mut rank = plain;
        for (id, drawing) in around.filter_map(|id| Some((id, self.drawing.get(id)?))) {
            if drawing.by_height {
                // From here on, all of it is one thing, which has the order of its own look.
                rank.inner.insert(0, (rank.order, rank.height));
                rank.order = self.own_order(id);
                let height = height.filter(|_| id == object);
                rank.height = Some((Reverse(self.ground(id, drawing.foot, height)), id));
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
    fn ground(&self, id: EntityId, foot: Fx, height: Option<Fx>) -> Fx {
        let place = self.objects.place(self.place, id);
        let height = height.unwrap_or(place.position.y);
        height.saturating_sub(foot.saturating_mul(place.scale.y.max(-Fx::MAX).abs()))
    }
}

/// Where a backdrop is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Moved {
    /// How far it is from its place.
    pub way: Vec2,
    pub repeat: Vec2,
}

impl Moved {
    /// The part of the world that shows in `sight`. Nothing if it is spread over all of it.
    pub(crate) fn sight(&self, sight: Area) -> Option<Area> {
        let back = |at: Vec2| {
            let [x, y] = [at.x.saturating_sub(self.way.x), at.y.saturating_sub(self.way.y)];
            Vec2::new(x, y)
        };
        (self.repeat == Vec2::ZERO).then(|| Area { from: back(sight.from), to: back(sight.to) })
    }
}

/// A backdrop, and where it is.
#[derive(Clone)]
pub(crate) struct Layer {
    pub at: Vec2,
    pub backdrop: Backdrop,
}
hash_fields!(Layer { at, backdrop });

impl Layer {
    /// The one that an object is in.
    pub(crate) fn around(
        id: EntityId,
        objects: &Objects,
        place: &Table<Place>,
        backdrop: &Table<Backdrop>,
    ) -> Option<Layer> {
        if backdrop.is_empty() {
            return None;
        }
        let mut around = core::iter::once(id).chain(objects.parents(id));
        let (id, backdrop) = around.find_map(|id| Some((id, backdrop.get(id)?)))?;
        Some(Layer { at: objects.place(place, id).position, backdrop: backdrop.clone() })
    }

    /// Where it is drawn if the middle of the view is at `center`.
    pub(crate) fn moved(&self, center: Vec2) -> Moved {
        let Layer { at, backdrop: Backdrop { scroll, repeat, drift, age } } = self;
        let repeat = Vec2::new(repeat.x.max(Fx::ZERO), repeat.y.max(Fx::ZERO));
        let way = |center: Fx, at: Fx, scroll: Fx, drift: Fx, repeat: Fx| {
            let behind = center.saturating_sub(at).saturating_mul(Fx::ONE.saturating_sub(scroll));
            behind.saturating_add(drifted(drift, *age, repeat))
        };
        let x = way(center.x, at.x, scroll.x, drift.x, repeat.x);
        let y = way(center.y, at.y, scroll.y, drift.y, repeat.y);
        Moved { way: Vec2::new(x, y), repeat }
    }
}

/// How the backdrop around an object moves it, if the middle of the view is at `center`.
pub(crate) fn backdrop_around(blocks: &Blocks, id: EntityId, center: Vec2) -> Option<Moved> {
    let layer = Layer::around(id, blocks.objects, blocks.place, blocks.backdrop)?;
    Some(layer.moved(center))
}

/// How far something came in this many ticks. If it repeats, whole rounds are left out.
fn drifted(drift: Fx, ticks: u32, repeat: Fx) -> Fx {
    let way = i128::from(drift.raw()) * i128::from(ticks) / i128::from(TICKS_PER_SECOND);
    let way = if repeat > Fx::ZERO { way % i128::from(repeat.raw()) } else { way };
    Fx::saturating_from_raw(way.clamp(i64::MIN.into(), i64::MAX.into()) as i64)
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
