//! Puts what is in a stack in its place, overlays in front of the camera, and what is
//! pinned at its edge.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, fx};

use super::arrange::{arrange, held_by, order_by_place, pinned};
use super::{Interface, Side, Stack};
use crate::view::View;
use crate::{Align, Place, Text, Vertical};

const HALF: Fx = Fx::ratio(1, 2);
/// How high a line of text is, in heights of its capital letters.
const LINE: Fx = fx!(1.6);
/// How much of the way a stack scrolls in one tick.
const QUICKNESS: Fx = fx!(0.35);

pub fn put_in_place(interface: &mut Interface) {
    let is_new = interface.objects.take_new();
    count_overlays(interface, &is_new);
    choose_pages(interface, &is_new);
    // Those inside of others come first, because the others are as large as they are.
    let depth = |interface: &Interface, id: EntityId| interface.objects.parents(id).count();
    let mut stacks = interface.stack.ids();
    stacks.sort_by_key(|id| core::cmp::Reverse(depth(interface, *id)));
    let inside = inside_of(interface, &stacks, &is_new);
    for (id, inside) in stacks.into_iter().zip(inside) {
        order(interface, id, &inside);
        fill(interface, id);
    }

    for id in interface.overlay.ids() {
        let overlay = &interface.overlay[id];
        let View { center, height, .. } = interface.cameras().view_for_overlay(overlay.player);
        let scale = height.saturating_div(overlay.height.max(Fx::ONE));
        let scale = scale.saturating_mul(interface.size_of_overlay(overlay.resizes));
        let mut place = Place { scale: Vec2::new(scale, scale), ..Place::at(center) };
        if let Some(tween) = interface.tween.get(id) {
            // In the units of the overlay, like everything inside of it.
            let (moved, grown) = (tween.moved(), tween.grown());
            place = Place {
                position: place.point(moved),
                angle: tween.turned(),
                scale: Vec2::new(scale.saturating_mul(grown.x), scale.saturating_mul(grown.y)),
            };
        }
        interface.place.set(id, place);
    }

    // What is around others comes first, because they hold on to its edges.
    let mut pinned: Vec<EntityId> = interface.pin.ids();
    pinned.sort_by_key(|id| depth(interface, *id));
    for id in pinned {
        let moved = interface.moved(id);
        if let Some(position) = pinned_at(interface, id)
            && let Some(place) = interface.place.get_mut(id)
        {
            place.position = plus(position, moved);
        }
    }
}

/// Notes which overlay was opened last. Their ids do not say it, because new objects take the
/// slots of old ones.
fn count_overlays(interface: &mut Interface, is_new: &[EntityId]) {
    let known = interface.overlay.iter_all().map(|(_, overlay)| overlay.opened).max();
    let mut last = known.unwrap_or(0);
    // A rule can also make an overlay of something that was there before.
    for id in is_new.iter().copied().chain(interface.overlay.ids_all()) {
        if let Some(overlay) = interface.overlay.get_mut(id).filter(|it| it.opened == 0) {
            last = last.saturating_add(1);
            overlay.opened = last;
        }
    }
}

/// The objects in each of these stacks. The new ones come in the order in which they were
/// added, and after all others.
#[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
fn inside_of(
    interface: &Interface,
    stacks: &[EntityId],
    is_new: &[EntityId],
) -> Vec<Vec<EntityId>> {
    // Sorted copies turn the search for the stack of an object, and for whether it is
    // new, into binary searches. Every list keeps the order it had: the buckets follow
    // `stacks`, and each of them holds what was there in the order the objects are
    // iterated, then the new ones in the order they were added.
    let mut by_id: Vec<(EntityId, usize)> = stacks.iter().copied().zip(0..).collect();
    by_id.sort();
    let mut sorted_new: Vec<EntityId> = is_new.to_vec();
    sorted_new.sort();
    let mut inside: Vec<Vec<EntityId>> = (0..stacks.len()).map(|_| Vec::new()).collect();
    for (id, object) in interface.objects.iter() {
        let Some(parent) = object.parent else { continue };
        let Ok(at) = by_id.binary_search_by_key(&parent, |(id, _)| *id) else { continue };
        if sorted_new.binary_search(&id).is_ok() || interface.pin.has(id) {
            continue;
        }
        inside[by_id[at].1].push(id);
    }
    // A new object that is gone, or whose parent is not one of the stacks, is in none.
    for id in is_new {
        let Some(parent) = interface.objects.get(*id).and_then(|object| object.parent) else {
            continue;
        };
        let Ok(at) = by_id.binary_search_by_key(&parent, |(id, _)| *id) else { continue };
        if interface.pin.has(*id) {
            continue;
        }
        inside[by_id[at].1].push(*id);
    }
    inside
}

/// Keeps the order of what was there, and puts the rest after it. What came together is in
/// the order in which it is placed.
#[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
fn order(interface: &mut Interface, id: EntityId, inside: &[EntityId]) {
    // Sorted copies turn the searches for a kept item and for a new one into binary
    // searches. The items keep their order, and their list is taken out and put back, so
    // that it keeps the memory it has.
    let mut sorted: Vec<EntityId> = inside.to_vec();
    sorted.sort();
    let mut items = core::mem::take(&mut interface.stack[id].items);
    items.retain(|item| sorted.binary_search(item).is_ok());
    sorted.clear();
    sorted.extend(items.iter().copied());
    sorted.sort();
    let new: Vec<EntityId> =
        inside.iter().copied().filter(|item| sorted.binary_search(item).is_err()).collect();
    let position = |item: &EntityId| interface.position_of(*item).unwrap_or_default();
    let places: Vec<(Vec2, Vec2)> =
        new.iter().map(|item| (position(item), space_for(interface, *item))).collect();
    for wanted in order_by_place(&places, interface.stack[id].columns) {
        if let Some(item) = new.get(wanted as usize) {
            items.push(*item);
        }
    }
    interface.stack[id].items = items;
}

/// Puts everything in a stack in its place, scrolls it, and makes the stack as large as it.
fn fill(interface: &mut Interface, id: EntityId) {
    let stack = &interface.stack[id];
    // What is hidden takes no room, and keeps its turn for when it shows again. When no
    // object has a drawing, a text or a tween, the questions about them are left out.
    // What rests is left out of `iter`, but `get` still finds it, so these ask `iter_all`.
    let no_drawing = interface.drawing.iter_all().next().is_none();
    let no_text = interface.text.iter_all().next().is_none();
    let no_tween = interface.tween.iter_all().next().is_none();
    let items: Vec<EntityId> = match no_drawing {
        true => stack.items.clone(),
        false => stack
            .items
            .iter()
            .copied()
            .filter(|item| !interface.drawing.get(*item).is_some_and(|it| it.hidden))
            .collect(),
    };
    let sizes: Vec<Vec2> = items.iter().map(|item| space_for(interface, *item)).collect();
    let arranged = arrange(&sizes, stack.columns, stack.gap);
    let own = interface.own_size(id);
    let stack = &mut interface.stack[id];
    let room = stack.room.saturating_mul(fx!(2));
    stack.all =
        Vec2::new(arranged.size.x.saturating_add(room), arranged.size.y.saturating_add(room));
    stack.seen = stack.all;
    let is_line = stack.is_line();
    if stack.shows > Fx::ZERO {
        *along(&mut stack.seen, is_line) = stack.shows;
    }
    stack.scroll_to(stack.scrolled);
    let way = stack.scrolled.saturating_sub(stack.glided);
    stack.glided = match way.abs() < fx!(0.02) {
        true => stack.scrolled,
        false => stack.glided.saturating_add(way.saturating_mul(QUICKNESS)),
    };

    stack.middle = match own {
        _ if stack.fits => Vec2::ZERO,
        Some(own) => pinned(stack.holds, Vec2::ZERO, own, stack.seen),
        None => held_by(stack.holds, stack.seen),
    };
    let (middle, shift) = (stack.middle, stack.shift());
    let (seen, fits) = (stack.seen, stack.fits);
    for (item, place) in items.into_iter().zip(arranged.places) {
        let aside = match no_text {
            true => Vec2::ZERO,
            false => aside(interface.text.get(item).filter(|_| interface.own_size(item).is_none())),
        };
        let at = Vec2::new(
            place.size.x.saturating_mul(aside.x).saturating_add(place.middle.x),
            place.size.y.saturating_mul(aside.y).saturating_add(place.middle.y),
        );
        let at = minus(plus(plus(at, middle), shift), interface.middle_of(item));
        let moved = match no_tween {
            true => Vec2::ZERO,
            false => interface.moved(item),
        };
        if let Some(own) = interface.place.get_mut(item) {
            own.position = plus(at, moved);
        }
    }
    if fits {
        interface.set_size(id, seen);
    }
    show_thumb(interface, id);
}

/// Which part of the space for a text its place is in, from the middle.
fn aside(text: Option<&Text>) -> Vec2 {
    let Some(text) = text else { return Vec2::ZERO };
    let x = match text.align {
        Align::Left => -HALF,
        Align::Center => Fx::ZERO,
        Align::Right => HALF,
    };
    let y = match text.vertical {
        Vertical::Top => HALF,
        Vertical::Middle => Fx::ZERO,
        Vertical::Bottom => -HALF,
    };
    Vec2::new(x, y)
}

/// How much space something needs in a stack.
fn space_for(interface: &Interface, id: EntityId) -> Vec2 {
    let scale = interface.first_scale(id);
    let size = interface.size_of(id).unwrap_or_else(|| {
        interface.text.get(id).map_or(Vec2::ZERO, |text| {
            let lines = Fx::int(text.text.lines().take(100).map(|_| 1).sum::<i32>().max(1));
            let height = text.size.saturating_mul(LINE).saturating_mul(lines);
            Vec2::new(text.width, height)
        })
    });
    scaled(size, scale)
}

fn scaled(size: Vec2, scale: Vec2) -> Vec2 {
    let length = |size: Fx, scale: Fx| size.saturating_mul(scale).max(-Fx::MAX).abs();
    Vec2::new(length(size.x, scale.x), length(size.y, scale.y))
}

pub fn plus(one: Vec2, other: Vec2) -> Vec2 {
    Vec2::new(one.x.saturating_add(other.x), one.y.saturating_add(other.y))
}

pub fn minus(one: Vec2, other: Vec2) -> Vec2 {
    Vec2::new(one.x.saturating_sub(other.x), one.y.saturating_sub(other.y))
}

/// The part of a size that a stack scrolls along.
fn along(size: &mut Vec2, is_line: bool) -> &mut Fx {
    if is_line { &mut size.x } else { &mut size.y }
}

impl Stack {
    /// Whether everything is next to each other, so that it scrolls to the side.
    fn is_line(&self) -> bool {
        self.columns <= 0
    }

    /// Whether it can scroll, and to the side or up and down.
    pub(super) fn scrolls_along(&self, is_across: bool) -> bool {
        self.shows > Fx::ZERO && self.is_line() == is_across
    }

    /// How far it can scroll.
    fn hidden_part(&self) -> Fx {
        let (mut all, mut seen) = (self.all, self.seen);
        let hidden = |all: Fx, seen: Fx| all.saturating_sub(seen).max(Fx::ZERO);
        hidden(*along(&mut all, self.is_line()), *along(&mut seen, self.is_line()))
    }

    pub(super) fn scroll_to(&mut self, wanted: Fx) {
        self.scrolled = wanted.clamp(Fx::ZERO, self.hidden_part());
    }

    /// How far everything is moved by scrolling. It begins at the top or at the left.
    fn shift(&self) -> Vec2 {
        let (mut all, mut seen) = (self.all, self.seen);
        let (all, seen) = (*along(&mut all, self.is_line()), *along(&mut seen, self.is_line()));
        let start = seen.saturating_sub(all).saturating_mul(HALF);
        let shift = start.saturating_add(self.glided);
        match self.is_line() {
            true => Vec2::new(shift.saturating_mul(-Fx::ONE), Fx::ZERO),
            false => Vec2::new(Fx::ZERO, shift),
        }
    }

    /// Scrolls just so far that something of this size can be seen, at a place as measured
    /// from that of the object.
    pub(super) fn follow(&mut self, position: Vec2, size: Vec2) {
        if self.shows <= Fx::ZERO {
            return;
        }
        let (middle, shift) = (self.middle, self.shift());
        let (at, half, seen, all) = match self.is_line() {
            true => {
                let x = position.x.saturating_sub(middle.x).saturating_sub(shift.x);
                (x, size.x, self.seen.x, self.all.x)
            }
            false => {
                let y = position.y.saturating_sub(middle.y).saturating_sub(shift.y);
                (y.saturating_mul(-Fx::ONE), size.y, self.seen.y, self.all.y)
            }
        };
        let half = half.saturating_mul(HALF).saturating_add(self.room);
        // As measured from where everything begins.
        let at = at.saturating_add(all.saturating_mul(HALF));
        let least = at.saturating_add(half).saturating_sub(seen);
        let most = at.saturating_sub(half);
        self.scroll_to(self.scrolled.max(least).min(most));
    }

    /// Scrolls to a part of the way, from 0 to 1.
    pub(super) fn scroll_to_part(&mut self, part: Fx) {
        self.scroll_to(self.hidden_part().saturating_mul(part));
        self.glided = self.scrolled;
    }
}

/// Moves the thumb of a stack along the track around it.
fn show_thumb(interface: &mut Interface, id: EntityId) {
    let stack = &interface.stack[id];
    let Some(thumb) = stack.thumb else { return };
    let Some(track) = interface.objects.get(thumb).and_then(|thumb| thumb.parent) else { return };
    let (Some(track), Some(mut size)) = (interface.size_of(track), interface.size_of(thumb)) else {
        return;
    };
    let (is_line, hidden) = (stack.is_line(), stack.hidden_part());
    let (mut all, mut seen, mut track) = (stack.all, stack.seen, track);
    let (all, seen) = (*along(&mut all, is_line), *along(&mut seen, is_line));
    let track = *along(&mut track, is_line);
    let part = if hidden == Fx::ZERO { Fx::ONE } else { seen.saturating_div(all.max(seen)) };
    let length = track.saturating_mul(part.max(fx!(0.08)));
    let done = if hidden == Fx::ZERO { Fx::ZERO } else { stack.glided.saturating_div(hidden) };
    let way = track.saturating_sub(length).saturating_mul(done.saturating_sub(HALF));
    *along(&mut size, is_line) = length;
    interface.set_size(thumb, size);
    if let Some(place) = interface.place.get_mut(thumb) {
        place.position = match is_line {
            true => Vec2::new(way, place.position.y),
            false => Vec2::new(place.position.x, way.saturating_mul(-Fx::ONE)),
        };
    }
}

/// Shows the first page if the one that was shown is gone or not there yet.
fn choose_pages(interface: &mut Interface, is_new: &[EntityId]) {
    for id in interface.pages.ids() {
        let is_inside = |page: &EntityId| {
            interface.objects.get(*page).is_some_and(|object| object.parent == Some(id))
        };
        if interface.pages[id].shown.filter(is_inside).is_none() {
            let old = || interface.objects.iter().map(|(id, _)| id).find(is_inside);
            let first = is_new.iter().copied().find(is_inside).or_else(old);
            interface.pages[id].shown = first;
        }
    }
}

fn pinned_at(interface: &Interface, id: EntityId) -> Option<Vec2> {
    let pin = interface.pin.get(id)?;
    let parent = interface.objects.get(id)?.parent?;
    let (around, from) = match interface.overlay.get(parent) {
        Some(overlay) => {
            let size = interface.size_of_overlay(overlay.resizes);
            let half = overlay.height.saturating_div(size);
            let view = interface.cameras().view_for_overlay(overlay.player);
            let window = view.window_half(interface.keys.window());
            let window = Vec2::new(window.x.saturating_mul(half), window.y.saturating_mul(half));
            (window, Vec2::ZERO)
        }
        None => (interface.size_of(parent)?, interface.middle_of(parent)),
    };
    let own = scaled(interface.size_of(id).unwrap_or(Vec2::ZERO), interface.first_scale(id));
    let at = plus(pinned(pin.to, pin.away, around, own), from);
    let middle = if pin.to == Side::Middle { Vec2::ZERO } else { interface.middle_of(id) };
    Some(minus(at, middle))
}
