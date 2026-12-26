//! The page with the actions of the player, and the keys for them.

use lindworm_app::Gamepad;
use lindworm_player::Choosing;
use lindworm_ui::{Button, Entry, Icon, Id, Rect, Style, Tab, Ui};
use lindworm_world::{Action, ActionKind, Actions, Binding, Key, Stick};

use super::dialogs::{Dialog, buttons, dialog};
use super::{HEADER, focus_on_click};
use crate::project::ACTIONS;
use crate::workspace::{Focus, Workspace};

/// The cards do not get wider than this.
const WIDEST: f32 = 760.0;
const CHIP: f32 = 26.0;
const GAP: f32 = 6.0;

/// What a direction gets when it is made.
const FIRST_WAYS: [Binding; 3] = [Binding::WASD, Binding::ARROWS, Binding::Stick(Stick::Left)];

/// What was done with a card. There is never more than one of these per frame.
enum Done {
    Rename(String, String),
    Remove(String),
    AddKey(String, Binding),
    /// For a second person at the same keyboard.
    AddSecondKey(String, Binding),
    RemoveKey(String, usize),
    /// Waits for a key, which can also be for a second person.
    Press {
        action: Action,
        is_second: bool,
    },
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    ui.fill(area, ui.theme.panel);
    let header = area.cut_top(HEADER);
    let is_changed = !workspace.are_actions_saved();
    let tab = Tab { icon: Some(Icon::Keyboard), is_changed, ..Tab::new("Input") };
    let (mut rest, _) = ui.tabs(header, &[tab], 0);
    rest.cut_right(12.0);
    show_controllers(workspace, ui, rest);
    focus_on_click(workspace, ui, area, Focus::Panels);

    let mut area = area.inset(16.0, 14.0);
    area.width = area.width.min(WIDEST);
    if let Some(problem) = workspace.damaged_files().actions.clone() {
        let text = format!(
            "{ACTIONS} is damaged, so the game has no actions: {problem}. Repair it with a text \
             editor, or delete it to start over."
        );
        return ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
    }
    let added = show_top(workspace, ui, &mut area);
    let actions = workspace.actions().clone();
    let mut done = None;
    let mut new_card = None;
    let list = Id::new("actions of the player");
    ui.scroll(list, area, |ui, content| {
        let mut rest = content;
        rest.cut_right(10.0);
        for action in &actions.0 {
            let top = rest.top;
            done = show_card(workspace, ui, &mut rest, action).or(done.take());
            if added.as_ref() == Some(&action.name) {
                new_card = Some((top - content.top, rest.top - top));
            }
            rest.cut_top(8.0);
        }
        rest.top - content.top
    });
    if let Some((top, height)) = new_card {
        ui.scroll_to(list, area.height, top, height);
    }
    if let Some(done) = done {
        answer(workspace, done);
    }
}

/// Which controllers there are, so that nobody has to guess why one does nothing.
fn show_controllers(workspace: &Workspace, ui: &mut Ui, mut area: Rect) {
    let all = workspace.keys.controllers();
    let text = about_controllers(all);
    let color = if all.is_empty() { ui.theme.faint } else { ui.theme.good };
    let width = ui.text_width(&text, Style::Small).min(area.width - 24.0);
    ui.text(area.cut_right(width), &text, Style::Small, color);
    area.cut_right(7.0);
    ui.icon(area.cut_right(16.0), Icon::Gamepad, 15.0, color);
}

fn about_controllers(all: &[Gamepad]) -> String {
    let still = all.iter().filter(|one| !one.can_shake).count();
    match (all, still) {
        ([], _) => "No controller connected".to_owned(),
        ([one], 0) => one.name.clone(),
        ([one], _) => format!("{}, cannot shake", one.name),
        (many, 0) => format!("{} controllers", many.len()),
        (many, _) => format!("{} controllers, {still} cannot shake", many.len()),
    }
}

/// Returns the name of an action that was added.
fn show_top(workspace: &mut Workspace, ui: &mut Ui, area: &mut Rect) -> Option<String> {
    let text = "What the player can do. Give each action a name and as many keys as you like. \
                Rules only ask for the name, so the keys can change at any time.";
    ui.paragraph(area, text, Style::Body, ui.theme.muted);
    area.cut_top(10.0);
    let mut row = area.cut_top(30.0);
    let kinds = [
        (ActionKind::Button, Button::Main, "Add button", "Something to press, such as jump"),
        (
            ActionKind::Direction,
            Button::Raised,
            "Add direction",
            "A way to go or look, such as move",
        ),
    ];
    let mut added = None;
    for (kind, look, name, tip) in kinds {
        let button = row.cut_left(ui.button_width(Some(Icon::Plus), name));
        row.cut_left(8.0);
        if !workspace.actions().has_space(kind) {
            let most = Actions::most(kind);
            ui.tip(button, &format!("A game can have at most {most} of these"));
            ui.button(button, Button::Plain, Some(Icon::Plus), name);
            continue;
        }
        ui.tip(button, tip);
        if ui.button(button, look, Some(Icon::Plus), name) {
            let keys = if kind == ActionKind::Direction { FIRST_WAYS.to_vec() } else { Vec::new() };
            let name = workspace.add_action(kind, keys);
            ui.type_in(name_field(&name), &name);
            added = Some(name);
        }
    }
    area.cut_top(14.0);
    added
}

fn name_field(action: &str) -> Id {
    Id::new(("name of an action", action))
}

fn show_card(workspace: &Workspace, ui: &mut Ui, rest: &mut Rect, action: &Action) -> Option<Done> {
    let inside_width = rest.width - 20.0;
    let add = if action.kind == ActionKind::Button { "Add key" } else { "Add keys" };
    let places = chip_places(ui, action, add, inside_width);
    let rows = places.last().map_or(1.0, |place| place.top / (CHIP + GAP) + 1.0);
    let card = rest.cut_top(10.0 + 28.0 + 8.0 + rows * (CHIP + GAP) - GAP + 10.0);
    let is_used = action.everything().any(|binding| workspace.keys.is_used(binding));
    let is_lit = is_used && !ui.is_typing();
    let border = if is_lit { ui.accent.opacity(0.7) } else { ui.theme.line };
    let shape = ui.shape(card, ui.theme.raised.opacity(0.35));
    ui.push(shape.rounded(ui.theme.corner).bordered(1.0, border));

    let mut inside = card.inset(10.0, 10.0);
    let mut done = show_first_row(ui, inside.cut_top(28.0), action);
    inside.cut_top(8.0);
    let at = |place: &Rect| Rect {
        left: inside.left + place.left,
        top: inside.top + place.top,
        ..*place
    };
    let all = action.everything().zip(labels(action)).enumerate();
    for (index, (binding, label)) in all {
        let is_lit = is_lit && workspace.keys.is_used(binding);
        if index >= action.bindings.len() {
            ui.tip(at(&places[index]), "Whoever plays alone can use this as well");
        }
        if show_chip(ui, at(&places[index]), (binding, &label), is_lit) {
            done = Some(Done::RemoveKey(action.name.clone(), index));
        }
    }
    let button = places.last().map(at)?;
    let menu = Id::new(("keys for an action", &action.name));
    if ui.button(button, Button::Plain, Some(Icon::Plus), add) {
        ui.open(menu);
    }
    show_keys(ui, menu, button, action).or(done)
}

/// The name, what rules write for it, and the way to remove it.
fn show_first_row(ui: &mut Ui, mut row: Rect, action: &Action) -> Option<Done> {
    let mut done = None;
    let remove = row.cut_right(26.0).middle(26.0, 26.0);
    if ui.icon_button(remove, Icon::Trash, "Remove the action", false) {
        done = Some(Done::Remove(action.name.clone()));
    }
    let name = row.cut_left((row.width * 0.4).min(220.0));
    if let Some(new) = ui.text_field(name_field(&action.name), name, &action.name, "Name") {
        done = Some(Done::Rename(action.name.clone(), new));
    }
    row.cut_left(12.0);
    let question = match action.kind {
        ActionKind::Button => "pressed",
        ActionKind::Direction => "direction_of",
    };
    let code = format!("world.keys.{question}(\"{}\")", action.name);
    let copy = row.cut_right(30.0).middle(26.0, 26.0);
    if ui.icon_button(copy, Icon::Copy, "Copy this for a rule", false) {
        ui.copy(&code);
    }
    ui.text(row, &code, Style::SmallCode, ui.theme.faint);
    done
}

/// What each key is called, and also for whom it is.
fn labels(action: &Action) -> impl Iterator<Item = String> {
    let second = action.second.iter().map(|binding| format!("{}, 2nd person", binding.label()));
    action.bindings.iter().map(|binding| binding.label()).chain(second)
}

/// Where each key goes, and at last the button for another one. They are counted
/// from the top left of the first one, and start a new row when there is no space.
fn chip_places(ui: &mut Ui, action: &Action, add: &str, width: f32) -> Vec<Rect> {
    let mut widths: Vec<f32> =
        labels(action).map(|label| ui.text_width(&label, Style::Body) + 58.0).collect();
    widths.push(ui.button_width(Some(Icon::Plus), add));
    let (mut left, mut top) = (0.0, 0.0);
    let mut places = Vec::new();
    for chip in widths {
        if left > 0.0 && left + chip > width {
            (left, top) = (0.0, top + CHIP + GAP);
        }
        places.push(Rect::new(left, top, chip, CHIP));
        left += chip + GAP;
    }
    places
}

/// One key. Returns whether it is taken away.
fn show_chip(ui: &mut Ui, area: Rect, (binding, label): (Binding, &str), is_lit: bool) -> bool {
    let fill = if is_lit { ui.accent.opacity(0.35) } else { ui.theme.raised };
    ui.round(area, fill);
    let mut inside = area.inset(8.0, 0.0);
    let color = if is_lit { ui.accent } else { ui.theme.muted };
    ui.icon(inside.cut_left(16.0), icon_of(binding), 15.0, color);
    inside.cut_left(6.0);
    let remove = Rect { left: area.right() - 23.0, width: 20.0, ..area }.middle(20.0, 20.0);
    ui.text(inside, label, Style::Body, ui.theme.text);
    ui.icon_button(remove, Icon::Close, "Take it away", false)
}

fn icon_of(binding: Binding) -> Icon {
    match binding {
        Binding::Key(Key::MouseLeft | Key::MouseRight | Key::MouseMiddle) => Icon::Mouse,
        _ if binding.is_on_controller() => Icon::Gamepad,
        _ => Icon::Keyboard,
    }
}

/// The menu with what can be added. Everything on a controller is in it, for those
/// who have none at hand.
fn show_keys(ui: &mut Ui, menu: Id, button: Rect, action: &Action) -> Option<Done> {
    let (press, all) = match action.kind {
        ActionKind::Button => {
            let mouse = [Key::MouseLeft, Key::MouseRight, Key::MouseMiddle, Key::Escape];
            let controller = Key::ALL.iter().copied().filter(|key| key.is_on_controller());
            let keys = mouse.into_iter().chain(controller).map(Binding::Key);
            ("Press a key or button...", keys.collect::<Vec<_>>())
        }
        ActionKind::Direction => {
            let sticks = [Stick::Left, Stick::Right].map(Binding::Stick);
            let keys = [Binding::WASD, Binding::ARROWS];
            ("Press four keys...", [&keys[..], &sticks[..], &[Binding::D_PAD]].concat())
        }
    };
    let is_free = |binding: &Binding| action.everything().all(|other| other != *binding);
    let free: Vec<Binding> = all.into_iter().filter(is_free).collect();
    let entry =
        |icon, text: &str| Entry { icon: Some(icon), text: text.to_owned(), ..Entry::default() };
    let second = match action.kind {
        ActionKind::Button => vec![(None, "Press a key for a second person...")],
        ActionKind::Direction => vec![
            (None, "Press four keys for a second person..."),
            (Some(Binding::ARROWS), "Arrow keys for a second person"),
        ],
    };
    let is_new = |(binding, _): &(Option<Binding>, &str)| {
        binding.is_none_or(|binding| !action.second.contains(&binding))
    };
    let second: Vec<_> = second.into_iter().filter(is_new).collect();
    let mut entries = vec![entry(Icon::Target, press)];
    entries.extend(second.iter().map(|(_, text)| entry(Icon::Keyboard, text)));
    let mut last = None;
    for binding in &free {
        let icon = icon_of(*binding);
        let separate = last != Some(icon);
        last = Some(icon);
        entries.push(Entry {
            icon: Some(icon),
            text: binding.label(),
            separate,
            ..Entry::default()
        });
    }
    let place = ui.menu(menu, button, &entries)?;
    let name = action.name.clone();
    Some(match place.checked_sub(1) {
        None => Done::Press { action: action.clone(), is_second: false },
        Some(place) if place < second.len() => match second[place].0 {
            None => Done::Press { action: action.clone(), is_second: true },
            Some(binding) => Done::AddSecondKey(name, binding),
        },
        Some(place) => Done::AddKey(name, free[place - second.len()]),
    })
}

fn answer(workspace: &mut Workspace, done: Done) {
    match done {
        Done::Rename(old, new) => {
            let renamed = workspace.rename_action(&old, &new);
            workspace.check_done(renamed);
        }
        Done::Remove(name) => workspace.remove_action(&name),
        Done::AddKey(name, binding) => workspace.add_key(&name, binding),
        Done::RemoveKey(name, place) => workspace.remove_key(&name, place),
        Done::AddSecondKey(name, binding) => workspace.add_second_key(&name, binding),
        Done::Press { action, is_second } => {
            let new = NewKey { is_second, ..NewKey::new(&action) };
            workspace.view.dialogs.open(Dialog::NewKey(new));
        }
    }
}

/// The user is about to press a key for an action.
pub struct NewKey {
    action: String,
    kind: ActionKind,
    choosing: Choosing,
    /// Whether it is for a second person at the same keyboard.
    is_second: bool,
    /// The click that opened it does not count.
    is_new: bool,
}

impl NewKey {
    fn new(Action { name, kind, .. }: &Action) -> NewKey {
        let choosing = Choosing::new(*kind);
        NewKey { action: name.clone(), kind: *kind, choosing, is_second: false, is_new: true }
    }
}

/// Returns what still waits for a key.
pub fn ask_for_key(workspace: &mut Workspace, ui: &mut Ui, mut new: NewKey) -> Option<NewKey> {
    let (title, text) = match new.kind {
        ActionKind::Button => (
            format!("Press a key for {}", new.action),
            "A key, a mouse button or a button of a controller. Esc cancels.".to_owned(),
        ),
        ActionKind::Direction => {
            let way = ["up", "left", "down", "right"][new.choosing.keys().len().min(3)];
            let pressed: Vec<&str> = new.choosing.keys().iter().map(|key| key.label()).collect();
            let pressed = pressed.join(" ");
            let text = "One after the other: up, left, down, right. Or push a stick. Esc cancels.";
            (format!("Press the key for {way}"), format!("{text}\n{pressed}"))
        }
    };
    let cancels = dialog(ui, &title, [440.0, 150.0], |ui, mut area| {
        for line in text.lines() {
            ui.paragraph(&mut area, line, Style::Body, ui.theme.muted);
        }
        buttons(ui, area, &["Cancel"]).is_some()
    });
    if cancels || ui.input.escape {
        return None;
    }
    if std::mem::take(&mut new.is_new) {
        return Some(new);
    }
    let Some(binding) = new.choosing.look(&workspace.keys) else { return Some(new) };
    if !new.is_second {
        workspace.add_key(&new.action, binding);
    } else if binding.is_on_controller() {
        // A second person has a whole controller, and not a part of one.
        return Some(NewKey { choosing: Choosing::new(new.kind), ..new });
    } else {
        workspace.add_second_key(&new.action, binding);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controller_that_cannot_shake_is_named() {
        let one = |can_shake| {
            let mut one = Gamepad::default();
            (one.name, one.can_shake) = ("Pad".to_owned(), can_shake);
            one
        };
        assert_eq!(about_controllers(&[]), "No controller connected");
        assert_eq!(about_controllers(&[one(true)]), "Pad");
        assert_eq!(about_controllers(&[one(false)]), "Pad, cannot shake");
        assert_eq!(about_controllers(&[one(true), one(true)]), "2 controllers");
        assert_eq!(about_controllers(&[one(true), one(false)]), "2 controllers, 1 cannot shake");
    }
}
