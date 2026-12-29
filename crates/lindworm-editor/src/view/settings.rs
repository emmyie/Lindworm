//! The window with all settings, over an open project or the start screen.

use lindworm_app::{Controls, KeyCode};
use lindworm_plugin::{Menu, Themes};
use lindworm_ui::{Button, Cap, Entry, Icon, Id, ROW, Rect, Shortcut, Style, Ui};

use super::game_rows::{self, GamePage, GameRow};
use super::plugin_rows::{OwnPage, show_setting};
use crate::actions::{Action, ActionInfo};
use crate::commands::Commands;
use crate::own::OwnPlugins;
use crate::plugins::Plugins;
use crate::project::GAME_SETTINGS;
use crate::settings::Settings;
use crate::sounds::Loudness;
use crate::themes::ThemeFiles;

const SIZE: [f32; 2] = [820.0, 600.0];
const PAGES_WIDTH: f32 = 150.0;
const LINE: f32 = 34.0;
/// Where the controls at the right of a line begin, seen from its right end.
const CONTROLS: f32 = 260.0;
/// The space left of them for an arrow that sets a value back.
const ARROW: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Project,
    Editor,
    Keys,
    Plugins,
}

impl Page {
    const ALL: [Page; 4] = [Page::Project, Page::Editor, Page::Keys, Page::Plugins];

    fn name(self) -> &'static str {
        match self {
            Page::Project => "Project",
            Page::Editor => "Editor",
            Page::Keys => "Keys",
            Page::Plugins => "Plugins",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Project => Icon::Folder,
            Page::Editor => Icon::Settings,
            Page::Keys => Icon::Keyboard,
            Page::Plugins => Icon::Box,
        }
    }
}

/// One setting. The search looks through all of them.
#[derive(Clone, Copy)]
enum Row {
    Game(GameRow),
    Theme,
    Volume,
    Mute,
    Key(ActionInfo),
    /// The place in the list of plugins.
    Plugin(usize),
    /// The place of the plugin, and of the setting in its list.
    PluginSetting(usize, usize),
}

/// What the window reads and changes.
pub struct Reach<'a> {
    pub settings: &'a mut Settings,
    pub themes: &'a mut ThemeFiles,
    pub plugins: &'a mut Plugins,
    pub own_plugins: &'a mut OwnPlugins,
    pub commands: &'a Commands,
    /// The settings of the project, if one is open.
    pub game: Option<GamePage<'a>>,
}

/// What the user did with the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    StaysOpen,
    Closed,
    /// It closes, and a plugin does this. See [`Action::Plugin`].
    Plugin(usize, usize),
    /// It closes, and the editor starts again.
    Restart,
}

/// What a page wants from the rest of the editor.
enum Wanted {
    Action(Action),
    Restart,
}

pub struct SettingsWindow {
    page: Page,
    search: String,
    /// The action that gets the next key that is pressed.
    waits_for: Option<Action>,
    /// A key that was pressed for an action, but does something else already.
    taken: Option<(Action, Shortcut)>,
    problem: Option<String>,
    own_page: OwnPage,
    /// What is typed into a list to find something there.
    typed: String,
    /// The click that opened it is still going on.
    is_new: bool,
}

impl Default for SettingsWindow {
    fn default() -> SettingsWindow {
        SettingsWindow {
            page: Page::Editor,
            search: String::new(),
            waits_for: None,
            taken: None,
            problem: None,
            own_page: OwnPage::default(),
            typed: String::new(),
            is_new: true,
        }
    }
}

impl SettingsWindow {
    pub fn of_project() -> SettingsWindow {
        SettingsWindow { page: Page::Project, ..SettingsWindow::default() }
    }

    pub fn show(&mut self, ui: &mut Ui, controls: &Controls, reach: &mut Reach) -> Outcome {
        // Before anything is drawn, so that a click on another key starts anew.
        let takes_escape = self.take_key(ui, controls, reach);
        let was_typing = ui.was_typing();
        let [width, height] = ui.window_size();
        let window = Rect::new(0.0, 0.0, width, height);
        let area = window.middle(SIZE[0].min(width - 40.0), SIZE[1].min(height - 40.0));
        let outcome = ui.over(window, |ui| {
            ui.fill(window, ui.theme.window.opacity(0.6));
            ui.floating_box(area);
            let mut inside = area.inset(20.0, 16.0);
            let mut top = inside.cut_top(30.0);
            let close = top.cut_right(28.0).middle(26.0, 26.0);
            top.cut_right(10.0);
            let search = top.cut_right(CONTROLS).inset(0.0, 1.0);
            ui.text(top, "Settings", Style::Title, ui.theme.text);
            let field = Id::new("search settings");
            if ui.live_field(field, search, &mut self.search, "Search all settings") {
                ui.scroll_to(Id::new("settings"), 0.0, 0.0, 0.0);
                self.stop_waiting();
            }
            let is_closed = ui.icon_button(close, Icon::Close, "Close (Esc)", false);
            inside.cut_top(12.0);
            let pages = inside.cut_left(PAGES_WIDTH);
            inside.cut_left(22.0);
            if let Some(problem) = &self.problem {
                ui.text(inside.cut_bottom(22.0), problem, Style::Small, ui.theme.bad);
            }
            let wanted = self.show_rows(ui, inside, reach);
            // After the rows, so that a field has handed over its text before a click here
            // shows another page.
            self.show_pages(ui, pages, reach);
            match wanted {
                Some(Wanted::Restart) => Outcome::Restart,
                Some(Wanted::Action(Action::Plugin(plugin, action))) => {
                    Outcome::Plugin(plugin, action)
                }
                _ if is_closed => Outcome::Closed,
                _ => Outcome::StaysOpen,
            }
        });
        let is_outside = ui.input.clicked && !area.contains(ui.input.mouse) && !ui.has_menu();
        let is_left = ui.input.escape && !takes_escape && !was_typing
            || is_outside && !std::mem::take(&mut self.is_new);
        self.is_new = false;
        if is_left && outcome == Outcome::StaysOpen { Outcome::Closed } else { outcome }
    }

    fn stop_waiting(&mut self) {
        self.waits_for = None;
        self.taken = None;
    }

    /// Gives the key that was pressed to the action that waits for one. Returns whether
    /// Esc was meant for this, and not for the window.
    fn take_key(&mut self, ui: &Ui, controls: &Controls, reach: &mut Reach) -> bool {
        if ui.input.escape {
            let had_one = self.waits_for.is_some() || self.taken.is_some();
            self.stop_waiting();
            return had_one;
        }
        // After a click into the search, for example.
        if ui.is_typing() {
            self.stop_waiting();
        }
        let Some(action) = self.waits_for else { return false };
        let Some(shortcut) = Shortcut::pressed(&ui.input, controls) else { return false };
        self.wish(action, shortcut, reach);
        false
    }

    /// Gives the action this key, or asks first if something else has it.
    fn wish(&mut self, action: Action, shortcut: Shortcut, reach: &mut Reach) {
        self.stop_waiting();
        self.problem = None;
        let info = reach.commands.all().iter().find(|info| info.action == action);
        let is_first = info.is_some_and(|info| info.first_shortcut == Some(shortcut));
        if has_fixed_meaning(shortcut) && !is_first {
            let text = format!("{} always does the same and cannot be used.", shortcut.text());
            self.problem = Some(text);
            return;
        }
        match reach.commands.user_of(shortcut) {
            Some(user) if user.action != action => self.taken = Some((action, shortcut)),
            _ => choose(reach, action, Some(shortcut)),
        }
    }

    fn show_pages(&mut self, ui: &mut Ui, mut area: Rect, reach: &Reach) {
        for page in Page::ALL {
            if page == Page::Project && reach.game.is_none() {
                continue;
            }
            let row = area.cut_top(32.0);
            area.cut_top(2.0);
            let is_shown = self.page == page && self.search.trim().is_empty();
            let glow = ui.fade(Id::new(("settings page", page.name())), ui.hovers(row));
            let fill =
                if is_shown { ui.accent.opacity(0.18) } else { ui.theme.raised.opacity(glow) };
            ui.round(row, fill);
            let mut inside = row.inset(10.0, 0.0);
            let color = if is_shown { ui.accent } else { ui.theme.muted };
            ui.icon(inside.cut_left(16.0), page.icon(), 16.0, color);
            inside.cut_left(9.0);
            let color = if is_shown { ui.theme.text } else { ui.theme.muted };
            ui.text(inside, page.name(), Style::Body, color);
            if ui.clicks(row) {
                self.page = page;
                self.search.clear();
                self.problem = None;
                self.stop_waiting();
                ui.scroll_to(Id::new("settings"), 0.0, 0.0, 0.0);
            }
        }
    }

    /// Shows one page, or all that fits to the search.
    fn show_rows(&mut self, ui: &mut Ui, area: Rect, reach: &mut Reach) -> Option<Wanted> {
        let typed = self.search.trim().to_lowercase();
        let pages: Vec<Page> = if typed.is_empty() { vec![self.page] } else { Page::ALL.to_vec() };
        let mut wanted = None;
        ui.scroll(Id::new("settings"), area, |ui, content| {
            let mut rest = content;
            rest.cut_right(12.0);
            match pages.as_slice() {
                [Page::Keys] => show_about_keys(ui, &mut rest, reach),
                [Page::Project] => show_about_project(ui, &mut rest, reach),
                _ => {}
            }
            let mut last = "";
            let mut is_empty = true;
            let all: Vec<_> = pages.iter().flat_map(|page| rows(*page, reach)).collect();
            for (group, row) in all {
                if !typed.is_empty() && !fits(row, group, &typed, reach) {
                    continue;
                }
                is_empty = false;
                if group != last {
                    let is_first = std::mem::replace(&mut last, group).is_empty();
                    rest.cut_top(if is_first { 0.0 } else { 14.0 });
                    ui.text(rest.cut_top(26.0), group, Style::Strong, ui.accent);
                }
                let action = self.show_row(ui, &mut rest, row, reach);
                wanted = action.map(Wanted::Action).or(wanted.take());
            }
            if pages == [Page::Plugins]
                && reach.own_plugins.folder().is_some()
                && self.own_page.show(ui, &mut rest, reach.own_plugins)
            {
                wanted = Some(Wanted::Restart);
            }
            if is_empty {
                let text = "No setting fits to that.";
                ui.text(rest.cut_top(LINE), text, Style::Body, ui.theme.faint);
            }
            rest.top - content.top + 8.0
        });
        wanted
    }

    fn show_row(
        &mut self,
        ui: &mut Ui,
        rest: &mut Rect,
        row: Row,
        reach: &mut Reach,
    ) -> Option<Action> {
        match row {
            Row::Game(row) => {
                if let Some(page) = &mut reach.game {
                    game_rows::show(ui, rest, row, page, &mut self.typed);
                }
                None
            }
            Row::Theme => self.show_theme(ui, rest, reach),
            Row::Volume => {
                let about = "Only in the editor, for all projects";
                let (area, arrow) = line(ui, rest, "Volume", about);
                let volume = reach.settings.loudness.volume;
                let first = Loudness::default().volume;
                if volume != first && reset_button(ui, arrow, "Use the first volume again") {
                    reach.settings.loudness.volume = first;
                    return None;
                }
                if let Some(volume) = ui.slider(Id::new("volume setting"), area, volume) {
                    reach.settings.loudness = Loudness { volume, is_muted: false };
                }
                None
            }
            Row::Mute => {
                let (mut area, _) =
                    line(ui, rest, "Mute the game", "Runs in the editor are silent");
                let area = area.cut_right(36.0);
                let is_muted = &mut reach.settings.loudness.is_muted;
                *is_muted ^= ui.switch(Id::new("mute setting"), area, *is_muted);
                None
            }
            Row::Key(info) => {
                self.show_key(ui, rest, &info, reach);
                None
            }
            Row::Plugin(place) => {
                show_plugin(ui, rest, place, reach);
                None
            }
            Row::PluginSetting(place, setting) => {
                let name = reach.plugins.list().nth(place).map_or("", |plugin| plugin.name);
                if let Some(mut values) = reach.plugins.values(place).cloned() {
                    let setting = values.settings().get(setting)?;
                    show_setting(ui, rest, name, setting, &mut values);
                    reach.plugins.set_values(place, values);
                }
                None
            }
        }
    }

    fn show_theme(&mut self, ui: &mut Ui, rest: &mut Rect, reach: &mut Reach) -> Option<Action> {
        let (area, _) = line(ui, rest, "Theme", "The colors of the editor");
        let name = reach.themes.name().to_owned();
        let menu = Id::new("theme setting");
        if ui.button(area.inset(0.0, 2.0), Button::Raised, Some(Icon::Palette), &name) {
            ui.open(menu);
        }
        let choice = choose_theme(ui, menu, area, reach.themes, Vec::new());
        if let Some(ThemeChoice::Chosen(result)) = choice {
            self.problem = result.err();
        }
        // Their panel needs a project behind the window.
        reach.game.as_ref()?;
        let of_themes = |info: &&ActionInfo| info.menu == Menu::Themes;
        let mut wanted = None;
        for info in reach.commands.all().iter().filter(of_themes) {
            let mut row = rest.cut_top(LINE).inset(0.0, 2.0);
            let button = row.cut_right(CONTROLS);
            if ui.button(button, Button::Plain, info.icon, info.name) {
                wanted = Some(info.action);
            }
        }
        wanted
    }

    fn show_key(&mut self, ui: &mut Ui, rest: &mut Rect, info: &ActionInfo, reach: &mut Reach) {
        let row = rest.cut_top(ROW + 2.0);
        let is_hovered = ui.hovers(row);
        if is_hovered {
            ui.round(row.inset(-6.0, 0.0), ui.theme.raised.opacity(0.5));
        }
        let mut inside = row;
        let shortcut = reach.commands.shortcut(info.action);
        let is_waiting = self.waits_for == Some(info.action);
        let text = match shortcut {
            _ if is_waiting => "Press a key, or Esc".to_owned(),
            Some(shortcut) => shortcut.text(),
            None => "none".to_owned(),
        };
        let area = inside.cut_right(ui.text_width(&text, Style::Small) + 20.0);
        let chip = area.inset(0.0, 3.0);
        let (fill, color) = match shortcut {
            _ if is_waiting => (ui.accent.opacity(0.3), ui.theme.text),
            Some(_) => (ui.theme.raised_hover, ui.theme.text),
            None => (ui.theme.raised.opacity(0.4), ui.theme.faint),
        };
        ui.round(chip, fill);
        ui.text_at(chip, &text, Style::Small, color, 0.5);
        // It would cover the question that comes below the row.
        if !is_waiting && self.taken.is_none() {
            ui.tip(area, "Click, and then press another key");
        }
        if ui.clicks(area) {
            self.stop_waiting();
            self.problem = None;
            self.waits_for = Some(info.action);
        }
        inside.cut_right(4.0);
        if shortcut != info.first_shortcut {
            let first = info.first_shortcut;
            let back = inside.cut_right(24.0).middle(22.0, 22.0);
            let tip = match first {
                Some(first) => format!("Use {} again", first.text()),
                None => "Take the key away".to_owned(),
            };
            if ui.icon_button(back, Icon::Undo, &tip, false) {
                match first {
                    Some(first) => self.wish(info.action, first, reach),
                    None => choose(reach, info.action, None),
                }
            }
        } else if shortcut.is_some() && is_hovered && !is_waiting {
            let away = inside.cut_right(24.0).middle(22.0, 22.0);
            if ui.icon_button(away, Icon::Close, "Take the key away", false) {
                choose(reach, info.action, None);
            }
        }
        let icon = inside.cut_left(18.0);
        if let Some(icon_of_action) = info.icon {
            ui.icon(icon, icon_of_action, 14.0, ui.theme.muted);
        }
        inside.cut_left(8.0);
        ui.text(inside, info.name, Style::Body, ui.theme.text);
        if let Some((action, wanted)) = self.taken.filter(|(action, _)| *action == info.action) {
            self.ask_about_taken(ui, rest, action, wanted, reach);
        }
    }

    fn ask_about_taken(
        &mut self,
        ui: &mut Ui,
        rest: &mut Rect,
        action: Action,
        shortcut: Shortcut,
        reach: &mut Reach,
    ) {
        let mut row = rest.cut_top(LINE);
        ui.round(row.inset(-6.0, 0.0), ui.theme.warning.opacity(0.14));
        row.cut_left(4.0);
        let user = reach.commands.user_of(shortcut).map_or("", |info| info.name);
        let take = row.cut_right(ui.button_width(None, "Take it")).inset(0.0, 4.0);
        row.cut_right(6.0);
        let keep = row.cut_right(ui.button_width(None, "Cancel")).inset(0.0, 4.0);
        row.cut_right(8.0);
        let text = format!("{} is the key of \u{201c}{user}\u{201d}.", shortcut.text());
        ui.text(row, &text, Style::Body, ui.theme.text);
        if ui.button(take, Button::Main, None, "Take it") {
            self.taken = None;
            choose(reach, action, Some(shortcut));
        } else if ui.button(keep, Button::Raised, None, "Cancel") {
            self.taken = None;
        }
    }
}

/// What was chosen below a button for themes.
pub enum ThemeChoice {
    /// A theme, and whether it can be used.
    Chosen(Result<(), String>),
    /// The place in the list of what there is besides them.
    More(usize),
}

/// Lists all themes below a button, and then something `more`.
pub fn choose_theme(
    ui: &mut Ui,
    menu: Id,
    button: Rect,
    themes: &mut ThemeFiles,
    more: Vec<Entry>,
) -> Option<ThemeChoice> {
    let entry = |name: &String| Entry {
        icon: (name == themes.name()).then_some(Icon::Check),
        text: name.clone(),
        ..Entry::default()
    };
    let mut entries: Vec<Entry> = themes.names().iter().map(entry).collect();
    let count = entries.len();
    entries.extend(more);
    if let Some(first) = entries.get_mut(count) {
        first.separate = true;
    }
    let chosen = ui.menu(menu, button, &entries)?;
    Some(match chosen.checked_sub(count) {
        Some(place) => ThemeChoice::More(place),
        None => ThemeChoice::Chosen(themes.choose(&entries[chosen].text)),
    })
}

fn choose(reach: &mut Reach, action: Action, shortcut: Option<Shortcut>) {
    let info = reach.commands.all().iter().find(|info| info.action == action);
    if let Some(info) = info {
        reach.settings.keys.choose(info, shortcut, reach.commands.all());
    }
}

/// Whether lists, fields and dialogs need the key for themselves.
fn has_fixed_meaning(shortcut: Shortcut) -> bool {
    use KeyCode::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Enter, Escape, Tab};
    let is_plain = !(shortcut.ctrl || shortcut.alt);
    let moves = [ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Enter, Tab];
    match shortcut.cap {
        Cap::Named(Escape) => true,
        Cap::Named(code) => is_plain && moves.contains(&code),
        Cap::Printed(_) => false,
    }
}

/// All settings of a page, each with the heading that it is below.
fn rows(page: Page, reach: &Reach) -> Vec<(&'static str, Row)> {
    match page {
        // Without a good file there is nothing to change.
        Page::Project if reach.game.as_ref().is_none_or(|page| page.damaged.is_some()) => vec![],
        Page::Project => GameRow::ALL.map(|(group, row)| (group, Row::Game(row))).to_vec(),
        Page::Editor => {
            vec![("Look", Row::Theme), ("Sound", Row::Volume), ("Sound", Row::Mute)]
        }
        Page::Keys => {
            const GROUPS: [(Menu, &str); 9] = [
                (Menu::Project, "Project"),
                (Menu::Edit, "Edit"),
                (Menu::Object, "Object"),
                (Menu::None, "Tools in the scene"),
                (Menu::Code, "Code"),
                (Menu::View, "View"),
                (Menu::Game, "Game"),
                (Menu::Help, "Help"),
                (Menu::Themes, "Themes"),
            ];
            let all = reach.commands.all();
            let own = GROUPS.iter().flat_map(|(menu, name)| {
                let inside = |info: &&ActionInfo| info.menu == *menu && info.plugin.is_empty();
                all.iter().filter(inside).map(|info| (*name, Row::Key(*info)))
            });
            let of_plugins = all.iter().filter(|info| !info.plugin.is_empty());
            own.chain(of_plugins.map(|info| (info.plugin, Row::Key(*info)))).collect()
        }
        Page::Plugins => {
            let places = 0..reach.plugins.list().count();
            let rows = places.flat_map(|place| {
                let settings = reach.plugins.values(place).map_or(0, |of| of.settings().len());
                let settings = (0..settings).map(move |setting| Row::PluginSetting(place, setting));
                std::iter::once(Row::Plugin(place)).chain(settings)
            });
            rows.map(|row| ("Plugins", row)).collect()
        }
    }
}

/// Whether the search is about this. A key such as `Ctrl S` also finds what it does.
fn fits(row: Row, group: &str, typed: &str, reach: &Reach) -> bool {
    let has = |text: &str| text.to_lowercase().contains(typed);
    has(group)
        || match row {
            Row::Game(row) => has(row.name()) || has(row.about()),
            Row::Theme => has("Theme and colors"),
            Row::Volume => has("Volume"),
            Row::Mute => has("Mute the game"),
            Row::Key(info) => {
                has(info.name) || reach.commands.text(info.action).to_lowercase() == typed
            }
            Row::Plugin(place) => reach
                .plugins
                .list()
                .nth(place)
                .is_some_and(|plugin| has(plugin.name) || has(plugin.about)),
            Row::PluginSetting(place, setting) => {
                let setting = reach.plugins.values(place).and_then(|of| of.settings().get(setting));
                setting.is_some_and(|setting| has(setting.name) || has(setting.about))
            }
        }
}

/// Draws the name of a setting, and returns the place for its control and the one for the
/// [`reset_button`].
pub(super) fn line(ui: &mut Ui, rest: &mut Rect, name: &str, about: &str) -> (Rect, Rect) {
    let mut row = rest.cut_top(LINE + 6.0);
    let area = row.cut_right(CONTROLS).middle(CONTROLS, LINE - 2.0);
    let arrow = row.cut_right(ARROW).middle(22.0, 22.0);
    row.cut_right(6.0);
    let mut words = row.middle(row.width, 34.0);
    ui.text(words.cut_top(18.0), name, Style::Body, ui.theme.text);
    ui.text(words, about, Style::Small, ui.theme.faint);
    (area, arrow)
}

/// The arrow of a setting that is not as it was at first. Returns whether it was clicked.
pub(super) fn reset_button(ui: &mut Ui, area: Rect, tip: &str) -> bool {
    ui.icon_button(area, Icon::Undo, tip, false)
}

fn show_about_project(ui: &mut Ui, rest: &mut Rect, reach: &Reach) {
    let damaged = reach.game.as_ref().and_then(|page| page.damaged);
    if let Some(problem) = damaged {
        let text = format!(
            "{GAME_SETTINGS} is damaged, so the game has the usual settings: {problem}. Repair \
             it with a text editor, or delete it to start over."
        );
        return ui.paragraph(rest, &text, Style::Body, ui.theme.muted);
    }
    let save = reach.commands.key(Action::Save);
    let undo = reach.commands.key(Action::Undo);
    let text = format!(
        "These belong to your game. They are saved together with the scenes, with {save}, and \
         {undo} takes changes back once this window is closed."
    );
    ui.paragraph(rest, &text, Style::Small, ui.theme.faint);
    rest.cut_top(10.0);
}

fn show_about_keys(ui: &mut Ui, rest: &mut Rect, reach: &mut Reach) {
    let has_changes = reach.settings.keys.lines().next().is_some();
    let mut area = *rest;
    let text = "Use all first keys again";
    if has_changes {
        let width = ui.button_width(None, text);
        let button = Rect { height: 28.0, ..area.cut_right(width) };
        area.cut_right(12.0);
        if ui.button(button, Button::Raised, None, text) {
            reach.settings.keys.use_first();
        }
    }
    let about = "Click a key to change it. While you write, letters stay with the text, and so \
                 does Ctrl with Z, X, C, V, A and D. The keys of your game are on the screen \
                 Input.";
    ui.paragraph(&mut area, about, Style::Small, ui.theme.faint);
    rest.cut_top((area.top - rest.top).max(28.0) + 10.0);
}

fn show_plugin(ui: &mut Ui, rest: &mut Rect, place: usize, reach: &mut Reach) {
    let Some(plugin) = reach.plugins.list().nth(place) else { return };
    let mut row = rest.cut_top(46.0);
    let switch = row.cut_right(36.0);
    row.cut_right(12.0);
    ui.icon(row.cut_left(20.0), Icon::Box, 18.0, ui.theme.muted);
    row.cut_left(10.0);
    let mut words = row.middle(row.width, 36.0);
    ui.text(words.cut_top(19.0), plugin.name, Style::Strong, ui.theme.text);
    if plugin.has_failed {
        let text = "Stopped because of a mistake in it. Start the editor again to try it anew.";
        return ui.text(words, text, Style::Small, ui.theme.bad);
    }
    ui.text(words, plugin.about, Style::Small, ui.theme.muted);
    if ui.switch(Id::new(("plugin", plugin.name)), switch, plugin.is_on) {
        reach.plugins.switch(place);
        reach.settings.switch_plugin(plugin.name, !plugin.is_on);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::Screen;
    use lindworm_ui::{Input, Theme};
    use lindworm_world::GameSettings;

    use super::*;
    use crate::commands::ChosenKeys;
    use crate::pictures::PictureFiles;

    /// The window without an editor behind it.
    struct Bench {
        ui: Ui,
        window: SettingsWindow,
        settings: Settings,
        themes: ThemeFiles,
        plugins: Plugins,
        own_plugins: OwnPlugins,
        game: GameSettings,
        pictures: PictureFiles,
    }

    fn page<'a>(game: &GameSettings, pictures: &'a PictureFiles) -> GamePage<'a> {
        let (game, first_title) = (game.clone(), String::new());
        GamePage { game, step: None, pictures, sheets: &[], damaged: None, first_title }
    }

    impl Bench {
        fn new(page: Page) -> Bench {
            Bench {
                ui: Ui::new(Theme::default()),
                window: SettingsWindow { page, ..SettingsWindow::default() },
                settings: Settings::default(),
                themes: ThemeFiles::built_in(),
                plugins: Plugins::default(),
                own_plugins: OwnPlugins::nowhere(),
                game: GameSettings::default(),
                pictures: PictureFiles::default(),
            }
        }

        fn frame(&mut self, input: Input) -> Outcome {
            let controls = Controls::default();
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            self.ui.begin(&controls, screen, Duration::from_millis(16));
            self.ui.input = input;
            let commands = self.commands();
            let mut reach = Reach {
                settings: &mut self.settings,
                themes: &mut self.themes,
                plugins: &mut self.plugins,
                own_plugins: &mut self.own_plugins,
                commands: &commands,
                game: Some(page(&self.game, &self.pictures)),
            };
            let outcome = self.window.show(&mut self.ui, &controls, &mut reach);
            let new = reach.game.map(|page| page.game);
            self.game = new.unwrap_or_default();
            self.ui.end();
            outcome
        }

        fn commands(&self) -> Commands {
            Commands::new(&[], &self.settings.keys)
        }

        fn press(&mut self, letter: char) -> Outcome {
            self.frame(Input { command: true, letters: vec![letter], ..Input::default() })
        }

        fn escape(&mut self) -> Outcome {
            self.frame(Input { escape: true, ..Input::default() })
        }

        /// The names of the settings that a search finds.
        fn find(&mut self, typed: &str) -> Vec<&'static str> {
            let commands = self.commands();
            let reach = Reach {
                settings: &mut self.settings,
                themes: &mut self.themes,
                plugins: &mut self.plugins,
                own_plugins: &mut self.own_plugins,
                commands: &commands,
                game: Some(page(&self.game, &self.pictures)),
            };
            let all = Page::ALL.iter().flat_map(|page| rows(*page, &reach));
            let found = all.filter(|(group, row)| fits(*row, group, typed, &reach));
            let name = |(_, row)| match row {
                Row::Key(info) => info.name,
                Row::Game(row) => row.name(),
                _ => "other",
            };
            found.map(name).collect()
        }
    }

    #[test]
    fn the_next_key_goes_to_the_action_that_waits_for_it() {
        let mut bench = Bench::new(Page::Keys);
        bench.press('k');
        assert_eq!(bench.settings.keys, ChosenKeys::default(), "nothing waits yet");
        bench.window.waits_for = Some(Action::Grid);
        assert_eq!(bench.press('k'), Outcome::StaysOpen);
        assert_eq!(bench.commands().text(Action::Grid), "Ctrl K");
        bench.press('j');
        assert_eq!(bench.commands().text(Action::Grid), "Ctrl K", "only one key was wanted");
    }

    #[test]
    fn a_key_that_is_used_is_only_taken_after_a_question() {
        let mut bench = Bench::new(Page::Keys);
        bench.window.waits_for = Some(Action::Grid);
        bench.press('s');
        assert_eq!(bench.commands().text(Action::Grid), "G");
        assert_eq!(bench.window.taken, Some((Action::Grid, Shortcut::command('s'))));

        // Esc answers the question first, and closes the window only then.
        assert_eq!(bench.escape(), Outcome::StaysOpen);
        assert_eq!(bench.window.taken, None);
        assert_eq!(bench.escape(), Outcome::Closed);
        assert_eq!(bench.commands().text(Action::Save), "Ctrl S");
    }

    #[test]
    fn typing_in_the_search_is_not_a_key_for_an_action() {
        let mut bench = Bench::new(Page::Keys);
        bench.window.waits_for = Some(Action::Save);
        bench.ui.type_in(Id::new("search settings"), "");
        let text = "k".to_owned();
        bench.frame(Input { letters: vec!['k'], text, ..Input::default() });
        assert_eq!(bench.settings.keys, ChosenKeys::default());
        assert_eq!((bench.window.search.as_str(), bench.window.waits_for), ("k", None));
    }

    #[test]
    fn a_click_on_another_page_keeps_what_was_typed() {
        let mut bench = Bench::new(Page::Project);
        bench.frame(Input::default());
        bench.ui.type_in(Id::new(("game setting", "title")), "Moths");
        bench.frame(Input::default());
        // The place of the page Keys.
        let mouse = [340.0, 212.0];
        bench.frame(Input { mouse, clicked: true, held: true, ..Input::default() });
        assert!(bench.window.page == Page::Keys);
        assert_eq!(bench.game.title, "Moths");
    }

    #[test]
    fn esc_can_go_back_to_the_action_that_had_it() {
        let mut bench = Bench::new(Page::Keys);
        bench.window.waits_for = Some(Action::SelectNothing);
        bench.press('k');
        assert_eq!(bench.commands().text(Action::SelectNothing), "Ctrl K");
        let commands = bench.commands();
        let mut reach = Reach {
            settings: &mut bench.settings,
            themes: &mut bench.themes,
            plugins: &mut bench.plugins,
            own_plugins: &mut bench.own_plugins,
            commands: &commands,
            game: Some(page(&bench.game, &bench.pictures)),
        };
        let escape = Shortcut::key(KeyCode::Escape);
        bench.window.wish(Action::Grid, escape, &mut reach);
        assert!(bench.window.problem.is_some());
        bench.window.wish(Action::SelectNothing, escape, &mut reach);
        assert_eq!(bench.window.problem, None);
        assert_eq!(bench.commands().text(Action::SelectNothing), "Esc");
    }

    #[test]
    fn keys_that_lists_and_dialogs_need_cannot_be_chosen() {
        for text in ["Esc", "Ctrl Esc", "Enter", "Up", "Shift Tab"] {
            assert!(has_fixed_meaning(Shortcut::parse(text).unwrap()), "{text}");
        }
        for info in crate::actions::ACTIONS {
            let first = info.first_shortcut;
            let is_escape = first == Some(Shortcut::key(KeyCode::Escape));
            assert!(is_escape || !first.is_some_and(has_fixed_meaning), "{}", info.name);
        }
    }

    #[test]
    fn the_search_finds_names_groups_and_keys() {
        let mut bench = Bench::new(Page::Editor);
        assert_eq!(bench.find("snap"), ["Snap to grid"]);
        assert_eq!(bench.find("ctrl d"), ["Duplicate"]);
        assert_eq!(bench.find("theme"), ["other"]);
        assert_eq!(bench.find("alias"), ["Smooth edges (anti-aliasing)"]);
        assert_eq!(bench.find("physics"), ["Gravity", "Bodies that lie still sleep"]);
        assert!(bench.find("nothing like this").is_empty());
    }
}
