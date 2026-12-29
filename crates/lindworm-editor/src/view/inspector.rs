use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use lindworm_draw::Color;
use lindworm_link::{FieldInfo, FieldKind, Value};
use lindworm_ui::{Button, Entry, Icon, Id, NumberEdit, NumberField, ROW, Rect, Style, Tab, Ui};
use lindworm_world::{
    Cells, FontFile, Fx, Layers, MAIN, Path, Points, SceneObject, SoundFile, is_clip_name,
    list_item, split_list,
};

use super::tree::{object_icon, went_far};
use super::{
    HEADER, asset_icon, component_icon, drawing, focus_on_click, font, painting, picker, show_file,
    shown,
};
use crate::actions::{self, Action, ActionInfo};
use crate::assets::Asset;
use crate::checks::names_of_layers;
use crate::findings::{Repair, hangs_on_itself};
use crate::names::title;
use crate::run::Phase;
use crate::stage::decimal;
use crate::workspace::{Focus, Screen, Workspace, check};

const LABEL_WIDTH: f32 = 96.0;
/// The room at both sides of a row, and for the button that takes a value back.
const SIDE: f32 = 12.0;
const BESIDE: f32 = 22.0;

const CHIP: f32 = 25.0;

#[derive(Default)]
pub struct InspectorState {
    /// Shows what the scene starts with while a game is on the screen.
    pub shows_start: bool,
    search: String,
    /// Which of several files of a sound is heard next.
    heard: usize,
    /// The component that Delete and Copy are about.
    pub marked: Option<String>,
    /// Opens the list of components as soon as the inspector is drawn.
    pub wants_picker: bool,
    /// Where the menu of the marked component opens.
    menu_at: Rect,
    /// Whether the pressed mouse button moves the marked component.
    is_dragging: bool,
    /// Whether letting go of the button folds the component: it was marked
    /// already, or its arrow was pressed.
    folds_on_release: bool,
    pub counted: CountedMap,
    /// How far down each component was drawn the last time.
    tops: HashMap<String, f32>,
    compared: RefCell<Compared>,
}

/// Which fields have the same value in all selected objects, and which any of them sets itself.
/// Going through many objects takes long, so that it is only done again once the scene or the
/// selection changes.
#[derive(Default)]
struct Compared {
    /// The revision of the document, the scene that is open and the selection.
    of: (u64, String, Vec<u32>),
    /// By component, field and default.
    found: HashMap<[String; 3], [bool; 2]>,
}

impl Compared {
    /// Whether all have the same value, and whether any sets it.
    fn of_field(&mut self, workspace: &Workspace, component: &str, field: &FieldInfo) -> [bool; 2] {
        let (revision, scene) = (workspace.document.revision(), workspace.document.name());
        if (self.of.0, &*self.of.1, &self.of.2) != (revision, scene, &workspace.selection) {
            self.of = (revision, scene.to_owned(), workspace.selection.clone());
            self.found.clear();
        }
        let key = [component, &field.name, &field.default].map(str::to_owned);
        *self.found.entry(key).or_insert_with(|| compare(workspace, component, field))
    }
}

fn compare(workspace: &Workspace, component: &str, field: &FieldInfo) -> [bool; 2] {
    let mut own = workspace.selected().filter_map(|object| object.part(component));
    let is_set = own.any(|part| part.field(&field.name).is_some());
    let mut objects = workspace.selected_whole();
    let Some(first) = objects.next() else { return [false, is_set] };
    let value = value_of(&first, component, field);
    [objects.all(|object| value_of(&object, component, field) == value), is_set]
}

/// How many tiles the map that was shown last has, so that a large one is not read in
/// every frame.
#[derive(Default)]
pub struct CountedMap {
    /// The value of the field. An empty one has no tiles.
    text: String,
    tiles: usize,
}

impl CountedMap {
    /// A text that makes no sense has no tiles.
    pub fn count(&mut self, text: &str) -> usize {
        if self.text != text {
            let tiles = Cells::parse(text).map_or(0, |cells| cells.len());
            self.keep(text.to_owned(), tiles);
        }
        self.tiles
    }

    /// For whoever writes a map and knows how many tiles it has.
    pub fn keep(&mut self, text: String, tiles: usize) {
        (self.text, self.tiles) = (text, tiles);
    }
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    if shown::show(workspace, ui, area) {
        return;
    }
    ui.fill(area, ui.theme.panel);
    focus_on_click(workspace, ui, area, Focus::Panels);
    let has_run = workspace.screen == Screen::Play && workspace.run.phase() != Phase::Stopped;
    let header = area.cut_top(HEADER);
    let shows_now = has_run && !workspace.view.inspector.shows_start;
    if has_run {
        let tabs = [Tab::new("Now"), Tab::new("At the start")];
        let (_, clicked) = ui.tabs(header, &tabs, usize::from(!shows_now));
        if let Some(clicked) = clicked {
            workspace.view.inspector.shows_start = clicked == 1;
        }
    } else {
        ui.tabs(header, &[Tab::new("Inspector")], 0);
    }

    if shows_now {
        return show_values(workspace, ui, area);
    }
    if workspace.selection.is_empty() {
        return match workspace.run.watched().filter(|_| has_run) {
            Some(_) => show_elsewhere(workspace, ui, area),
            None => show_nothing(workspace, ui, area),
        };
    }
    show_title(workspace, ui, area.cut_top(44.0));
    if show_source(workspace, ui, &mut area) {
        return;
    }
    let (shared, partial) = components(workspace);
    show_strip(workspace, ui, &mut area, &shared);

    let scroll = Id::new("inspector");
    if workspace.view.inspector.is_dragging {
        scroll_at_edges(ui, scroll, area);
    }
    ui.scroll(scroll, area, |ui, content| {
        let mut rest = content;
        let mut tops = HashMap::new();
        for component in &shared {
            tops.insert(component.clone(), rest.top - content.top);
            show_component(workspace, ui, &mut rest, component);
        }
        let end = rest.top;
        for (component, count) in &partial {
            show_partial(workspace, ui, &mut rest, component, *count);
        }
        drag_component(workspace, ui, &shared, &tops, content, end);
        workspace.view.inspector.tops = tops;
        rest.top - content.top + 12.0
    });
    show_component_menu(workspace, ui, &shared);
}

/// For an object of the running game that is not in the scene that is open.
fn show_elsewhere(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let mut rest = area.inset(16.0, 14.0);
    let Some((scene, _)) = workspace.watched_elsewhere() else {
        let text = "The rules made this object, so it has no values at the start.";
        return ui.paragraph(&mut rest, text, Style::Body, ui.theme.faint);
    };
    let text = format!("The values that this object starts with are in the scene {scene}.");
    ui.paragraph(&mut rest, &text, Style::Body, ui.theme.faint);
    rest.cut_top(10.0);
    let text = "Open scene";
    let button = rest.cut_top(26.0).cut_left(ui.text_width(text, Style::Body) + 20.0);
    if ui.button(button, Button::Raised, None, text) {
        workspace.show_written();
    }
}

/// What can be done while no object is selected.
fn show_nothing(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let mut rest = area.inset(16.0, 14.0);
    let text = "Select an object to see and change what it is made of, or add one:";
    ui.paragraph(&mut rest, text, Style::Body, ui.theme.faint);
    rest.cut_top(10.0);
    for action in [
        Action::AddBox,
        Action::AddRound,
        Action::AddText,
        Action::AddCamera,
        Action::AddMap,
        Action::AddPart,
        Action::AddEffect,
        Action::AddEmpty,
    ] {
        let entry = super::entry_for(workspace, ActionInfo::of(action));
        if ui.entry(rest.cut_top(ROW + 2.0).inset(-8.0, 0.0), &entry, false) {
            actions::perform(workspace, ui, action);
        }
    }
}

/// All components at a glance, and the button that adds one. They stay in sight
/// while the list below is scrolled.
fn show_strip(workspace: &mut Workspace, ui: &mut Ui, area: &mut Rect, shared: &[String]) {
    let left = area.left + 12.0;
    let right = area.right() - 12.0;
    let mut place = [left, area.top];
    let mut next = |width: f32| {
        if place[0] + width > right && place[0] > left {
            place = [left, place[1] + CHIP + 4.0];
        }
        let chip = Rect::new(place[0], place[1], width, CHIP);
        place[0] += width + 4.0;
        chip
    };
    for component in shared {
        let name = title(component);
        let chip = next(ui.text_width(&name, Style::Small) + 36.0);
        let is_marked = is_marked(workspace, component);
        let glow = ui.fade(Id::new(("chip", component)), ui.hovers(chip) || is_marked);
        let fill = if is_marked { ui.accent.opacity(0.24) } else { ui.theme.field };
        ui.round(chip, fill.mix(ui.theme.raised, if is_marked { 0.0 } else { glow }));
        let mut inside = chip.inset(8.0, 0.0);
        let own = !workspace.is_block(component);
        let color = if own { ui.accent } else { ui.theme.muted };
        ui.icon(inside.cut_left(13.0), component_icon(component), 13.0, color);
        inside.cut_left(4.0);
        let color = ui.theme.muted.mix(ui.theme.text, glow);
        ui.text(inside, &name, Style::Small, color);
        if ui.clicks(chip) {
            mark(workspace, component);
            workspace.view.closed_sections.remove(component);
            let top = workspace.view.inspector.tops.get(component).copied().unwrap_or(0.0);
            ui.scroll_to(Id::new("inspector"), 0.0, top, 0.0);
        }
        if ui.hovers(chip) && ui.input.right_clicked {
            mark(workspace, component);
            open_component_menu(workspace, ui);
        }
    }
    let add = next(ui.text_width("Add", Style::Strong) + 36.0);
    area.cut_top(add.bottom() - area.top + 9.0);
    let info = ActionInfo::of(Action::AddComponent);
    ui.tip(add, &format!("{} ({})", info.name, workspace.commands.text(info.action)));
    let is_asked = std::mem::take(&mut workspace.view.inspector.wants_picker);
    if ui.button(add, Button::Main, Some(Icon::Plus), "Add") || is_asked {
        picker::open(workspace, ui);
    }
    picker::show(workspace, ui, add);
}

fn is_marked(workspace: &Workspace, component: &str) -> bool {
    workspace.focus == Focus::Component
        && workspace.view.inspector.marked.as_deref() == Some(component)
}

fn mark(workspace: &mut Workspace, component: &str) {
    workspace.focus = Focus::Component;
    workspace.view.inspector.marked = Some(component.to_owned());
}

fn open_component_menu(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.view.inspector.menu_at = ui.open_at_mouse(Id::new("component menu"));
}

fn show_hint(ui: &mut Ui, area: Rect, text: &str) {
    let mut lines = area.inset(16.0, 14.0);
    ui.paragraph(&mut lines, text, Style::Body, ui.theme.faint);
}

fn show_title(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let mut area = area.inset(12.0, 8.0);
    let (icon, _) = object_icon(workspace, workspace.first_selected());
    ui.icon(area.cut_left(20.0), icon, 18.0, ui.accent);
    area.cut_left(8.0);
    let name = workspace.selection_name();
    match workspace.selection.as_slice() {
        &[object] => {
            if let Some(name) = ui.text_field(Id::new(("name", object)), area, &name, "Name") {
                let change = lindworm_document::Change::Rename { object, name };
                workspace.document.apply("Rename object", [change]);
            }
        }
        _ => ui.text(area, &name, Style::Strong, ui.theme.text),
    }
}

/// The scene of a copy, with the way to it. Returns whether that was taken.
fn show_source(workspace: &mut Workspace, ui: &mut Ui, area: &mut Rect) -> bool {
    let &[id] = workspace.selection.as_slice() else { return false };
    let object = workspace.document.scene().get(id);
    let Some(from) = object.and_then(|object| object.from.clone()) else { return false };
    let mut row = area.cut_top(32.0).inset(12.0, 0.0);
    row.cut_bottom(8.0);
    if workspace.document.get(&from).is_none() {
        let text = format!("There is no scene called {from}");
        ui.text(row, &text, Style::Body, ui.theme.warning);
        return false;
    }
    let width = ui.text_width("Open scene", Style::Body) + 16.0;
    let button = row.cut_right(width).middle(width, 24.0);
    let is_asked = ui.button(button, Button::Raised, None, "Open scene");
    row.cut_right(6.0);
    ui.icon(row.cut_left(16.0), Icon::Layers, 14.0, ui.theme.muted);
    row.cut_left(6.0);
    ui.text(row, &format!("Copy of {from}"), Style::Body, ui.theme.muted);
    ui.tip(row, "Its values come from that scene, unless they are changed here");
    if is_asked {
        workspace.show_scene(&from);
    }
    is_asked
}

/// The components that all selected objects have, in the order of the first
/// object, and those that only some have, with how many.
fn components(workspace: &Workspace) -> (Vec<String>, Vec<(String, usize)>) {
    let mut found: Vec<(String, usize)> = Vec::new();
    for object in workspace.selected_whole() {
        for part in &object.parts {
            match found.iter_mut().find(|(name, _)| *name == part.component) {
                Some((_, count)) => *count += 1,
                None => found.push((part.component.clone(), 1)),
            }
        }
    }
    let all = workspace.selection.len();
    let (shared, partial): (Vec<_>, Vec<_>) =
        found.into_iter().partition(|(_, count)| *count == all);
    (shared.into_iter().map(|(name, _)| name).collect(), partial)
}

/// A component that only some of the selected objects have.
fn show_partial(
    workspace: &mut Workspace,
    ui: &mut Ui,
    rest: &mut Rect,
    component: &str,
    count: usize,
) {
    ui.fill(rest.cut_top(1.0), ui.theme.line);
    let mut row = rest.cut_top(34.0).inset(8.0, 0.0);
    row.cut_left(19.0);
    ui.icon(row.cut_left(16.0), component_icon(component), 15.0, ui.theme.faint);
    row.cut_left(8.0);
    let remove = row.cut_right(24.0).middle(24.0, 24.0);
    if can_remove(workspace, component)
        && ui.icon_button(remove, Icon::Close, "Remove from all", false)
    {
        workspace.remove_component(component);
    }
    let width = ui.text_width("Add to all", Style::Body) + 16.0;
    if ui.button(row.cut_right(width).middle(width, 24.0), Button::Plain, None, "Add to all") {
        workspace.add_component(component);
    }
    row.cut_right(6.0);
    let name = title(component);
    let name_area = row.cut_left(ui.text_width(&name, Style::Strong));
    ui.text(name_area, &name, Style::Strong, ui.theme.muted);
    row.cut_left(8.0);
    let text = format!("{count} of {}", workspace.selection.len());
    ui.text(row, &text, Style::Small, ui.theme.faint);
}

/// The line above the fields of a component. Returns whether it is open.
fn show_section(
    workspace: &mut Workspace,
    ui: &mut Ui,
    rest: &mut Rect,
    component: &str,
    about: &str,
    can_edit: bool,
) -> bool {
    let line = rest.cut_top(1.0);
    ui.fill(line, ui.theme.line);
    let header = rest.cut_top(32.0);
    let is_closed = workspace.view.closed_sections.contains(component);
    let hovered = ui.hovers(header);
    if can_edit {
        let back = header.inset(4.0, 2.0);
        if is_marked(workspace, component) {
            ui.round(back, ui.accent.opacity(0.24));
        } else {
            let glow = ui.fade(Id::new(("section", component)), hovered);
            ui.round(back, ui.theme.raised.opacity(0.5 * glow));
        }
    }
    let mut row = header.inset(8.0, 0.0);
    let icon = if is_closed { Icon::ChevronRight } else { Icon::ChevronDown };
    let arrow = row.cut_left(16.0);
    ui.icon(arrow, icon, 13.0, ui.theme.muted);
    row.cut_left(3.0);
    let is_block = workspace.is_block(component);
    let color = if is_block { ui.theme.muted } else { ui.accent };
    ui.icon(row.cut_left(16.0), component_icon(component), 15.0, color);
    row.cut_left(8.0);

    if can_edit {
        let remove = row.cut_right(24.0).middle(24.0, 24.0);
        let more = row.cut_right(24.0).middle(24.0, 24.0);
        if !can_remove(workspace, component) {
            ui.icon(remove, Icon::Layers, 13.0, ui.theme.faint);
            ui.tip(remove, "It comes from the scene, so the copy keeps it");
        } else if hovered || is_marked(workspace, component) {
            let tip = format!("Remove from {}", workspace.selection_name());
            if ui.icon_button(remove, Icon::Close, &tip, false) {
                workspace.remove_component(component);
                return false;
            }
        }
        if ui.icon_button(more, Icon::More, "", false) || hovered && ui.input.right_clicked {
            mark(workspace, component);
            open_component_menu(workspace, ui);
            return !is_closed;
        }
        row.cut_right(4.0);
    }
    let mut code_area = Rect::default();
    if let Some(file) = workspace.code_of(component) {
        let width = ui.text_width(&file, Style::SmallCode) + 8.0;
        code_area = row.cut_right(width);
        let hovered = ui.hovers(code_area);
        let color = if hovered { ui.accent } else { ui.theme.faint };
        ui.text(code_area, &file, Style::SmallCode, color);
        if ui.clicks(code_area) {
            workspace.show_code(&file, None);
        }
    }
    ui.text(row, &title(component), Style::Strong, ui.theme.text);
    ui.tip(row, about);
    let grip = Rect { width: row.right() - header.left, ..header };
    if !can_edit {
        if ui.clicks(header) && !code_area.contains(ui.input.mouse) {
            fold(workspace, component);
        }
        return !is_closed;
    }
    // The first click marks it, and the next one closes or opens it.
    if ui.clicks(grip) {
        let is_ready = is_marked(workspace, component) || arrow.contains(ui.input.mouse);
        workspace.view.inspector.folds_on_release = is_ready;
        mark(workspace, component);
    }
    if ui.drags(Id::new(("component", component)), grip) {
        let state = &mut workspace.view.inspector;
        state.is_dragging |= went_far(ui);
        if !ui.input.held && !state.is_dragging && state.folds_on_release {
            fold(workspace, component);
        }
    }
    !is_closed
}

/// Whether any selected object can lose the component. A copy keeps what its
/// scene has.
fn can_remove(workspace: &Workspace, component: &str) -> bool {
    workspace.selected().any(|object| {
        object.part(component).is_some() && !workspace.document.from_scene(object, component)
    })
}

/// Whether a copy is selected, whose components stay in the order of its scene.
fn has_copies(workspace: &Workspace) -> bool {
    workspace.selected_whole().any(|object| object.from.is_some())
}

fn fold(workspace: &mut Workspace, component: &str) {
    if !workspace.view.closed_sections.remove(component) {
        workspace.view.closed_sections.insert(component.to_owned());
    }
}

/// Scrolls on while something is dragged near the top or the bottom of a list, so
/// that every place can be reached. The wheel does nothing during a drag.
fn scroll_at_edges(ui: &mut Ui, id: Id, area: Rect) {
    const EDGE: f32 = 24.0;
    const STEP: f32 = 8.0;
    let mouse = ui.input.mouse[1];
    let way = if mouse < area.top + EDGE {
        -STEP
    } else if mouse > area.bottom() - EDGE {
        STEP
    } else {
        return;
    };
    let most = (ui.scrolled_height(id) - area.height).max(0.0);
    let goal = (ui.scrolled(id) + way).clamp(0.0, most);
    ui.scroll_to(id, area.height, goal, area.height);
}

/// Shows where a dragged component would go, and puts it there.
fn drag_component(
    workspace: &mut Workspace,
    ui: &mut Ui,
    shared: &[String],
    tops: &HashMap<String, f32>,
    content: Rect,
    end: f32,
) {
    if !workspace.view.inspector.is_dragging || has_copies(workspace) {
        workspace.view.inspector.is_dragging = false;
        return;
    }
    let mouse = ui.input.mouse[1];
    let mut lines =
        shared.iter().map(|component| content.top + tops[component]).collect::<Vec<_>>();
    lines.push(end);
    let distance = |line: &f32| (line - mouse).abs();
    let nearest = (0..lines.len())
        .min_by(|one, other| distance(&lines[*one]).total_cmp(&distance(&lines[*other])))
        .unwrap_or(0);
    let line = Rect { top: lines[nearest] - 1.0, height: 2.0, ..content.inset(8.0, 0.0) };
    ui.fill(line, ui.accent);
    if ui.input.held {
        return;
    }
    workspace.view.inspector.is_dragging = false;
    if let Some(moved) = workspace.view.inspector.marked.clone() {
        let before = shared.get(nearest).map(String::as_str);
        if before != Some(moved.as_str()) {
            workspace.put_component(&moved, before);
        }
    }
}

/// What the menu of a component offers.
#[derive(Clone, Copy)]
enum Choice {
    OpenCode,
    Copy,
    Paste,
    Defaults,
    FoldOthers,
    OpenAll,
    Remove,
}

fn show_component_menu(workspace: &mut Workspace, ui: &mut Ui, shared: &[String]) {
    let menu = Id::new("component menu");
    if !ui.is_open(menu) {
        return;
    }
    let Some(component) = workspace.view.inspector.marked.clone() else { return };
    if !shared.contains(&component) {
        return;
    }
    let entry = |icon, text: &str| Entry { icon, text: text.to_owned(), ..Entry::default() };
    let hinted = |action, icon, text: &str| Entry {
        hint: workspace.commands.text(action),
        ..entry(icon, text)
    };
    let after = |entry| Entry { separate: true, ..entry };
    let mut choices = Vec::new();
    let code = workspace.code_of(&component);
    if code.is_some() {
        choices.push((Choice::OpenCode, entry(Some(Icon::FileCode), "Open its code")));
    }
    let copy = hinted(Action::Copy, Some(Icon::Copy), "Copy with its values");
    choices.push((Choice::Copy, if code.is_some() { after(copy) } else { copy }));
    choices.push((Choice::Paste, hinted(Action::Paste, None, "Paste a component")));
    let is_from_scene = way_back(workspace, &component, "") == Some("Use the value of the scene");
    let text = if is_from_scene { "Use the values of the scene" } else { "Use the defaults" };
    choices.push((Choice::Defaults, entry(Some(Icon::Undo), text)));
    choices.push((Choice::FoldOthers, after(entry(None, "Close all others"))));
    choices.push((Choice::OpenAll, entry(None, "Open all")));
    let text = format!("Remove from {}", workspace.selection_name());
    let remove = after(hinted(Action::Delete, Some(Icon::Trash), &text));
    let disabled = !can_remove(workspace, &component);
    choices.push((Choice::Remove, Entry { disabled, ..remove }));

    let entries: Vec<Entry> = choices.iter().map(|(_, entry)| entry.clone()).collect();
    let anchor = workspace.view.inspector.menu_at;
    let Some(chosen) = ui.menu(menu, anchor, &entries) else { return };
    match choices[chosen].0 {
        Choice::OpenCode => {
            if let Some(file) = code {
                workspace.show_code(&file, None);
            }
        }
        Choice::Copy => _ = actions::perform(workspace, ui, Action::Copy),
        Choice::Paste => _ = actions::perform(workspace, ui, Action::Paste),
        Choice::Defaults => {
            let info = workspace.component(&component);
            let fields = info.map(|info| info.fields.as_slice()).unwrap_or_default();
            let names: Vec<String> = fields.iter().map(|field| field.name.clone()).collect();
            workspace.use_defaults(&component, &names);
        }
        Choice::FoldOthers => {
            workspace.view.closed_sections = shared.iter().cloned().collect();
            workspace.view.closed_sections.remove(&component);
        }
        Choice::OpenAll => workspace.view.closed_sections.clear(),
        Choice::Remove => workspace.remove_component(&component),
    }
}

/// What makes a component work that has no effect yet.
enum Remedy {
    Add(&'static str),
    Repair(&'static str, Repair),
}

/// Why a component of the first selected object has no effect, and what helps.
fn missing(workspace: &Workspace, component: &str) -> Option<(Remedy, &'static str)> {
    let object = workspace.first_whole()?;
    let has = |name| object.part(name).is_some();
    let needs_place = match component {
        // A sound that is everywhere the same does not need to be anywhere.
        "sound" => workspace.reach_of(object.id).is_some(),
        // Only what keeps the world around it awake has to be somewhere.
        "far" => keeps_awake(&object),
        _ => true,
    };
    if component != "place" && needs_place && workspace.is_block(component) && !has("place") {
        return Some((Remedy::Add("place"), "It is nowhere without a Place."));
    }
    if component == "animation" && !has("sprite") {
        return Some((Remedy::Add("sprite"), "It moves the frames of a Sprite."));
    }
    let is_joint = component == "hinge" || component == "rail";
    if is_joint && !has("body") {
        return Some((Remedy::Add("body"), "It only holds things that have a Body."));
    }
    if is_joint && hangs_on_itself(&object, component) {
        let scene = workspace.document.name().to_owned();
        let component = component.to_owned();
        let repair = Repair::HangOnBackground { scene, component, objects: vec![object.id] };
        let remedy = Remedy::Repair("Use the background", repair);
        return Some((remedy, "It hangs on itself, so it holds nothing."));
    }
    let gravity = object.part("body").and_then(|part| part.field("gravity"));
    let usual = workspace.document.all().game.gravity;
    let gravity = gravity.map_or(Some(usual), Fx::parse);
    let falls = gravity.is_some_and(|gravity| gravity != Fx::ZERO);
    if component == "body" && falls && !has("collider") {
        return Some((Remedy::Add("collider"), "It falls through everything."));
    }
    None
}

fn keeps_awake(object: &SceneObject) -> bool {
    let value = object.part("far").and_then(|part| part.field("keeps_awake"));
    value.and_then(Fx::parse).is_some_and(|radius| radius > Fx::ZERO)
}

/// Says why a component has no effect, with a button that helps.
fn show_missing(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, component: &str) {
    let Some((remedy, text)) = missing(workspace, component) else { return };
    let button_text = match &remedy {
        Remedy::Add(needed) => format!("Add {}", title(needed)),
        Remedy::Repair(name, _) => (*name).to_owned(),
    };
    let button_width = ui.text_width(&button_text, Style::Body) + 16.0;
    let width = rest.width - 24.0 - 26.0 - button_width - 14.0;
    let lines = ui.wrap(text, Style::Small, width);
    let mut area = rest.cut_top((lines.len() as f32 * 16.0 + 10.0).max(32.0)).inset(12.0, 0.0);
    rest.cut_top(4.0);
    ui.round(area, ui.theme.warning.opacity(0.12));
    ui.icon(area.cut_left(26.0), Icon::Warning, 14.0, ui.theme.warning);
    let button = area.cut_right(button_width + 5.0).middle(button_width - 1.0, 22.0);
    if ui.button(button, Button::Raised, None, &button_text) {
        match &remedy {
            Remedy::Add(needed) => workspace.add_component(needed),
            Remedy::Repair(_, repair) => workspace.repair(repair),
        }
    }
    let mut words = area.middle(area.width, lines.len() as f32 * 16.0);
    for line in lines {
        ui.text(words.cut_top(16.0), &line, Style::Small, ui.theme.warning);
    }
}

fn show_component(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, component: &str) {
    let info = workspace.component(component).cloned();
    let about = info.as_ref().map_or("", |info| info.doc.as_str());
    let is_shown = show_section(workspace, ui, rest, component, about, true);
    show_missing(workspace, ui, rest, component);
    if !is_shown {
        return;
    }
    if component == "tiles" {
        painting::show_palette(workspace, ui, rest);
    }
    let is_built = info.is_some();
    let mut fields = match info {
        Some(info) => info.fields,
        // The game was not built yet, or its code changed. The values are kept.
        None => unknown_fields(workspace, component),
    };
    if component == "sprite" {
        limit_frame(workspace, &mut fields);
    }
    if matches!(component, "shape" | "collider") {
        keep_what_the_form_uses(workspace, component, &mut fields);
    }
    if matches!(component, "button" | "slider" | "picker") {
        keep_what_it_uses(workspace, component, &mut fields);
    }
    if component == "particles" {
        keep_what_particles_use(workspace, &mut fields);
    }
    if component == "tween" && workspace.first_whole().is_none_or(|it| it.part("shape").is_none()) {
        fields.retain(|field| field.name != "border_by");
    }
    if component == "place" {
        show_who_places_it(workspace, ui, rest, &mut fields);
    }
    if fields.iter().all(|field| field.kind == FieldKind::Hidden) {
        let row = rest.cut_top(ROW).inset(18.0, 0.0);
        let text =
            if is_built { "Nothing to set" } else { "The game does not know its fields now" };
        ui.text(row, text, Style::Small, ui.theme.faint);
    }
    for field in fields.iter().filter(|field| field.kind != FieldKind::Hidden) {
        let height = height_of(workspace, ui, rest.width, component, field);
        let row = rest.cut_top(height + 3.0);
        show_field(workspace, ui, row, component, field);
    }
    rest.cut_top(7.0);
}

/// The number of a frame only goes as far as the picture.
fn limit_frame(workspace: &Workspace, fields: &mut [FieldInfo]) {
    let Some(frame) = fields.iter_mut().find(|field| field.name == "frame") else { return };
    let object = workspace.first_whole();
    let sprite = object.as_ref().and_then(|object| object.part("sprite"));
    let picture = sprite.and_then(|sprite| sprite.field("picture")).unwrap_or_default();
    let count = workspace.sheet(picture).count();
    frame.range = (count > 1).then(|| [0.0, (count - 1) as f32]);
}

/// A free form has points, and every other one a size. Only a box has corners that can be
/// round.
fn keep_what_the_form_uses(workspace: &Workspace, component: &str, fields: &mut Vec<FieldInfo>) {
    let form = fields.iter().find(|field| field.name == "form");
    // What differs between the selected objects can be anything.
    let Some(form) = form.and_then(|field| owned_value(workspace, component, field)) else {
        return fields.retain(|field| field.name != "points");
    };
    fields.retain(|field| match field.name.as_str() {
        "size" => form != "Free",
        "points" => form == "Free",
        "corner" => form == "Box",
        _ => true,
    });
}

/// Most fields of a button are only for one of the things that it can do, and only some
/// settings have a name.
fn keep_what_it_uses(workspace: &Workspace, component: &str, fields: &mut Vec<FieldInfo>) {
    let which = if component == "button" { "does" } else { "sets" };
    let field = fields.iter().find(|field| field.name == which);
    let Some(chosen) = field.and_then(|field| owned_value(workspace, component, field)) else {
        return;
    };
    fields.retain(|field| match field.name.as_str() {
        "scene" => matches!(&*chosen, "Open" | "OpenLevel"),
        "through" => chosen == "OpenLevel",
        "action" | "value_text" if component == "button" => chosen == "ChangeKey",
        "page" => chosen == "ShowPage",
        "name" => matches!(&*chosen, "Volume" | "Own"),
        _ => true,
    });
}

/// Some fields of particles only matter together with others.
fn keep_what_particles_use(workspace: &Workspace, fields: &mut Vec<FieldInfo>) {
    let value = |name: &str| {
        let field = fields.iter().find(|field| field.name == name)?;
        shared_value(workspace, "particles", field).0
    };
    let is = |name: &str, wanted: &str| value(name).is_some_and(|value| value == wanted);
    let (is_point, comes_at_once) = (is("area", "0 0"), is("rate", "0"));
    let has_picture = !is("picture", "");
    let is_outward = !is_point && is("outward", "true");
    fields.retain(|field| match field.name.as_str() {
        "area_form" | "outward" => !is_point,
        "spread" => !is_outward,
        "seconds" | "ahead" => !comes_at_once,
        "form" | "soft" => !has_picture,
        _ => true,
    });
}

/// Something in a stack, or with a pin, is not where its position says.
fn show_who_places_it(
    workspace: &Workspace,
    ui: &mut Ui,
    rest: &mut Rect,
    fields: &mut Vec<FieldInfo>,
) {
    let placed = workspace.selection.iter().map(|id| workspace.stage.placed_by(*id));
    let Some(notes) = placed.collect::<Option<Vec<String>>>() else { return };
    let Some(note) = notes.first() else { return };
    fields.retain(|field| field.name != "position");
    let mut lines = rest.inset(18.0, 0.0);
    ui.paragraph(&mut lines, note, Style::Small, ui.theme.faint);
    rest.cut_top(lines.top - rest.top + 4.0);
}

fn unknown_fields(workspace: &Workspace, component: &str) -> Vec<FieldInfo> {
    let object = workspace.first_whole();
    let part = object.as_ref().and_then(|object| object.part(component));
    let fields = part.into_iter().flat_map(|part| &part.fields);
    fields
        .map(|(name, _)| FieldInfo {
            name: name.clone(),
            doc: "The game does not know this field now.".to_owned(),
            kind: FieldKind::Text,
            range: None,
            default: String::new(),
        })
        .collect()
}

/// What an object has in a field: what is set, or else the default.
fn value_of<'a>(object: &'a SceneObject, component: &str, field: &'a FieldInfo) -> &'a str {
    let set = object.part(component).and_then(|part| part.field(&field.name));
    set.unwrap_or(&field.default)
}

/// The value that all selected objects have, if they have the same.
fn owned_value(workspace: &Workspace, component: &str, field: &FieldInfo) -> Option<String> {
    shared_value(workspace, component, field).0.map(Cow::into_owned)
}

/// The value that all selected objects have, and whether any of them sets it
/// itself.
fn shared_value<'a>(
    workspace: &'a Workspace,
    component: &str,
    field: &'a FieldInfo,
) -> (Option<Cow<'a, str>>, bool) {
    let compared = &workspace.view.inspector.compared;
    let [is_same, is_set] = compared.borrow_mut().of_field(workspace, component, field);
    let first = workspace.selected_whole().next().filter(|_| is_same);
    // The cells of a large map are many megabytes, and are not copied.
    let value = first.map(|object| match object {
        Cow::Borrowed(object) => Cow::Borrowed(value_of(object, component, field)),
        Cow::Owned(object) => Cow::Owned(value_of(&object, component, field).to_owned()),
    });
    (value, is_set)
}

/// What the button says that takes an own value away from the selected objects.
/// There is none for the position of a copy, which its scene does not give.
fn way_back(workspace: &Workspace, component: &str, field: &str) -> Option<&'static str> {
    let selected = || workspace.selected();
    if (component, field) == ("place", "position") && selected().all(|object| object.from.is_some())
    {
        return None;
    }
    let from_scene = |object| workspace.document.from_scene(object, component);
    Some(match selected().filter(|object| from_scene(object)).count() {
        0 => "Use the default",
        copies if copies == selected().count() => "Use the value of the scene",
        _ => "Use the default, or the value of the scene",
    })
}

/// A text is as high as its lines. What the game does not know can be anything.
fn height_of(
    workspace: &Workspace,
    ui: &mut Ui,
    width: f32,
    component: &str,
    field: &FieldInfo,
) -> f32 {
    let first = workspace.selection.first();
    let Some(&first) = first.filter(|_| has_lines(workspace, component, field)) else { return ROW };
    let text = shared_value(workspace, component, field).0.unwrap_or_default();
    let id = field_id(first, component, &field.name);
    ui.lines_height(id, width - 2.0 * SIDE - LABEL_WIDTH - BESIDE, &text)
}

fn has_lines(workspace: &Workspace, component: &str, field: &FieldInfo) -> bool {
    field.kind == FieldKind::Text && workspace.component(component).is_some()
}

fn show_field(
    workspace: &mut Workspace,
    ui: &mut Ui,
    row: Rect,
    component: &str,
    field: &FieldInfo,
) {
    // A field above this one may have opened another scene.
    let Some(&first) = workspace.selection.first() else { return };
    let mut counted = std::mem::take(&mut workspace.view.inspector.counted);
    let (value, is_set) = shared_value(workspace, component, field);
    // A map is only counted, so that nothing has to be copied.
    let is_map = field.kind == FieldKind::Tiles;
    let painted = workspace.view.painting.tiles_while_painting(first);
    let tiles = value.as_deref().filter(|_| is_map);
    let tiles = tiles.map(|text| painted.unwrap_or_else(|| counted.count(text)));
    let value = value.filter(|_| !is_map).map(Cow::into_owned);
    workspace.view.inspector.counted = counted;
    let hovered = ui.hovers(row);
    let mut row = row.inset(SIDE, 1.5);
    let label = Rect { height: ROW, ..row.cut_left(LABEL_WIDTH) };
    let color = if is_set { ui.theme.text } else { ui.theme.muted };
    let shown = Rect { left: label.left + 7.0, width: label.width - 11.0, ..label };
    ui.text(shown, &title(&field.name), Style::Body, color);
    ui.tip(label, &field.doc);
    let revert = Rect { height: ROW, ..row.cut_right(BESIDE - 2.0) };
    if is_set
        && hovered
        && let Some(tip) = way_back(workspace, component, &field.name)
        && ui.icon_button(revert, Icon::Undo, tip, false)
    {
        workspace.use_defaults(component, std::slice::from_ref(&field.name));
        return;
    }
    row.cut_right(2.0);

    let id = field_id(first, component, &field.name);
    let text = value.as_deref().unwrap_or("");
    let step = step(ui, field);
    let edit = match &field.kind {
        FieldKind::Picture => {
            if let Some(new) = choose_file(workspace, ui, id, row, Asset::Picture, value.as_deref())
            {
                workspace.choose_picture(component, &field.name, &new);
            }
            None
        }
        FieldKind::Frames => show_frames(workspace, ui, id, row, value.as_deref()).map(Edit::Text),
        FieldKind::Object => {
            let name = &field.name;
            show_link(workspace, ui, id, row, component, name, value.as_deref()).map(Edit::Text)
        }
        FieldKind::Tiles => {
            show_tiles(ui, row, tiles);
            None
        }
        FieldKind::Points => {
            show_points(workspace, ui, row, component, value.as_deref());
            None
        }
        FieldKind::Path => {
            show_path(workspace, ui, row, component, value.as_deref());
            None
        }
        FieldKind::Text if has_lines(workspace, component, field) => {
            let hint = if value.is_none() { MIXED } else { "" };
            ui.tip(row, "Enter keeps it. Shift Enter starts a new line.");
            ui.lines_field(id, row, text, hint).map(Edit::Text)
        }
        _ => value_field(workspace, ui, id, row, field, value.as_deref()),
    };
    match edit {
        Some(Edit::Text(form)) if is_form(component, field) => {
            drawing::change_form(workspace, component, &form);
        }
        Some(edit) => change(workspace, component, field, &edit, step),
        None => {}
    }
}

/// A field for a value that means the same without an object. `value` is nothing if the
/// selected objects differ.
pub fn value_field(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    field: &FieldInfo,
    value: Option<&str>,
) -> Option<Edit> {
    let text = value.unwrap_or("");
    match &field.kind {
        FieldKind::Number | FieldKind::Whole | FieldKind::Angle => {
            show_number(ui, id, row, text, field, None).map(Edit::Number)
        }
        FieldKind::Vector => show_vector(ui, id, row, text, field),
        FieldKind::Switch => {
            let is_on = text == "true";
            if value.is_none() {
                let beside = Rect { left: row.left + 42.0, ..row };
                ui.text(beside, MIXED, Style::Body, ui.theme.faint);
            }
            ui.switch(id, row, is_on).then(|| Edit::Text((!is_on).to_string()))
        }
        // What does not fit is kept as it was typed, so that it can be said.
        FieldKind::Color => {
            ui.color_field(id, row, value.map(read_color), MIXED).map(|new| match new {
                Ok(new) => Edit::Color(new),
                Err(typed) => Edit::Text(typed),
            })
        }
        FieldKind::Choice(names) => show_choice(ui, id, row, text, names).map(Edit::Text),
        FieldKind::Picture => {
            choose_file(workspace, ui, id, row, Asset::Picture, value).map(Edit::Text)
        }
        FieldKind::Font => choose_font(workspace, ui, id, row, value).map(Edit::Text),
        FieldKind::Sound => show_sound(workspace, ui, id, row, value).map(Edit::Text),
        FieldKind::Scene => choose_scene(workspace, ui, id, row, value).map(Edit::Text),
        FieldKind::Row(table) => choose_row(workspace, ui, id, row, table, value).map(Edit::Text),
        FieldKind::List(inner) => show_list(workspace, ui, id, row, inner, value),
        FieldKind::Layers => show_layers(workspace, ui, id, row, value),
        _ => {
            let hint = if value.is_none() { MIXED } else { "" };
            ui.text_field(id, row, text, hint).map(Edit::Text)
        }
    }
}

fn is_form(component: &str, field: &FieldInfo) -> bool {
    matches!(component, "shape" | "collider") && field.name == "form"
}

/// The names of layers, which can be typed, or chosen from those that the game has already.
fn show_layers(
    workspace: &Workspace,
    ui: &mut Ui,
    id: Id,
    mut row: Rect,
    value: Option<&str>,
) -> Option<Edit> {
    let list = id.with("list");
    if ui.icon_button(row.cut_right(24.0), Icon::ChevronDown, "Layers of this game", false) {
        ui.open(list);
    }
    row.cut_right(2.0);
    let hint = if value.is_none() { MIXED } else { "" };
    let typed = ui.text_field(id, row, value.unwrap_or_default(), hint).map(Edit::Text);
    if !ui.is_open(list) {
        return typed;
    }
    let own = Layers::from(value.unwrap_or_default());
    let known = names_of_layers(workspace.document.all(), workspace.components());
    let mut entries: Vec<Entry> =
        known.iter().map(|name| checked(own.has(name), name.as_str())).collect();
    if entries.is_empty() {
        let text = "None yet. Type a name to make one".to_owned();
        entries.push(Entry { text, disabled: true, ..Entry::default() });
    }
    let name = known.iter().nth(ui.menu(list, row, &entries)?)?;
    Some(Edit::Layer(name.clone(), !own.has(name)))
}

/// Values with commas between them, which can be typed. If they are names of something that is
/// known, they can also be chosen.
fn show_list(
    workspace: &Workspace,
    ui: &mut Ui,
    id: Id,
    mut row: Rect,
    inner: &FieldKind,
    value: Option<&str>,
) -> Option<Edit> {
    let known = names_to_choose(workspace, inner);
    let list = id.with("list");
    if let Some((_, tip)) = &known
        && ui.icon_button(row.cut_right(24.0), Icon::ChevronDown, tip, false)
    {
        ui.open(list);
    }
    let hint = if value.is_none() { MIXED } else { "" };
    ui.tip(row, "Several, with commas between them. Text with a comma goes into \"quotes\".");
    let typed = ui.text_field(id, row, value.unwrap_or_default(), hint).map(Edit::Text);
    let Some((names, _)) = known.filter(|_| ui.is_open(list)) else { return typed };
    let own = split_list(value.unwrap_or_default()).unwrap_or_default();
    let entries: Vec<Entry> =
        names.iter().map(|name| checked(own.contains(name), name.as_str())).collect();
    let name = names.get(ui.menu(list, row, &entries)?)?;
    Some(Edit::Item(name.clone(), !own.contains(name)))
}

/// The names that there are for fields of this kind, and what the button for them says.
fn names_to_choose(workspace: &Workspace, kind: &FieldKind) -> Option<(Vec<String>, String)> {
    let asset = Asset::ALL.into_iter().find(|asset| asset.field() == *kind);
    match kind {
        FieldKind::Choice(names) => Some((names.clone(), "What there is to choose".to_owned())),
        FieldKind::Scene => {
            let others = workspace.document.all().others.iter();
            Some((others.map(|(name, _)| name.clone()).collect(), "Scenes of this game".to_owned()))
        }
        FieldKind::Row(table) => {
            let rows = workspace.table(table).map_or(&[][..], |table| &table.rows);
            let names = rows.iter().map(|row| row.name.clone()).collect();
            Some((names, format!("Rows of {}", title(table))))
        }
        _ => asset.map(|asset| (workspace.assets(asset), format!("{}s", title(asset.word())))),
    }
}

/// How many corners a free form has, and what can be done with them. They are moved in
/// the scene.
fn show_points(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut row: Rect,
    component: &str,
    value: Option<&str>,
) {
    let count = value.map(|text| Points::parse(text).map_or(0, |points| points.iter().count()));
    let text = match count {
        None => MIXED.to_owned(),
        Some(0) => "None yet".to_owned(),
        Some(count) => format!("{count} corners"),
    };
    // These two are only for the forms that the engine itself knows.
    if matches!(component, "shape" | "collider") {
        let has_corners = count.is_none_or(|count| count > 3);
        if has_corners && ui.icon_button(row.cut_right(24.0), Icon::Broom, "Fewer corners", false) {
            drawing::fewer_corners(workspace, component);
        }
        let has_picture = workspace.first_whole().is_some_and(|object| {
            let picture = object.part("sprite").and_then(|sprite| sprite.field("picture"));
            picture.is_some_and(|picture| !picture.is_empty())
        });
        let tip = "Find the outline of the picture";
        if has_picture && ui.icon_button(row.cut_right(24.0), Icon::Image, tip, false) {
            drawing::trace(workspace, component);
        }
        let is_single = workspace.selection.len() == 1;
        if is_single && ui.icon_button(row.cut_right(24.0), Icon::Free, "Draw it anew", false) {
            drawing::start(workspace, Some(component));
        }
        if ui.clicks(row) {
            drawing::choose(workspace, component);
        }
    }
    let left = Rect { left: row.left + 7.0, width: row.width - 7.0, ..row };
    ui.text(left, &text, Style::Body, ui.theme.muted);
}

/// How many points a line has. They are moved in the scene.
fn show_path(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut row: Rect,
    component: &str,
    value: Option<&str>,
) {
    let count = value.map(|text| Path::parse(text).map_or(0, |path| path.iter().count()));
    let text = match count {
        None => MIXED.to_owned(),
        Some(0) => "None yet".to_owned(),
        Some(1) => "1 point".to_owned(),
        Some(count) => format!("{count} points"),
    };
    // Only the line of the engine is drawn in the scene.
    if component == "line" {
        let is_single = workspace.selection.len() == 1;
        if is_single && ui.icon_button(row.cut_right(24.0), Icon::Line, "Draw it anew", false) {
            drawing::start(workspace, Some(component));
        }
        if ui.clicks(row) {
            drawing::choose(workspace, component);
        }
    }
    ui.text(row.inset(7.0, 0.0), &text, Style::Body, ui.theme.muted);
}

/// How many tiles a map has. They are painted in the scene.
/// `count` is how many tiles there are, or nothing if the selected maps differ.
fn show_tiles(ui: &mut Ui, row: Rect, count: Option<usize>) {
    let text = match count {
        None => MIXED.to_owned(),
        Some(0) => "No tiles yet".to_owned(),
        Some(1) => "1 tile".to_owned(),
        Some(count) => format!("{count} tiles"),
    };
    ui.text(row.inset(7.0, 0.0), &text, Style::Body, ui.theme.muted);
}

/// Changes a field of every selected object, or of none if the value does not
/// fit.
fn change(workspace: &mut Workspace, component: &str, field: &FieldInfo, edit: &Edit, step: f32) {
    let edited = |object: Cow<SceneObject>| {
        (object.id, edit.apply(value_of(&object, component, field), field, step))
    };
    let edited: Vec<(u32, String)> = workspace.selected_whole().map(edited).collect();
    let mut values = Vec::new();
    for (id, new) in edited {
        let Some(new) = check(&field.kind, &new) else {
            let name = title(&field.name);
            return workspace.complain(format!("\u{201c}{new}\u{201d} does not fit {name}."));
        };
        values.push((id, new));
    }
    if component == "rope" && field.name == "to" {
        return workspace.tie_ropes(values);
    }
    // Everything up to the next click is undone at once.
    let gesture = edit.is_a_drag().then_some(workspace.view.gesture);
    workspace.set_fields(component, &field.name, values, gesture);
}

/// Shown where the selected objects differ.
const MIXED: &str = "\u{2013}";

/// How the user changed a field.
pub enum Edit {
    Text(String),
    /// What was picked, which has no opacity of its own.
    Color(Color),
    /// Whether this layer is one of those that are named.
    Layer(String, bool),
    /// The same for a list.
    Item(String, bool),
    Number(NumberEdit),
    /// Only `x` or only `y` of a vector.
    Axis(usize, NumberEdit),
}

impl Edit {
    /// Whether it may be one of many until the mouse button is let go.
    pub fn is_a_drag(&self) -> bool {
        !matches!(self, Edit::Text(_) | Edit::Layer(..) | Edit::Item(..))
    }

    /// The new value for an object that has the value `old`.
    pub fn apply(&self, old: &str, field: &FieldInfo, step: f32) -> String {
        match self {
            Edit::Text(new) => new.clone(),
            Edit::Color(new) => write_color(*new, read_color(old)),
            Edit::Layer(name, true) => format!("{old}, {name}"),
            Edit::Layer(name, false) => {
                let old = Layers::from(old);
                let others: Vec<&str> = old.iter().filter(|other| other != name).collect();
                others.join(", ")
            }
            Edit::Item(name, is_added) => {
                let mut items = split_list(old).unwrap_or_default();
                items.retain(|other| other != name);
                items.extend(is_added.then(|| name.clone()));
                items.iter().map(|item| list_item(item)).collect::<Vec<_>>().join(", ")
            }
            Edit::Number(edit) => new_number(edit, old, field, step),
            Edit::Axis(axis, edit) => {
                let (x, y) = old.split_once(' ').unwrap_or(("0", "0"));
                if *axis == 0 {
                    format!("{} {y}", new_number(edit, x, field, step))
                } else {
                    format!("{x} {}", new_number(edit, y, field, step))
                }
            }
        }
    }
}

fn new_number(edit: &NumberEdit, old: &str, field: &FieldInfo, step: f32) -> String {
    let digits = if field.kind == FieldKind::Whole { 0 } else { 3 };
    match (edit, field.range) {
        (NumberEdit::Typed(typed), _) => typed.trim().replace(',', "."),
        (NumberEdit::Steps(steps), _) => {
            let old: f64 = old.parse().unwrap_or(0.0);
            decimal(old + f64::from(*steps) * exact(step), digits)
        }
        (NumberEdit::Part(part), Some([low, high])) => {
            let exact = low + part * (high - low);
            decimal((exact / step).round() * step, digits)
        }
        (NumberEdit::Part(_), None) => old.to_owned(),
    }
}

/// A step as it is meant. An `f32` holds 0.1 with an error that shows in large numbers.
fn exact(step: f32) -> f64 {
    (f64::from(step) * 10_000.0).round() / 10_000.0
}

/// The field for a value of the first selected object.
pub fn field_id(object: u32, component: &str, field: &str) -> Id {
    Id::new(("field", object, component, field))
}

/// How much one step of a drag changes a number.
pub fn step(ui: &Ui, field: &FieldInfo) -> f32 {
    let step = match (&field.kind, field.range) {
        (FieldKind::Whole | FieldKind::Angle, _) => 1.0,
        (_, Some([low, high])) => ((high - low) / 100.0).max(0.001),
        _ => 0.1,
    };
    if ui.input.shift {
        step * 10.0
    } else if ui.input.alt && field.kind != FieldKind::Whole {
        step * 0.1
    } else {
        step
    }
}

fn show_number(
    ui: &mut Ui,
    id: Id,
    row: Rect,
    text: &str,
    field: &FieldInfo,
    name: Option<(&str, Color)>,
) -> Option<NumberEdit> {
    let value = text.parse::<f32>().ok();
    let part = field.range.map(|[low, high]| {
        if high == low { 0.0 } else { (value.unwrap_or(low) - low) / (high - low) }
    });
    let unit = if field.kind == FieldKind::Angle { "deg" } else { "" };
    let text = if text.is_empty() { MIXED } else { text };
    ui.number_field(id, row, NumberField { text, name, unit, part })
}

fn show_vector(ui: &mut Ui, id: Id, row: Rect, text: &str, field: &FieldInfo) -> Option<Edit> {
    let (x, y) = text.split_once(' ').unwrap_or(("", ""));
    let mut left = row;
    let right = left.cut_right((row.width - 4.0) / 2.0);
    left.cut_right(4.0);
    let (red, green) = (ui.theme.bad, ui.theme.good);
    let new_x = show_number(ui, id.with("x"), left, x, field, Some(("x", red)));
    let new_y = show_number(ui, id.with("y"), right, y, field, Some(("y", green)));
    let new_x = new_x.map(|edit| Edit::Axis(0, edit));
    new_x.or(new_y.map(|edit| Edit::Axis(1, edit)))
}

fn read_color(text: &str) -> Color {
    lindworm_world::Color::parse(text).map_or(Color::hex(0xffffff), |color| Color(color.0))
}

/// Keeps the opacity, which the picker does not know.
fn write_color(new: Color, old: Color) -> String {
    let [red, green, blue, _] = new.0;
    lindworm_world::Color([red, green, blue, old.0[3]]).to_string()
}

fn show_choice(ui: &mut Ui, id: Id, row: Rect, text: &str, names: &[String]) -> Option<String> {
    let entries: Vec<Entry> = names.iter().map(|name| checked(name == text, title(name))).collect();
    let shown = if text.is_empty() { MIXED.to_owned() } else { title(text) };
    drop_down(ui, id, row, &shown, None);
    ui.menu(id, row, &entries).map(|chosen| names[chosen].clone())
}

/// A field for one of the animations of the picture. `text` is nothing if the
/// selected objects differ.
fn show_frames(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    text: Option<&str>,
) -> Option<String> {
    const ALL: &str = "All frames";
    let object = workspace.first_whole();
    let sprite = object.as_ref().and_then(|object| object.part("sprite"));
    let picture = sprite.and_then(|sprite| sprite.field("picture")).unwrap_or_default().to_owned();
    let sheet = workspace.sheet(&picture);
    let mut names = vec![String::new()];
    names.extend(sheet.clips.iter().map(|clip| clip.name.clone()));
    let entry = |name: &String| {
        checked(Some(name.as_str()) == text, if name.is_empty() { ALL } else { name })
    };
    let mut entries: Vec<Entry> = names.iter().map(entry).collect();
    if workspace.pictures.exists(&picture) {
        entries.push(Entry {
            icon: Some(Icon::Image),
            text: "Edit the animations".to_owned(),
            separate: true,
            ..Entry::default()
        });
    }
    let shown = match text {
        None => MIXED.to_owned(),
        Some("") => ALL.to_owned(),
        Some(text) if !is_clip_name(text) => format!("Frames {}", text.replace('-', " to ")),
        Some(text) => text.to_owned(),
    };
    drop_down(ui, id, row, &shown, None);
    if let Some(name) =
        text.filter(|name| is_clip_name(name) && !names.iter().any(|known| known == name))
    {
        ui.push(
            ui.shape(row, Color::hex(0).opacity(0.0))
                .rounded(ui.theme.corner)
                .bordered(1.0, ui.theme.warning),
        );
        ui.tip(row, &format!("{picture} has no animation called {name}"));
    }
    let chosen = ui.menu(id, row, &entries)?;
    if chosen < names.len() {
        return Some(names[chosen].clone());
    }
    show_file(workspace, Asset::Picture, &picture);
    None
}

/// A field for the name of a sound, with a button to hear it.
fn show_sound(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    mut row: Rect,
    value: Option<&str>,
) -> Option<String> {
    let names: Vec<&str> = SoundFile::names_in(value.unwrap_or_default()).collect();
    let mut found = None;
    if !names.is_empty() {
        found = show_more_sounds(workspace, ui, id, row.cut_right(26.0).middle(24.0, 24.0), &names);
    }
    let there: Vec<&str> =
        names.iter().copied().filter(|name| workspace.sounds.player.get(name).is_some()).collect();
    if !there.is_empty() {
        let button = row.cut_right(26.0).middle(24.0, 24.0);
        let playing = there.iter().position(|name| workspace.sounds.player.is_trying_out(name));
        let icon = if playing.is_some() { Icon::Stop } else { Icon::Play };
        if ui.icon_button(button, icon, "Hear the sound", false) {
            // Of several, each click plays the next one.
            let place = playing.unwrap_or(workspace.view.inspector.heard % there.len());
            workspace.view.inspector.heard = place + 1;
            workspace.sounds.try_out(there[place]);
        }
    }
    found.or(choose_file(workspace, ui, id, row, Asset::Sound, value))
}

/// Adds other files to a sound, or takes them away again. One of them is played by chance.
fn show_more_sounds(
    workspace: &Workspace,
    ui: &mut Ui,
    id: Id,
    button: Rect,
    names: &[&str],
) -> Option<String> {
    let menu = id.with("more sounds");
    if ui.icon_button(button, Icon::Plus, "More files, one of them by chance", false) {
        ui.open(menu);
    }
    let files = workspace.assets(Asset::Sound);
    let entries: Vec<Entry> =
        files.iter().map(|file| checked(names.contains(&file.as_str()), file.as_str())).collect();
    let file = files.get(ui.menu(menu, button, &entries)?)?;
    let is_new = !names.contains(&file.as_str());
    let kept = names.iter().copied().filter(|name| name != file);
    let all: Vec<&str> = kept.chain(is_new.then_some(file.as_str())).collect();
    Some(all.join(", "))
}

/// A field for the name of a font. Every game has some, which are no files.
fn choose_font(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    value: Option<&str>,
) -> Option<String> {
    let built_in = std::iter::once("").chain(FontFile::BUILT_IN);
    let built_in = built_in.map(|name| (name.to_owned(), font::label(name).to_owned())).collect();
    choose_of(workspace, ui, id, row, (Asset::Font, built_in), value)
}

/// A field for the name of a picture or a sound. `value` is nothing if the selected
/// objects differ.
fn choose_file(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    asset: Asset,
    value: Option<&str>,
) -> Option<String> {
    choose_of(workspace, ui, id, row, (asset, Vec::new()), value)
}

/// `others` are names that can be chosen next to the files, and what they are called.
fn choose_of(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    (asset, others): (Asset, Vec<(String, String)>),
    value: Option<&str>,
) -> Option<String> {
    let text = value.unwrap_or_default();
    let files = workspace.assets(asset);
    let is_there = files.iter().any(|name| name == text);
    let called = others.iter().find(|(name, _)| name == text).map(|(_, label)| label.clone());
    let files = files.into_iter().map(|name| (name.clone(), name));
    let names: Vec<(String, String)> = others.into_iter().chain(files).collect();
    let entry =
        |(name, label): &(String, String)| checked(value == Some(name.as_str()), label.as_str());
    let mut entries: Vec<Entry> = names.iter().map(entry).collect();
    let (show, add) = match asset {
        Asset::Picture => ("Edit its frames", "Add pictures"),
        Asset::Sound => ("Show it", "Add sounds"),
        Asset::Font => ("Show it", "Add fonts"),
    };
    let icon = asset_icon(asset);
    let more = [
        (icon, show, !is_there),
        (Icon::Plus, add, false),
        (Icon::Folder, "Open the folder", false),
    ];
    entries.extend(more.iter().enumerate().map(|(place, (icon, text, disabled))| Entry {
        icon: Some(*icon),
        text: (*text).to_owned(),
        disabled: *disabled,
        separate: place == 0 && !names.is_empty(),
        ..Entry::default()
    }));
    let shown = match value {
        None => MIXED,
        Some(name) => called.as_deref().unwrap_or(if name.is_empty() { "None" } else { name }),
    };
    drop_down(ui, id, row, shown, Some(icon));
    if let Some(problem) = workspace.problem_of(asset, text) {
        ui.tip(row, problem);
    }
    let chosen = ui.menu(id, row, &entries)?;
    match chosen.checked_sub(names.len()) {
        None => return Some(names[chosen].0.clone()),
        Some(0) => show_file(workspace, asset, text),
        Some(1) => workspace.browse_for_files(Some(asset)),
        Some(_) => {
            let folder = workspace.folder.path(asset.folder());
            if let Err(error) = std::fs::create_dir_all(&folder) {
                workspace.complain(format!("{}: {error}", folder.display()));
                return None;
            }
            actions::open_elsewhere(workspace, &folder);
        }
    }
    None
}

/// A field for the name of a scene. The main one is no choice, because it is
/// always there. `text` is nothing if the selected objects differ.
fn choose_scene(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    text: Option<&str>,
) -> Option<String> {
    let others = workspace.document.all().others.iter().map(|(name, _)| name.clone());
    let names: Vec<String> = std::iter::once(String::new()).chain(others).collect();
    let entry = |name: &String| {
        checked(Some(name.as_str()) == text, if name.is_empty() { "None" } else { name })
    };
    let mut entries: Vec<Entry> = names.iter().map(entry).collect();
    let chosen_scene = text.filter(|text| !text.is_empty());
    let is_there = chosen_scene.is_some_and(|text| workspace.document.get(text).is_some());
    entries.push(Entry {
        icon: Some(Icon::Layers),
        text: "Open this scene".to_owned(),
        disabled: !is_there,
        separate: true,
        ..Entry::default()
    });
    let shown = match text {
        None => MIXED,
        Some("") => "None",
        Some(name) => name,
    };
    drop_down(ui, id, row, shown, Some(Icon::Layers));
    if let Some(missing) = chosen_scene.filter(|_| !is_there) {
        ui.tip(row, &format!("There is no scene called {missing}"));
    }
    let chosen = ui.menu(id, row, &entries)?;
    if chosen < names.len() {
        return Some(names[chosen].clone());
    }
    workspace.show_scene(chosen_scene.unwrap_or_default());
    None
}

/// A field for the name of a row of a table. `text` is nothing if the selected objects differ.
fn choose_row(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    table: &str,
    text: Option<&str>,
) -> Option<String> {
    let shown = match text {
        None => MIXED,
        Some("") => "None",
        Some(name) => name,
    };
    drop_down(ui, id, row, shown, Some(Icon::Table));
    let chosen_row = text.filter(|text| !text.is_empty());
    let is_there = |name: &str| workspace.table(table).is_some_and(|it| it.row(name).is_some());
    if let Some(missing) = chosen_row.filter(|name| !is_there(name)) {
        ui.tip(row, &format!("{} has no row called {missing}", title(table)));
    }
    if !ui.is_open(id) {
        return None;
    }
    let rows = workspace.table(table).map_or(&[][..], |table| &table.rows);
    let names = std::iter::once("").chain(rows.iter().map(|row| row.name.as_str()));
    let names: Vec<String> = names.map(str::to_owned).collect();
    let entry = |name: &String| {
        checked(Some(name.as_str()) == text, if name.is_empty() { "None" } else { name })
    };
    let mut entries: Vec<Entry> = names.iter().map(entry).collect();
    entries.push(Entry {
        icon: Some(Icon::Table),
        text: format!("Show it in {}", title(table)),
        separate: true,
        ..Entry::default()
    });
    let chosen = ui.menu(id, row, &entries)?;
    if chosen < names.len() {
        return Some(names[chosen].clone());
    }
    super::show_row(workspace, table, chosen_row.unwrap_or_default());
    None
}

/// An entry of a menu to choose from, with a mark if it is the current one.
fn checked(is_current: bool, text: impl Into<String>) -> Entry {
    Entry { icon: is_current.then_some(Icon::Check), text: text.into(), ..Entry::default() }
}

/// A field that opens a menu.
pub fn drop_down(ui: &mut Ui, id: Id, row: Rect, text: &str, icon: Option<Icon>) {
    let hovered = ui.hovers(row);
    ui.round(row, if hovered { ui.theme.raised } else { ui.theme.field });
    let mut inside = row.inset(8.0, 0.0);
    ui.icon(inside.cut_right(12.0), Icon::ChevronDown, 12.0, ui.theme.muted);
    if let Some(icon) = icon {
        ui.icon(inside.cut_left(14.0), icon, 14.0, ui.theme.muted);
        inside.cut_left(6.0);
    }
    ui.text(inside, text, Style::Body, ui.theme.text);
    if ui.clicks(row) {
        ui.open(id);
    }
}

/// A field that points to another object.
fn show_link(
    workspace: &mut Workspace,
    ui: &mut Ui,
    id: Id,
    row: Rect,
    component: &str,
    field: &str,
    value: Option<&str>,
) -> Option<String> {
    let text = value.unwrap_or_default();
    let id_of_target = u32::from_str_radix(text, 16).ok();
    // A value that a copy takes over is about the objects of its scene.
    let open = workspace.document.name();
    let first = workspace.selection[0];
    let home = workspace.document.written_in(open, first, component, field);
    let scene = workspace.document.get(home);
    let object = id_of_target.and_then(|id| scene?.get(id));
    let name = match (value, object) {
        (None, _) => MIXED,
        (_, Some(object)) => object.name.as_str(),
        (Some(""), None) => "None",
        (Some(_), None) => "Missing object",
    };
    let name = name.to_owned();
    let target = id_of_target.filter(|_| home == open);
    let was_open = ui.is_open(id);
    drop_down(ui, id, row, &name, Some(Icon::Target));
    if ui.is_open(id) && !was_open {
        workspace.view.inspector.search.clear();
        ui.type_in(id.with("search"), "");
    }
    let mut search = std::mem::take(&mut workspace.view.inspector.search);
    let chosen = ui.menu_area(id, row, [row.width.max(220.0), 260.0], |ui, area| {
        let mut area = area.inset(6.0, 6.0);
        ui.live_field(id.with("search"), area.cut_top(26.0), &mut search, "Search objects");
        area.cut_top(5.0);
        let filter = search.trim().to_lowercase();
        let mut chosen = None;
        ui.scroll(id.with("list"), area, |ui, content| {
            let mut rest = content;
            let none = Entry { text: "None".to_owned(), ..Entry::default() };
            if filter.is_empty() && ui.entry(rest.cut_top(ROW), &none, value == Some("")) {
                chosen = Some(String::new());
            }
            // Nothing can hang on itself.
            let is_joint = matches!(component, "hinge" | "rail" | "rope");
            let selected: HashSet<u32> = workspace.selection.iter().copied().collect();
            for object in &workspace.document.scene().objects {
                let is_useless = is_joint && selected.contains(&object.id);
                if !is_useless && object.name.to_lowercase().contains(&filter) {
                    let entry = Entry {
                        icon: Some(object_icon(workspace, Some(object)).0),
                        text: object.name.clone(),
                        ..Entry::default()
                    };
                    if ui.entry(rest.cut_top(ROW), &entry, target == Some(object.id)) {
                        chosen = Some(format!("{:08x}", object.id));
                    }
                }
            }
            rest.top - content.top
        });
        chosen
    });
    workspace.view.inspector.search = search;
    let chosen = chosen.flatten();
    if chosen.is_some() {
        ui.close();
    }
    chosen
}

/// Says where a running object comes from, if it is not in the open scene. Returns whether
/// the user wants to go there.
fn show_origin(workspace: &Workspace, ui: &mut Ui, row: &mut Rect, scene: Option<&str>) -> bool {
    let Some(scene) = scene else {
        let text = "made by the rules";
        let note = row.cut_right(ui.text_width(text, Style::Small));
        ui.text(note, text, Style::Small, ui.theme.faint);
        return false;
    };
    if scene == workspace.document.name() {
        return false;
    }
    let text = format!("in {scene}");
    let width = ui.text_width(&text, Style::Body) + 14.0;
    let button = row.cut_right(width).middle(width, 24.0);
    ui.tip(button, "Open that scene, with the values that the object starts with");
    ui.button(button, Button::Plain, None, &text)
}

/// The values of an object in the running game.
fn show_values(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    let moment = workspace.run.moment();
    let watched = moment.and_then(|moment| moment.watched.clone());
    let Some(watched) = watched else {
        let is_frozen = workspace.run.phase() == Phase::Frozen;
        let text = match (workspace.run.watched().is_some(), is_frozen) {
            (true, false) => {
                "The object is not there at this moment. Freeze the game and go back to see its \
                 values."
            }
            (true, true) => "The object is not there at this moment. Go back to see its values.",
            (false, false) => {
                "Select an object to follow its values. Freeze the game to look at any earlier \
                 moment."
            }
            (false, true) => "Select an object to see its values at this moment.",
        };
        return show_hint(ui, area, text);
    };
    let object = moment.and_then(|moment| {
        moment.objects.iter().find(|object| object.id == watched.object).cloned()
    });
    let mut row = area.cut_top(40.0).inset(12.0, 0.0);
    let written = moment.zip(object.as_ref()).and_then(|(moment, object)| {
        workspace
            .written(moment, object)
            .map(|(scene, written)| (scene.to_owned(), written.clone()))
    });
    let (icon, _) = object_icon(workspace, written.as_ref().map(|(_, object)| object));
    ui.icon(row.cut_left(20.0), icon, 18.0, ui.accent);
    row.cut_left(8.0);
    if show_origin(workspace, ui, &mut row, written.as_ref().map(|(scene, _)| scene.as_str())) {
        return workspace.show_written();
    }
    let name = object.map(|object| object.name).unwrap_or_default();
    ui.text(row, &name, Style::Strong, ui.theme.text);
    let written = written.as_ref().map(|(scene, object)| (scene.as_str(), object.id));

    ui.scroll(Id::new("values"), area, |ui, content| {
        let mut rest = content;
        for (component, values) in &watched.parts {
            let info = workspace.component(component).cloned();
            let about = info.as_ref().map_or("", |info| info.doc.as_str());
            if !show_section(workspace, ui, &mut rest, component, about, false) {
                continue;
            }
            for value in values {
                let field = info
                    .as_ref()
                    .and_then(|info| info.fields.iter().find(|field| field.name == value.field));
                let row = rest.cut_top(24.0);
                let home = written.map_or(MAIN, |(scene, id)| {
                    workspace.document.written_in(scene, id, component, &value.field)
                });
                show_value(workspace, ui, row, value, field, home);
            }
            rest.cut_top(7.0);
        }
        rest.top - content.top + 12.0
    });
}

fn show_value(
    workspace: &Workspace,
    ui: &mut Ui,
    row: Rect,
    value: &Value,
    field: Option<&FieldInfo>,
    home: &str,
) {
    let mut row = row.inset(12.0, 1.0);
    let label = row.cut_left(LABEL_WIDTH);
    ui.text(label.inset(7.0, 0.0), &title(&value.field), Style::Body, ui.theme.muted);
    ui.tip(label, field.map_or("", |field| field.doc.as_str()));
    let kind = field.map(|field| &field.kind);
    let shown = |text: &str| match kind {
        Some(FieldKind::Object) => link_name(workspace, home, text),
        Some(FieldKind::Number) => short(text, 3),
        // An angle is not stored more exactly than this.
        Some(FieldKind::Angle) => short(text, 2),
        Some(FieldKind::Vector) => {
            text.split(' ').map(|number| short(number, 2)).collect::<Vec<_>>().join(", ")
        }
        _ => text.to_owned(),
    };
    let now = shown(&value.now);
    // Things at rest still shiver a little, which nobody wants to see.
    let before = value.before.as_deref().map(shown).filter(|before| *before != now);
    let id = Id::new(("value", &value.field, row.top as i32));
    // Changes glow for a moment, so that they are seen while the game runs.
    let glow = ui.fade(id, before.is_some());
    if glow > 0.0 {
        ui.round(row, ui.accent.opacity(0.13 * glow));
    }
    let mut inside = row.inset(8.0, 0.0);
    if kind == Some(&FieldKind::Color) {
        let swatch = inside.cut_left(14.0).middle(14.0, 14.0);
        ui.push(ui.shape(swatch, read_color(&value.now)).rounded(3.0));
        inside.cut_left(7.0);
    }
    if let Some(before) = before.filter(|_| workspace.run.phase() == Phase::Frozen) {
        let before = format!("was {before}");
        // The new value matters more if there is no room for both.
        let room = inside.width - ui.text_width(&now, Style::Body) - 8.0;
        let width = ui.text_width(&before, Style::Small);
        if width <= room {
            let old = inside.cut_right(width);
            ui.text(old, &before, Style::Small, ui.theme.faint);
        } else {
            ui.tip(row, &before);
        }
    }
    let color = ui.theme.text.mix(ui.accent, glow);
    ui.text(inside, &now, Style::Body, color);
}

/// A number with fewer digits. They would only flicker while the game runs.
fn short(number: &str, digits: usize) -> String {
    number.parse().map_or(number.to_owned(), |number: f64| decimal(number, digits))
}

fn link_name(workspace: &Workspace, scene: &str, text: &str) -> String {
    let id = u32::from_str_radix(text, 16).ok();
    let object = id.and_then(|id| workspace.document.get(scene)?.get(id));
    match object {
        Some(object) => object.name.clone(),
        None if text.is_empty() => "None".to_owned(),
        None => text.trim_matches('"').to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, Screen};
    use lindworm_ui::{Key, Theme};
    use lindworm_world::Scene;

    use super::*;
    use crate::project::{Builder, Folder};
    use crate::trial::Bench;

    fn field(kind: FieldKind, range: Option<[f32; 2]>) -> FieldInfo {
        let (name, doc, default) = Default::default();
        FieldInfo { name, doc, kind, range, default }
    }

    /// The count is kept, and has to follow every change of the text.
    #[test]
    fn the_tiles_of_a_map_are_counted_also_when_its_text_is_damaged() {
        let mut counted = CountedMap::default();
        let texts = [
            ("", 0),
            ("\n0 0 1*3 . 2f", 4),
            ("\n0 0 1*3 . 2f", 4),
            ("\n0 0 1*3 x", 0),
            ("\n0 0 1*3\n1 0 2*3", 4),
            ("\n0 0 1 .*9", 1),
            ("\n500000000 0 1", 0),
            ("\n0 0 1*70000", 70_000),
            ("\n0 0 1*3000000000", 0),
        ];
        for (text, tiles) in texts {
            assert_eq!(counted.count(text), tiles, "{text}");
        }
    }

    #[test]
    fn every_object_keeps_what_was_not_changed() {
        let vector = field(FieldKind::Vector, None);
        let typed = Edit::Axis(0, NumberEdit::Typed(" 1,5 ".to_owned()));
        assert_eq!(typed.apply("3 4", &vector, 0.1), "1.5 4");
        let dragged = Edit::Axis(1, NumberEdit::Steps(-2));
        assert_eq!(dragged.apply("3 4", &vector, 0.1), "3 3.8");
        assert_eq!(dragged.apply("7 9", &vector, 0.1), "7 8.8");
    }

    #[test]
    fn a_new_color_keeps_the_opacity_of_each_object() {
        let color = field(FieldKind::Color, None);
        let picked = Edit::Color(Color::hex(0x102030));
        let new = ["ff000040", "00ff00", "0000ff80"].map(|old| picked.apply(old, &color, 1.0));
        assert_eq!(new, ["10203040", "102030", "10203080"]);
    }

    #[test]
    fn every_object_keeps_its_other_layers() {
        let layers = field(FieldKind::Layers, None);
        let new = |is_on| {
            let edit = Edit::Layer("enemy".to_owned(), is_on);
            let new = ["", "enemy", "wall, enemy"].map(|old| edit.apply(old, &layers, 1.0));
            new.map(|new| check(&layers.kind, &new).unwrap())
        };
        assert_eq!(new(true), ["enemy", "enemy", "enemy, wall"]);
        assert_eq!(new(false), ["", "", "wall"]);
    }

    /// The comparison of all selected objects is remembered, which must not outlive a change.
    #[test]
    fn what_several_objects_share_follows_the_scene_and_the_selection() {
        let mut bench = Bench::empty("shared", "Shared");
        let workspace = &mut bench.workspace;
        let ids = [0, 1].map(|_| {
            let shape = crate::actions::part("shape", &[("color", "ff0000")]);
            workspace.add_object("Box", None, [0.0; 2], vec![shape])
        });
        workspace.selection = ids.to_vec();
        let color = FieldInfo { name: "color".to_owned(), ..field(FieldKind::Color, None) };
        let shared = |workspace: &Workspace| owned_value(workspace, "shape", &color);
        assert_eq!(shared(workspace).as_deref(), Some("ff0000"));
        workspace.set_fields("shape", "color", vec![(ids[1], "00ff00".to_owned())], None);
        assert_eq!(shared(workspace), None);
        workspace.selection = vec![ids[1]];
        assert_eq!(shared(workspace).as_deref(), Some("00ff00"));
        workspace.undo().unwrap();
        workspace.selection = ids.to_vec();
        assert_eq!(shared(workspace).as_deref(), Some("ff0000"));
    }

    /// The opacity of a copy can be the one that its scene gives it.
    #[test]
    fn a_new_color_keeps_the_opacity_that_a_copy_has_from_its_scene() {
        const SCENES: &str = "lindworm-scene 1

object 00000001 Window
  from glass
  place

object 00000002 Box
  place
  shape
    color 00ff00

scene glass

object 00000001 Pane
  place
  shape
    color ff000040
";
        let root = std::env::temp_dir().join(format!("lindworm-glass-{}", std::process::id()));
        Folder::create(&root, "Glass").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        workspace.document.replace("Trial", Scene::parse(SCENES).unwrap());
        workspace.selection = vec![1, 2];
        let color = FieldInfo { name: "color".to_owned(), ..field(FieldKind::Color, None) };
        change(&mut workspace, "shape", &color, &Edit::Color(Color::hex(0x102030)), 1.0);
        let set = |id| {
            let object = workspace.document.scene().get(id).unwrap();
            object.part("shape").and_then(|part| part.field("color")).map(str::to_owned)
        };
        assert_eq!([set(1), set(2)], ["10203040", "102030"].map(|color| Some(color.to_owned())));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The field was filled with white, so that typing added to it.
    #[test]
    fn the_color_field_of_objects_that_differ_is_empty() {
        let root = std::env::temp_dir().join(format!("lindworm-colors-{}", std::process::id()));
        Folder::create(&root, "Colors").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let ids = ["ff0000", "00ff00"].map(|color| {
            let shape = crate::actions::part("shape", &[("color", color)]);
            workspace.add_object("Box", None, [0.0; 2], vec![shape])
        });
        workspace.selection = ids.to_vec();
        let color = FieldInfo { name: "color".to_owned(), ..field(FieldKind::Color, None) };
        let mut ui = Ui::new(Theme::default());
        let mut frame = |click: bool, keys: Vec<Key>, text: &str| {
            let screen = Screen { size: [400.0, 100.0], scale: 1.0 };
            ui.begin(&Controls::default(), screen, Duration::from_millis(16));
            (ui.input.mouse, ui.input.clicked) = ([250.0, 12.0], click);
            (ui.input.keys, ui.input.text) = (keys, text.to_owned());
            let row = Rect::new(0.0, 0.0, 300.0, ROW);
            show_field(&mut workspace, &mut ui, row, "shape", &color);
            ui.end();
        };
        frame(true, Vec::new(), "");
        frame(false, vec![Key::End], "102030");
        frame(false, vec![Key::Enter], "");
        for id in ids {
            let shape = workspace.document.scene().get(id).unwrap().part("shape").unwrap();
            assert_eq!(shape.field("color"), Some("102030"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Dragging is the only way to put components in another order.
    #[test]
    fn a_dragged_component_reaches_every_place() {
        let mut bench = crate::trial::Bench::empty("dragged", "Dragged");
        let workspace = &mut bench.workspace;
        workspace.add_object("Thing", None, [0.0; 2], Vec::new());
        workspace.add_component("shape");
        workspace.add_component("body");
        let shared = ["place", "shape", "body"].map(str::to_owned).to_vec();
        let lines = [0.0, 100.0, 200.0, 300.0];
        let tops = shared.iter().cloned().zip(lines).collect();
        let mut ui = Ui::new(Theme::default());
        for (moved, line, expected) in [
            ("place", 300.0, ["shape", "body", "place"]),
            ("body", 0.0, ["body", "place", "shape"]),
            ("place", 200.0, ["shape", "place", "body"]),
            ("body", 100.0, ["place", "body", "shape"]),
        ] {
            workspace.view.inspector.marked = Some(moved.to_owned());
            workspace.view.inspector.is_dragging = true;
            ui.input.mouse = [0.0, line];
            let content = Rect::new(0.0, 0.0, 280.0, 300.0);
            drag_component(workspace, &mut ui, &shared, &tops, content, 300.0);
            assert_eq!(components(workspace).0, expected, "{moved} to {line}");
            workspace.undo();
        }
    }

    #[test]
    fn a_drag_at_the_edge_scrolls_to_the_end_of_a_long_list() {
        let mut ui = Ui::new(Theme::default());
        let id = Id::new("list");
        let area = Rect::new(0.0, 0.0, 100.0, 200.0);
        let mut drag_at = |mouse: f32| {
            for _ in 0..200 {
                let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
                ui.begin(&Controls::default(), screen, Duration::from_millis(16));
                ui.input.mouse = [50.0, mouse];
                scroll_at_edges(&mut ui, id, area);
                ui.scroll(id, area, |_, _| 1000.0);
                ui.end();
            }
            ui.scrolled(id)
        };
        assert_eq!(drag_at(100.0), 0.0, "away from the edges");
        assert_eq!(drag_at(199.0), 800.0);
        assert_eq!(drag_at(1.0), 0.0);
    }

    #[test]
    fn far_asks_for_a_place_only_to_keep_the_world_around_it_awake() {
        let mut bench = Bench::empty("far-hint", "Far hint");
        let workspace = &mut bench.workspace;
        let id = workspace.add_object("Rules", None, [0.0; 2], Vec::new());
        workspace.remove_component("place");
        workspace.add_component("far");
        assert!(missing(workspace, "far").is_none());
        workspace.set_fields("far", "keeps_awake", vec![(id, "8".to_owned())], None);
        let hint = missing(workspace, "far").map(|(_, hint)| hint);
        assert_eq!(hint, Some("It is nowhere without a Place."));
    }

    #[test]
    fn sliders_stop_at_whole_steps() {
        let slider = field(FieldKind::Number, Some([0.0, 5.0]));
        let edit = Edit::Number(NumberEdit::Part(0.333));
        assert_eq!(edit.apply("0", &slider, 0.05), "1.65");
    }
}
