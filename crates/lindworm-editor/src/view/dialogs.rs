use lindworm_draw::Color;
use lindworm_ui::{Button, Icon, Id, Key, Rect, Style, Ui};

use super::files;
use crate::actions::{Action, Request, keys};
use crate::filing::Deletion;
use crate::names::{ComponentNames, time_since, title};
use crate::project::files::{is_inside, join, name};
use crate::safety::Rescue;
use crate::workspace::{Conflict, Focus, Keep, Workspace};

const WIDTH: f32 = 440.0;
const LINE: f32 = 19.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewKind {
    Component,
    Code,
    Folder,
}

impl NewKind {
    pub fn title(self) -> &'static str {
        match self {
            NewKind::Component => "New component in Rust",
            NewKind::Code => "New Rust file",
            NewKind::Folder => "New folder",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            NewKind::Component => Icon::Braces,
            NewKind::Code => Icon::FileCode,
            NewKind::Folder => Icon::NewFolder,
        }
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
        let is_source = folder == "src" || is_inside(&folder, "src");
        let folder = if kind == NewKind::Folder || is_source { folder } else { "src".to_owned() };
        NewFile { kind, folder, name: String::new() }
    }

    pub fn named(self, name: &str) -> NewFile {
        NewFile { name: name.to_owned(), ..self }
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

fn paragraph(ui: &mut Ui, area: &mut Rect, text: &str, color: Color) {
    for line in ui.wrap(text, Style::Body, area.width) {
        ui.text(area.cut_top(LINE), &line, Style::Body, color);
    }
}

/// Returns what may be done now that the user answered.
pub fn show(workspace: &mut Workspace, ui: &mut Ui) -> Option<Request> {
    if let Some(conflict) = workspace.view.conflict.take() {
        ask_about_conflict(workspace, ui, conflict);
    }
    if let Some(new) = workspace.view.new_file.take() {
        ask_for_name(workspace, ui, new);
    }
    if let Some(file) = workspace.view.closing.take() {
        ask_about_closing(workspace, ui, file);
    }
    if let Some(deletion) = workspace.view.deleting.take() {
        ask_about_deleting(workspace, ui, deletion);
    }
    if let Some(rescue) = workspace.view.rescue.take() {
        ask_about_rescue(workspace, ui, rescue);
        return None;
    }
    let leaving = workspace.view.leaving.clone()?;
    ask_about_unsaved(workspace, ui).then_some(leaving)
}

fn ask_about_rescue(workspace: &mut Workspace, ui: &mut Ui, rescue: Rescue) {
    let mut names = Vec::new();
    names.extend(rescue.unsaved.scene.as_ref().map(|_| "the scene".to_owned()));
    names.extend(rescue.unsaved.code.iter().map(|(name, _)| name.clone()));
    let since = rescue.since.map_or(String::new(), |time| format!(" {}", time_since(time)));
    let text = format!(
        "The editor stopped{since}, before this was saved: {}. There is a copy of it.",
        names.join(", ")
    );
    let end = "Bringing it back does not change your files until you save.";
    let mut height = 24.0 + 8.0 + 32.0 + 30.0 + 16.0;
    for text in [&text, end] {
        height += ui.wrap(text, Style::Body, WIDTH - 56.0).len() as f32 * LINE;
    }
    let answer = dialog(ui, "Bring back your work?", [WIDTH, height], |ui, mut area| {
        paragraph(ui, &mut area, &text, ui.theme.muted);
        area.cut_top(8.0);
        paragraph(ui, &mut area, end, ui.theme.muted);
        buttons(ui, area, &["Throw it away", "Bring it back"])
    });
    match answer {
        None => workspace.view.rescue = Some(rescue),
        Some(1) => {
            let result = workspace.bring_back(&rescue.unsaved);
            if workspace.check_done(result).is_some() {
                workspace.say("Your work is back. Save it to keep it.");
            } else {
                // Otherwise the next copy would replace it.
                workspace.view.rescue = Some(rescue);
            }
        }
        Some(_) => workspace.safety.clear(),
    }
}

fn ask_about_conflict(workspace: &mut Workspace, ui: &mut Ui, conflict: Conflict) {
    let (name, text, names): (_, _, &[&str]) = match &conflict {
        Conflict::Scene => (
            "The scene",
            "Another program wrote to the scene file since it was opened. Saving now replaces \
             what it wrote.",
            &["Cancel", "Replace it"],
        ),
        Conflict::Code(name) => (
            name.as_str(),
            "Another program wrote to this file while it had unsaved changes here. If you take \
             the other version, Undo brings yours back.",
            &["Cancel", "Take the other", "Keep mine"],
        ),
    };
    let heading = format!("{name} was changed elsewhere");
    let answer = dialog(ui, &heading, [WIDTH, 164.0], |ui, mut area| {
        paragraph(ui, &mut area, text, ui.theme.muted);
        buttons(ui, area, names)
    });
    match answer {
        _ if ui.input.escape => {}
        None => workspace.view.conflict = Some(conflict),
        Some(0) => {}
        Some(place) if place + 1 == names.len() => workspace.resolve(conflict, Keep::Mine),
        Some(_) => workspace.resolve(conflict, Keep::Theirs),
    }
}

fn ask_for_name(workspace: &mut Workspace, ui: &mut Ui, mut new: NewFile) {
    let field = Id::new("name of a new file");
    if !ui.is_typing() {
        ui.type_in(field, &new.name);
    }
    let kind = new.kind;
    let is_empty = |name: &str| name.trim().is_empty();
    let answer = dialog(ui, kind.title(), [WIDTH, 212.0], |ui, mut area| {
        let hint = match kind {
            NewKind::Component => "Name, such as Lantern Light",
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
            Ok(names) if is_taken(names) => Some("Something has this name already.".to_owned()),
            Ok(_) => None,
            Err(problem) => Some(problem.clone()),
        };
        let about = match (kind, &names) {
            (NewKind::Folder, _) => "Folders keep things in order. The code does not \
                notice when a file moves to another one."
                .to_owned(),
            (_, Ok(names)) if !is_empty(&new.name) => {
                let path = join(&new.folder, &format!("{}.rs", names.table));
                let content =
                    if kind == NewKind::Component { " with your own data and rules" } else { "" };
                format!("Writes {path}{content}.")
            }
            (NewKind::Component, _) => {
                "A component is data that objects can have, with rules that change it.".to_owned()
            }
            (NewKind::Code, _) => {
                "For code that several components share. It is not a component itself.".to_owned()
            }
        };
        match &problem {
            Some(problem) => paragraph(ui, &mut area, problem, ui.theme.bad),
            None => paragraph(ui, &mut area, &about, ui.theme.muted),
        }
        if kind == NewKind::Component && !workspace.selection.is_empty() {
            let text = format!("Goes to {}.", workspace.selection_name());
            paragraph(ui, &mut area, &text, ui.theme.muted);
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
        return;
    }
    if answer.is_none() {
        workspace.view.new_file = Some(new);
        return;
    }
    ui.finish_typing();
    let made = match kind {
        NewKind::Component => workspace.new_component(&new.name, &new.folder),
        NewKind::Code => workspace.new_code_file(&new.name, &new.folder),
        NewKind::Folder => workspace.new_folder(&new.name, &new.folder).map(|path| {
            files::reveal(&mut workspace.view.files, &path);
            workspace.focus = Focus::Files;
        }),
    };
    workspace.check_done(made);
}

fn ask_about_deleting(workspace: &mut Workspace, ui: &mut Ui, deletion: Deletion) {
    let count = |number: usize, one: &str| {
        if number == 1 { format!("1 {one}") } else { format!("{number} {one}s") }
    };
    let Deletion { path, files, components, objects, uses, can_undo } = &deletion;
    let mut effects = Vec::new();
    if !components.is_empty() {
        effects.push("takes it out of main.rs".to_owned());
        effects.push(match objects.len() {
            0 => "changes no object, because none has it".to_owned(),
            1..4 => format!("removes it from {}", objects.join(", ")),
            many => format!("removes it from {many} objects"),
        });
    }
    for (file, lines) in uses {
        effects.push(format!("leaves {} in {file} for you to change", count(*lines, "line")));
    }
    let intro = match (components.as_slice(), files) {
        ([], None) if effects.is_empty() => String::new(),
        ([], None) => "Deleting it:".to_owned(),
        ([], Some(files)) => format!("There are {} inside.", count(*files, "file")),
        ([one], None) => {
            format!("This is the code of the component {}. Deleting it:", title(one))
        }
        (many, files) => {
            let names: Vec<String> = many.iter().map(|name| title(name)).collect();
            let inside = files.map_or(String::new(), |files| {
                format!("There are {} inside. ", count(files, "file"))
            });
            format!("{inside}It has the code of {}. Deleting it:", names.join(", "))
        }
    };
    let what = if files.is_some() { "The folder" } else { "The file" };
    let undo = keys(Action::Undo);
    let end = if *can_undo {
        format!("{what} goes to your trash. {undo} brings everything back.")
    } else {
        format!("{what} goes to your trash. It is too large to come back with {undo}.")
    };
    let mut height = 24.0 + 8.0 + 32.0 + 30.0 + 16.0;
    for text in effects.iter().chain([&intro, &end]) {
        height += ui.wrap(text, Style::Body, WIDTH - 56.0).len() as f32 * LINE;
    }
    let heading = format!("Delete {}?", name(path));
    let answer = dialog(ui, &heading, [WIDTH, height], |ui, mut area| {
        if !intro.is_empty() {
            paragraph(ui, &mut area, &intro, ui.theme.muted);
        }
        for effect in &effects {
            let dot = Rect { height: LINE, ..area }.cut_left(14.0).middle(4.0, 4.0);
            ui.push(ui.shape(dot, ui.theme.muted).rounded(2.0));
            let mut text = area;
            text.cut_left(16.0);
            paragraph(ui, &mut text, effect, ui.theme.text);
            area.cut_top(text.top - area.top);
        }
        area.cut_top(8.0);
        paragraph(ui, &mut area, &end, ui.theme.muted);
        let clicked = buttons_with(ui, area, &["Cancel", "Delete"], Button::Danger);
        clicked.or(ui.input.key(Key::Enter).then_some(1))
    });
    if ui.input.escape || answer == Some(0) {
        return;
    }
    if answer.is_none() {
        workspace.view.deleting = Some(deletion);
        return;
    }
    let result = workspace.delete_file(path);
    if workspace.check_done(result).is_some() {
        workspace.say_with_undo(format!("{} deleted", name(path)));
    }
}

fn ask_about_closing(workspace: &mut Workspace, ui: &mut Ui, file: String) {
    let Some(place) = workspace.code.open.iter().position(|open| open.name == file) else {
        return;
    };
    let heading = format!("Save {file} first?");
    let answer = dialog(ui, &heading, [WIDTH, 136.0], |ui, mut area| {
        let text = "It has changes that are only here. They would be lost.";
        paragraph(ui, &mut area, text, ui.theme.muted);
        let clicked = buttons(ui, area, &["Cancel", "Throw away", "Save"]);
        clicked.or(ui.input.key(Key::Enter).then_some(2))
    });
    match answer {
        _ if ui.input.escape => {}
        None => workspace.view.closing = Some(file),
        Some(0) => {}
        Some(1) => {
            workspace.code.close(place);
            workspace.update_safety_copy();
        }
        Some(_) if workspace.code.open[place].is_changed_elsewhere() => {
            workspace.view.conflict = Some(Conflict::Code(file));
        }
        Some(_) => {
            let saved = workspace.code.open[place].save();
            if workspace.check_done(saved).is_some() {
                workspace.code.close(place);
            }
        }
    }
}

/// Asks what to do with unsaved work before it would be lost. Returns whether
/// it was taken care of.
fn ask_about_unsaved(workspace: &mut Workspace, ui: &mut Ui) -> bool {
    let clicked = dialog(ui, "Save your work?", [WIDTH, 150.0], |ui, mut area| {
        ui.icon(area.cut_left(20.0).cut_top(19.0), Icon::Warning, 16.0, ui.theme.warning);
        area.cut_left(6.0);
        let text = format!("{} has changes that are not saved.", workspace.folder.name());
        paragraph(ui, &mut area, &text, ui.theme.muted);
        buttons(ui, area, &["Cancel", "Discard them", "Save"])
    });
    if clicked.is_some() || ui.input.escape {
        workspace.view.leaving = None;
    }
    match clicked {
        Some(1) => {
            workspace.safety.clear();
            true
        }
        Some(2) => {
            let is_saved = workspace.save();
            workspace.update_safety_copy();
            is_saved
        }
        _ => false,
    }
}
