//! What can be seen of an object: a page that is not shown hides everything inside of it, and
//! a stack that scrolls cuts off what is outside of it.

use lindworm_sim::{EntityId, Fx, Table, Vec2};

use super::{Interface, Pages, Pin, Stack};
use crate::blocks::{distance, moved};
use crate::picture::length;
use crate::{Blocks, Objects, Place};

/// The lower left and the upper right corner of a part of the world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub from: Vec2,
    pub to: Vec2,
}

impl Area {
    pub fn has(&self, at: Vec2) -> bool {
        (self.from.x..=self.to.x).contains(&at.x) && (self.from.y..=self.to.y).contains(&at.y)
    }

    /// The same with this much more on every side.
    pub fn wider(&self, by: Fx) -> Area {
        let by = Vec2::new(by, by);
        Area { from: distance(by, self.from), to: moved(self.to, by) }
    }

    /// What is in both of them.
    fn and(&self, other: &Area) -> Area {
        let from = Vec2::new(self.from.x.max(other.from.x), self.from.y.max(other.from.y));
        let to = Vec2::new(self.to.x.min(other.to.x), self.to.y.min(other.to.y));
        Area { from, to }
    }
}

/// What decides whether something can be seen.
#[derive(Clone, Copy)]
pub struct Showing<'a> {
    pub objects: &'a Objects,
    pub place: &'a Table<Place>,
    pub pin: &'a Table<Pin>,
    pub stack: &'a Table<Stack>,
    pub pages: &'a Table<Pages>,
}

impl<'a> Showing<'a> {
    pub fn of(blocks: &Blocks<'a>) -> Showing<'a> {
        let Blocks { objects, place, pin, stack, pages, .. } = *blocks;
        Showing { objects, place, pin, stack, pages }
    }

    pub fn is_needed(&self) -> bool {
        self.stack.iter().next().is_some() || self.pages.iter().next().is_some()
    }

    /// Each object around this one, together with the one inside of it that leads here.
    fn around(&self, id: EntityId) -> impl Iterator<Item = (EntityId, EntityId)> {
        let inner = core::iter::once(id).chain(self.objects.parents(id));
        inner.zip(self.objects.parents(id))
    }

    /// Whether it is on a page that is not shown.
    pub fn is_hidden(&self, id: EntityId) -> bool {
        self.around(id).any(|(inner, outer)| {
            self.pages.get(outer).is_some_and(|pages| pages.shown != Some(inner))
        })
    }

    /// The part of the world outside of which nothing of it can be seen.
    pub fn area(&self, id: EntityId) -> Option<Area> {
        let scrolling = self.around(id).filter(|(inner, _)| !self.pin.has(*inner));
        let areas = scrolling.filter_map(|(_, outer)| self.area_of(outer));
        areas.reduce(|one, other| one.and(&other))
    }

    /// What a stack shows, if it can scroll. It cuts nothing off at its other two sides, so
    /// that what is chosen can grow there.
    pub fn area_of(&self, id: EntityId) -> Option<Area> {
        let stack = self.stack.get(id).filter(|stack| stack.shows > Fx::ZERO)?;
        let place = self.objects.place(self.place, id);
        let middle = place.point(stack.middle);
        let half = |size: Fx, scale: Fx| length(size.saturating_mul(scale)) * Fx::ratio(1, 2);
        let half = Vec2::new(half(stack.seen.x, place.scale.x), half(stack.seen.y, place.scale.y));
        let mut area = Area {
            from: Vec2::new(middle.x.saturating_sub(half.x), middle.y.saturating_sub(half.y)),
            to: Vec2::new(middle.x.saturating_add(half.x), middle.y.saturating_add(half.y)),
        };
        if stack.columns <= 0 {
            (area.from.y, area.to.y) = (Fx::MIN, Fx::MAX);
        } else {
            (area.from.x, area.to.x) = (Fx::MIN, Fx::MAX);
        }
        Some(area)
    }
}

impl Interface<'_> {
    pub(super) fn showing(&self) -> Showing<'_> {
        Showing {
            objects: self.objects,
            place: self.place,
            pin: self.pin,
            stack: self.stack,
            pages: self.pages,
        }
    }
}
