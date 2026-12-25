use lindworm::prelude::*;

use crate::hud::add_to_screen;
use crate::{World, settings, title};

const TEXT: Color = Color::hex(0xE8ECF5);
const CHOSEN_TEXT: Color = Color::hex(0x5AD1FF);
const ROW: Color = Color::hex(0x1A1F2E);
const CHOSEN_ROW: Color = Color::hex(0x2A3350);

/// Has rows inside, one of which is chosen with keys, a controller or the mouse.
#[derive(Component)]
pub struct Menu {
    /// Only the menu with the highest number is used. It lies over the others.
    pub layer: i32,
    /// The row that is chosen, counted from the top.
    #[hidden]
    pub chosen: i32,
    /// Whether a direction is held, and when it counts again.
    #[hidden]
    pub is_held: bool,
    #[hidden]
    pub again: Timer,
    /// The mouse went down on the bar of the chosen row, and is still down.
    #[hidden]
    pub drags: bool,
}

/// One line of a menu. Its shape is where the mouse can click it.
#[derive(Component)]
pub struct Row {
    pub label: String,
    pub does: Does,
    /// The text for the label.
    pub label_text: Option<EntityId>,
    /// The text for what is set right now.
    pub value_text: Option<EntityId>,
    /// A bar for numbers, and the part of it that is full.
    pub bar: Option<EntityId>,
    pub fill: Option<EntityId>,
}

#[derive(Choice, Default, Debug)]
pub enum Does {
    #[default]
    Play,
    GoOn,
    StartOver,
    Settings,
    Back,
    Quit,
    FullScreen,
    Resolution,
    Vsync,
    FpsCap,
    SmoothEdges,
    Volume,
    Music,
    Effects,
    Shake,
    MouseSpeed,
    StickSpeed,
    KeysToWalk,
    KeyToShoot,
    KeyToPause,
    FirstKeys,
}

/// Goes on while the game is paused, or nobody could leave a menu.
pub fn update(world: &mut World) {
    let Some(menu) = top(world) else {
        if world.keys.pressed("pause") && !world.player.ids().is_empty() {
            add_to_screen(world, "pause", Vec2::ZERO);
            world.pause();
        }
        return;
    };
    let rows = rows_of(world, menu);
    if rows.is_empty() {
        return;
    }
    // Nothing is below the title. There, the button Start of a controller starts the
    // game, although it is the one for a pause as well.
    let goes_back = world.keys.pressed("pause") || world.keys.pressed("back");
    if goes_back && world.menu[menu].layer > 0 {
        close(world, menu);
        return;
    }

    let (across, down) = steps(world, menu);
    let chosen = &mut world.menu[menu].chosen;
    // From the last row to the first one, and back.
    *chosen = (*chosen + down).rem_euclid(rows.len() as i32);
    let is_clicked = use_mouse(world, menu, &rows);
    let row = rows[world.menu[menu].chosen as usize];
    let does = world.row[row].does;
    if across != 0 {
        settings::change(world, does, across);
    }
    if is_clicked || world.keys.pressed("start") {
        press(world, menu, does);
    }
    for id in rows {
        show(world, id, id == row);
    }
}

/// A fight has a crosshair, unless it is played with a controller. Menus have the arrow
/// that every program has.
pub fn show_pointer(world: &mut World) {
    let player = world.player.iter().next().map(|(_, player)| player);
    let pointer = match player.filter(|_| top(world).is_none()) {
        None => Pointer::Arrow,
        Some(player) if player.uses_stick => Pointer::Hidden,
        Some(_) => Pointer::Crosshair,
    };
    world.keys.show_pointer(pointer);
}

/// The menu that is used now.
fn top(world: &World) -> Option<EntityId> {
    world.menu.iter().max_by_key(|(_, menu)| menu.layer).map(|(id, _)| id)
}

/// The row that is chosen in the menu that is used now.
#[cfg(test)]
pub fn chosen(world: &World) -> Option<EntityId> {
    let menu = top(world)?;
    rows_of(world, menu).get(world.menu[menu].chosen as usize).copied()
}

/// Goes back to what is below the menu.
fn close(world: &mut World, menu: EntityId) {
    world.objects.remove(menu);
    if world.menu.ids().len() == 1 {
        world.resume();
    }
}

fn press(world: &mut World, menu: EntityId, does: Does) {
    match does {
        Does::Play => title::play(world),
        Does::GoOn | Does::Back => close(world, menu),
        Does::StartOver => world.restart(),
        Does::Settings => {
            add_to_screen(world, "settings", Vec2::ZERO);
        }
        Does::Quit => world.quit(),
        Does::FullScreen | Does::Resolution | Does::Vsync | Does::FpsCap | Does::SmoothEdges => {
            settings::change(world, does, 1)
        }
        Does::KeysToWalk => world.keys.ask_for_key("move"),
        Does::KeyToShoot => world.keys.ask_for_key("shoot"),
        Does::KeyToPause => world.keys.ask_for_key("pause"),
        Does::FirstKeys => world.keys.use_first_keys(),
        // Only the bar and the directions change numbers.
        Does::Volume
        | Does::Music
        | Does::Effects
        | Does::Shake
        | Does::MouseSpeed
        | Does::StickSpeed => {}
    }
}

/// The rows of a menu, from the top to the bottom.
fn rows_of(world: &World, menu: EntityId) -> Vec<EntityId> {
    let is_inside = |id: &EntityId| world.objects.parents(*id).next() == Some(menu);
    let mut rows: Vec<EntityId> = world.row.ids().into_iter().filter(is_inside).collect();
    rows.sort_by_key(|id| -world.place[*id].position.y);
    rows
}

/// How many steps to go to the right and down. A direction that is held counts again
/// and again.
fn steps(world: &mut World, menu: EntityId) -> (i32, i32) {
    let way = world.keys.direction_of("move");
    let step = |part: Fx| i32::from(part > fx!(0.5)) - i32::from(part < fx!(-0.5));
    let steps = (step(way.x), step(-way.y));
    let menu = &mut world.menu[menu];
    let was_held = std::mem::replace(&mut menu.is_held, steps != (0, 0));
    if !was_held {
        menu.again.start(fx!(0.4));
        return steps;
    }
    if menu.again.run() {
        menu.again.start(fx!(0.08));
        return steps;
    }
    (0, 0)
}

/// Chooses the row under the mouse, and drags its bar. Returns whether the row was
/// clicked somewhere else.
fn use_mouse(world: &mut World, menu: EntityId, rows: &[EntityId]) -> bool {
    let is_new = world.keys.pressed(Button::MouseLeft);
    let chosen = rows[world.menu[menu].chosen as usize];
    if world.menu[menu].drags && world.keys.held(Button::MouseLeft) {
        drag(world, chosen);
        return false;
    }
    world.menu[menu].drags = false;
    if !is_new && !world.keys.has_mouse_moved() {
        return false;
    }
    let Some(number) = rows.iter().position(|id| is_mouse_over(world, *id, Fx::ZERO)) else {
        return false;
    };
    // Around the bar, so that both of its ends are easy to reach.
    let bar = world.row[rows[number]].bar;
    let is_on_bar = bar.is_some_and(|bar| is_mouse_over(world, bar, fx!(0.4)));
    let menu = &mut world.menu[menu];
    menu.chosen = number as i32;
    menu.drags = is_new && is_on_bar;
    if menu.drags {
        drag(world, rows[number]);
    }
    is_new && !is_on_bar
}

/// Whether the mouse is on a shape, or not further from it than `around`.
fn is_mouse_over(world: &World, id: EntityId, around: Fx) -> bool {
    let way = world.mouse() - world.objects.place(&world.place, id).position;
    let half = world.shape[id].size / fx!(2);
    way.x.abs() < half.x + around && way.y.abs() < half.y + around
}

/// Fills the bar of a row up to the mouse.
fn drag(world: &mut World, row: EntityId) {
    let does = world.row[row].does;
    let (Some(bar), Some((least, most))) = (world.row[row].bar, settings::range(does)) else {
        return;
    };
    let way = world.mouse().x - world.objects.place(&world.place, bar).position.x;
    let part = way / world.shape[bar].size.x + fx!(0.5);
    let steps = (part * Fx::int(most - least) + fx!(0.5)).floor();
    settings::set_tenths(world, does, least + steps);
}

/// Shows what is set, and whether the row is chosen.
fn show(world: &mut World, id: EntityId, is_chosen: bool) {
    let row = &world.row[id];
    let (does, label_text, value_text) = (row.does, row.label_text, row.value_text);
    let (bar, fill, label) = (row.bar, row.fill, row.label.clone());
    let color = if is_chosen { CHOSEN_TEXT } else { TEXT };
    let words = settings::words(world, does);
    for (text, words) in [(label_text, label), (value_text, words)] {
        if let Some(text) = text.and_then(|text| world.text.get_mut(text)) {
            text.text = words;
            text.color = color;
        }
    }
    world.shape[id].color = if is_chosen { CHOSEN_ROW } else { ROW };
    if let (Some(bar), Some(fill), Some((least, most))) = (bar, fill, settings::range(does)) {
        let part = Fx::ratio(settings::tenths(world, does) - least, most - least);
        let width = world.shape[bar].size.x;
        world.shape[fill].size.x = width * part;
        world.shape[fill].color = color;
        world.place[fill].position.x = width * (part - Fx::ONE) / fx!(2);
    }
}
