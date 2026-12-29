//! Chooses and presses with keys, a controller and the mouse.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2, fx};

use super::Interface;
use super::layout::plus;
use super::typing::begin;
use crate::{ActionKind, Button, Does, Keys, Sound, SoundFile};

/// The actions that move through an interface. A game that does not have them uses the
/// arrow keys, Enter, Space and Escape.
const MOVE: &str = "menu_move";
pub const PRESS: &str = "menu_press";
pub const BACK: &str = "menu_back";
/// Turn the pages of tabs, in a game that has them.
const NEXT_PAGE: &str = "menu_next_page";
const LAST_PAGE: &str = "menu_last_page";

/// Seconds until a direction that is held counts again, at first and later.
const FIRST_WAIT: Fx = fx!(0.4);
const NEXT_WAIT: Fx = fx!(0.08);

pub fn forget_presses(interface: &mut Interface) {
    interface.button.iter_mut().for_each(|(_, button)| button.is_pressed = false);
    interface.slider.iter_mut().for_each(|(_, slider)| slider.is_changed = false);
    interface.picker.iter_mut().for_each(|(_, picker)| picker.is_changed = false);
    interface.entry.iter_mut().for_each(|(_, entry)| entry.is_done = false);
}

pub fn steer(interface: &mut Interface, overlay: EntityId, choices: &[EntityId]) {
    let Some(before) = chosen_or_first(interface, overlay, choices) else {
        // Without anything to choose, nothing is chosen, and no key does anything.
        interface.overlay[overlay].chosen = None;
        return;
    };
    let mut chosen = before;
    let keys = interface.keys_for(overlay);
    let (goes_back, presses) = (
        is_pressed(keys, BACK, &[Button::Escape]),
        is_pressed(keys, PRESS, &[Button::Enter, Button::Space]),
    );
    if goes_back && interface.overlay[overlay].closes {
        interface.overlay[overlay].is_closing = true;
        play(interface, overlay, None);
        return;
    }
    if let Some(first) = turn_pages(interface, overlay) {
        follow(interface, first);
        play_move(interface, overlay);
        interface.overlay[overlay].chosen = Some(first);
        return;
    }

    let [across, down] = steps(interface, overlay);
    if across != 0 && (interface.slider.has(chosen) || interface.picker.has(chosen)) {
        change(interface, overlay, chosen, across);
    } else if [across, down] != [0, 0] {
        chosen = neighbor(interface, overlay, (chosen, choices), [across, down]);
    }
    if presses {
        press(interface, overlay, chosen);
    }
    if chosen != before {
        follow(interface, chosen);
    }
    scroll(interface, overlay, chosen);
    chosen = use_mouse(interface, overlay, choices).unwrap_or(chosen);
    if chosen != before {
        play_move(interface, overlay);
    }
    interface.overlay[overlay].chosen = Some(chosen);
}

/// What is chosen, or what is highest up if that is gone. Nothing if there is nothing
/// to choose.
fn chosen_or_first(
    interface: &Interface,
    overlay: EntityId,
    choices: &[EntityId],
) -> Option<EntityId> {
    let chosen = interface.overlay[overlay].chosen.filter(|id| choices.contains(id));
    chosen.or_else(|| highest(interface, choices.iter().copied()))
}

/// The one that is highest up, and of those the one furthest left.
fn highest(interface: &Interface, among: impl Iterator<Item = EntityId>) -> Option<EntityId> {
    among.min_by_key(|id| reading_order(interface, *id))
}

fn reading_order(interface: &Interface, id: EntityId) -> (Fx, Fx) {
    let position = interface.place_of(id).position;
    (position.y.saturating_mul(-Fx::ONE), position.x)
}

/// A page that can be turned to, after the tab that shows it.
type Tab = (EntityId, EntityId);

/// Turns to the page before or after, if the player asks for that. Returns what is chosen
/// then: the first choice on that page, or else the first of the whole overlay.
fn turn_pages(interface: &mut Interface, overlay: EntityId) -> Option<EntityId> {
    let keys = interface.keys_for(overlay);
    let (next, last) = (is_pressed(keys, NEXT_PAGE, &[]), is_pressed(keys, LAST_PAGE, &[]));
    if next == last {
        return None;
    }
    let (pages, tabs) = turned(interface, overlay)?;
    let shown = interface.pages[pages].shown;
    let at = tabs.iter().position(|(_, page)| Some(*page) == shown);
    let to = match at {
        Some(at) if next => (at + 1) % tabs.len(),
        Some(at) => (at + tabs.len() - 1) % tabs.len(),
        None if next => 0,
        None => tabs.len() - 1,
    };
    let page = tabs[to].1;
    if Some(page) == shown {
        return None;
    }
    interface.pages[pages].shown = Some(page);
    let choices = interface.choices_in(overlay);
    if choices.is_empty() {
        // Without anything to choose, nothing would turn back either.
        interface.pages[pages].shown = shown;
        return None;
    }
    let is_on_it = |id: &EntityId| interface.objects.parents(*id).any(|outer| outer == page);
    let on_page = highest(interface, choices.iter().copied().filter(is_on_it));
    on_page.or_else(|| highest(interface, choices.iter().copied()))
}

/// The pages of an overlay that turn, with their tabs. Of several, those whose first tab is
/// highest up.
fn turned(interface: &mut Interface, overlay: EntityId) -> Option<(EntityId, Vec<Tab>)> {
    let is_here = |id: &EntityId| {
        interface.overlay_of(*id) == Some(overlay) && !interface.showing().is_hidden(*id)
    };
    let groups: Vec<EntityId> = interface.pages.ids().into_iter().filter(is_here).collect();
    let mut found = Vec::new();
    for pages in groups {
        let tabs = tabs_of(interface, overlay, pages);
        if !tabs.is_empty() {
            found.push((pages, tabs));
        }
    }
    found.into_iter().min_by_key(|(_, tabs)| reading_order(interface, tabs[0].0))
}

/// Those of the pages that a player can turn to, in the order of their tabs as they are read.
/// A tab is a button outside of the pages that shows one of them: what cannot be clicked,
/// cannot be turned to. Pages without any such button have the order of their IDs, and are
/// their own tabs.
fn tabs_of(interface: &mut Interface, overlay: EntityId, pages: EntityId) -> Vec<Tab> {
    let all = interface.objects.children(pages);
    let is_locked = |page: EntityId| interface.drawing.get(page).is_some_and(|it| it.hidden);
    let is_outside = |id: EntityId| !interface.objects.parents(id).any(|outer| outer == pages);
    let buttons = interface.button.iter().filter_map(|(id, button)| {
        let page = button.page.filter(|_| button.does == Does::ShowPage)?;
        (all.contains(&page) && is_outside(id)).then_some((id, button.off, page))
    });
    let buttons: Vec<(EntityId, bool, EntityId)> = buttons.collect();
    if buttons.is_empty() {
        let open = all.iter().filter(|page| !is_locked(**page));
        return open.map(|page| (*page, *page)).collect();
    }
    let can_click = |(id, off, page): &(EntityId, bool, EntityId)| {
        let is_here = interface.overlay_of(*id) == Some(overlay);
        !off && !is_locked(*page) && is_here && !interface.showing().is_hidden(*id)
    };
    let tabs = buttons.into_iter().filter(can_click).map(|(id, _, page)| (id, page));
    let mut tabs: Vec<Tab> = tabs.collect();
    tabs.sort_by_key(|(tab, _)| reading_order(interface, *tab));
    // Of several buttons for a page, the first one counts.
    let mut seen = Vec::new();
    tabs.retain(|(_, page)| {
        let is_new = !seen.contains(page);
        seen.push(*page);
        is_new
    });
    tabs
}

pub fn is_pressed(keys: &Keys, action: &str, others: &[Button]) -> bool {
    if keys.actions().place(action, ActionKind::Button).is_some() {
        return keys.pressed(action);
    }
    others.iter().any(|button| keys.pressed(*button))
}

/// How many steps to go to the right and down.
fn steps(interface: &mut Interface, overlay: EntityId) -> [i32; 2] {
    let keys = interface.keys_for(overlay);
    let has_action = keys.actions().place(MOVE, ActionKind::Direction).is_some();
    let way = if has_action { keys.direction_of(MOVE) } else { keys.direction() };
    let step = |part: Fx| i32::from(part > fx!(0.5)) - i32::from(part < fx!(-0.5));
    // Only one of them, so that nothing is skipped when a stick is not pushed straight.
    let is_across = way.x.abs() > way.y.abs();
    let steps = if is_across { [step(way.x), 0] } else { [0, step(-way.y)] };
    let overlay = &mut interface.overlay[overlay];
    let was_held = core::mem::replace(&mut overlay.is_held, steps != [0, 0]);
    if !was_held {
        overlay.again.start(FIRST_WAIT);
        return steps;
    }
    if overlay.again.run() {
        overlay.again.start(NEXT_WAIT);
        return steps;
    }
    [0, 0]
}

/// The closest one in a direction. After the last one comes the first.
fn neighbor(
    interface: &Interface,
    overlay: EntityId,
    (from, choices): (EntityId, &[EntityId]),
    way: [i32; 2],
) -> EntityId {
    // As measured in the overlay. In the world, all of it is tiny if the camera is close.
    let around = interface.place_of(overlay);
    let position = |id: EntityId| around.inner_point(interface.place_of(id).position);
    let others = || choices.iter().copied().filter(|id| *id != from);

    // A list goes on to its end before something outside of it can follow. What was scrolled
    // out of it lies behind that.
    let scrolls = |id: &EntityId| {
        interface.stack.get(*id).is_some_and(|stack| stack.scrolls_along(way[0] != 0))
    };
    for list in interface.objects.parents(from).filter(scrolls) {
        let inside = others().filter(|id| interface.objects.parents(*id).any(|id| id == list));
        let far = inside.map(|id| (id, Far::new(position(from), position(id), way)));
        if let Some((next, _)) = closest(far) {
            return next;
        }
    }

    // From outside, all that was scrolled out of a list is at its edge.
    let edge = |id: EntityId| {
        let position = interface.place_of(id).position;
        let area = interface.showing().area(id);
        around.inner_point(area.map_or(position, |area| area.nearest(position)))
    };
    let far = others().map(|id| {
        let real = Far::new(position(from), position(id), way).along;
        (id, Far { real, ..Far::new(edge(from), edge(id), way) })
    });
    let behind = || {
        // Only in a line, or the way back would be somewhere else.
        let behind = far.clone().filter(|(_, far)| far.all < Fx::ZERO);
        behind.min_by_key(|(_, far)| (far.all, far.real))
    };
    closest(far.clone()).or_else(behind).map_or(from, |(id, _)| id)
}

fn closest(all: impl Iterator<Item = (EntityId, Far)>) -> Option<(EntityId, Far)> {
    all.filter(|(_, far)| far.along > fx!(0.1)).min_by_key(|(_, far)| (far.all, far.real))
}

/// How far something is away in a direction.
#[derive(Clone, Copy)]
struct Far {
    along: Fx,
    /// Together with what it lies to the side.
    all: Fx,
    /// Like `along`, also for what was scrolled out of a list.
    real: Fx,
}

impl Far {
    fn new(start: Vec2, to: Vec2, [across, down]: [i32; 2]) -> Far {
        let (x, y) = (to.x.saturating_sub(start.x), start.y.saturating_sub(to.y));
        let (along, aside) = match across {
            0 => (y.saturating_mul(Fx::int(down)), x),
            _ => (x.saturating_mul(Fx::int(across)), y),
        };
        // What lies to the side counts as further away.
        let aside = aside.max(-Fx::MAX).abs().saturating_mul(fx!(2));
        Far { along, all: along.saturating_add(aside), real: along }
    }
}

/// Does what Enter does.
fn press(interface: &mut Interface, overlay: EntityId, id: EntityId) {
    if let Some(button) = interface.button.get_mut(id) {
        button.is_pressed = true;
        button.look.sink = Fx::ONE;
        let sound = button.sound.clone();
        play(interface, overlay, Some(sound));
    } else if interface.picker.has(id) {
        change(interface, overlay, id, 1);
    } else if interface.entry.has(id) {
        begin(interface, id);
        play(interface, overlay, None);
    }
}

/// Moves a slider or a picker by so many steps.
fn change(interface: &mut Interface, overlay: EntityId, id: EntityId, steps: i32) {
    if let Some(slider) = interface.slider.get_mut(id) {
        let before = slider.value;
        slider.go(steps);
        slider.is_changed = slider.value != before;
    }
    if let Some(picker) = interface.picker.get_mut(id) {
        picker.go(steps);
        picker.is_changed = true;
    }
    play_move(interface, overlay);
}

/// Scrolls the stacks around something until it can be seen.
pub fn follow(interface: &mut Interface, id: EntityId) {
    let around: Vec<EntityId> = interface.objects.parents(id).collect();
    let mut inner = id;
    for outer in around {
        let place = interface.position_of(inner);
        let place = place.map(|position| plus(position, interface.middle_of(inner)));
        let size = interface.size_of(inner);
        if let (Some(position), Some(size)) = (place, size)
            && let Some(stack) = interface.stack.get_mut(outer)
        {
            stack.follow(position, size);
        }
        inner = outer;
    }
}

/// Scrolls with the wheel: what is under the mouse, or else what is around what is chosen.
fn scroll(interface: &mut Interface, overlay: EntityId, chosen: EntityId) {
    let wheel = interface.keys_for(overlay).wheel();
    if wheel == 0 {
        return;
    }
    let scrolls = |id: &EntityId| interface.stack.get(*id).is_some_and(|it| it.shows > Fx::ZERO);
    let is_under = |id: &EntityId| {
        let area = interface.showing().area_of(*id);
        area.is_some_and(|area| area.has(interface.mouse_for(*id)))
    };
    let in_overlay = |id: &EntityId| interface.overlay_of(*id) == Some(overlay);
    let ids = interface.stack.ids().into_iter().filter(scrolls).filter(in_overlay);
    // The innermost one.
    let under = ids.filter(is_under).max_by_key(|id| interface.objects.parents(*id).count());
    let around = || interface.objects.parents(chosen).find(scrolls);
    if let Some(id) = under.or_else(around) {
        let stack = &mut interface.stack[id];
        let step = stack.shows.saturating_mul(fx!(0.25));
        let way = step.saturating_mul(Fx::int(-wheel));
        stack.scroll_to(stack.scrolled.saturating_add(way));
    }
}

/// The stack that a thumb belongs to.
fn scrolled_by(interface: &Interface, thumb: EntityId) -> Option<EntityId> {
    interface.stack.iter().find(|(_, stack)| stack.thumb == Some(thumb)).map(|(id, _)| id)
}

/// The thumb whose track is under the mouse.
fn thumb_under_mouse(interface: &Interface, overlay: EntityId) -> Option<EntityId> {
    let thumbs = interface.stack.iter().filter_map(|(_, stack)| stack.thumb);
    let is_under = |thumb: &EntityId| {
        let track = interface.objects.parents(*thumb).next();
        track.is_some_and(|track| interface.is_mouse_over(track, Fx::ZERO))
    };
    let is_here = |thumb: &EntityId| interface.overlay_of(*thumb) == Some(overlay);
    let mut thumbs = thumbs.filter(is_here).filter(is_under);
    thumbs.next()
}

/// Scrolls to where the mouse is on the track.
fn drag_thumb(interface: &mut Interface, thumb: EntityId, id: EntityId) {
    let Some(track) = interface.objects.parents(thumb).next() else { return };
    let (Some(space), Some(size)) = (interface.size_of(track), interface.size_of(thumb)) else {
        return;
    };
    let at = interface.place_of(track).inner_point(interface.mouse_for(track));
    let part = |at: Fx, space: Fx, size: Fx| {
        let way = space.saturating_sub(size);
        if way <= Fx::ZERO { Fx::ZERO } else { at.saturating_div(way).saturating_add(fx!(0.5)) }
    };
    let part = match interface.stack[id].columns <= 0 {
        true => part(at.x, space.x, size.x),
        false => part(-at.y.max(-Fx::MAX), space.y, size.y),
    };
    interface.stack[id].scroll_to_part(part.clamp(Fx::ZERO, Fx::ONE));
}

/// Returns what the mouse chose. A button is pressed when the mouse is let go over it, so
/// that a player who changes their mind can still move away.
fn use_mouse(
    interface: &mut Interface,
    overlay: EntityId,
    choices: &[EntityId],
) -> Option<EntityId> {
    let is_down = interface.keys_for(overlay).held(Button::MouseLeft);
    let grabbed = interface.overlay[overlay].grabbed;
    if let Some((thumb, id)) = grabbed.and_then(|id| Some((id, scrolled_by(interface, id)?))) {
        match is_down {
            true => drag_thumb(interface, thumb, id),
            false => interface.overlay[overlay].grabbed = None,
        }
        return None;
    }
    if let Some(grabbed) = grabbed.filter(|id| choices.contains(id)) {
        if is_down {
            drag(interface, overlay, grabbed);
        } else {
            interface.overlay[overlay].grabbed = None;
            if interface.is_mouse_over(grabbed, Fx::ZERO) {
                press(interface, overlay, grabbed);
            }
        }
        return Some(grabbed);
    }
    interface.overlay[overlay].grabbed = None;
    let keys = interface.keys_for(overlay);
    let is_new = keys.pressed(Button::MouseLeft);
    if !is_new && !keys.has_mouse_moved() {
        return None;
    }
    if is_new && let Some(thumb) = thumb_under_mouse(interface, overlay) {
        interface.overlay[overlay].grabbed = Some(thumb);
        return None;
    }
    let found = choices.iter().copied().rfind(|id| interface.is_mouse_over(*id, Fx::ZERO))?;
    if is_new && is_on_bar(interface, found) {
        interface.overlay[overlay].grabbed = Some(found);
        drag(interface, overlay, found);
    }
    Some(found)
}

/// Whether the mouse can drag a slider from where it is. Its words only choose it. For
/// everything else, all of it counts.
fn is_on_bar(interface: &Interface, id: EntityId) -> bool {
    /// Bars are often thin.
    const AROUND: Fx = fx!(0.4);
    let bar = interface.slider.get(id).and_then(|slider| slider.bar);
    bar.is_none_or(|bar| interface.is_mouse_over(bar, AROUND))
}

/// Fills the bar of a slider up to the mouse.
fn drag(interface: &mut Interface, overlay: EntityId, id: EntityId) {
    let Some(slider) = interface.slider.get(id) else { return };
    let bar = slider.bar.unwrap_or(id);
    let Some(size) = interface.size_of(bar).filter(|size| size.x > Fx::ZERO) else { return };
    let at = interface.place_of(bar).inner_point(interface.mouse_for(bar)).x;
    let part = at.saturating_div(size.x).saturating_add(fx!(0.5)).clamp(Fx::ZERO, Fx::ONE);
    let slider = &mut interface.slider[id];
    let before = slider.value;
    slider.go_to_part(part);
    if slider.value != before {
        slider.is_changed = true;
        play_move(interface, overlay);
    }
}

/// Plays the sound of a press. That of the button comes before that of the overlay.
fn play(interface: &mut Interface, overlay: EntityId, own: Option<SoundFile>) {
    let own = own.filter(|sound| !sound.0.is_empty());
    let sound = own.unwrap_or_else(|| interface.overlay[overlay].press_sound.clone());
    play_file(interface, sound);
}

/// Plays the sound for a small change.
pub fn play_move(interface: &mut Interface, overlay: EntityId) {
    let sound = interface.overlay[overlay].move_sound.clone();
    play_file(interface, sound);
}

fn play_file(interface: &mut Interface, file: SoundFile) {
    if !file.0.is_empty() {
        interface.sounds.play(Sound::of(file));
    }
}
