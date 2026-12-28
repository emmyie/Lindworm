use std::collections::HashSet;

use lindworm_document::Change;
use lindworm_ui::{Entry, Icon, Id, Key, ROW, Rect, Style, Tab, Ui};
use lindworm_world::MAIN;

use super::dialogs::{Dialog, NewFile, NewKind};
use super::tree::went_far;
use super::{HEADER, Search, focus_on_click, show_file};
use crate::actions::{self, Action, ActionInfo};
use crate::assets::Asset;
use crate::filing::{has_fixed_name, is_needed, is_of_editor};
use crate::languages::language_code;
use crate::project::files::{is_inside, name, parent};
use crate::project::{
    ACTIONS, ANIMATIONS, FileEntry, GAME_SETTINGS, LANGUAGES, RUNS, SCENES, TABLES,
};
use crate::scenes::{USUAL_REGION, scene_name};
use crate::stage::snap;
use crate::tables::table_name;
use crate::used::Used;
use crate::workspace::{Focus, Screen, Workspace};

const INDENT: f32 = 16.0;

/// The list of files, apart from the files themselves.
pub struct FilesState {
    /// The path that Delete, Rename and the arrow keys are about.
    pub marked: Option<String>,
    pub renaming: Option<String>,
    /// Folders whose contents are hidden.
    closed: HashSet<String>,
    is_dragging: bool,
    menu_at: Rect,
    /// Scroll to the marked file when the list is drawn next.
    must_show: bool,
}

impl Default for FilesState {
    fn default() -> FilesState {
        FilesState {
            marked: None,
            renaming: None,
            // The editor writes the animations and tables itself. Pictures and sounds are many,
            // and would push the scenes out of sight.
            closed: [ANIMATIONS, TABLES, LANGUAGES]
                .into_iter()
                .chain(Asset::ALL.map(Asset::folder))
                .map(str::to_owned)
                .collect(),
            is_dragging: false,
            menu_at: Rect::default(),
            must_show: false,
        }
    }
}

/// What the menu of a file offers.
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Open,
    /// The page of a picture, a sound or a font.
    Show,
    /// Starts the game with this scene as the level.
    Play,
    New(NewKind),
    Do(Action),
    /// Lists everything that uses the file.
    ShowUsers,
    ShowElsewhere,
    /// Turns it on or off that a level is loaded in regions.
    Regions,
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    ui.fill(area, ui.theme.panel);
    let (mut rest, _) = ui.tabs(area.cut_top(HEADER), &[Tab::new("Files")], 0);
    rest.cut_right(5.0);
    let menu = Id::new("new file");
    let button = rest.cut_right(26.0).middle(26.0, 26.0);
    if ui.icon_button(button, Icon::Plus, "New file or folder", ui.is_open(menu)) {
        ui.open(menu);
    }
    let kinds = NewKind::ALL;
    let mut entries = kinds.map(|kind| entry(kind.icon(), kind.title())).to_vec();
    let add = ActionInfo::of(Action::AddFiles);
    entries.push(Entry { icon: add.icon, separate: true, ..entry(Icon::Image, add.name) });
    match ui.menu(menu, button, &entries) {
        Some(chosen) if chosen < kinds.len() => {
            let folder = folder_for_new(workspace);
            workspace.view.dialogs.open(Dialog::NewFile(NewFile::new(kinds[chosen], folder)));
        }
        Some(_) => _ = actions::perform(workspace, ui, Action::AddFiles),
        None => {}
    }
    focus_on_click(workspace, ui, area, Focus::Files);
    if ui.clicks(area) {
        workspace.view.files.marked = None;
    }

    // Without any code, the first step is not obvious.
    let mut below = Rect::default();
    if workspace.own_code.is_empty() && area.height > 130.0 {
        below = area.cut_bottom(38.0).inset(12.0, 5.0);
    }
    let rows = shown_files(workspace);
    walk(workspace, ui, &rows, area);
    if std::mem::take(&mut workspace.view.files.must_show) {
        let marked = workspace.view.files.marked.as_ref();
        if let Some(place) = rows.iter().position(|row| Some(&row.path) == marked) {
            scroll_to(ui, area, place);
        }
    }
    ui.scroll(Id::new("files"), area, |ui, content| {
        let mut rest = content;
        rest.cut_top(5.0);
        let mut target = String::new();
        for row in &rows {
            let line = rest.cut_top(ROW);
            show_row(workspace, ui, line, row);
            if workspace.view.files.is_dragging && line.contains(ui.input.mouse) {
                let folder = if row.is_folder { &row.path } else { parent(&row.path) };
                folder.clone_into(&mut target);
                if row.is_folder {
                    let border = ui.shape(line.inset(5.0, 0.0), ui.accent.opacity(0.1));
                    ui.push(border.rounded(ui.theme.corner).bordered(1.5, ui.accent));
                }
            }
        }
        finish_drag(workspace, ui, &target, area);
        rest.top - content.top + 8.0
    });
    if below.height > 0.0 {
        let text = ActionInfo::of(Action::NewComponent).name;
        if ui.button(below, lindworm_ui::Button::Raised, Some(Icon::Plus), text) {
            actions::perform(workspace, ui, Action::NewComponent);
        }
    }
    if ui.hovers(area) && ui.input.right_clicked {
        let menu = Id::new("file menu");
        if !ui.is_open(menu) {
            workspace.focus = Focus::Files;
            workspace.view.files.marked = None;
            open_menu(workspace, ui);
        }
    }
    show_menu(workspace, ui);
}

fn entry(icon: Icon, text: &str) -> Entry {
    Entry { icon: Some(icon), text: text.to_owned(), ..Entry::default() }
}

/// The folder of the marked file, or `src`.
pub fn folder_for_new(workspace: &Workspace) -> String {
    let marked = workspace.view.files.marked.as_deref();
    let marked = marked.and_then(|path| workspace.files.iter().find(|entry| entry.path == path));
    match marked {
        Some(entry) if entry.is_folder => entry.path.clone(),
        Some(entry) => parent(&entry.path).to_owned(),
        None => "src".to_owned(),
    }
}

pub fn shown_files(workspace: &Workspace) -> Vec<FileEntry> {
    let closed = &workspace.view.files.closed;
    let is_hidden = |entry: &&FileEntry| closed.iter().any(|folder| is_inside(&entry.path, folder));
    workspace.files.iter().filter(|entry| !is_hidden(entry)).cloned().collect()
}

/// The arrow keys mark another file, and open and close folders.
fn walk(workspace: &mut Workspace, ui: &mut Ui, rows: &[FileEntry], area: Rect) {
    let is_blocked = ui.was_typing() || ui.has_menu() || !workspace.view.dialogs.are_closed();
    if workspace.focus != Focus::Files || is_blocked {
        return;
    }
    let Some(marked) = workspace.view.files.marked.clone() else { return };
    let Some(place) = rows.iter().position(|row| row.path == marked) else { return };
    let mut goal = place;
    if ui.input.key(Key::Up) {
        goal = place.saturating_sub(1);
    } else if ui.input.key(Key::Down) {
        goal = (place + 1).min(rows.len() - 1);
    } else if ui.input.key(Key::Left) {
        if rows[place].is_folder && !workspace.view.files.closed.contains(&marked) {
            workspace.view.files.closed.insert(marked.clone());
        } else {
            let folder = parent(&marked);
            goal = rows.iter().position(|row| row.path == folder).unwrap_or(place);
        }
    } else if ui.input.key(Key::Right) {
        workspace.view.files.closed.remove(&marked);
    } else if ui.input.key(Key::Enter) {
        open(workspace, &rows[place]);
        if workspace.screen == Screen::Code {
            workspace.focus = Focus::Code;
        }
        return;
    }
    if goal != place {
        workspace.view.files.marked = Some(rows[goal].path.clone());
        scroll_to(ui, area, goal);
    }
}

fn scroll_to(ui: &mut Ui, area: Rect, place: usize) {
    ui.scroll_to(Id::new("files"), area.height, place as f32 * ROW + 5.0, ROW);
}

/// Shows a file, or opens or closes a folder.
fn open(workspace: &mut Workspace, entry: &FileEntry) {
    if entry.is_folder {
        if !workspace.view.files.closed.remove(&entry.path) {
            workspace.view.files.closed.insert(entry.path.clone());
        }
    } else if let Some(scene) = scene_name(&entry.path)
        // A damaged one can only be repaired as text.
        && !workspace.damaged_files().scenes.contains_key(scene)
    {
        let scene = scene.to_owned();
        workspace.show_scene(&scene);
    } else if entry.path == ACTIONS && workspace.damaged_files().actions.is_none() {
        workspace.screen = Screen::Input;
    } else if let Some(table) = table_name(&entry.path) {
        super::show_row(workspace, table, "");
    } else if language_code(&entry.path).is_some() {
        super::show_text(workspace, "");
    } else if entry.path == GAME_SETTINGS && workspace.damaged_files().game.is_none() {
        workspace.view.wants_game_settings = true;
    } else if let Some(code) = code_name(&entry.path) {
        workspace.show_code(code, None);
    } else if let Some(run) = run_name(&entry.path) {
        workspace.open_run(run);
    } else {
        let path = workspace.folder.path(&entry.path);
        actions::open_elsewhere(workspace, &path);
    }
}

/// The picture or sound that a file is or belongs to.
fn asset_of(entry: &FileEntry) -> Option<(Asset, &str)> {
    let found = Asset::ALL.into_iter().find_map(|asset| Some((asset, asset.name_of(entry)?)));
    let sheet = entry.path.strip_prefix(ANIMATIONS).and_then(|path| path.strip_prefix('/'));
    found.or_else(|| Some((Asset::Picture, sheet?.strip_suffix(".frames")?)))
}

/// What the code panel calls this file.
fn code_name(path: &str) -> Option<&str> {
    path.strip_prefix("src/").filter(|path| path.ends_with(".rs"))
}

/// What [`Runs`](crate::runs::Runs) calls a run for a test.
fn run_name(path: &str) -> Option<&str> {
    let name = path.strip_prefix(RUNS)?.strip_prefix('/')?;
    Some(name).filter(|name| name.ends_with(".run") && !name.contains('/'))
}

fn icon_of(workspace: &Workspace, entry: &FileEntry) -> Icon {
    match entry.path.to_lowercase().rsplit('.').next() {
        _ if entry.is_folder && workspace.view.files.closed.contains(&entry.path) => Icon::Folder,
        _ if entry.is_folder => Icon::FolderOpen,
        Some("rs") => Icon::FileCode,
        Some("scene") => Icon::Layers,
        Some("toml" | "settings") => Icon::Settings,
        Some("png" | "jpg" | "jpeg" | "webp" | "gif") => Icon::Image,
        Some("wav" | "ogg" | "mp3" | "flac") => Icon::Volume,
        Some("ttf" | "otf" | "woff" | "woff2") => Icon::Text,
        Some("frames") => Icon::Play,
        Some("run") => Icon::Rewind,
        Some("actions") => Icon::Keyboard,
        Some("table") => Icon::Table,
        Some("language") => Icon::Languages,
        _ => Icon::File,
    }
}

fn show_row(workspace: &mut Workspace, ui: &mut Ui, line: Rect, entry: &FileEntry) {
    let code = code_name(&entry.path);
    let scene = scene_name(&entry.path);
    let is_marked = workspace.focus == Focus::Files
        && workspace.view.files.marked.as_ref() == Some(&entry.path);
    let is_shown = match workspace.screen {
        Screen::Scene => scene == Some(workspace.document.name()),
        Screen::Code => {
            workspace.code.current().is_some_and(|file| Some(file.name.as_str()) == code)
        }
        Screen::Input => entry.path == ACTIONS,
        Screen::Data if workspace.view.tables.shows_languages() => {
            language_code(&entry.path).is_some()
        }
        Screen::Data => table_name(&entry.path) == Some(workspace.view.tables.shown()),
        Screen::Play => false,
    };
    let open_file = workspace.code.open.iter().find(|file| Some(file.name.as_str()) == code);
    let is_saved = open_file.is_none_or(|file| file.is_saved())
        && scene.is_none_or(|scene| workspace.is_scene_saved(scene))
        && (entry.path != ACTIONS || workspace.are_actions_saved())
        && table_name(&entry.path).is_none_or(|table| workspace.is_table_saved(table))
        && language_code(&entry.path).is_none_or(|code| workspace.is_language_saved(code))
        && (entry.path != GAME_SETTINGS || workspace.is_game_saved());

    let back = line.inset(5.0, 0.0);
    let hovered = ui.hovers(line);
    if is_marked {
        let shape = ui.shape(back, ui.accent.opacity(0.26));
        ui.push(shape.rounded(ui.theme.corner).bordered(1.0, ui.accent.opacity(0.55)));
    } else if is_shown {
        ui.round(back, ui.accent.opacity(0.14));
    } else if hovered {
        ui.round(back, ui.theme.raised);
    }
    let mut row = line.inset(8.0, 0.0);
    row.cut_left(entry.depth() as f32 * INDENT);
    let arrow = row.cut_left(14.0);
    if entry.is_folder {
        let is_closed = workspace.view.files.closed.contains(&entry.path);
        let icon = if is_closed { Icon::ChevronRight } else { Icon::ChevronDown };
        ui.icon(arrow, icon, 13.0, ui.theme.muted);
    }
    row.cut_left(3.0);
    let color = if code.is_some() { ui.accent } else { ui.theme.muted };
    let icon = icon_of(workspace, entry);
    ui.icon(row.cut_left(16.0), icon, 15.0, color);
    row.cut_left(7.0);
    if workspace.view.files.renaming.as_ref() == Some(&entry.path) {
        return rename(workspace, ui, row, entry);
    }
    let more = row.cut_right(22.0).middle(22.0, 22.0);
    let on_more = hovered && more.contains(ui.input.mouse);
    if hovered {
        ui.icon_button(more, Icon::More, "", false);
    } else if !is_saved {
        ui.push(ui.shape(more.middle(7.0, 7.0), ui.theme.warning).rounded(3.5));
    }
    ui.text(row, entry.name(), Style::Body, ui.theme.text);

    if hovered && (ui.input.right_clicked || on_more && ui.input.clicked) {
        workspace.focus = Focus::Files;
        workspace.view.files.marked = Some(entry.path.clone());
        open_menu(workspace, ui);
        return;
    }
    if ui.clicks(line) {
        // The first click on a folder closes or opens it right away. A picture shows its
        // frames and a sound is played, and only the second click starts another program.
        match asset_of(entry) {
            Some((asset, name)) if !ui.input.double_clicked => {
                if workspace.screen.has_inspector() {
                    workspace.view.shown_file.open(asset, name, &workspace.selection);
                }
                if asset == Asset::Sound {
                    workspace.sounds.try_out(name);
                }
            }
            asset => {
                if let Some((Asset::Sound, name)) = asset
                    && workspace.sounds.player.is_trying_out(name)
                {
                    workspace.sounds.try_out(name);
                }
                workspace.view.shown_file.close();
                // A scene opens on release, because it can also be dragged into the
                // open one.
                if scene.is_none() {
                    open(workspace, entry);
                }
            }
        }
        workspace.focus = Focus::Files;
        workspace.view.files.marked = Some(entry.path.clone());
        if ui.input.double_clicked && workspace.screen == Screen::Code && code.is_some() {
            workspace.focus = Focus::Code;
        }
    }
    if ui.drags(Id::new(("file", &entry.path)), line) {
        workspace.view.files.is_dragging |= went_far(ui);
        if !ui.input.held && !workspace.view.files.is_dragging && scene.is_some() {
            open(workspace, entry);
        }
    }
}

fn finish_drag(workspace: &mut Workspace, ui: &Ui, target: &str, area: Rect) {
    let is_scene = workspace.view.files.marked.as_deref().and_then(scene_name).is_some();
    // The list of objects takes scenes too.
    workspace.view.tree.incoming = workspace.view.files.is_dragging && ui.input.held && is_scene;
    if ui.input.held || !std::mem::take(&mut workspace.view.files.is_dragging) {
        return;
    }
    let Some(marked) = workspace.view.files.marked.clone() else { return };
    if !area.contains(ui.input.mouse) {
        return drop_into_scene(workspace, ui.input.mouse, &marked);
    }
    let result = workspace.move_file(&marked, target);
    if let Some(new) = workspace.check_done(result).filter(|new| *new != marked) {
        workspace.say_with_undo(format!("{} moved to {}", name(&new), folder_name(target)));
        workspace.view.files.marked = Some(new);
    }
}

/// Makes an object from a picture, a sound or a scene that was dragged into the scene.
/// A scene can also go into the list of objects.
fn drop_into_scene(workspace: &mut Workspace, mouse: [f32; 2], path: &str) {
    let scene = scene_name(path);
    if let Some(scene) = scene
        && let Some(parent) = workspace.view.tree.dropped_on.take()
    {
        let middle = workspace.view.scene.middle(workspace.snap);
        let position = if parent.is_some() { [0.0; 2] } else { middle };
        workspace.place_copy(scene, parent, position);
        workspace.focus = Focus::Panels;
        return;
    }
    let area = workspace.view.scene.area;
    let is_scene_shown = match workspace.screen {
        Screen::Scene => true,
        Screen::Code | Screen::Input => workspace.run.moment().is_none(),
        Screen::Data | Screen::Play => false,
    };
    if !is_scene_shown || !area.contains(mouse) {
        return;
    }
    let file = workspace.files.iter().find(|file| file.path == path);
    let asset = file.and_then(asset_of).map(|(asset, name)| (asset, name.to_owned()));
    let at = workspace.view.scene.to_world(area, mouse).map(|value| snap(value, 0.25));
    if let Some(scene) = scene {
        workspace.place_copy(scene, None, at);
    } else if let Some((asset, name)) = asset {
        match asset {
            Asset::Picture => workspace.add_picture_object(&name, at),
            Asset::Sound => workspace.add_sound_object(&name, at),
            Asset::Font => workspace.add_font_object(&name, at),
        }
    } else {
        return workspace.complain("Only scenes, pictures, sounds and fonts can go into the scene");
    }
    workspace.focus = Focus::Panels;
}

fn folder_name(path: &str) -> &str {
    if path.is_empty() { "the project" } else { path }
}

/// The name without the ending that code, kept runs, pictures, sounds, fonts and scenes
/// always have.
fn stem(entry: &FileEntry) -> &str {
    let name = entry.name();
    let is_known = !entry.is_folder
        && (name.ends_with(".rs")
            || name.ends_with(".run")
            || Asset::ALL.iter().any(|asset| asset.name_of(entry).is_some())
            || scene_name(&entry.path).is_some());
    name.rsplit_once('.').filter(|_| is_known).map_or(name, |(stem, _)| stem)
}

fn rename(workspace: &mut Workspace, ui: &mut Ui, area: Rect, entry: &FileEntry) {
    let field = Id::new(("rename file", &entry.path));
    if !ui.is_typing() {
        ui.type_in(field, stem(entry));
    }
    let area = area.middle(area.width, 22.0);
    if let Some(typed) = ui.text_field(field, area, stem(entry), "Name") {
        let before = workspace.document.revision();
        let result = workspace.rename_file(&entry.path, &typed);
        if let Some(new) = workspace.check_done(result) {
            // A scene always changes the document, also without any copies.
            let everywhere = workspace.document.revision() != before && !is_inside(&new, SCENES);
            let more = if everywhere { ", also on the objects that use it" } else { "" };
            workspace.say_with_undo(format!("Renamed to {}{more}", name(&new)));
            workspace.view.files.marked = Some(new);
        }
    }
    if !ui.is_typing() {
        workspace.view.files.renaming = None;
    }
}

fn open_menu(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.view.files.menu_at = ui.open_at_mouse(Id::new("file menu"));
}

fn show_menu(workspace: &mut Workspace, ui: &mut Ui) {
    let menu = Id::new("file menu");
    if !ui.is_open(menu) {
        return;
    }
    let marked = workspace.view.files.marked.clone();
    let found = marked.and_then(|path| workspace.files.iter().find(|entry| entry.path == path));
    let found = found.cloned();
    let mut choices: Vec<(Choice, Entry)> = Vec::new();
    if found.as_ref().is_some_and(|entry| !entry.is_folder) {
        let open = Entry { hint: "Enter".to_owned(), ..entry(Icon::External, "Open") };
        choices.push((Choice::Open, open));
        match found.as_ref().and_then(asset_of) {
            Some((Asset::Picture, _)) => {
                choices.push((Choice::Show, entry(Icon::Image, "Frames and animations")));
            }
            Some((Asset::Sound, _)) => {
                choices.push((Choice::Show, entry(Icon::Volume, "Hear the sound")));
            }
            Some((Asset::Font, _)) => {
                choices.push((Choice::Show, entry(Icon::Text, "Look at the font")));
            }
            None => {}
        }
        let scene = found.as_ref().and_then(|found| scene_name(&found.path));
        if scene.is_some_and(|scene| scene != MAIN && workspace.document.get(scene).is_some()) {
            let info = ActionInfo::of(Action::PlayScene);
            let play = Entry {
                hint: workspace.commands.text(info.action),
                ..entry(Icon::Play, info.name)
            };
            choices.push((Choice::Play, Entry { disabled: !workspace.run.is_ready(), ..play }));
            let is_on = scene.is_some_and(|scene| is_in_regions(workspace, scene));
            let icon = if is_on { Icon::Check } else { Icon::Grid };
            choices.push((Choice::Regions, entry(icon, "Load in regions")));
        }
    } else {
        for kind in NewKind::ALL {
            choices.push((Choice::New(kind), entry(kind.icon(), kind.title())));
        }
    }
    if let Some(found) = &found {
        let is_free = !is_needed(&found.path) && !is_of_editor(&found.path);
        let of_action = |action, disabled, separate| Entry {
            disabled,
            separate,
            ..super::entry_for(workspace, ActionInfo::of(action))
        };
        let is_fixed = !is_free || has_fixed_name(&found.path);
        choices.push((Choice::Do(Action::Rename), of_action(Action::Rename, is_fixed, true)));
        if !found.is_folder {
            let copy = of_action(Action::Duplicate, !is_free, false);
            choices.push((Choice::Do(Action::Duplicate), copy));
        }
        if used_as(found).is_some() {
            choices.push((Choice::ShowUsers, entry(Icon::Search, "Where is it used")));
        }
        choices.push((Choice::ShowElsewhere, entry(Icon::Folder, "Show in file manager")));
        let delete = of_action(Action::Delete, !is_free, true);
        choices.push((Choice::Do(Action::Delete), delete));
    } else {
        let show = Entry { separate: true, ..entry(Icon::Folder, "Show in file manager") };
        choices.push((Choice::ShowElsewhere, show));
    }
    let entries: Vec<Entry> = choices.iter().map(|(_, entry)| entry.clone()).collect();
    let anchor = workspace.view.files.menu_at;
    let Some(chosen) = ui.menu(menu, anchor, &entries) else { return };
    match (choices[chosen].0, &found) {
        (Choice::Open, Some(entry)) => open(workspace, entry),
        (Choice::Show, Some(entry)) => {
            if let Some((asset, name)) = asset_of(entry) {
                show_file(workspace, asset, name);
                if asset == Asset::Sound {
                    workspace.sounds.try_out(name);
                }
            }
        }
        (Choice::Play, Some(entry)) => {
            open(workspace, entry);
            _ = actions::perform(workspace, ui, Action::PlayScene);
        }
        (Choice::Regions, Some(entry)) => {
            if let Some(scene) = scene_name(&entry.path) {
                switch_regions(workspace, scene);
            }
        }
        (Choice::New(kind), _) => {
            let folder = match (&found, kind) {
                (None, NewKind::Folder) => String::new(),
                _ => folder_for_new(workspace),
            };
            workspace.view.dialogs.open(Dialog::NewFile(NewFile::new(kind, folder)));
        }
        (Choice::Do(action), _) => _ = actions::perform(workspace, ui, action),
        (Choice::ShowUsers, Some(entry)) => show_users(workspace, entry),
        (Choice::ShowElsewhere, _) => {
            let path = found.map_or(String::new(), |entry| parent(&entry.path).to_owned());
            let folder = workspace.folder.path(&path);
            actions::open_elsewhere(workspace, &folder);
        }
        (Choice::Open | Choice::Show | Choice::Play | Choice::ShowUsers, None)
        | (Choice::Regions, None) => {}
    }
}

fn is_in_regions(workspace: &Workspace, scene: &str) -> bool {
    workspace.document.get(scene).is_some_and(|scene| scene.regions > 0)
}

/// Makes a level one that is loaded in regions of the usual size, or a whole one again.
fn switch_regions(workspace: &mut Workspace, scene: &str) {
    let side = if is_in_regions(workspace, scene) { 0 } else { USUAL_REGION };
    let changes = vec![Change::SetRegions(side)];
    let change = Change::In { scene: scene.to_owned(), changes };
    let step = if side > 0 { "Load in regions" } else { "Load as a whole" };
    workspace.apply(step, vec![change], None);
}

fn used_as(entry: &FileEntry) -> Option<Used<'_>> {
    if entry.is_folder {
        return None;
    }
    let asset = asset_of(entry).map(|(asset, name)| Used::Asset(asset, name));
    let scene = || scene_name(&entry.path).map(Used::Scene);
    asset.or_else(scene).or_else(|| code_name(&entry.path).map(Used::Code))
}

fn show_users(workspace: &mut Workspace, entry: &FileEntry) {
    let Some(used) = used_as(entry) else { return };
    let places = workspace.places_that_use(used);
    let name = name(&entry.path);
    if places.is_empty() {
        return workspace.say(format!("No scene uses {name}, and no code has its name."));
    }
    workspace.view.dialogs.open(Dialog::Search(Search::users_of(name, places)));
}

/// Shows a file in the list, also if it is in a closed folder.
pub fn reveal(state: &mut FilesState, path: &str) {
    state.closed.retain(|folder| !is_inside(path, folder));
    state.marked = Some(path.to_owned());
    state.must_show = true;
}
