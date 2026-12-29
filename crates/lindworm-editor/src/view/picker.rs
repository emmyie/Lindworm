use lindworm_ui::{Icon, Id, Key, Rect, Style, Ui};

use super::component_icon;
use super::dialogs::{Dialog, NewFile, NewKind};
use crate::names::{ComponentNames, fits, title};
use crate::workspace::Workspace;

const WIDTH: f32 = 350.0;
const TALL_ROW: f32 = 40.0;
const HEADING: f32 = 25.0;

/// The list of components to add.
#[derive(Default)]
pub struct Picker {
    search: String,
    /// Counts only what can be chosen.
    marked: usize,
}

/// One component in the list.
struct Offer {
    name: String,
    about: String,
    /// All selected objects have it already.
    is_there: bool,
}

/// What the user chose.
enum Chosen {
    Add(String),
    Create,
}

fn menu() -> Id {
    Id::new("add component")
}

pub fn open(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.view.picker = Picker::default();
    ui.open(menu());
    ui.type_in(menu().with("search"), "");
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, anchor: Rect) {
    if !ui.is_open(menu()) {
        return;
    }
    let mut picker = std::mem::take(&mut workspace.view.picker);
    let typed = picker.search.trim().to_owned();
    let [own, blocks] = offers(workspace, &typed);
    let is_known = ComponentNames::of_existing(&typed)
        .is_ok_and(|names| workspace.component(&names.table).is_some());
    // Without a name, a dialog asks for one.
    let offers_new = typed.is_empty() || !is_known;

    let rows = own.len() + blocks.len() + usize::from(offers_new);
    let headings =
        [&own, &blocks].iter().filter(|group| !group.is_empty()).count() + usize::from(offers_new);
    let height = rows as f32 * TALL_ROW + headings as f32 * HEADING + 82.0;
    let size = [WIDTH, height.min(500.0)];
    let chosen = ui.menu_area(menu(), anchor, size, |ui, area| {
        let mut area = area.inset(8.0, 8.0);
        let field = menu().with("search");
        let hint = "Search, or name a new one";
        if ui.live_field(field, area.cut_top(28.0), &mut picker.search, hint) {
            picker.marked = 0;
        }
        let keys = area.cut_bottom(22.0);
        let text = "Enter adds it, Shift Enter adds it and stays open";
        ui.text_at(keys, text, Style::Small, ui.theme.faint, 0.0);
        area.cut_top(3.0);

        let can_choose = |offer: &&Offer| !offer.is_there;
        let free = own.iter().chain(&blocks).filter(can_choose).count();
        let choices = free + usize::from(offers_new);
        let walks = ui.input.key(Key::Down) || ui.input.key(Key::Up);
        if ui.input.key(Key::Down) {
            picker.marked += 1;
        }
        if ui.input.key(Key::Up) {
            picker.marked = picker.marked.saturating_sub(1);
        }
        picker.marked = picker.marked.min(choices.saturating_sub(1));
        let is_done = ui.input.key(Key::Enter);
        let mut chosen = None;
        let list = menu().with("list");
        let mut goal = None;
        ui.scroll(list, area, |ui, content| {
            let mut rest = content;
            let mut place = 0;
            for (heading, group) in [("Your code", &own), ("Building blocks", &blocks)] {
                if group.is_empty() {
                    continue;
                }
                show_heading(ui, &mut rest, heading);
                for offer in group {
                    let row = rest.cut_top(TALL_ROW);
                    let icon = component_icon(&offer.name);
                    let name = title(&offer.name);
                    if offer.is_there {
                        show_offer(ui, row, icon, &name, &offer.about, Look::There);
                        continue;
                    }
                    let is_marked = place == picker.marked;
                    let look = if is_marked { Look::Marked } else { Look::Free };
                    let clicked = show_offer(ui, row, icon, &name, &offer.about, look);
                    if is_marked {
                        goal = Some(row.top - content.top);
                    }
                    if clicked || is_done && is_marked {
                        chosen = Some(Chosen::Add(offer.name.clone()));
                    }
                    place += 1;
                }
            }
            if offers_new {
                show_heading(ui, &mut rest, "New");
                let name = match typed.as_str() {
                    "" => "New component in Rust".to_owned(),
                    name => format!("Create \u{201c}{name}\u{201d} in Rust"),
                };
                let row = rest.cut_top(TALL_ROW);
                let is_marked = place == picker.marked;
                let look = if is_marked { Look::Marked } else { Look::Free };
                let about = "Makes the file and opens it";
                if is_marked {
                    goal = Some(row.top - content.top);
                }
                if show_offer(ui, row, Icon::Plus, &name, about, look) || is_done && is_marked {
                    chosen = Some(Chosen::Create);
                }
            }
            rest.top - content.top
        });
        if let Some(top) = goal.filter(|_| walks) {
            ui.scroll_to(list, area.height, top, TALL_ROW);
        }
        chosen
    });
    workspace.view.picker = picker;
    if let Some(chosen) = chosen.flatten() {
        carry_out(workspace, ui, chosen, &typed);
    }
}

fn carry_out(workspace: &mut Workspace, ui: &mut Ui, chosen: Chosen, typed: &str) {
    match chosen {
        Chosen::Add(name) => {
            workspace.add_component(&name);
            workspace.view.inspector.marked = Some(name.clone());
            if !ui.input.shift {
                ui.close();
                ui.finish_typing();
            }
        }
        Chosen::Create => {
            ui.close();
            ui.finish_typing();
            // Enter would also reach the new code, which is drawn after this.
            ui.input.keys.clear();
            // The dialog helps if there is no name, or one that cannot be used.
            if typed.is_empty() || workspace.new_component(typed, "src").is_err() {
                let new = NewFile::new(NewKind::Component, "src".to_owned()).named(typed);
                workspace.view.dialogs.open(Dialog::NewFile(new));
            }
        }
    }
}

/// The user's own components, and those of the engine.
fn offers(workspace: &Workspace, typed: &str) -> [Vec<Offer>; 2] {
    let filter = typed.to_lowercase();
    let have_all =
        |name: &str| workspace.selected_whole().all(|object| object.part(name).is_some());
    let mut groups = [Vec::new(), Vec::new()];
    for info in workspace.components() {
        let about = info.doc.lines().next().unwrap_or_default().to_owned();
        let is_named = fits(&info.name, typed);
        if is_named || about.to_lowercase().contains(&filter) {
            let is_there = have_all(&info.name);
            let group = &mut groups[usize::from(workspace.is_block(&info.name))];
            // The best matches are at the top, and what cannot be added at the end.
            let offer = Offer { name: info.name.clone(), about, is_there };
            group.push((is_there, !is_named, offer));
        }
    }
    groups.map(|mut group| {
        group.sort_by_key(|(is_there, is_worse, _)| (*is_there, *is_worse));
        group.into_iter().map(|(_, _, offer)| offer).collect()
    })
}

fn show_heading(ui: &mut Ui, rest: &mut Rect, text: &str) {
    let row = rest.cut_top(HEADING).inset(8.0, 0.0);
    ui.text(row, text, Style::Small, ui.theme.faint);
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Free,
    Marked,
    There,
}

/// Returns whether it was clicked.
fn show_offer(ui: &mut Ui, row: Rect, icon: Icon, name: &str, about: &str, look: Look) -> bool {
    if look == Look::Marked {
        ui.round(row, ui.accent.opacity(0.22));
    } else if look == Look::Free && ui.hovers(row) {
        ui.round(row, ui.theme.raised);
    }
    let (color, muted) = match look {
        Look::There => (ui.theme.faint, ui.theme.faint),
        _ => (ui.theme.text, ui.theme.muted),
    };
    let mut inside = row.inset(8.0, 3.0);
    ui.icon(inside.cut_left(18.0), icon, 16.0, muted);
    inside.cut_left(9.0);
    let first = inside.cut_top(18.0);
    ui.text(first, name, Style::Body, color);
    if look == Look::There {
        ui.text_at(first, "on it already", Style::Small, ui.theme.faint, 1.0);
    }
    ui.text(inside, about, Style::Small, muted);
    ui.tip(row, about);
    look != Look::There && ui.clicks(row)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, Screen};
    use lindworm_ui::Theme;

    use super::*;
    use crate::project::{Builder, Folder};

    /// The name of a component that there is offers no new one, so the arrow keys
    /// must not go past the last offer.
    #[test]
    fn the_arrow_keys_stop_at_the_last_row_that_is_there() {
        let root = std::env::temp_dir().join(format!("lindworm-picker-{}", std::process::id()));
        Folder::create(&root, "Picker").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let object = workspace.add_object("Thing", None, [0.0; 2], Vec::new());
        let mut ui = Ui::new(Theme::default());
        open(&mut workspace, &mut ui);
        let mut frame = |text: &str, key: Option<Key>| {
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            ui.begin(&Controls::default(), screen, Duration::from_millis(16));
            text.clone_into(&mut ui.input.text);
            ui.input.keys.extend(key);
            show(&mut workspace, &mut ui, Rect::new(900.0, 100.0, 60.0, 24.0));
            ui.end();
        };
        frame("collider", None);
        for key in std::iter::repeat_n(Key::Down, 20).chain([Key::Enter]) {
            frame("", Some(key));
        }
        let parts = workspace.document.scene().get(object).unwrap().parts.len();
        assert_eq!(parts, 2, "its place, and what Enter added");
        std::fs::remove_dir_all(root).unwrap();
    }
}
