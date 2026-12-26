use std::path::PathBuf;

use lindworm_plugin::Menu;
use lindworm_ui::{Button, Entry, Icon, Id, Rect, Style, Ui};

use super::settings::{ThemeChoice, choose_theme};
use super::{Around, Dialog, entry_for};
use crate::actions::{self, Action, ActionInfo, Request};
use crate::findings::Goal;
use crate::names::title;
use crate::run::Phase;
use crate::workspace::{Screen, Workspace};

const MENUS: [(&str, Menu); 6] = [
    ("Edit", Menu::Edit),
    ("Object", Menu::Object),
    ("Code", Menu::Code),
    ("View", Menu::View),
    ("Game", Menu::Game),
    ("Help", Menu::Help),
];
/// How many other projects the menu lists.
const MOST_RECENT: usize = 5;

pub fn show(
    workspace: &mut Workspace,
    ui: &mut Ui,
    around: &mut Around,
    mut bar: Rect,
) -> Option<Request> {
    ui.fill(bar, ui.theme.bar);
    let whole = bar;
    bar.cut_left(10.0);
    let mark = bar.cut_left(26.0);
    ui.icon(mark, Icon::Worm, 22.0, ui.accent);
    bar.cut_left(4.0);

    let mut chosen = None;
    let saved = if workspace.is_saved() { "" } else { " \u{2022}" };
    let name = format!("{}{saved}", workspace.folder.name());
    let mut other = None;
    let others = around.recent.iter().filter(|root| *root != workspace.folder.root());
    let others: Vec<&PathBuf> = others.take(MOST_RECENT).collect();
    match menu(workspace, ui, &mut bar, &name, Menu::Project, &others) {
        Some(Chosen::Action(action)) => chosen = Some(action),
        Some(Chosen::Project(root)) => other = Some(root),
        None => {}
    }
    for (name, which) in MENUS {
        if let Some(Chosen::Action(action)) = menu(workspace, ui, &mut bar, name, which, &[]) {
            chosen = Some(action);
        }
    }
    show_screens(workspace, ui, whole);

    bar.cut_right(10.0);
    chosen = show_play_buttons(workspace, ui, &mut bar).or(chosen);
    bar.cut_right(6.0);
    let search = bar.cut_right(30.0).middle(30.0, 28.0);
    if super::action_button(workspace, ui, search, Action::Search) {
        chosen = Some(Action::Search);
    }
    let look = bar.cut_right(30.0).middle(30.0, 28.0);
    if ui.icon_button(look, Icon::Palette, "Theme", false) {
        ui.open(Id::new("themes"));
    }
    chosen = show_themes(workspace, ui, look, around).or(chosen);
    let settings = bar.cut_right(30.0).middle(30.0, 28.0);
    if super::action_button(workspace, ui, settings, Action::Settings) {
        chosen = Some(Action::Settings);
    }

    show_build(workspace, ui, bar);
    if let Some(root) = other {
        return workspace.leave(Request::Open(root));
    }
    chosen.and_then(|action| actions::perform(workspace, ui, action))
}

/// All themes, and below them what plugins can do with them.
fn show_themes(
    workspace: &mut Workspace,
    ui: &mut Ui,
    button: Rect,
    around: &mut Around,
) -> Option<Action> {
    let of_themes = |info: &&ActionInfo| info.menu == Menu::Themes;
    let infos: Vec<ActionInfo> =
        workspace.commands.all().iter().filter(of_themes).copied().collect();
    let more: Vec<Entry> = infos.iter().map(|info| entry_for(workspace, info)).collect();
    match choose_theme(ui, Id::new("themes"), button, around.themes, more)? {
        ThemeChoice::Chosen(result) => {
            workspace.check_done(result);
            None
        }
        ThemeChoice::More(place) => Some(infos[place].action),
    }
}

enum Chosen {
    Action(Action),
    /// Another project, which is opened instead.
    Project(PathBuf),
}

fn menu_id(which: Menu) -> Id {
    Id::new(("menu", which as u32))
}

fn menu(
    workspace: &Workspace,
    ui: &mut Ui,
    bar: &mut Rect,
    name: &str,
    which: Menu,
    projects: &[&PathBuf],
) -> Option<Chosen> {
    let style = if which == Menu::Project { Style::Strong } else { Style::Body };
    let width = ui.text_width(name, style) + 18.0;
    let button = bar.cut_left(width).middle(width, 28.0);
    let id = menu_id(which);
    let hovered = ui.hovers(button);
    // While one of them is open, the mouse only has to point at the next.
    let is_other_open = ui.is_open(menu_id(Menu::Project))
        || MENUS.iter().any(|(_, menu)| ui.is_open(menu_id(*menu)));
    if ui.clicks(button) || hovered && is_other_open && !ui.is_open(id) {
        ui.open(id);
    }
    let is_open = ui.is_open(id);
    if hovered || is_open {
        ui.round(button, ui.theme.raised);
    }
    let color =
        if hovered || is_open || which == Menu::Project { ui.theme.text } else { ui.theme.muted };
    ui.text_at(button, name, style, color, 0.5);
    if !is_open {
        return None;
    }
    let infos: Vec<_> = workspace.commands.all().iter().filter(|info| info.menu == which).collect();
    let mut entries: Vec<Entry> = infos.iter().map(|info| entry_for(workspace, info)).collect();
    // Those of plugins come after all others.
    if let Some(place) = infos.iter().position(|info| !info.plugin.is_empty()) {
        entries[place].separate = true;
    }
    // Other projects go below "New project" and "Open project".
    let start = 2;
    if which == Menu::Project {
        entries[start].separate = true;
    }
    for (place, root) in projects.iter().enumerate() {
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        let entry = Entry { text: title(&name), hint: "Open".to_owned(), ..Entry::default() };
        entries.insert(start + place, entry);
    }
    let chosen = ui.menu(id, button, &entries)?;
    let project = chosen.checked_sub(start).and_then(|place| projects.get(place));
    if let Some(root) = project {
        return Some(Chosen::Project((*root).clone()));
    }
    let place = if chosen < start { chosen } else { chosen - projects.len() };
    Some(Chosen::Action(infos[place].action))
}

/// The switch between the screens, in the middle of the window.
fn show_screens(workspace: &mut Workspace, ui: &mut Ui, bar: Rect) {
    let screens = [
        (Icon::Shapes, "Scene", Screen::Scene, Action::ShowScene),
        (Icon::Code, "Code", Screen::Code, Action::ShowCode),
        (Icon::Keyboard, "Input", Screen::Input, Action::ShowInput),
        (Icon::Table, "Data", Screen::Data, Action::ShowData),
        (Icon::Rewind, "Play", Screen::Play, Action::ShowPlay),
    ];
    let mut group = bar.middle(440.0, 30.0);
    ui.round(group, ui.theme.field);
    for (icon, name, screen, action) in screens {
        let button = group.cut_left(88.0).inset(2.0, 2.0);
        let look = if workspace.screen == screen { Button::On } else { Button::Plain };
        if ui.button(button, look, Some(icon), name) {
            actions::perform(workspace, ui, action);
        }
    }
}

fn show_play_buttons(workspace: &Workspace, ui: &mut Ui, bar: &mut Rect) -> Option<Action> {
    let mut chosen = None;
    let phase = workspace.run.phase();
    let is_watching = workspace.run.is_watching();
    let (icon, text, action) = match phase {
        Phase::Frozen if is_watching => (Icon::Pause, "Freeze", Action::FreezeOrPlayOn),
        Phase::Stopped => (Icon::Play, "Play", Action::PlayOrStop),
        Phase::Running => (Icon::Pause, "Freeze", Action::FreezeOrPlayOn),
        Phase::Frozen => (Icon::Play, "Play on", Action::FreezeOrPlayOn),
    };
    // The last build failed, so Play starts the program from before it.
    let is_old = phase == Phase::Stopped && workspace.builder.has_errors();
    let is_possible = actions::is_possible(workspace, action);
    let text = if is_old && is_possible { "Play old build" } else { text };
    let width = ui.button_width(Some(icon), text);
    let main = bar.cut_right(width).middle(width, 28.0);
    let look = match (is_possible, is_old) {
        (false, _) => Button::Raised,
        (true, true) => Button::Careful,
        (true, false) => Button::Main,
    };
    if is_old {
        ui.tip(main, "The code has errors, so this is the game as it was before them.");
    }
    if ui.button(main, look, Some(icon), text) && is_possible {
        chosen = Some(action);
    }
    if phase != Phase::Stopped {
        bar.cut_right(6.0);
        let width = ui.button_width(Some(Icon::Stop), "Stop");
        let stop = bar.cut_right(width).middle(width, 28.0);
        if ui.button(stop, Button::Raised, Some(Icon::Stop), "Stop") {
            chosen = Some(Action::PlayOrStop);
        }
    }
    chosen
}

/// What cargo is doing, or how it went.
fn show_build(workspace: &mut Workspace, ui: &mut Ui, bar: Rect) {
    // The same order as below, where the icon and the words are chosen.
    let is_export =
        workspace.builder.building_for().is_none() && workspace.exporter.progress().is_some();
    let findings = workspace.findings();
    let errors = findings.iter().filter(|finding| finding.is_error).count();
    let theme = &ui.theme;
    let (icon, text, color) = if let Some(time) = workspace.builder.building_for() {
        let text = match workspace.builder.last {
            None => format!("First build, {} s", time.as_secs()),
            Some(_) => "Building".to_owned(),
        };
        (Icon::Hammer, text, theme.warning)
    } else if let Some((platform, _, time)) = workspace.exporter.progress() {
        let text = format!("Exporting for {}, {} s", platform.name(), time.as_secs());
        (Icon::Export, text, theme.warning)
    } else if errors > 0 {
        let text = if errors == 1 { "1 error".to_owned() } else { format!("{errors} errors") };
        (Icon::Error, text, theme.bad)
    } else {
        let time = workspace.builder.last.map_or(0.0, |time| time.as_secs_f32());
        let text =
            if time < 0.2 { "Up to date".to_owned() } else { format!("Built in {time:.1} s") };
        (Icon::Check, text, theme.good)
    };
    let width = ui.text_width(&text, Style::Small);
    let mut area = bar;
    let button = area.cut_right(width + 36.0).middle(width + 36.0, 28.0);
    ui.tip(button, if is_export { "Show the export" } else { "Show the problems" });
    let is_clicked = ui.button(button, Button::Plain, None, "");
    if is_clicked && is_export {
        workspace.view.dialogs.open(Dialog::Export);
    } else if is_clicked {
        workspace.view.show_problems();
        let first = findings.iter().find(|finding| finding.is_error);
        if let Some(Goal::Code(file, line, column)) = first.map(|finding| &finding.goal) {
            workspace.show_code(file, Some((*line, *column)));
        }
    }
    let mut area = button;
    area.cut_right(8.0);
    let words = area.cut_right(width);
    ui.text(words, &text, Style::Small, ui.theme.muted);
    area.cut_right(6.0);
    ui.icon(area.cut_right(14.0), icon, 14.0, color);
}
