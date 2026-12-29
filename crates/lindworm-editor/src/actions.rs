//! Every command of the editor, in one list. Menus, shortcuts and the search all
//! come from it. Dragging and typing in fields change the project without one.

use std::path::{Path, PathBuf};

use lindworm_app::{Controls, KeyCode};
use lindworm_plugin::Menu;
use lindworm_ui::{Cap, Icon, Input, Shortcut, TextEdit, Ui};
use lindworm_world::Part;

use crate::brush::{Stamp, Way};
use crate::code::CodeFile;
use crate::filing::{has_fixed_name, keep_as_it_is};
use crate::fonts::new_text;
use crate::marks::Mark;
use crate::names::title;
use crate::project::files::name;
use crate::run::Phase;
use crate::stats::Level;
use crate::upgrade;
use crate::view::{
    self, Dialog, FindBox, NewFile, NewKind, Search, drawing, effects, painting, parts,
};
use crate::workspace::{Focus, Screen, Subject, Tool, Workspace};

const ISSUES: &str = "https://github.com/emmyie/Lindworm/issues";
const DOCUMENTATION: &str = "https://github.com/emmyie/Lindworm/tree/main/docs";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Save,
    NewProject,
    OpenProject,
    Export,
    ShowFolder,
    UndoUpgrade,
    AddFiles,
    ReadMapAgain,
    NewScene,
    CloseProject,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    SelectNothing,
    Rename,
    AddEmpty,
    AddInside,
    AddBox,
    AddRound,
    AddText,
    AddCamera,
    AddMap,
    AddPart,
    AddEffect,
    Hide,
    Lock,
    AddComponent,
    MakeScene,
    Unlink,
    NewComponent,
    ToolSelect,
    ToolBox,
    ToolRound,
    ToolCapsule,
    ToolTriangle,
    ToolRamp,
    ToolDiamond,
    ToolHexagon,
    ToolFree,
    ToolLine,
    ToolText,
    ToolPaint,
    Erase,
    FlipTiles,
    TurnTiles,
    ShowScene,
    ShowCode,
    ShowInput,
    ShowData,
    ShowPlay,
    Search,
    Snap,
    Grid,
    Colliders,
    ChangeWindow,
    ZoomToSelection,
    ZoomToAll,
    Find,
    Replace,
    FindEverywhere,
    GoToLine,
    GoToDefinition,
    CommentLines,
    LinesUp,
    LinesDown,
    CloseCode,
    OpenCodeElsewhere,
    Settings,
    PlayOrStop,
    PlayScene,
    FreezeOrPlayOn,
    WatchAgain,
    SlowMotion,
    Mute,
    Statistics,
    KeepProgress,
    ForgetProgress,
    StepBack,
    StepForward,
    TenBack,
    TenForward,
    ToStart,
    ToEnd,
    PreviousEvent,
    NextEvent,
    ShowRuns,
    Build,
    Documentation,
    Shortcuts,
    ReportProblem,
    /// One of a plugin, given by the place of the plugin and of the action in its list.
    Plugin(usize, usize),
}

#[derive(Clone, Copy, Debug)]
pub struct ActionInfo {
    pub action: Action,
    pub name: &'static str,
    pub icon: Option<Icon>,
    pub menu: Menu,
    /// The key that it has until the user chooses another one.
    pub first_shortcut: Option<Shortcut>,
    /// The plugin that it comes from, or nothing for the editor itself.
    pub plugin: &'static str,
}

const fn info(
    action: Action,
    name: &'static str,
    icon: Option<Icon>,
    menu: Menu,
    first_shortcut: Option<Shortcut>,
) -> ActionInfo {
    ActionInfo { action, name, icon, menu, first_shortcut, plugin: "" }
}

const NO_KEY: Option<Shortcut> = None;

const fn command(letter: char) -> Option<Shortcut> {
    Some(Shortcut::command(letter))
}

const fn command_shift(letter: char) -> Option<Shortcut> {
    Some(Shortcut::command_shift(letter))
}

const fn letter(letter: char) -> Option<Shortcut> {
    Some(Shortcut::letter(letter))
}

const fn key(code: KeyCode) -> Option<Shortcut> {
    Some(Shortcut::key(code))
}

const fn alt(code: KeyCode) -> Option<Shortcut> {
    Some(Shortcut::key(code).with_alt())
}

#[rustfmt::skip]
pub const ACTIONS: &[ActionInfo] = &[
    info(Action::NewProject, "New project", Some(Icon::Plus), Menu::Project, NO_KEY),
    info(Action::OpenProject, "Open project", Some(Icon::FolderOpen), Menu::Project, command('o')),
    info(Action::Save, "Save", Some(Icon::Save), Menu::Project, command('s')),
    info(Action::Export, "Export", Some(Icon::Export), Menu::Project, command('e')),
    info(Action::NewScene, "New scene", Some(Icon::Plus), Menu::Project, NO_KEY),
    info(Action::AddFiles, "Add pictures, sounds, fonts or maps", Some(Icon::Image), Menu::Project, NO_KEY),
    info(Action::ReadMapAgain, "Read the map again", None, Menu::Project, NO_KEY),
    info(Action::ShowFolder, "Show folder", Some(Icon::Folder), Menu::Project, NO_KEY),
    info(Action::UndoUpgrade, "Undo upgrade", None, Menu::Project, NO_KEY),
    info(Action::CloseProject, "Close project", None, Menu::Project, NO_KEY),
    info(Action::Quit, "Quit", Some(Icon::Power), Menu::Project, command('q')),

    info(Action::Undo, "Undo", Some(Icon::Undo), Menu::Edit, command('z')),
    info(Action::Redo, "Redo", Some(Icon::Redo), Menu::Edit, command_shift('z')),
    info(Action::Cut, "Cut", None, Menu::Edit, command('x')),
    info(Action::Copy, "Copy", Some(Icon::Copy), Menu::Edit, command('c')),
    info(Action::Paste, "Paste", None, Menu::Edit, command('v')),
    info(Action::Duplicate, "Duplicate", None, Menu::Edit, command('d')),
    info(Action::Delete, "Delete", Some(Icon::Trash), Menu::Edit, key(KeyCode::Delete)),
    info(Action::SelectAll, "Select all", None, Menu::Edit, command('a')),
    info(Action::SelectNothing, "Select nothing", None, Menu::Edit, key(KeyCode::Escape)),

    info(Action::AddEmpty, "Add empty object", Some(Icon::Plus), Menu::Object, command_shift('n')),
    info(Action::AddInside, "Add object inside", None, Menu::Object, NO_KEY),
    info(Action::AddBox, "Add box", Some(Icon::Stop), Menu::Object, NO_KEY),
    info(Action::AddRound, "Add circle", Some(Icon::Circle), Menu::Object, NO_KEY),
    info(Action::AddText, "Add text", Some(Icon::Text), Menu::Object, NO_KEY),
    info(Action::AddCamera, "Add camera", Some(Icon::Camera), Menu::Object, NO_KEY),
    info(Action::AddMap, "Add map of tiles", Some(Icon::Tiles), Menu::Object, NO_KEY),
    info(Action::AddPart, "Add part of an interface", Some(Icon::Computer), Menu::Object, command_shift('i')),
    info(Action::AddEffect, "Add effect", Some(Icon::Sparkles), Menu::Object, NO_KEY),
    info(Action::Rename, "Rename", None, Menu::Object, key(KeyCode::F2)),
    info(Action::Hide, "Hide in the editor", Some(Icon::EyeOff), Menu::Object, command_shift('h')),
    info(Action::Lock, "Lock against the mouse", Some(Icon::Lock), Menu::Object, command('l')),
    info(Action::AddComponent, "Add component", Some(Icon::Shapes), Menu::Object, command_shift('a')),
    info(Action::MakeScene, "Make a scene from this", Some(Icon::Layers), Menu::Object, NO_KEY),
    info(Action::Unlink, "Unlink from its scene", None, Menu::Object, NO_KEY),

    info(Action::NewComponent, "New component in Rust", Some(Icon::Braces), Menu::Code, NO_KEY),
    info(Action::Find, "Find", Some(Icon::Search), Menu::Code, command('f')),
    info(Action::Replace, "Replace", None, Menu::Code, command('h')),
    info(Action::FindEverywhere, "Find in all code", None, Menu::Code, command_shift('f')),
    info(Action::GoToLine, "Go to line", None, Menu::Code, command('g')),
    info(Action::GoToDefinition, "Go to where it is made", Some(Icon::Target), Menu::Code, key(KeyCode::F12)),
    info(Action::CommentLines, "Comment lines", None, Menu::Code, command('/')),
    info(Action::LinesUp, "Move lines up", None, Menu::Code, alt(KeyCode::ArrowUp)),
    info(Action::LinesDown, "Move lines down", None, Menu::Code, alt(KeyCode::ArrowDown)),
    info(Action::CloseCode, "Close file", Some(Icon::Close), Menu::Code, command('w')),
    info(Action::OpenCodeElsewhere, "Open code in your own editor", Some(Icon::External), Menu::Code, NO_KEY),

    info(Action::ShowScene, "Show scene", Some(Icon::Shapes), Menu::View, key(KeyCode::F1)),
    info(Action::ShowCode, "Show code", Some(Icon::Code), Menu::View, key(KeyCode::F3)),
    info(Action::ShowInput, "Show input", Some(Icon::Keyboard), Menu::View, key(KeyCode::F8)),
    info(Action::ShowData, "Show data", Some(Icon::Table), Menu::View, key(KeyCode::F10)),
    info(Action::ShowPlay, "Show game", Some(Icon::Rewind), Menu::View, key(KeyCode::F4)),
    info(Action::Search, "Search for anything", Some(Icon::Search), Menu::View, command('p')),
    info(Action::Snap, "Snap to grid", Some(Icon::Snap), Menu::View, letter('n')),
    info(Action::Grid, "Grid", Some(Icon::Grid), Menu::View, letter('g')),
    info(Action::Colliders, "Outlines of colliders", Some(Icon::Collider), Menu::View, letter('c')),
    info(Action::ChangeWindow, "Another shape of window", Some(Icon::Computer), Menu::View, letter('w')),
    info(Action::ZoomToSelection, "Zoom to selection", Some(Icon::Crosshair), Menu::View, letter('f')),
    info(Action::ZoomToAll, "Zoom to everything", Some(Icon::Maximize), Menu::View, letter('h')),
    info(Action::Settings, "Settings", Some(Icon::Settings), Menu::Edit, command(',')),

    info(Action::PlayOrStop, "Play or stop", Some(Icon::Play), Menu::Game, key(KeyCode::F5)),
    info(Action::PlayScene, "Play this scene", Some(Icon::Play), Menu::Game, key(KeyCode::F7)),
    info(Action::FreezeOrPlayOn, "Freeze or play on", Some(Icon::Pause), Menu::Game, key(KeyCode::F6)),
    info(Action::WatchAgain, "Watch again", Some(Icon::Again), Menu::Game, key(KeyCode::Space)),
    info(Action::SlowMotion, "Slow motion", Some(Icon::Slow), Menu::Game, letter('m')),
    info(Action::Mute, "Mute the game", Some(Icon::VolumeOff), Menu::Game, NO_KEY),
    info(Action::Statistics, "Statistics", Some(Icon::Gauge), Menu::Game, key(KeyCode::F9)),
    info(Action::KeepProgress, "Keep progress between runs", None, Menu::Game, NO_KEY),
    info(Action::ForgetProgress, "Forget the kept progress", None, Menu::Game, NO_KEY),
    info(Action::StepBack, "One tick back", Some(Icon::StepBack), Menu::Game, letter(',')),
    info(Action::StepForward, "One tick forward", Some(Icon::StepForward), Menu::Game, letter('.')),
    info(Action::TenBack, "Ten ticks back", None, Menu::Game, key(KeyCode::PageUp)),
    info(Action::TenForward, "Ten ticks forward", None, Menu::Game, key(KeyCode::PageDown)),
    info(Action::ToStart, "To the start of the run", None, Menu::Game, key(KeyCode::Home)),
    info(Action::ToEnd, "To the end of the run", None, Menu::Game, key(KeyCode::End)),
    info(Action::PreviousEvent, "Previous event", Some(Icon::PreviousEvent), Menu::Game, NO_KEY),
    info(Action::NextEvent, "Next event", Some(Icon::NextEvent), Menu::Game, NO_KEY),
    info(Action::ShowRuns, "Saved runs", Some(Icon::Rewind), Menu::Game, NO_KEY),
    info(Action::Build, "Build again", Some(Icon::Hammer), Menu::Game, command('b')),

    info(Action::Documentation, "Documentation", Some(Icon::External), Menu::Help, NO_KEY),
    info(Action::Shortcuts, "Keys and mouse", Some(Icon::Keyboard), Menu::Help, NO_KEY),
    info(Action::ReportProblem, "Report a problem", Some(Icon::Bug), Menu::Help, NO_KEY),

    info(Action::ToolSelect, "Select and move", Some(Icon::Select), Menu::None, letter('v')),
    info(Action::ToolBox, "Draw a box", Some(Icon::Stop), Menu::None, letter('b')),
    info(Action::ToolRound, "Draw a circle", Some(Icon::Circle), Menu::None, letter('o')),
    info(Action::ToolCapsule, "Draw a capsule", Some(Icon::Capsule), Menu::None, NO_KEY),
    info(Action::ToolTriangle, "Draw a triangle", Some(Icon::Triangle), Menu::None, NO_KEY),
    info(Action::ToolRamp, "Draw a ramp", Some(Icon::Ramp), Menu::None, NO_KEY),
    info(Action::ToolDiamond, "Draw a diamond", Some(Icon::Diamond), Menu::None, NO_KEY),
    info(Action::ToolHexagon, "Draw a hexagon", Some(Icon::Hexagon), Menu::None, NO_KEY),
    info(Action::ToolFree, "Draw a free form", Some(Icon::Free), Menu::None, letter('d')),
    info(Action::ToolLine, "Draw a line", Some(Icon::Line), Menu::None, letter('l')),
    info(Action::ToolText, "Write text", Some(Icon::Text), Menu::None, letter('t')),
    info(Action::ToolPaint, "Paint tiles", Some(Icon::Brush), Menu::None, letter('p')),
    info(Action::Erase, "Erase tiles", Some(Icon::Eraser), Menu::None, letter('e')),
    info(Action::FlipTiles, "Mirror the tiles in the brush", Some(Icon::Flip), Menu::None, letter('x')),
    info(Action::TurnTiles, "Turn the tiles in the brush", Some(Icon::Turn), Menu::None, letter('r')),
];

impl ActionInfo {
    /// What the settings call it.
    pub fn saved_name(&self) -> String {
        if self.plugin.is_empty() {
            self.name.to_owned()
        } else {
            format!("{}: {}", self.plugin, self.name)
        }
    }

    /// One of the editor itself, and not of a plugin.
    pub fn of(action: Action) -> &'static ActionInfo {
        let found = ACTIONS.iter().find(|info| info.action == action);
        found.expect("every editor action is in the list")
    }
}

/// Whether it works again and again while its key is held.
fn repeats(action: Action) -> bool {
    matches!(action, Action::TenBack | Action::TenForward | Action::LinesUp | Action::LinesDown)
}

/// Whether keys such as letters and Space are for a text field, a menu, the code or
/// the game.
pub fn keys_are_taken(workspace: &Workspace, ui: &Ui) -> bool {
    ui.is_typing() || ui.has_menu() || matches!(workspace.focus, Focus::Code | Focus::Game)
}

/// The action whose shortcut was pressed.
pub fn pressed(workspace: &Workspace, ui: &Ui, controls: &Controls) -> Option<Action> {
    let is_typing = keys_are_taken(workspace, ui);
    let went_down = |action, code| {
        if repeats(action) { controls.typed(code) } else { controls.pressed(code) }
    };
    let is_blocked = |shortcut: Shortcut| {
        // Whoever has just opened a file may start to type.
        let is_letter = matches!(shortcut.cap, Cap::Printed(_)) && !shortcut.ctrl;
        is_typing && shortcut.is_for_text() || is_letter && workspace.focus == Focus::Files
    };
    let exact = workspace.commands.find(|action, shortcut| {
        !is_blocked(shortcut) && shortcut.is_pressed(&ui.input, |code| went_down(action, code))
    });
    // Delete, for example, also works while Shift is still held from selecting. That is
    // only so if nothing else has the key together with Shift.
    let nearly = || {
        let input = Input { shift: false, command: false, ..ui.input.clone() };
        workspace.commands.find(|action, shortcut| {
            matches!(shortcut.cap, Cap::Named(_))
                && !is_blocked(shortcut)
                && shortcut.is_pressed(&input, |code| went_down(action, code))
        })
    };
    // Many programs use this one instead.
    let redoes = !is_typing && ui.input.shortcut('y');
    exact.or_else(nearly).or(redoes.then_some(Action::Redo))
}

pub fn is_possible(workspace: &Workspace, action: Action) -> bool {
    let has_selection = !workspace.selection.is_empty();
    let phase = workspace.run.phase();
    let (tick, end) = workspace.run.ticks();
    if workspace.focus == Focus::Code
        && let Some(file) = workspace.code.open.get(workspace.code.current)
        && let Some(is_possible) = is_possible_in_code(&file.edit, action)
    {
        return is_possible;
    }
    let is_code = workspace.screen == Screen::Code && !workspace.code.open.is_empty();
    match action {
        Action::Undo => workspace.document.next_undo().is_some(),
        Action::Redo => workspace.document.next_redo().is_some(),
        Action::ReadMapAgain => workspace.map_of_scene().is_some(),
        Action::Cut | Action::Copy | Action::Duplicate | Action::Delete | Action::Rename => {
            match workspace.subject() {
                Subject::Nothing => false,
                // Folders cannot be copied.
                Subject::File(path) if action == Action::Duplicate => {
                    !workspace.folder.path(&path).is_dir()
                }
                Subject::File(_) => !matches!(action, Action::Cut | Action::Copy),
                _ if action == Action::Rename => workspace.selection.len() == 1,
                _ => has_selection,
            }
        }
        Action::AddComponent | Action::Hide | Action::Lock => has_selection,
        Action::ToolPaint => painting::any_map(workspace).is_some(),
        Action::Erase => workspace.tool == Tool::Paint,
        Action::FlipTiles => workspace.tool == Tool::Paint && painting::has_stamp(workspace),
        Action::TurnTiles => workspace.tool == Tool::Paint && painting::can_turn(workspace),
        Action::AddInside | Action::MakeScene => workspace.selection.len() == 1,
        Action::Unlink => {
            workspace.selection.len() == 1
                && workspace.first_selected().is_some_and(|object| object.from.is_some())
        }
        Action::PlayOrStop => workspace.run.is_ready() || phase != Phase::Stopped,
        Action::PlayScene => workspace.run.is_ready() && workspace.single_scene().is_some(),
        Action::FreezeOrPlayOn => match phase {
            Phase::Stopped => false,
            Phase::Running => true,
            Phase::Frozen => {
                workspace.run.is_ready() && (workspace.run.crash().is_none() || tick < end)
            }
        },
        Action::WatchAgain => phase == Phase::Frozen && end > 0,
        Action::SlowMotion => phase != Phase::Stopped,
        // At its end, a run would bring them back.
        Action::ForgetProgress => phase == Phase::Stopped && !workspace.progress.is_empty(),
        Action::StepBack | Action::TenBack | Action::ToStart => phase == Phase::Frozen && tick > 0,
        Action::TenForward | Action::ToEnd => phase == Phase::Frozen && tick < end,
        Action::StepForward => {
            phase == Phase::Frozen && (tick < end || workspace.run.crash().is_none())
        }
        // The log of a stopped run is still there, but no tick of it can be shown.
        Action::PreviousEvent => {
            phase != Phase::Stopped && workspace.run.log().iter().any(|(at, _)| *at < tick)
        }
        Action::NextEvent => {
            phase != Phase::Stopped && workspace.run.log().iter().any(|(at, _)| *at > tick)
        }
        Action::Replace
        | Action::GoToLine
        | Action::CommentLines
        | Action::LinesUp
        | Action::LinesDown
        | Action::CloseCode
        | Action::OpenCodeElsewhere => is_code,
        Action::UndoUpgrade => upgrade::can_undo(&workspace.folder),
        Action::GoToDefinition => is_code && workspace.name_at_cursor().is_some(),
        _ => true,
    }
}

/// For the actions that work on the text while code is written. `None` for all
/// others.
fn is_possible_in_code(edit: &TextEdit, action: Action) -> Option<bool> {
    match action {
        Action::Undo => Some(edit.can_undo()),
        Action::Redo => Some(edit.can_redo()),
        Action::Cut | Action::Copy | Action::Delete => Some(!edit.selection().is_empty()),
        Action::Paste | Action::Duplicate | Action::SelectAll => Some(true),
        Action::Rename => Some(false),
        _ => None,
    }
}

/// Does it with the code. Returns false if the action is not about text.
fn perform_in_code(ui: &mut Ui, file: &mut CodeFile, action: Action) -> bool {
    let edit = &mut file.edit;
    match action {
        Action::Undo => _ = edit.undo(),
        Action::Redo => _ = edit.redo(),
        Action::Copy => ui.copy(edit.selected()),
        Action::Cut => {
            ui.copy(edit.selected());
            edit.insert("");
        }
        Action::Paste => edit.insert(&ui.paste()),
        Action::Delete => edit.insert(""),
        Action::Duplicate => edit.duplicate_lines(),
        Action::SelectAll => edit.select_all(),
        Action::CommentLines => edit.comment_lines("//"),
        Action::LinesUp => edit.shift_lines(true),
        Action::LinesDown => edit.shift_lines(false),
        _ => return false,
    }
    file.must_show_cursor = true;
    true
}

/// Whether something that can be switched is on.
pub fn is_on(workspace: &Workspace, action: Action) -> bool {
    match action {
        Action::Snap => workspace.snap,
        Action::Grid => workspace.view.grid,
        Action::Colliders => workspace.view.colliders,
        Action::Mute => workspace.sounds.loudness.is_muted,
        Action::Statistics => workspace.stats.level != Level::Off,
        Action::KeepProgress => workspace.progress.is_on(),
        Action::WatchAgain => workspace.run.is_watching(),
        Action::SlowMotion => workspace.run.is_slow(),
        Action::ToolSelect => workspace.tool == Tool::Select,
        Action::ToolBox
        | Action::ToolRound
        | Action::ToolCapsule
        | Action::ToolTriangle
        | Action::ToolRamp
        | Action::ToolDiamond
        | Action::ToolHexagon => {
            drawing::drawn_by(action).is_some_and(|(form, _)| workspace.tool == Tool::Form(form))
        }
        Action::ToolFree => workspace.tool == Tool::Free && !drawing::is_line(workspace),
        Action::ToolLine => workspace.tool == Tool::Free && drawing::is_line(workspace),
        Action::ToolText => workspace.tool == Tool::Text,
        Action::ToolPaint => workspace.tool == Tool::Paint,
        Action::Hide => are_marked(workspace, Mark::Hidden),
        Action::Lock => are_marked(workspace, Mark::Locked),
        _ => false,
    }
}

fn are_marked(workspace: &Workspace, mark: Mark) -> bool {
    let mut selected = workspace.selection.iter();
    !workspace.selection.is_empty() && selected.all(|id| workspace.marks.is_marked(mark, *id))
}

/// What the window itself has to do afterwards.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Request {
    Quit,
    CloseProject,
    /// Lets the user choose a folder first.
    Browse,
    Open(PathBuf),
    Settings,
    /// Ends the editor and starts it again, with the plugins that were just built.
    Restart,
    /// Something that a plugin does. See [`Action::Plugin`].
    Plugin(usize, usize),
}

/// Does it, if it is possible.
pub fn perform(workspace: &mut Workspace, ui: &mut Ui, action: Action) -> Option<Request> {
    if !is_possible(workspace, action) {
        return None;
    }
    if workspace.focus == Focus::Code
        && let Some(file) = workspace.code.current()
        && perform_in_code(ui, file, action)
    {
        return None;
    }
    match action {
        Action::Quit => return workspace.leave(Request::Quit),
        Action::CloseProject | Action::NewProject => {
            return workspace.leave(Request::CloseProject);
        }
        Action::OpenProject => return Some(Request::Browse),
        Action::Shortcuts => workspace.view.dialogs.open(Dialog::Shortcuts { is_new: true }),
        Action::Documentation => open_elsewhere(workspace, Path::new(DOCUMENTATION)),
        Action::ShowRuns => workspace.view.show_runs(),
        Action::ReportProblem => open_elsewhere(workspace, Path::new(ISSUES)),
        Action::Settings => return Some(Request::Settings),
        Action::Plugin(plugin, action) => return Some(Request::Plugin(plugin, action)),
        Action::Save => _ = workspace.save(),
        Action::Export => workspace.view.dialogs.open(Dialog::Export),
        Action::AddFiles => workspace.browse_for_files(None),
        Action::ReadMapAgain => workspace.read_map_again(),
        Action::ShowFolder => {
            let folder = workspace.folder.root().to_owned();
            open_elsewhere(workspace, &folder);
        }
        Action::UndoUpgrade => workspace.undo_upgrade(),
        Action::Find if workspace.screen != Screen::Code => view::find_object(workspace, ui),
        Action::Find => view::open_find(workspace, ui, FindBox::Find),
        Action::Replace => view::open_find(workspace, ui, FindBox::Replace),
        Action::GoToLine => view::open_find(workspace, ui, FindBox::GoToLine),
        Action::FindEverywhere => view::open_find_everywhere(workspace, ui),
        Action::GoToDefinition => {
            if let Some((file, line, column)) = workspace.definition_at_cursor() {
                workspace.show_code(&file, Some((line, column)));
            } else if let Some(name) = workspace.name_at_cursor() {
                workspace.say(format!("{name} is not made in the code of this project"));
            }
        }
        Action::CommentLines | Action::LinesUp | Action::LinesDown => {}
        Action::CloseCode => workspace.close_code(workspace.code.current),
        Action::OpenCodeElsewhere => {
            if let Some(file) = workspace.code.current() {
                let name = file.name.clone();
                let path = workspace.folder.code_path(&name);
                open_elsewhere(workspace, &path);
            }
        }
        // A stroke would go on with the next move of the mouse, and be back.
        Action::Undo if painting::give_up(workspace) => {}
        Action::Undo => {
            if let Some(text) = workspace.undo() {
                workspace.say(text);
            }
        }
        Action::Redo => {
            if let Some(text) = workspace.redo() {
                workspace.say(text);
            }
        }
        Action::Copy | Action::Cut => {
            if let Subject::Component(component) = workspace.subject() {
                if let Some(text) = workspace.copy_component(&component) {
                    ui.copy(&text);
                }
                if action == Action::Cut {
                    workspace.remove_component(&component);
                } else {
                    workspace.say(format!("{} copied, with its values", title(&component)));
                }
            } else {
                ui.copy(&workspace.document.copy(&workspace.selection));
                if action == Action::Cut {
                    workspace.delete_selected();
                }
            }
        }
        Action::Paste => {
            let text = ui.paste();
            if let Some(part) = Workspace::copied_component(&text) {
                if workspace.selection.is_empty() {
                    workspace.say("Select the object that gets the component first.");
                } else {
                    workspace.paste_component(&part);
                }
            } else if !workspace.paste(&text, workspace.view.place_for_new()) {
                workspace.say("There is nothing copied that fits here.");
            }
        }
        Action::Duplicate => match workspace.subject() {
            Subject::File(path) => {
                let copy = workspace.duplicate_file(&path);
                if let Some(copy) = workspace.check_done(copy) {
                    workspace.say_with_undo(format!("{} made", name(&copy)));
                    view::reveal(workspace, &copy);
                }
            }
            _ => workspace.duplicate_selected(None),
        },
        Action::Delete => match workspace.subject() {
            Subject::Nothing => {}
            Subject::Objects => workspace.delete_selected(),
            Subject::Component(component) => workspace.remove_component(&component),
            Subject::File(path) => match workspace.deletion(&path) {
                Ok(deletion) => workspace.view.dialogs.open(Dialog::Deleting(deletion)),
                Err(problem) => workspace.complain(problem),
            },
        },
        Action::SelectAll => {
            // What is out of reach is not meant.
            let objects = workspace.document.scene().objects.iter().map(|object| object.id);
            let is_free = |id: &u32| !workspace.is_locked(*id) && !workspace.stage.is_hidden(*id);
            workspace.selection = objects.filter(is_free).collect();
        }
        Action::SelectNothing => {
            // While something is painted, Esc only gives that up.
            if painting::give_up(workspace) {
                return None;
            }
            if workspace.tool == Tool::Select {
                workspace.select(None);
            }
            // Esc first throws away what was begun, and then ends drawing.
            if drawing::has_begun(workspace) {
                drawing::start_over(workspace);
            } else {
                drawing::stop(workspace);
            }
        }
        Action::Rename => match workspace.subject() {
            Subject::File(path) if has_fixed_name(&path) => {
                workspace.complain(keep_as_it_is(&path));
            }
            Subject::File(path) => workspace.view.files.renaming = Some(path),
            _ => workspace.view.renaming = Some(workspace.selection[0]),
        },
        Action::Hide => workspace.toggle_mark(Mark::Hidden, &workspace.selection.clone()),
        Action::Lock => workspace.toggle_mark(Mark::Locked, &workspace.selection.clone()),
        Action::AddComponent => {
            if !workspace.screen.has_inspector() {
                show(workspace, Screen::Scene);
            }
            workspace.view.inspector.shows_start = workspace.run.phase() != Phase::Stopped;
            workspace.view.inspector.wants_picker = true;
        }
        Action::NewScene => {
            let new = NewFile::new(NewKind::Scene, view::folder_for_new(workspace));
            workspace.view.dialogs.open(Dialog::NewFile(new));
        }
        Action::NewComponent => {
            let new = NewFile::new(NewKind::Component, "src".to_owned());
            workspace.view.dialogs.open(Dialog::NewFile(new));
        }
        Action::MakeScene => {
            let made = workspace.make_scene_from_selection();
            workspace.check_done(made);
        }
        Action::Unlink => workspace.unlink_selected(),
        Action::AddEmpty => add(workspace, "Object", Vec::new()),
        Action::AddInside => {
            let parent = workspace.selection[0];
            workspace.add_object("Object", Some(parent), [0.0, 0.0], Vec::new());
        }
        Action::AddBox => add(workspace, "Box", vec![part("shape", &[])]),
        Action::AddRound => add(workspace, "Circle", vec![part("shape", &[("form", "Round")])]),
        Action::AddText => add(workspace, "Text", vec![new_text()]),
        Action::AddCamera => add(workspace, "Camera", vec![part("camera", &[])]),
        Action::AddMap => add_map(workspace),
        Action::AddPart => parts::open(workspace, ui),
        Action::AddEffect => effects::open(workspace, ui),
        Action::ToolSelect => workspace.tool = Tool::Select,
        Action::ToolBox
        | Action::ToolRound
        | Action::ToolCapsule
        | Action::ToolTriangle
        | Action::ToolRamp
        | Action::ToolDiamond
        | Action::ToolHexagon => {
            if let Some((form, _)) = drawing::drawn_by(action) {
                workspace.tool = Tool::Form(form);
            }
        }
        Action::ToolFree => drawing::start(workspace, None),
        Action::ToolLine => drawing::start_line(workspace),
        Action::ToolText => workspace.tool = Tool::Text,
        Action::ToolPaint => painting::choose_way(workspace, Way::Brush),
        Action::Erase => painting::choose_way(workspace, Way::Eraser),
        Action::FlipTiles => painting::change_stamp(workspace, Stamp::flipped),
        Action::TurnTiles => painting::change_stamp(workspace, Stamp::turned),
        Action::ShowScene => show(workspace, Screen::Scene),
        Action::ShowCode => {
            show(workspace, Screen::Code);
            if workspace.code.open.is_empty() {
                let first = workspace.code_files.first().cloned();
                if let Some(file) = first {
                    workspace.show_code(&file, None);
                }
            } else {
                // What is typed next goes into the open file.
                workspace.focus = Focus::Code;
            }
        }
        Action::ShowInput => show(workspace, Screen::Input),
        Action::ShowData => show(workspace, Screen::Data),
        Action::ShowPlay => show(workspace, Screen::Play),
        Action::Search => workspace.view.dialogs.open(Dialog::Search(Search::default())),
        Action::Snap => workspace.snap = !workspace.snap,
        Action::Grid => workspace.view.grid = !workspace.view.grid,
        Action::Colliders => workspace.view.colliders = !workspace.view.colliders,
        Action::ChangeWindow => workspace.change_window(),
        Action::ZoomToSelection => workspace.view.zoom_to = Some(workspace.selection.clone()),
        Action::ZoomToAll => workspace.view.zoom_to = Some(Vec::new()),
        Action::PlayOrStop => {
            if workspace.run.phase() == Phase::Stopped {
                play(workspace, None);
            } else {
                stop(workspace);
            }
        }
        Action::PlayScene => {
            let scene = workspace.single_scene().map(str::to_owned);
            play(workspace, scene);
        }
        Action::FreezeOrPlayOn => {
            if workspace.run.phase() == Phase::Running || workspace.run.is_watching() {
                workspace.run.freeze();
                workspace.focus = Focus::Panels;
            } else {
                workspace.run.play_on();
                workspace.focus = Focus::Game;
            }
        }
        Action::WatchAgain if workspace.run.is_watching() => workspace.run.freeze(),
        Action::WatchAgain => workspace.run.watch_again(),
        Action::SlowMotion => workspace.run.toggle_slow_motion(),
        // Remembered by the window, for all projects.
        Action::Mute => workspace.sounds.loudness.is_muted ^= true,
        Action::Statistics => workspace.stats.level = workspace.stats.level.next(),
        Action::KeepProgress => workspace.progress.toggle(),
        Action::ForgetProgress => {
            workspace.progress.forget();
            workspace.say("The next run starts as if it was the first");
        }
        Action::StepBack => workspace.run.show(workspace.run.ticks().0.saturating_sub(1)),
        Action::StepForward => workspace.run.step(view::nothing_held(workspace)),
        Action::TenBack => workspace.run.show(workspace.run.ticks().0.saturating_sub(10)),
        Action::TenForward => workspace.run.show(workspace.run.ticks().0.saturating_add(10)),
        Action::ToStart => workspace.run.show(0),
        Action::ToEnd => workspace.run.show(u32::MAX),
        Action::PreviousEvent => {
            let tick = workspace.run.ticks().0;
            let events = workspace.run.log().iter().rev();
            if let Some(event) = events.map(|(at, _)| *at).find(|at| *at < tick) {
                workspace.run.show(event);
            }
        }
        Action::NextEvent => {
            let tick = workspace.run.ticks().0;
            if let Some(event) = workspace.run.log().iter().map(|(at, _)| *at).find(|at| *at > tick)
            {
                workspace.run.show(event);
            }
        }
        Action::Build => workspace.builder.build(),
    }
    None
}

fn show(workspace: &mut Workspace, screen: Screen) {
    workspace.screen = screen;
    workspace.focus = Focus::Panels;
}

/// Ends the run, and shows what can be edited.
pub fn stop(workspace: &mut Workspace) {
    workspace.run.stop();
    // Whoever tries out keys goes on with those.
    let next = match workspace.screen {
        Screen::Input | Screen::Data => workspace.screen,
        _ => Screen::Scene,
    };
    show(workspace, next);
}

/// Starts the game, or one scene of it as the level. Right after a step that also
/// changed the code, it starts with the new program.
pub fn play(workspace: &mut Workspace, level: Option<String>) {
    if workspace.builder.is_catching_up() {
        workspace.waiting_game = Some(level);
        return workspace.say("The game starts as soon as the new code is built");
    }
    workspace.played_level = level;
    // A game that still runs ends here, so that the new one starts with its settings.
    workspace.run.stop();
    workspace.keep_run();
    let scene = workspace.scene_to_play(workspace.progress.for_next_run());
    // Without the keys that were chosen in the last game.
    workspace.use_first_keys();
    workspace.sounds.forget_missing();
    workspace.run.play(lindworm_player::new_seed(), scene);
    if workspace.screen == Screen::Scene {
        workspace.screen = Screen::Play;
    }
    workspace.focus = Focus::Game;
    workspace.view.show_timeline();
}

fn add(workspace: &mut Workspace, name: &str, parts: Vec<Part>) {
    let place = workspace.view.place_for_new();
    let place = place.unwrap_or_else(|| workspace.view.middle_of_scene(workspace.snap));
    workspace.add_object(name, None, place, parts);
    if workspace.screen == Screen::Play {
        workspace.screen = Screen::Scene;
    }
}

/// A map that uses the picture whose tiles are known already, so that it can be painted
/// right away.
fn add_map(workspace: &mut Workspace) {
    let sheets = &workspace.document.all().sheets;
    let known = sheets.iter().find(|sheet| !sheet.kinds.is_empty() || !sheet.forms.is_empty());
    let picture = known.map(|sheet| sheet.picture.clone());
    let fields: Vec<(&str, &str)> = picture.iter().map(|name| ("picture", &**name)).collect();
    add(workspace, "Map", vec![part("tiles", &fields)]);
}

pub fn part(component: &str, fields: &[(&str, &str)]) -> Part {
    let fields = fields.iter().map(|(name, value)| ((*name).into(), (*value).into())).collect();
    Part { component: component.to_owned(), fields }
}

pub fn open_elsewhere(workspace: &mut Workspace, path: &Path) {
    if let Err(problem) = open_with_system(path) {
        workspace.complain(problem);
    }
}

/// Opens a file, a folder or a page in whatever program the system uses for it.
pub fn open_with_system(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";
    // On any other system no program is known; the spawn below fails and says so.
    #[cfg(not(any(windows, unix)))]
    let program = "";
    let started = std::process::Command::new(program).arg(path).spawn();
    let mut child = started.map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
    // A program that has ended stays in the list of processes until it is waited for.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use lindworm_ui::Theme;

    use super::*;
    use crate::project::{Builder, Folder};

    #[test]
    fn every_shortcut_and_every_name_is_there_once() {
        for (place, info) in ACTIONS.iter().enumerate() {
            let twin = ACTIONS[place + 1..].iter().find(|other| {
                other.action == info.action
                    || other.name == info.name
                    || other.first_shortcut == info.first_shortcut && other.first_shortcut.is_some()
            });
            assert!(twin.is_none(), "{} and {}", info.name, twin.map_or("", |twin| twin.name));
        }
    }

    /// While code is written, Ctrl with these letters belongs to the text. With
    /// Shift as well, most of them do not.
    #[test]
    fn a_shortcut_with_shift_works_in_the_code() {
        let is_for_text = |action| ActionInfo::of(action).first_shortcut.unwrap().is_for_text();
        assert!(is_for_text(Action::SelectAll));
        assert!(!is_for_text(Action::AddComponent));
        assert!(is_for_text(Action::Redo));
    }

    #[test]
    fn code_that_is_shown_takes_the_keyboard_and_a_folder_is_not_copied() {
        let root = std::env::temp_dir().join(format!("lindworm-actions-{}", std::process::id()));
        Folder::create(&root, "Actions").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let mut ui = Ui::new(Theme::default());
        workspace.show_code("main.rs", None);
        perform(&mut workspace, &mut ui, Action::ShowScene);
        perform(&mut workspace, &mut ui, Action::ShowCode);
        assert!(workspace.focus == Focus::Code);

        view::reveal(&mut workspace, "src");
        assert!(!is_possible(&workspace, Action::Duplicate));
        view::reveal(&mut workspace, "src/main.rs");
        assert!(is_possible(&workspace, Action::Duplicate));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_stopped_run_has_no_events_to_go_to() {
        let mut bench = crate::trial::Bench::empty("stopped-events", "Events");
        let workspace = &mut bench.workspace;
        let moment = lindworm_link::Moment { end: 90, ..Default::default() };
        workspace.run.pretend(moment, &[(7, "Caught a star")]);
        assert!(is_possible(workspace, Action::NextEvent));
        workspace.run.stop();
        assert!(!is_possible(workspace, Action::NextEvent));
        assert!(!is_possible(workspace, Action::PreviousEvent));
    }

    #[test]
    fn every_action_is_in_the_list() {
        let code = include_str!("actions.rs");
        let (_, code) = code.split_once("pub enum Action {").unwrap();
        let (all, _) = code.split_once('}').unwrap();
        let names = all.lines().map(|line| line.trim().trim_end_matches(','));
        let names = names.filter(|line| !line.is_empty() && !line.starts_with("//"));
        for name in names.filter(|name| !name.starts_with("Plugin(")) {
            let is_listed = ACTIONS.iter().any(|info| format!("{:?}", info.action) == name);
            assert!(is_listed, "{name} is missing");
        }
    }
}
