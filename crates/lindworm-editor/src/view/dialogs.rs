use std::mem::discriminant;

use lindworm_draw::Color;
use lindworm_ui::{Button, Icon, Id, Key, Rect, Style, Ui};

use super::input::{self, NewKey};
use super::painting::{self, Painting};
use super::search::{self, Search};
use super::{export, files, shortcuts};
use crate::actions::{Action, Request};
use crate::filing::Deletion;
use crate::names::{ComponentNames, time_since, title};
use crate::project::SCENES;
use crate::project::files::{is_inside, join, name};
use crate::runs::Runs;
use crate::safety::Rescue;
use crate::upgrade::Upgrade;
use crate::workspace::{Conflict, Focus, Keep, Workspace};

const WIDTH: f32 = 440.0;
const LINE: f32 = 19.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewKind {
    Scene,
    Component,
    Table,
    Code,
    Folder,
}

impl NewKind {
    pub const ALL: [NewKind; 5] =
        [NewKind::Scene, NewKind::Component, NewKind::Table, NewKind::Code, NewKind::Folder];

    pub fn title(self) -> &'static str {
        match self {
            NewKind::Scene => "New scene",
            NewKind::Component => "New component in Rust",
            NewKind::Table => "New table of data",
            NewKind::Code => "New Rust file",
            NewKind::Folder => "New folder",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            NewKind::Scene => Icon::Layers,
            NewKind::Component => Icon::Braces,
            NewKind::Table => Icon::Table,
            NewKind::Code => Icon::FileCode,
            NewKind::Folder => Icon::NewFolder,
        }
    }
}

/// Something in the middle of the window that has to be closed before anything
/// else reacts.
pub enum Dialog {
    Search(Search),
    NewFile(NewFile),
    KeepRun(KeptRun),
    Deleting(Deletion),
    /// Waits for a key for an action.
    NewKey(NewKey),
    /// A file with unsaved changes that the user wants to close.
    Closing(String),
    Conflict(Conflict),
    /// What the user wants although there is unsaved work.
    Leaving(Request),
    /// What the last session did not save.
    Rescue(Rescue),
    /// The project is from an older version.
    Upgrade(Upgrade),
    /// The version of the newer editor that the project was last opened with.
    TooNew(String),
    Shortcuts {
        is_new: bool,
    },
    Export,
    /// A large area is painted.
    Painting(Painting),
    /// What a map of another program held that was not taken over.
    Imported {
        title: String,
        notes: Vec<String>,
    },
}

/// Only the last one is shown. The others wait below it.
#[derive(Default)]
pub struct Dialogs {
    open: Vec<Dialog>,
    /// The window with the settings is above everything else.
    pub are_covered: bool,
}

impl Dialogs {
    /// Replaces one of the same kind, so that nothing is asked twice.
    pub fn open(&mut self, dialog: Dialog) {
        self.open.retain(|open| discriminant(open) != discriminant(&dialog));
        self.open.push(dialog);
    }

    pub fn take(&mut self) -> Option<Dialog> {
        self.open.pop()
    }

    pub fn are_closed(&self) -> bool {
        self.open.is_empty() && !self.are_covered
    }

    /// What the last map did not hand over, if that is shown.
    #[cfg(test)]
    pub fn notes(&self) -> Option<&[String]> {
        self.open.iter().rev().find_map(|dialog| match dialog {
            Dialog::Imported { notes, .. } => Some(notes.as_slice()),
            _ => None,
        })
    }

    pub fn has_rescue(&self) -> bool {
        self.open.iter().any(|dialog| matches!(dialog, Dialog::Rescue(_)))
    }

    pub fn shows_export(&self) -> bool {
        self.open.iter().any(|dialog| matches!(dialog, Dialog::Export))
    }

    /// Whether a large area is being painted in a thread, behind its window.
    pub fn shows_painting(&self) -> bool {
        self.open.iter().any(|dialog| matches!(dialog, Dialog::Painting(_)))
    }
}

/// A file or folder that is about to be made.
pub struct NewFile {
    kind: NewKind,
    /// Where it goes. Empty for the project itself.
    folder: String,
    name: String,
}

impl NewFile {
    pub fn new(kind: NewKind, folder: String) -> NewFile {
        // The game only finds each kind in its own folder.
        let home = match kind {
            NewKind::Scene => SCENES,
            NewKind::Component | NewKind::Table | NewKind::Code => "src",
            NewKind::Folder => "",
        };
        let is_home = folder == home || is_inside(&folder, home);
        let folder = if is_home { folder } else { home.to_owned() };
        NewFile { kind, folder, name: String::new() }
    }

    pub fn named(self, name: &str) -> NewFile {
        NewFile { name: name.to_owned(), ..self }
    }
}

/// A saved run that is about to get a file for a test.
pub struct KeptRun {
    run: String,
    name: String,
}

impl KeptRun {
    pub fn new(run: String) -> KeptRun {
        KeptRun { run, name: String::new() }
    }
}

/// Asks something in the middle of the window. Nothing else reacts meanwhile.
pub fn dialog<T>(
    ui: &mut Ui,
    title: &str,
    size: [f32; 2],
    draw: impl FnOnce(&mut Ui, Rect) -> T,
) -> T {
    let [width, window_height] = ui.window_size();
    let window = Rect::new(0.0, 0.0, width, window_height);
    ui.over(window, |ui| {
        ui.fill(window, Color::hex(0).opacity(0.45));
        let area = window.middle(size[0], size[1]);
        ui.floating_box(area);
        ui.fill(Rect { width: 46.0, height: 3.0, ..area.inset(20.0, 0.0) }, ui.accent);
        let mut inside = area.inset(20.0, 16.0);
        ui.text(inside.cut_top(24.0), title, Style::Title, ui.theme.text);
        inside.cut_top(8.0);
        draw(ui, inside)
    })
}

/// The height of a dialog that shows these paragraphs above its buttons.
fn height_for<'a>(ui: &mut Ui, texts: impl IntoIterator<Item = &'a String>) -> f32 {
    // The paddings and the title of `dialog`, and the row of its buttons.
    let mut height = 24.0 + 8.0 + 32.0 + 30.0 + 16.0;
    for text in texts {
        height += ui.wrap(text, Style::Body, WIDTH - 56.0).len() as f32 * LINE;
    }
    height
}

/// Buttons at the bottom right, the last one being the main one. Returns the
/// place of the clicked one.
pub fn buttons(ui: &mut Ui, area: Rect, names: &[&str]) -> Option<usize> {
    buttons_with(ui, area, names, Button::Main)
}

fn buttons_with(ui: &mut Ui, mut area: Rect, names: &[&str], main: Button) -> Option<usize> {
    let mut row = area.cut_bottom(30.0);
    let mut clicked = None;
    for (place, name) in names.iter().enumerate().rev() {
        let is_main = place + 1 == names.len();
        let look = if is_main { main } else { Button::Raised };
        let width = ui.button_width(None, name).max(76.0);
        if ui.button(row.cut_right(width), look, None, name) {
            clicked = Some(place);
        }
        row.cut_right(8.0);
    }
    clicked
}

/// Shows the last dialog that was opened. Returns what the window has to do now
/// that the user answered.
pub fn show(workspace: &mut Workspace, ui: &mut Ui) -> Option<Request> {
    let dialog = workspace.view.dialogs.take()?;
    let place = workspace.view.dialogs.open.len();
    let mut request = None;
    // What is still open afterwards.
    let dialog = match dialog {
        Dialog::Search(search) => {
            let (search, wanted) = search::show(workspace, ui, search);
            request = wanted;
            search.map(Dialog::Search)
        }
        Dialog::NewFile(new) => ask_for_name(workspace, ui, new),
        Dialog::KeepRun(kept) => ask_about_keeping(workspace, ui, kept),
        Dialog::Deleting(deletion) => ask_about_deleting(workspace, ui, deletion),
        Dialog::NewKey(new) => input::ask_for_key(workspace, ui, new).map(Dialog::NewKey),
        Dialog::Closing(file) => ask_about_closing(workspace, ui, file),
        Dialog::Conflict(conflict) => ask_about_conflict(workspace, ui, conflict),
        Dialog::Leaving(wanted) => match ask_about_unsaved(workspace, ui) {
            Some(may_leave) => {
                request = may_leave.then_some(wanted);
                None
            }
            None => Some(Dialog::Leaving(wanted)),
        },
        Dialog::Rescue(rescue) => ask_about_rescue(workspace, ui, rescue),
        Dialog::Upgrade(upgrade) => ask_about_upgrade(workspace, ui, upgrade),
        Dialog::TooNew(version) => match ask_about_newer(ui, &version) {
            Some(opens_anyway) => {
                request = (!opens_anyway).then_some(Request::CloseProject);
                None
            }
            None => Some(Dialog::TooNew(version)),
        },
        Dialog::Shortcuts { is_new } => shortcuts::show(ui, &workspace.commands, is_new)
            .then_some(Dialog::Shortcuts { is_new: false }),
        Dialog::Export => export::show(workspace, ui).then_some(Dialog::Export),
        Dialog::Painting(work) => painting::show_behind(workspace, ui, work).map(Dialog::Painting),
        Dialog::Imported { title, notes } => {
            tell_notes(ui, &title, &notes).then_some(Dialog::Imported { title, notes })
        }
    };
    if let Some(dialog) = dialog {
        // Something else may have opened above it meanwhile.
        workspace.view.dialogs.open.insert(place, dialog);
    }
    request
}

fn ask_about_rescue(workspace: &mut Workspace, ui: &mut Ui, rescue: Rescue) -> Option<Dialog> {
    let mut names = Vec::new();
    names.extend(rescue.unsaved.scene.as_ref().map(|_| "scenes and data".to_owned()));
    names.extend(rescue.unsaved.code.iter().map(|(name, _)| name.clone()));
    let since = rescue.since.map_or(String::new(), |time| format!(" {}", time_since(time)));
    let text = format!(
        "The editor stopped{since}, before this was saved: {}. There is a copy of it.",
        names.join(", ")
    );
    let end = "Bringing it back does not change your files until you save.".to_owned();
    let height = height_for(ui, [&text, &end]);
    let answer = dialog(ui, "Bring back your work?", [WIDTH, height], |ui, mut area| {
        ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
        area.cut_top(8.0);
        ui.paragraph(&mut area, &end, Style::Body, ui.theme.muted);
        buttons(ui, area, &["Throw away", "Bring it back"])
    });
    match answer {
        None => return Some(Dialog::Rescue(rescue)),
        Some(1) => {
            let result = workspace.bring_back(&rescue.unsaved);
            if workspace.check_done(result).is_some() {
                workspace.say("Your work is back. Save it to keep it.");
            } else {
                // Otherwise the next copy would replace it.
                return Some(Dialog::Rescue(rescue));
            }
        }
        Some(_) => workspace.safety.clear(),
    }
    None
}

fn ask_about_upgrade(workspace: &mut Workspace, ui: &mut Ui, upgrade: Upgrade) -> Option<Dialog> {
    let version = env!("CARGO_PKG_VERSION");
    let start = format!("It is from {}. For {version}, this changes:", upgrade.from);
    let steps: Vec<String> = upgrade.steps.iter().map(|step| format!("- {step}")).collect();
    let end = "The old files are kept, and Undo upgrade brings them back. If your code uses \
               something that is gone, Problems says what to write instead."
        .to_owned();
    let height = height_for(ui, steps.iter().chain([&start, &end])) + 16.0;
    let answer = dialog(ui, "Upgrade this project?", [WIDTH, height], |ui, mut area| {
        ui.paragraph(&mut area, &start, Style::Body, ui.theme.muted);
        area.cut_top(8.0);
        for step in &steps {
            ui.paragraph(&mut area, step, Style::Body, ui.theme.text);
        }
        area.cut_top(8.0);
        ui.paragraph(&mut area, &end, Style::Body, ui.theme.muted);
        buttons(ui, area, &["Not now", "Upgrade"])
    });
    match answer {
        None => return Some(Dialog::Upgrade(upgrade)),
        Some(1) => workspace.upgrade(&upgrade),
        Some(_) => {}
    }
    None
}

/// More notes than this would not fit on a small window.
const MOST_NOTES: usize = 12;

/// Returns whether it stays open.
fn tell_notes(ui: &mut Ui, title: &str, notes: &[String]) -> bool {
    let mut shown: Vec<String> =
        notes.iter().take(MOST_NOTES).map(|note| format!("- {note}")).collect();
    if notes.len() > MOST_NOTES {
        shown.push(format!("and {} more", notes.len() - MOST_NOTES));
    }
    let height = height_for(ui, &shown);
    dialog(ui, title, [WIDTH, height], |ui, mut area| {
        for note in &shown {
            ui.paragraph(&mut area, note, Style::Body, ui.theme.muted);
        }
        buttons(ui, area, &["Close"]).is_none()
    })
}

/// Returns whether the user wants to open the project anyway, once they answered.
fn ask_about_newer(ui: &mut Ui, version: &str) -> Option<bool> {
    let text = format!(
        "It was last opened with Lindworm {version}, and this is {}. What is new in it may be \
         missing here, and saving can lose it.",
        env!("CARGO_PKG_VERSION")
    );
    let height = height_for(ui, [&text]);
    let answer =
        dialog(ui, "This project is from a newer version", [WIDTH, height], |ui, mut area| {
            ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
            buttons(ui, area, &["Open anyway", "Close it"])
        });
    answer.map(|place| place == 0)
}

/// The heading and the text of the question about files that both sides changed.
fn conflict_texts(conflict: &Conflict) -> (String, String) {
    let files = match conflict {
        Conflict::Scene(files) => files.as_slice(),
        Conflict::Code(name) => std::slice::from_ref(name),
    };
    let (heading, what, they, versions) = match files {
        [file] => {
            (format!("{file} was changed elsewhere"), "this file".to_owned(), "it", "version")
        }
        _ => {
            let heading = format!("{} files were changed elsewhere", files.len());
            (heading, files.join(", "), "they", "versions")
        }
    };
    let text = format!(
        "Another program wrote to {what} while {they} had unsaved changes here. If you take the \
         other {versions}, Undo brings yours back."
    );
    (heading, text)
}

fn ask_about_conflict(
    workspace: &mut Workspace,
    ui: &mut Ui,
    conflict: Conflict,
) -> Option<Dialog> {
    let (heading, text) = conflict_texts(&conflict);
    // No Enter here: either answer gives up one of the two versions.
    let height = height_for(ui, [&text]);
    let answer = dialog(ui, &heading, [WIDTH, height], |ui, mut area| {
        ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
        buttons(ui, area, &["Cancel", "Take the other", "Keep mine"])
    });
    match answer {
        _ if ui.input.escape => {}
        None => return Some(Dialog::Conflict(conflict)),
        Some(0) => {}
        Some(1) => workspace.resolve(conflict, Keep::Theirs),
        Some(_) => workspace.resolve(conflict, Keep::Mine),
    }
    None
}

fn ask_for_name(workspace: &mut Workspace, ui: &mut Ui, mut new: NewFile) -> Option<Dialog> {
    let field = Id::new("name of a new file");
    if !ui.is_typing() {
        ui.type_in(field, &new.name);
    }
    let kind = new.kind;
    let is_empty = |name: &str| name.trim().is_empty();
    let answer = dialog(ui, kind.title(), [WIDTH, 212.0], |ui, mut area| {
        let hint = match kind {
            NewKind::Scene => "Name, such as cave",
            NewKind::Component => "Name, such as Lantern Light",
            NewKind::Table => "Name of many things, such as Weapons",
            NewKind::Code => "Name, such as Helpers",
            NewKind::Folder => "Name, such as pictures",
        };
        ui.live_field(field, area.cut_top(32.0), &mut new.name, hint);
        area.cut_top(10.0);
        let names = ComponentNames::new(&new.name);
        let is_taken = |names: &ComponentNames| {
            workspace.component(&names.table).is_some()
                || workspace.own_code.iter().any(|own| own.module == names.table)
        };
        let problem = match &names {
            _ if is_empty(&new.name) || kind == NewKind::Folder => None,
            _ if kind == NewKind::Scene => workspace.free_scene_name(&new.name, &new.folder).err(),
            Ok(names) if is_taken(names) => Some("Something has this name already.".to_owned()),
            Ok(_) => None,
            Err(problem) => Some(problem.clone()),
        };
        let about = match (kind, &names) {
            (NewKind::Folder, _) => "The code does not notice when a file moves to \
                another folder."
                .to_owned(),
            (NewKind::Scene, _) => "A level, or something that is placed more than once or \
                added by the rules, such as a gate or a bullet."
                .to_owned(),
            (_, Ok(names)) if !is_empty(&new.name) => {
                let path = join(&new.folder, &format!("{}.rs", names.table));
                let content = match kind {
                    NewKind::Component => " with your own data and rules",
                    NewKind::Table => ", where each field of the struct is a column",
                    _ => "",
                };
                format!("Writes {path}{content}.")
            }
            (NewKind::Component, _) => {
                "A component is data that objects can have, with rules that change it.".to_owned()
            }
            (NewKind::Table, _) => {
                "Rows of the same kind that rules read, such as items with their prices.".to_owned()
            }
            (NewKind::Code, _) => {
                "For code that several components share. It is not a component itself.".to_owned()
            }
        };
        match &problem {
            Some(problem) => ui.paragraph(&mut area, problem, Style::Body, ui.theme.bad),
            None => ui.paragraph(&mut area, &about, Style::Body, ui.theme.muted),
        }
        if kind == NewKind::Component && !workspace.selection.is_empty() {
            let text = format!("Goes to {}.", workspace.selection_name());
            ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
        }
        let clicked = buttons(ui, area, &["Cancel", "Create"]);
        let is_ready = problem.is_none() && !is_empty(&new.name);
        match clicked {
            None if ui.input.key(Key::Enter) && is_ready => Some(1),
            Some(1) if !is_ready => None,
            clicked => clicked,
        }
    });
    if ui.input.escape || answer == Some(0) {
        ui.finish_typing();
        return None;
    }
    if answer.is_none() {
        return Some(Dialog::NewFile(new));
    }
    ui.finish_typing();
    let made = match kind {
        NewKind::Scene => workspace.new_scene(&new.name, &new.folder).map(drop),
        NewKind::Component => workspace.new_component(&new.name, &new.folder),
        NewKind::Table => workspace
            .new_table(&new.name, &new.folder)
            .map(|table| super::show_row(workspace, &table, "")),
        NewKind::Code => workspace.new_code_file(&new.name, &new.folder),
        NewKind::Folder => workspace.new_folder(&new.name, &new.folder).map(|path| {
            files::reveal(&mut workspace.view.files, &path);
            workspace.focus = Focus::Files;
        }),
    };
    workspace.check_done(made);
    None
}

fn ask_about_keeping(workspace: &mut Workspace, ui: &mut Ui, mut kept: KeptRun) -> Option<Dialog> {
    let field = Id::new("name of a kept run");
    if !ui.is_typing() {
        ui.type_in(field, &kept.name);
    }
    let answer = dialog(ui, "Keep this run for a test", [WIDTH, 212.0], |ui, mut area| {
        let hint = "What went wrong, such as falls-through-bridge";
        ui.live_field(field, area.cut_top(32.0), &mut kept.name, hint);
        area.cut_top(10.0);
        let file = match kept.name.trim() {
            "" => None,
            name => Some(Runs::of(&workspace.folder).name_to_keep(name)),
        };
        let about = "Writes a file with the scenes and everything that was pressed. A test can \
                     repeat it, so that a mistake that was corrected does not come back.";
        match &file {
            Some(Err(problem)) => ui.paragraph(&mut area, problem, Style::Body, ui.theme.bad),
            _ => ui.paragraph(&mut area, about, Style::Body, ui.theme.muted),
        }
        let clicked = buttons(ui, area, &["Cancel", "Keep"]);
        let is_ready = matches!(file, Some(Ok(_)));
        match clicked {
            None if ui.input.key(Key::Enter) && is_ready => Some(1),
            Some(1) if !is_ready => None,
            clicked => clicked,
        }
    });
    if answer.is_none() && !ui.input.escape {
        return Some(Dialog::KeepRun(kept));
    }
    ui.finish_typing();
    if answer == Some(1) {
        workspace.keep_for_test(&kept.run, &kept.name);
    }
    None
}

fn ask_about_deleting(
    workspace: &mut Workspace,
    ui: &mut Ui,
    deletion: Deletion,
) -> Option<Dialog> {
    let count = |number: usize, one: &str| {
        if number == 1 { format!("1 {one}") } else { format!("{number} {one}s") }
    };
    let Deletion { path, files, components, tables, objects, uses, .. } = &deletion;
    let Deletion { is_of_scenes, with_copies, leading_there, can_undo, .. } = &deletion;
    let mut effects = Vec::new();
    if !components.is_empty() {
        effects.push("takes it out of main.rs".to_owned());
        effects.push(match objects.len() {
            0 => "changes no object, because none has it".to_owned(),
            1..4 => format!("removes it from {}", objects.join(", ")),
            many => format!("removes it from {many} objects"),
        });
    }
    for (table, rows) in tables {
        let rows = count(*rows, "row");
        effects.push(format!("takes the table {} away, with {rows}", title(table)));
    }
    let left = [
        (&deletion.without_picture, "picture"),
        (&deletion.without_sound, "sound"),
        (&deletion.without_font, "font"),
    ];
    for (objects, what) in left.into_iter().filter(|(objects, _)| !objects.is_empty()) {
        effects.push(match objects.len() {
            1..4 => format!("leaves {} without a {what}", objects.join(", ")),
            many => format!("leaves {many} objects without a {what}"),
        });
    }
    if deletion.has_icon {
        effects.push("leaves the game without its icon".to_owned());
    }
    if !with_copies.is_empty() {
        let scenes = with_copies.join(", ");
        effects.push(format!("leaves the copies in {scenes} with nothing to show"));
    }
    if !leading_there.is_empty() {
        let scenes = leading_there.join(", ");
        effects.push(format!("leaves fields in {scenes} that lead to nothing"));
    }
    for (file, lines) in uses {
        effects.push(format!("leaves {} in {file} for you to change", count(*lines, "line")));
    }
    let intro = before_effects(components, *files, !effects.is_empty());
    let what = if files.is_some() { "The folder" } else { "The file" };
    let undo = workspace.commands.key(Action::Undo);
    let end = if *is_of_scenes {
        format!("{what} is removed, not put into your trash. {undo} brings everything back.")
    } else if *can_undo {
        format!("{what} goes to your trash. {undo} brings everything back.")
    } else {
        format!("{what} goes to your trash. It is too large to come back with {undo}.")
    };
    let height = height_for(ui, effects.iter().chain([&intro, &end]));
    let heading = format!("Delete {}?", name(path));
    let answer = dialog(ui, &heading, [WIDTH, height], |ui, mut area| {
        if !intro.is_empty() {
            ui.paragraph(&mut area, &intro, Style::Body, ui.theme.muted);
        }
        for effect in &effects {
            let dot = Rect { height: LINE, ..area }.cut_left(14.0).middle(4.0, 4.0);
            ui.push(ui.shape(dot, ui.theme.muted).rounded(2.0));
            let mut text = area;
            text.cut_left(16.0);
            ui.paragraph(&mut text, effect, Style::Body, ui.theme.text);
            area.cut_top(text.top - area.top);
        }
        area.cut_top(8.0);
        ui.paragraph(&mut area, &end, Style::Body, ui.theme.muted);
        let clicked = buttons_with(ui, area, &["Cancel", "Delete"], Button::Danger);
        clicked.or(ui.input.key(Key::Enter).then_some(1))
    });
    if ui.input.escape || answer == Some(0) {
        return None;
    }
    if answer.is_none() {
        return Some(Dialog::Deleting(deletion));
    }
    let result = workspace.delete_file(path);
    if workspace.check_done(result).is_some() {
        workspace.say_with_undo(format!("{} deleted", name(path)));
    }
    None
}

/// What is said before the list of what deleting does.
fn before_effects(components: &[String], files: Option<usize>, has_effects: bool) -> String {
    let inside = match files {
        Some(1) => "There is 1 file inside.".to_owned(),
        Some(files) => format!("There are {files} files inside."),
        None => String::new(),
    };
    let names: Vec<String> = components.iter().map(|name| title(name)).collect();
    let code = match (names.as_slice(), files) {
        ([], _) => String::new(),
        ([one], None) => format!("This is the code of the component {one}."),
        (many, _) => format!("It has the code of {}.", many.join(", ")),
    };
    let deleting = if has_effects { "Deleting it:" } else { "" };
    let parts = [inside.as_str(), &code, deleting];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

fn ask_about_closing(workspace: &mut Workspace, ui: &mut Ui, file: String) -> Option<Dialog> {
    let place = workspace.code.open.iter().position(|open| open.name == file)?;
    let heading = format!("Save {file} first?");
    let answer = dialog(ui, &heading, [WIDTH, 136.0], |ui, mut area| {
        let text = "It has changes that are only here. They would be lost.";
        ui.paragraph(&mut area, text, Style::Body, ui.theme.muted);
        let clicked = buttons(ui, area, &["Cancel", "Throw away", "Save"]);
        clicked.or(ui.input.key(Key::Enter).then_some(2))
    });
    match answer {
        _ if ui.input.escape => {}
        None => return Some(Dialog::Closing(file)),
        Some(0) => {}
        Some(1) => {
            workspace.code.close(place);
            workspace.update_safety_copy();
        }
        Some(_) if workspace.code.open[place].is_changed_elsewhere() => {
            workspace.view.dialogs.open(Dialog::Conflict(Conflict::Code(file)));
        }
        Some(_) => {
            let saved = workspace.code.open[place].save();
            if workspace.check_done(saved).is_some() {
                workspace.code.close(place);
            }
        }
    }
    None
}

/// Asks what to do with unsaved work before it would be lost. Once the user has
/// answered, it returns whether it was taken care of.
fn ask_about_unsaved(workspace: &mut Workspace, ui: &mut Ui) -> Option<bool> {
    let clicked = dialog(ui, "Save your work?", [WIDTH, 150.0], |ui, mut area| {
        ui.icon(area.cut_left(20.0).cut_top(19.0), Icon::Warning, 16.0, ui.theme.warning);
        area.cut_left(6.0);
        let text = format!("{} has changes that are not saved.", workspace.folder.name());
        ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
        let clicked = buttons(ui, area, &["Cancel", "Throw away", "Save"]);
        clicked.or(ui.input.key(Key::Enter).then_some(2))
    });
    match clicked {
        Some(1) => {
            workspace.safety.clear();
            Some(true)
        }
        Some(2) => {
            let is_saved = workspace.save();
            workspace.update_safety_copy();
            Some(is_saved)
        }
        None if !ui.input.escape => None,
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delete_dialog_speaks_of_one_file_and_introduces_its_list() {
        assert_eq!(before_effects(&[], Some(1), false), "There is 1 file inside.");
        assert_eq!(before_effects(&[], Some(3), true), "There are 3 files inside. Deleting it:");
        let one = before_effects(&["fire_fly".to_owned()], None, true);
        assert_eq!(one, "This is the code of the component Fire fly. Deleting it:");
        assert_eq!(before_effects(&[], None, false), "");
    }

    #[test]
    fn what_opens_later_does_not_replace_the_rescue() {
        let mut dialogs = Dialogs::default();
        let unsaved = crate::safety::Unsaved::default();
        dialogs.open(Dialog::Rescue(Rescue { unsaved, since: None }));
        // The window is closed twice.
        for _ in 0..2 {
            dialogs.open(Dialog::Leaving(Request::Quit));
        }
        assert!(matches!(dialogs.take(), Some(Dialog::Leaving(Request::Quit))));
        assert!(dialogs.has_rescue());
        assert!(matches!(dialogs.take(), Some(Dialog::Rescue(_))));
        assert!(dialogs.are_closed());
    }
}
