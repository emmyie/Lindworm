//! What the editor looks like. Each panel has its own file, reads the
//! [`Workspace`] and changes it only in answer to the user.

mod bottom;
mod cameras;
mod code;
mod dialogs;
pub mod drawing;
pub mod effects;
mod export;
mod files;
mod find;
mod font;
mod game;
mod game_rows;
mod hand;
mod input;
mod inspector;
mod languages;
pub mod paint;
pub mod painting;
pub mod parts;
mod pick;
mod picker;
mod picture;
mod plugin_rows;
mod runs;
mod scene;
mod search;
mod settings;
mod shortcuts;
mod shown;
mod sound;
mod speed;
mod start;
mod stats;
mod tables;
mod tile_cells;
mod tile_marks;
mod timeline;
mod toast;
mod top;
mod tree;
mod under;

use std::collections::HashSet;
use std::path::PathBuf;

use lindworm_app::Controls;
use lindworm_ui::{Entry, Icon, Id, Rect, Tab, Ui};

use crate::actions::{self, Action, ActionInfo, Request};
use crate::assets::Asset;
use crate::outline::At;
use crate::plugins::Plugins;
use crate::run::Phase;
use crate::stage::Window;
use crate::themes::ThemeFiles;
use crate::workspace::{Focus, Screen, Workspace};

pub use dialogs::{Dialog, Dialogs, NewFile, NewKind};
pub use files::folder_for_new;
pub use find::{FindBox, open as open_find};
pub use game::{has_controls, hold_mouse, input, nothing_held};
pub use game_rows::GamePage;
pub use languages::show_text;
pub use search::Search;
pub use settings::{Outcome, Reach, SettingsWindow};
pub use sound::length;
pub use start::{StartRequest, StartScreen};
pub use tables::show_row;
pub use tree::find as find_object;

const TOP_BAR: f32 = 42.0;
const STATUS_BAR: f32 = 24.0;
/// The row with the tabs of a panel.
const HEADER: f32 = 33.0;

/// Sizes, open menus and everything else that is not worth saving.
pub struct ViewState {
    left: f32,
    right: f32,
    bottom: f32,
    files_height: f32,
    /// The width of the view next to the code or the input.
    beside_code: f32,
    pub grid: bool,
    pub colliders: bool,
    /// The shape of the window in which the scene shows interfaces.
    pub window: Window,
    /// The code of the language that the scene and new runs are shown in. If it is empty, it
    /// is that of the game, or what the player chose.
    pub language: String,
    pub paths: bool,
    scene: scene::SceneView,
    painting: painting::PaintState,
    drawing: drawing::Drawing,
    /// Objects to show as large as possible, or everything if there are none.
    pub zoom_to: Option<Vec<u32>>,
    /// Starts anew with every click, so that each drag is undone at once.
    pub gesture: u64,
    tree: tree::TreeState,
    /// The object that is renamed in the list.
    pub renaming: Option<u32>,
    /// The window was asked to close while something was typed.
    pub wants_to_quit: bool,
    /// Something leads to the settings of the game.
    pub wants_game_settings: bool,
    pub files: files::FilesState,
    pub inspector: inspector::InspectorState,
    picker: picker::Picker,
    /// Where the menu with parts of an interface opens.
    parts_at: Rect,
    pub shown_file: shown::ShownFile,
    pub tables: tables::TablesState,
    pub languages: languages::LanguagesState,
    bottom_tab: bottom::BottomTab,
    /// How many lines of output were there, to notice new ones.
    output_lines: usize,
    output_filter: String,
    /// The same for the log of the run.
    log_lines: usize,
    log_filter: String,
    log_found: bottom::Found,
    /// The text of the problem that is shown in full.
    full_problem: Option<String>,
    pub dialogs: Dialogs,
    find: find::FindState,
    /// Where the menu of the code opens.
    code_menu: Rect,
    /// Where the player's mouse is, in the units of a pad.
    game_mouse: [i16; 2],
    is_mouse_on_game: bool,
    /// The shape of the area that the game has, as in [`Pad::with_window`](lindworm_world::Pad).
    pub game_window: u16,
    /// Where the game was shown in the last frame, in pixels: left, top, width and height.
    game_area: Option<[f32; 4]>,
    closed_sections: HashSet<String>,
}

impl Default for ViewState {
    fn default() -> ViewState {
        ViewState {
            left: 236.0,
            right: 292.0,
            bottom: 176.0,
            files_height: 290.0,
            beside_code: 430.0,
            grid: true,
            colliders: false,
            window: Window::default(),
            language: String::new(),
            paths: true,
            scene: scene::SceneView::default(),
            painting: painting::PaintState::default(),
            drawing: drawing::Drawing::default(),
            zoom_to: Some(Vec::new()),
            gesture: 0,
            tree: tree::TreeState::default(),
            renaming: None,
            wants_to_quit: false,
            wants_game_settings: false,
            files: files::FilesState::default(),
            inspector: inspector::InspectorState::default(),
            picker: picker::Picker::default(),
            parts_at: Rect::default(),
            shown_file: shown::ShownFile::default(),
            tables: tables::TablesState::default(),
            languages: languages::LanguagesState::default(),
            bottom_tab: bottom::BottomTab::Problems,
            output_lines: 0,
            output_filter: String::new(),
            log_lines: 0,
            log_filter: String::new(),
            log_found: bottom::Found::default(),
            full_problem: None,
            dialogs: Dialogs::default(),
            find: find::FindState::default(),
            code_menu: Rect::default(),
            game_mouse: [0, 0],
            is_mouse_on_game: false,
            game_window: 0,
            game_area: None,
            closed_sections: HashSet::new(),
        }
    }
}

impl ViewState {
    /// Looks at another scene. One that was not open before is shown as a whole.
    pub fn show_another_scene(&mut self, old: &str, new: &str) {
        self.renaming = None;
        self.zoom_to = (!self.scene.change(old, new)).then(Vec::new);
    }

    /// Where new objects appear.
    pub fn middle_of_scene(&self, snap: bool) -> At {
        self.scene.middle(snap)
    }

    /// Where the menu of the scene was opened, as long as it is used.
    pub fn place_for_new(&self) -> Option<At> {
        self.scene.menu_place()
    }

    /// Whether a paint stroke goes on right now. While it does, the game is sent the
    /// scene once when the stroke ends, and not with every step of it.
    pub fn is_stroking(&self) -> bool {
        self.painting.is_stroking()
    }

    /// Whether paint work goes on right now: a stroke, or a large step painted in a
    /// thread behind its window, which consumes the stroke mid-drag. While it does,
    /// the game is sent the scene once when the work ends, and not meanwhile.
    pub fn is_painting(&self) -> bool {
        self.is_stroking() || self.dialogs.shows_painting()
    }

    pub fn show_timeline(&mut self) {
        self.bottom_tab = bottom::BottomTab::Timeline;
    }

    pub fn show_runs(&mut self) {
        self.open_bottom(bottom::BottomTab::Runs);
    }

    fn show_problems(&mut self) {
        self.open_bottom(bottom::BottomTab::Problems);
    }

    /// Shows a tab of the bottom panel, and makes the panel high enough to see
    /// something in it.
    fn open_bottom(&mut self, tab: bottom::BottomTab) {
        self.bottom_tab = tab;
        self.bottom = self.bottom.max(140.0);
    }
}

/// Marks a file in the list.
pub fn reveal(workspace: &mut Workspace, path: &str) {
    files::reveal(&mut workspace.view.files, path);
    workspace.focus = Focus::Files;
}

/// Asks for a new name for a file, right in the list.
pub fn rename_file(workspace: &mut Workspace, path: &str) {
    reveal(workspace, path);
    workspace.view.files.renaming = Some(path.to_owned());
}

/// Shows the page of a picture or a sound.
pub fn show_file(workspace: &mut Workspace, asset: Asset, name: &str) {
    reveal(workspace, &asset.path_of(name));
    workspace.view.shown_file.open(asset, name, &workspace.selection);
    if !workspace.screen.has_inspector() {
        workspace.screen = Screen::Scene;
    }
}

pub fn open_find_everywhere(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.view.open_bottom(bottom::BottomTab::Find);
    find::open_everywhere(workspace, ui);
}

/// What the project knows about the rest of the editor.
pub struct Around<'a> {
    pub themes: &'a mut ThemeFiles,
    pub plugins: &'a mut Plugins,
    /// The projects that were opened last, this one included.
    pub recent: &'a [PathBuf],
}

/// Shows an open project in the whole window.
pub fn show(
    workspace: &mut Workspace,
    ui: &mut Ui,
    controls: &Controls,
    around: &mut Around,
    window: Rect,
) -> Option<Request> {
    ui.accent = match workspace.run.phase() {
        Phase::Stopped => ui.theme.accent,
        Phase::Running => ui.theme.live,
        Phase::Frozen => ui.theme.past,
    };
    if ui.input.clicked {
        workspace.view.gesture = workspace.new_gesture();
    }
    painting::end_left_stroke(&mut workspace.view.painting);
    // While something is dragged, Esc gives that up and keeps the selection.
    let is_given_up = ui.input.escape && workspace.view.scene.is_dragging();
    let action = if std::mem::take(&mut workspace.view.wants_to_quit) {
        Some(Action::Quit)
    } else if workspace.view.dialogs.are_closed() && !is_given_up {
        let pressed = actions::pressed(workspace, ui, controls);
        hand::use_space(workspace, ui, controls, pressed)
    } else {
        None
    };
    if !controls.dropped_files.is_empty() {
        if workspace.view.dialogs.are_closed() {
            workspace.add_files(&controls.dropped_files);
        } else {
            workspace.complain("Close the dialog, then drop the files again.".to_owned());
        }
    }
    draw_and_perform(workspace, ui, around, window, action)
}

/// Draws the window, and does what a shortcut asked for only afterwards. By then,
/// every field has handed over what was typed into it, so that saving includes it
/// and hiding a panel does not lose it.
fn draw_and_perform(
    workspace: &mut Workspace,
    ui: &mut Ui,
    around: &mut Around,
    mut window: Rect,
    action: Option<Action>,
) -> Option<Request> {
    if action.is_some() {
        ui.finish_typing();
    }
    workspace.view.game_area = None;
    workspace.view.is_mouse_on_game = false;

    ui.fill(window, ui.theme.window);
    let top = window.cut_top(TOP_BAR);
    let status = window.cut_bottom(STATUS_BAR);
    bottom::status_bar(workspace, ui, status);
    show_columns(workspace, ui, around, window);
    // After the panels, for the same reason: its buttons and menus act at once.
    let mut request = top::show(workspace, ui, around, top);
    if let Some(action) = action {
        request = actions::perform(workspace, ui, action).or(request);
    }

    parts::show(workspace, ui);
    effects::show(workspace, ui);
    toast::show(workspace, ui);
    // They wait until the settings are closed, which Esc would do to both.
    if workspace.view.dialogs.are_covered {
        return request;
    }
    dialogs::show(workspace, ui).or(request)
}

fn show_columns(workspace: &mut Workspace, ui: &mut Ui, around: &mut Around, mut window: Rect) {
    let gap = ui.theme.gap;
    let half = window.width / 2.0;

    let left = window.cut_left(workspace.view.left);
    let border = window.cut_left(gap);
    ui.splitter(Id::new("left"), border, true, 1.0, &mut workspace.view.left, [150.0, half]);

    if let Some(name) = around.plugins.open() {
        let size = &mut workspace.view.right;
        let right = window.cut_right(*size);
        let border = window.cut_right(gap);
        ui.splitter(Id::new("right"), border, true, -1.0, size, [220.0, half]);
        show_plugin(workspace, ui, around, name, right);
    } else if workspace.screen == Screen::Data && workspace.run.moment().is_none() {
        // A table needs all the space there is.
    } else if !workspace.screen.has_inspector() {
        let size = &mut workspace.view.beside_code;
        let right = window.cut_right(*size);
        let border = window.cut_right(gap);
        ui.splitter(Id::new("beside code"), border, true, -1.0, size, [200.0, half]);
        if workspace.run.moment().is_some() {
            game::show(workspace, ui, right);
        } else {
            scene::show(workspace, ui, right);
        }
    } else {
        let size = &mut workspace.view.right;
        let right = window.cut_right(*size);
        let border = window.cut_right(gap);
        ui.splitter(Id::new("right"), border, true, -1.0, size, [220.0, half]);
        inspector::show(workspace, ui, right);
    }
    // After the inspector, so that what was typed there still belongs to the object
    // or picture that it shows.
    show_left(workspace, ui, left);

    let most = (window.height - 120.0).max(60.0);
    let below = window.cut_bottom(workspace.view.bottom);
    let border = window.cut_bottom(gap);
    let size = &mut workspace.view.bottom;
    ui.splitter(Id::new("bottom"), border, false, -1.0, size, [HEADER, most]);
    if workspace.screen == Screen::Scene && ui.clicks(window) {
        workspace.view.shown_file.close();
    }
    match workspace.screen {
        Screen::Scene => scene::show(workspace, ui, window),
        Screen::Code => code::show(workspace, ui, window),
        Screen::Input => input::show(workspace, ui, window),
        Screen::Data => tables::show(workspace, ui, window),
        Screen::Play => game::show(workspace, ui, window),
    }
    bottom::show(workspace, ui, below);
}

/// The panel of a plugin, in place of the inspector.
fn show_plugin(
    workspace: &mut Workspace,
    ui: &mut Ui,
    around: &mut Around,
    name: &str,
    mut area: Rect,
) {
    ui.fill(area, ui.theme.panel);
    focus_on_click(workspace, ui, area, Focus::Panels);
    let (mut rest, _) = ui.tabs(area.cut_top(HEADER), &[Tab::new(name)], 0);
    rest.cut_right(6.0);
    let close = rest.cut_right(26.0).middle(24.0, 24.0);
    if ui.icon_button(close, Icon::Close, "Close", false) {
        around.plugins.close();
    }
    if let Some(message) = around.plugins.show_panel(ui, area, around.themes) {
        workspace.show_message(message);
    }
}

fn show_left(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    let most = (area.height - 120.0).max(60.0);
    let files = area.cut_bottom(workspace.view.files_height);
    let border = area.cut_bottom(ui.theme.gap);
    let size = &mut workspace.view.files_height;
    ui.splitter(Id::new("files"), border, false, -1.0, size, [HEADER, most]);
    if ui.clicks(area) {
        workspace.view.shown_file.close();
    }
    tree::show(workspace, ui, area);
    files::show(workspace, ui, files);
}

/// A click in a panel takes the keyboard from the code and the game.
fn focus_on_click(workspace: &mut Workspace, ui: &Ui, area: Rect, focus: Focus) {
    if ui.clicks(area) {
        workspace.focus = focus;
    }
}

/// A row of a menu: an icon and a text.
fn entry(icon: Icon, text: &str) -> Entry {
    Entry { icon: Some(icon), text: text.to_owned(), ..Entry::default() }
}

fn entry_for(workspace: &Workspace, info: &ActionInfo) -> Entry {
    let is_on = actions::is_on(workspace, info.action);
    Entry {
        icon: if is_on { Some(Icon::Check) } else { info.icon },
        text: info.name.to_owned(),
        hint: workspace.commands.text(info.action),
        disabled: !actions::is_possible(workspace, info.action),
        separate: false,
    }
}

/// A menu with some of the actions, and which of them have a line above.
fn action_menu(
    workspace: &Workspace,
    ui: &mut Ui,
    id: Id,
    anchor: Rect,
    list: &[(Action, bool)],
) -> Option<Action> {
    if !ui.is_open(id) {
        return None;
    }
    let action_entry = |(action, separate): &(Action, bool)| Entry {
        separate: *separate,
        ..entry_for(workspace, ActionInfo::of(*action))
    };
    let entries: Vec<Entry> = list.iter().map(action_entry).collect();
    ui.menu(id, anchor, &entries).map(|chosen| list[chosen].0)
}

/// A button for an action, explained by its name and shortcut.
fn action_button(workspace: &Workspace, ui: &mut Ui, rect: Rect, action: Action) -> bool {
    let info = ActionInfo::of(action);
    let shortcut = workspace.commands.text(action);
    let tip = if shortcut.is_empty() {
        info.name.to_owned()
    } else {
        format!("{} ({shortcut})", info.name)
    };
    let is_possible = actions::is_possible(workspace, action);
    let is_frozen = workspace.run.phase() == Phase::Frozen && !workspace.run.is_watching();
    let icon = match info.icon {
        _ if action == Action::FreezeOrPlayOn && is_frozen => Icon::Play,
        _ if action == Action::Mute && !workspace.sounds.loudness.is_muted => Icon::Volume,
        icon => icon.unwrap_or(Icon::More),
    };
    if !is_possible {
        ui.tip(rect, &tip);
        ui.icon(rect, icon, 16.0, ui.theme.faint);
        return false;
    }
    ui.icon_button(rect, icon, &tip, actions::is_on(workspace, action))
}

fn component_icon(name: &str) -> Icon {
    match name {
        "place" => Icon::Move,
        "shape" => Icon::Shapes,
        "sprite" => Icon::Image,
        "animation" => Icon::Play,
        "tiles" => Icon::Tiles,
        "text" => Icon::Text,
        "body" => Icon::Body,
        "collider" => Icon::Collider,
        "hinge" => Icon::Hinge,
        "rail" => Icon::Rail,
        "rope" => Icon::Rope,
        "acoustics" => Icon::Acoustics,
        "camera" => Icon::Camera,
        "sound" => Icon::Volume,
        "lifetime" => Icon::Clock,
        "particles" => Icon::Sparkles,
        "tween" => Icon::Ease,
        "drawing" => Icon::Eye,
        "backdrop" => Icon::Backdrop,
        "trail" => Icon::Slow,
        "line" => Icon::Line,
        "far" => Icon::Pause,
        "transition" => Icon::Transition,
        "overlay" => Icon::Computer,
        "pin" => Icon::Pin,
        "stack" => Icon::Rows,
        "pages" => Icon::File,
        "button" => Icon::Press,
        "slider" => Icon::Slider,
        "picker" => Icon::ChevronDown,
        "entry" => Icon::Keyboard,
        "bar" => Icon::Bar,
        _ => Icon::Braces,
    }
}

fn asset_icon(asset: Asset) -> Icon {
    match asset {
        Asset::Picture => Icon::Image,
        Asset::Sound => Icon::Volume,
        Asset::Font => Icon::Text,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use std::{env, fs, process};

    use lindworm_app::Screen as Window;
    use lindworm_ui::Theme;

    use super::*;
    use crate::project::Builder;
    use crate::project::{Folder, SCENE_FILE};

    /// One frame of the whole window, with letters typed and an action pressed.
    fn frame(workspace: &mut Workspace, ui: &mut Ui, text: &str, action: Option<Action>) {
        let mut controls = Controls::default();
        text.clone_into(&mut controls.text);
        let screen = Window { size: [1440.0, 860.0], scale: 1.0 };
        let window = ui.begin(&controls, screen, Duration::from_millis(16));
        let mut themes = ThemeFiles::built_in();
        let mut plugins = Plugins::default();
        let mut around = Around { themes: &mut themes, plugins: &mut plugins, recent: &[] };
        draw_and_perform(workspace, ui, &mut around, window, action);
        ui.end();
    }

    #[test]
    fn an_action_waits_for_what_is_still_being_typed() {
        let root = env::temp_dir().join(format!("lindworm-typing-action-{}", process::id()));
        Folder::create(&root, "Typing").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let mut ui = Ui::new(Theme::default());
        let id = workspace.add_object("First", None, [0.0; 2], Vec::new());
        let name = |workspace: &Workspace| workspace.document.scene().get(id).unwrap().name.clone();

        // Renaming in the tree, and saving.
        workspace.view.renaming = Some(id);
        frame(&mut workspace, &mut ui, "", None);
        frame(&mut workspace, &mut ui, "Moon", None);
        frame(&mut workspace, &mut ui, "", Some(Action::Save));
        let saved = fs::read_to_string(root.join(SCENE_FILE)).unwrap();
        assert!(saved.contains("Moon"), "{saved}");
        assert!(workspace.is_saved());
        frame(&mut workspace, &mut ui, "", None);
        assert!(!ui.is_typing(), "the renaming is over");
        assert_eq!(name(&workspace), "Moon");

        // The name in the inspector, and an action that hides the inspector.
        ui.type_in(Id::new(("name", id)), "Moon");
        frame(&mut workspace, &mut ui, "", None);
        frame(&mut workspace, &mut ui, "Sun", None);
        frame(&mut workspace, &mut ui, "", Some(Action::ShowCode));
        assert!(workspace.screen == Screen::Code);
        assert_eq!(name(&workspace), "Sun");
        fs::remove_dir_all(root).unwrap();
    }
}
