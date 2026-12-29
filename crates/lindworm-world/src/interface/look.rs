//! What is chosen glows and grows, what is pressed sinks, and values show themselves.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, fx};

use super::arrange::pinned;
use super::{Bar, Does, Interface, Liveliness, PushButton, Side, Slider};
use crate::{Button, Color, TICKS_PER_SECOND};

/// How much of the way to its new look something goes in one tick.
const QUICKNESS: Fx = fx!(0.3);
/// How much smaller something gets when it is pressed.
const SINKS: Fx = fx!(0.06);

pub fn show_all(interface: &mut Interface) {
    show_values(interface);
    show_hints(interface);
    interface.bar.ids().into_iter().for_each(|id| show_bar(interface, id));
    let tops = interface.players().into_iter().filter_map(|player| interface.top(player));
    let chosen: Vec<EntityId> =
        tops.filter_map(|(overlay, _)| interface.overlay[overlay].chosen).collect();
    let is_down = interface.keys.is_down(Button::MouseLeft);
    let grabbed = interface.overlay.iter().filter_map(|(_, overlay)| overlay.grabbed);
    let grabbed: Vec<EntityId> = grabbed.filter(|_| is_down).collect();

    let ids = interface.button.ids().into_iter().chain(interface.slider.ids());
    let ids: Vec<EntityId> =
        ids.chain(interface.picker.ids()).chain(interface.entry.ids()).collect();
    for id in ids {
        let is_pressed = grabbed.contains(&id)
            && interface.button.has(id)
            && interface.is_mouse_over(id, Fx::ZERO);
        let is_open = interface.button.get(id).is_some_and(|button| is_open(interface, button));
        let glow = match chosen.contains(&id) {
            true => Fx::ONE,
            false if is_open => fx!(0.6),
            false => Fx::ZERO,
        };
        show(interface, id, glow, Fx::int(is_pressed.into()));
    }
}

/// Whether the page of a button is shown.
fn is_open(interface: &Interface, button: &PushButton) -> bool {
    let page = button.page.filter(|_| button.does == Does::ShowPage);
    page.is_some_and(|page| interface.pages.iter().any(|(_, pages)| pages.shown == Some(page)))
}

fn closer(now: Fx, goal: Fx) -> Fx {
    closer_by(now, goal, QUICKNESS)
}

/// Both are between 0 and 1.
fn closer_by(now: Fx, goal: Fx, quickness: Fx) -> Fx {
    let way = goal.saturating_sub(now);
    // It arrives, and does not only get closer forever.
    if way.max(-Fx::MAX).abs() < fx!(0.02) {
        goal
    } else {
        now.saturating_add(way.saturating_mul(quickness))
    }
}

/// Lets something glide to how it should look. As long as it looks like at first, rules can
/// change its color and its scale. A tween can make it larger at the same time.
fn show(interface: &mut Interface, id: EntityId, glow: Fx, sink: Fx) {
    let color = interface.shape.get(id).map(|shape| shape.color);
    let color = color.or_else(|| interface.sprite.get(id).map(|sprite| sprite.color));
    let Some(place) = interface.place.get_mut(id) else { return };
    let mut tween = interface.tween.get_mut(id);
    let (own, grown) = match &tween {
        // Before its first tick, nobody knows how large the object is without it.
        Some(tween) => match tween.own_scale() {
            Some(own) => (own, tween.grown()),
            None => return,
        },
        None => (place.scale, Vec2::new(Fx::ONE, Fx::ONE)),
    };
    let Some((look, grows, chosen_color)) = lively(
        interface.button.get_mut(id).map(|it| (&mut it.look, it.grows, it.chosen_color)),
        interface.slider.get_mut(id).map(|it| (&mut it.look, it.grows, it.chosen_color)),
        interface.picker.get_mut(id).map(|it| (&mut it.look, it.grows, it.chosen_color)),
        interface.entry.get_mut(id).map(|it| (&mut it.look, it.grows, it.chosen_color)),
    ) else {
        return;
    };
    let is_at_rest = |look: &Liveliness| look.glow == Fx::ZERO && look.sink == Fx::ZERO;
    let was_at_rest = is_at_rest(look);
    if was_at_rest {
        look.first = Some((own, color.unwrap_or_default()));
    }
    look.glow = closer(look.glow, glow);
    look.sink = closer(look.sink, sink);
    let Some((scale, first)) = look.first.filter(|_| !was_at_rest || !is_at_rest(look)) else {
        return;
    };
    let size = (Fx::ONE - SINKS * look.sink).saturating_add(grows.saturating_mul(look.glow));
    let scaled = |scale: Fx, grown: Fx| scale.saturating_mul(size).saturating_mul(grown);
    place.scale = Vec2::new(scaled(scale.x, grown.x), scaled(scale.y, grown.y));
    if let Some(tween) = &mut tween {
        tween.accept(scale, place.scale);
    }
    let color = first.mix(chosen_color, look.glow);
    if let Some(shape) = interface.shape.get_mut(id) {
        shape.color = color;
    } else if let Some(sprite) = interface.sprite.get_mut(id) {
        sprite.color = color;
    }
}

type Lively<'a> = Option<(&'a mut Liveliness, Fx, Color)>;

/// An object is only one of them.
fn lively<'a>(
    button: Lively<'a>,
    slider: Lively<'a>,
    picker: Lively<'a>,
    entry: Lively<'a>,
) -> Lively<'a> {
    button.or(slider).or(picker).or(entry)
}

fn show_values(interface: &mut Interface) {
    /// How many times a second the end of a line that is written comes and goes.
    const BLINKS: u32 = 2;
    let is_lit = interface.tick / (TICKS_PER_SECOND / BLINKS / 2) % 2 == 0;
    let Interface { button, slider, picker, entry, bar, text, .. } = interface;
    let mut write = |id: Option<EntityId>, words: &str| {
        let text = id.and_then(|id| text.get_mut(id));
        if let Some(text) = text.filter(|text| !words.is_empty() && text.text != words) {
            words.clone_into(&mut text.text);
        }
    };
    for (_, button) in button.iter() {
        write(button.label_text, &button.label);
        if !button.action.is_empty() {
            write(button.value_text, &format!("{{{}}}", button.action));
        }
    }
    for (_, slider) in slider.iter() {
        write(slider.label_text, &slider.label);
        write(slider.value_text, &words(slider.value, slider.percent));
    }
    for (_, picker) in picker.iter() {
        write(picker.label_text, &picker.label);
        write(picker.value_text, &format!("< {} >", picker.word()));
    }
    for (_, entry) in entry.iter() {
        let end = if is_lit { "|" } else { " " };
        let words = match (entry.is_writing, entry.text.as_str()) {
            (true, text) => format!("{text}{end}"),
            (false, "") => entry.empty.clone(),
            (false, text) => text.to_owned(),
        };
        // Something always has to replace what was there before.
        write(entry.value_text, if words.is_empty() { " " } else { &words });
    }
    for (_, bar) in bar.iter() {
        let all = |bar: &Bar| format!("{} / {}", words(bar.value, false), words(bar.most, false));
        let value = if bar.percent { words(bar.part(), true) } else { all(bar) };
        write(bar.value_text, &value);
    }
    fill_sliders(interface);
}

fn fill_sliders(interface: &mut Interface) {
    let filled =
        |(_, slider): (EntityId, &Slider)| Some((slider.bar?, slider.fill?, slider.part()));
    let all: Vec<(EntityId, EntityId, Fx)> = interface.slider.iter().filter_map(filled).collect();
    for (bar, fill, part) in all {
        fill_up(interface, (bar, fill), (Side::Left, Fx::ZERO), part);
    }
}

/// Makes `fill` as large as a part of the object around it, from one of its edges.
fn fill_up(
    interface: &mut Interface,
    (around, fill): (EntityId, EntityId),
    (from, room): (Side, Fx),
    part: Fx,
) {
    let Some(size) = interface.size_of(around) else { return };
    let inside = |size: Fx| size.saturating_sub(room.saturating_mul(fx!(2))).max(Fx::ZERO);
    let size = Vec2::new(inside(size.x), inside(size.y));
    let [x, y] = from.way();
    let filled = |way: Fx, size: Fx| if way == Fx::ZERO { size } else { size.saturating_mul(part) };
    let own = Vec2::new(filled(x, size.x), filled(y, size.y));
    interface.set_size(fill, own);
    if let Some(place) = interface.place.get_mut(fill) {
        place.position = pinned(from, Vec2::ZERO, size, own);
    }
}

fn show_bar(interface: &mut Interface, id: EntityId) {
    /// The part behind follows this much more slowly.
    const REST: Fx = fx!(0.12);
    let bar = &mut interface.bar[id];
    let part = bar.part();
    let before = bar.full.filter(|_| bar.glides).unwrap_or(Vec2::new(part, part));
    let rest = match before.y > part {
        true => closer_by(before.y, part, QUICKNESS * REST),
        false => part,
    };
    bar.full = Some(Vec2::new(closer(before.x, part), rest));
    let Bar { fill, rest, from, room, full, .. } = *bar;
    let shown = full.unwrap_or_default();
    for (object, part) in [(fill, shown.x), (rest, shown.y)] {
        if let Some(object) = object {
            fill_up(interface, (id, object), (from, room), part);
        }
    }
}

/// Shows the hint of what is chosen in each overlay.
fn show_hints(interface: &mut Interface) {
    for id in interface.overlay.ids() {
        let overlay = &interface.overlay[id];
        let Some(shown) = overlay.hint_text else { continue };
        let chosen = overlay.chosen;
        let hint = chosen.and_then(|id| interface.hint_of(id)).unwrap_or_default().to_owned();
        if let Some(text) = interface.text.get_mut(shown).filter(|text| text.text != hint) {
            text.text = hint;
        }
    }
}

/// Such as `40 %`, or `2.5`.
fn words(value: Fx, is_percent: bool) -> String {
    // Ten times a large number is too large for `Fx`.
    let one = Fx::ONE.raw();
    let times = |factor: i64| (value.raw() * factor + one / 2).div_euclid(one);
    if is_percent {
        return format!("{} %", times(100));
    }
    let tenths = times(10);
    let sign = if tenths < 0 { "-" } else { "" };
    match (tenths.abs() / 10, tenths.abs() % 10) {
        (whole, 0) => format!("{sign}{whole}"),
        (whole, part) => format!("{sign}{whole}.{part}"),
    }
}
