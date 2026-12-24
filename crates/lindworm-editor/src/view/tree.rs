use std::collections::{HashMap, HashSet};

use lindworm_document::Document;
use lindworm_link::{Moment, ObjectInfo};
use lindworm_ui::{Icon, Id, Key, ROW, Rect, Style, Tab, Ui};
use lindworm_world::SceneObject;

use super::{HEADER, action_menu, focus_on_click};
use crate::actions::{self, Action};
use crate::marks::Mark;
use crate::names::fits;
use crate::workspace::{Focus, Screen, Workspace};

const INDENT: f32 = 16.0;

#[derive(Default)]
pub struct TreeState {
    filter: String,
    /// Objects whose contents are hidden.
    closed: HashSet<u64>,
    /// Whether the pressed mouse button moves the selected objects.
    is_dragging: bool,
    menu_at: Rect,
    /// The row that the arrow keys start from.
    current: Option<u64>,
    /// The other end of a range that is selected with Shift.
    anchor: Option<u64>,
    /// What was selected when the tree was drawn the last time.
    seen: Vec<u32>,
    /// Scroll to the current row when the tree is drawn next.
    must_show: bool,
    /// Whether a scene is being dragged out of the list of files.
    pub incoming: bool,
    /// Where it would go: into an object, or to the end of the list.
    pub dropped_on: Option<Option<u32>>,
}

/// One line of the tree. It is an object of the scene or of the running game.
struct Row {
    /// The id in the running game, or else in the scene.
    key: u64,
    scene_id: Option<u32>,
    name: String,
    depth: usize,
    has_contents: bool,
    icon: Icon,
    has_own_code: bool,
    /// The scene that it is a copy of.
    from: Option<String>,
    /// Whether it is in a scene. The rules add others while the game runs.
    is_written: bool,
}

/// Where dragged objects would go.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Inside(u32),
    Before(u32),
    After(u32),
    End,
}

fn filter_field() -> Id {
    Id::new("filter objects")
}

pub fn find(workspace: &mut Workspace, ui: &mut Ui) {
    let filter = workspace.view.tree.filter.clone();
    ui.type_in(filter_field(), &filter);
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    ui.fill(area, ui.theme.panel);
    let is_running = workspace.screen != Screen::Scene && workspace.run.moment().is_some();
    let title = if is_running { "Objects now" } else { "Objects" };
    let (mut rest, _) = ui.tabs(area.cut_top(HEADER), &[Tab::new(title)], 0);
    rest.cut_right(5.0);
    let button = rest.cut_right(26.0).middle(26.0, 26.0);
    if !is_running && super::action_button(workspace, ui, button, Action::AddEmpty) {
        actions::perform(workspace, ui, Action::AddEmpty);
    }
    focus_on_click(workspace, ui, area, Focus::Tree);
    follow_selection(workspace);

    let mut top = area.cut_top(37.0).inset(8.0, 0.0);
    top.top += 6.0;
    top.height = 26.0;
    let mut filter = std::mem::take(&mut workspace.view.tree.filter);
    let hint = if is_running { "Find by name" } else { "Find by name or component" };
    ui.live_field(filter_field(), top, &mut filter, hint);
    if ui.input.escape && ui.is_typing_in(filter_field()) {
        filter.clear();
        ui.finish_typing();
    }
    workspace.view.tree.filter = filter;

    let takes_scenes = workspace.view.tree.incoming && !is_running && area.contains(ui.input.mouse);
    workspace.view.tree.dropped_on = takes_scenes.then_some(None);
    let rows = match workspace.run.moment().filter(|_| is_running) {
        Some(moment) => running_rows(workspace, moment),
        None => scene_rows(workspace),
    };
    if rows.is_empty() {
        show_empty(workspace, ui, area);
        return;
    }
    let list = Id::new(("tree", is_running));
    walk(workspace, ui, &rows, is_running);
    if std::mem::take(&mut workspace.view.tree.must_show)
        && let Some(place) =
            rows.iter().position(|row| Some(row.key) == workspace.view.tree.current)
    {
        ui.scroll_to(list, area.height, place as f32 * ROW, ROW);
    }
    ui.scroll(list, area, |ui, content| {
        let mut target = None;
        let mut rest = Rect { height: f32::MAX, ..content };
        for row in &rows {
            let line = rest.cut_top(ROW);
            show_row(workspace, ui, line, row, &rows, is_running);
            if takes_scenes && line.contains(ui.input.mouse) {
                let border = ui.shape(line.inset(5.0, 0.0), ui.accent.opacity(0.1));
                ui.push(border.rounded(ui.theme.corner).bordered(1.5, ui.accent));
                workspace.view.tree.dropped_on = Some(row.scene_id);
            }
            if !is_running && workspace.view.tree.is_dragging {
                target = target.or(target_at(ui, line, row));
            }
        }
        if !is_running {
            finish_drag(workspace, ui, target.unwrap_or(Target::End), area);
        }
        rest.top - content.top + ROW
    });
    // The space below the rows.
    let used = ui.scrolled_height(list);
    let below = Rect { top: area.top + used - ROW, height: area.height - used + ROW, ..area };
    if ui.clicks(below) {
        workspace.select(None);
    }
    show_menu(workspace, ui, area, is_running);
}

/// Shows an object that was selected somewhere else, even in a closed one.
fn follow_selection(workspace: &mut Workspace) {
    if workspace.view.tree.seen == workspace.selection {
        return;
    }
    workspace.view.tree.seen.clone_from(&workspace.selection);
    let Some(last) = workspace.selection.last().copied() else { return };
    if workspace.view.tree.current == Some(last.into()) {
        return;
    }
    let mut outer = workspace.document.parent(last);
    while let Some(id) = outer {
        workspace.view.tree.closed.remove(&id.into());
        outer = workspace.document.parent(id);
    }
    let state = &mut workspace.view.tree;
    (state.current, state.anchor) = (Some(last.into()), Some(last.into()));
    state.must_show = true;
}

/// The arrow keys select another object, and open and close the ones that
/// contain others.
fn walk(workspace: &mut Workspace, ui: &Ui, rows: &[Row], is_running: bool) {
    let is_blocked = ui.was_typing() || ui.has_menu() || !workspace.view.dialogs.are_closed();
    if workspace.focus != Focus::Tree || is_blocked {
        return;
    }
    let current = workspace.view.tree.current;
    let place = rows.iter().position(|row| Some(row.key) == current);
    let Some(place) = place else {
        if ui.input.key(Key::Down) {
            choose(workspace, ui, rows, 0, is_running);
        }
        return;
    };
    let row = &rows[place];
    let is_closed = workspace.view.tree.closed.contains(&row.key);
    if ui.input.key(Key::Up) {
        choose(workspace, ui, rows, place.saturating_sub(1), is_running);
    } else if ui.input.key(Key::Down) {
        choose(workspace, ui, rows, (place + 1).min(rows.len() - 1), is_running);
    } else if ui.input.key(Key::Left) {
        if row.has_contents && !is_closed {
            workspace.view.tree.closed.insert(row.key);
        } else if let Some(outer) = rows[..place].iter().rposition(|other| other.depth < row.depth)
        {
            choose(workspace, ui, rows, outer, is_running);
        }
    } else if ui.input.key(Key::Right)
        && row.has_contents
        && !workspace.view.tree.closed.remove(&row.key)
    {
        choose(workspace, ui, rows, place + 1, is_running);
    }
}

/// Selects a row, or everything up to it with Shift.
fn choose(workspace: &mut Workspace, ui: &Ui, rows: &[Row], place: usize, is_running: bool) {
    let Some(row) = rows.get(place) else { return };
    workspace.view.tree.current = Some(row.key);
    workspace.view.tree.must_show = true;
    if is_running {
        return workspace.select_running(Some(row.key));
    }
    let anchor = workspace.view.tree.anchor;
    let start = rows.iter().position(|row| Some(row.key) == anchor);
    match start.filter(|_| ui.input.shift) {
        Some(start) => {
            let range = &rows[start.min(place)..=start.max(place)];
            workspace.selection = range.iter().filter_map(|row| row.scene_id).collect();
            workspace.watch_selection();
        }
        None => {
            workspace.view.tree.anchor = Some(row.key);
            workspace.select(row.scene_id);
        }
    }
}

fn show_empty(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let mut lines = area.inset(16.0, 14.0);
    let text = if workspace.view.tree.filter.is_empty() {
        "Nothing here yet. Draw a shape in the scene, or press + for an empty object."
    } else {
        "No object fits."
    };
    for line in ui.wrap(text, Style::Body, lines.width) {
        ui.text(lines.cut_top(19.0), &line, Style::Body, ui.theme.faint);
    }
}

fn show_row(
    workspace: &mut Workspace,
    ui: &mut Ui,
    line: Rect,
    row: &Row,
    rows: &[Row],
    is_running: bool,
) {
    let is_selected = match row.scene_id {
        Some(id) => workspace.selection.contains(&id),
        None => is_running && workspace.run.watched() == Some(row.key),
    };
    let back = line.inset(5.0, 0.0);
    if is_selected {
        let is_active = workspace.focus == Focus::Tree;
        ui.round(back, ui.accent.opacity(if is_active { 0.26 } else { 0.18 }));
    } else if ui.hovers(line) {
        ui.round(back, ui.theme.raised);
    }
    let mut inside = line.inset(8.0, 0.0);
    inside.cut_left(row.depth as f32 * INDENT);
    let arrow = inside.cut_left(16.0);
    let is_closed = workspace.view.tree.closed.contains(&row.key);
    if row.has_contents {
        let icon = if is_closed { Icon::ChevronRight } else { Icon::ChevronDown };
        ui.icon(arrow, icon, 13.0, ui.theme.muted);
    }
    let color = if row.has_own_code { ui.accent } else { ui.theme.muted };
    inside.cut_left(2.0);
    ui.icon(inside.cut_left(16.0), row.icon, 15.0, color);
    inside.cut_left(7.0);
    if let Some(id) = row.scene_id.filter(|id| workspace.view.renaming == Some(*id)) {
        return rename(workspace, ui, inside, id, &row.name);
    }
    if !is_running && let Some(id) = row.scene_id {
        let is_off = workspace.stage.is_hidden(id);
        if show_marks(workspace, ui, line, &mut inside, id) {
            return;
        }
        show_from(ui, &mut inside, row);
        ui.text(
            inside,
            &row.name,
            Style::Body,
            if is_off { ui.theme.faint } else { ui.theme.text },
        );
    } else {
        show_from(ui, &mut inside, row);
        // Objects that the rules added are in no scene.
        let color = if row.is_written { ui.theme.text } else { ui.theme.muted };
        ui.text(inside, &row.name, Style::Body, color);
    }

    if row.has_contents && ui.clicks(arrow) {
        if !workspace.view.tree.closed.remove(&row.key) {
            workspace.view.tree.closed.insert(row.key);
        }
        return;
    }
    if is_running {
        if ui.clicks(line) {
            workspace.view.tree.current = Some(row.key);
            workspace.select_running(Some(row.key));
        }
        return;
    }
    let Some(id) = row.scene_id else { return };
    if ui.clicks(line) {
        if ui.input.command {
            workspace.toggle_selected(id);
            workspace.view.tree.current = Some(row.key);
            workspace.view.tree.anchor = Some(row.key);
        } else if ui.input.shift {
            let place = rows.iter().position(|other| other.key == row.key);
            choose(workspace, ui, rows, place.unwrap_or(0), false);
            return;
        } else if !is_selected {
            workspace.select(Some(id));
        }
        if ui.input.double_clicked {
            workspace.view.renaming = Some(id);
        }
    }
    if ui.drags(Id::new(("row", id)), line) {
        let [x, y] = ui.drag_distance();
        workspace.view.tree.is_dragging |= x.hypot(y) > 5.0;
        // Only now it is clear that the other selected objects were not meant.
        if !ui.input.held && !workspace.view.tree.is_dragging && !ui.input.command {
            workspace.select(Some(id));
        }
    }
    if ui.hovers(line) && ui.input.right_clicked {
        if !is_selected {
            workspace.select(Some(id));
        }
        let [left, top] = ui.input.mouse;
        workspace.view.tree.menu_at = Rect::new(left, top, 0.0, 0.0);
        ui.open(Id::new("object menu"));
    }
}

/// The scene of a copy, at the end of the row if there is room next to the name.
fn show_from(ui: &mut Ui, rest: &mut Rect, row: &Row) {
    let Some(from) = &row.from else { return };
    let width = ui.text_width(from, Style::Small);
    if width + ui.text_width(&row.name, Style::Body) + 12.0 <= rest.width {
        ui.text(rest.cut_right(width), from, Style::Small, ui.theme.faint);
    }
}

/// The buttons that hide and lock an object. They are always there if they are
/// on. Returns whether one was clicked.
fn show_marks(
    workspace: &mut Workspace,
    ui: &mut Ui,
    line: Rect,
    rest: &mut Rect,
    id: u32,
) -> bool {
    let hovered = ui.hovers(line) && !workspace.view.tree.is_dragging;
    for (mark, is_on, icons, tips) in [
        (
            Mark::Hidden,
            workspace.stage.is_hidden(id),
            [Icon::Eye, Icon::EyeOff],
            ["Hide in the editor", "Show again"],
        ),
        (
            Mark::Locked,
            workspace.is_locked(id),
            [Icon::Unlock, Icon::Lock],
            ["Lock against the mouse in the scene", "Unlock"],
        ),
    ] {
        if !is_on && !hovered {
            // The others stay in one column.
            if mark == Mark::Hidden && workspace.is_locked(id) {
                rest.cut_right(20.0);
            }
            continue;
        }
        let button = rest.cut_right(20.0).middle(20.0, 20.0);
        let is_own = workspace.marks.is_marked(mark, id);
        let tip = if is_on && !is_own {
            "Because of the object that it is in"
        } else {
            tips[usize::from(is_on)]
        };
        ui.tip(button, tip);
        let over = ui.hovers(button);
        let color = if over { ui.theme.text } else { ui.theme.faint };
        ui.icon(button, icons[usize::from(is_on)], 14.0, color);
        if ui.clicks(button) {
            // Several selected objects go together.
            let several = workspace.selection.contains(&id);
            let ids = if several { workspace.selection.clone() } else { vec![id] };
            workspace.toggle_mark(mark, &ids);
            return true;
        }
    }
    rest.cut_right(4.0);
    false
}

fn rename(workspace: &mut Workspace, ui: &mut Ui, area: Rect, id: u32, name: &str) {
    let field = Id::new(("rename", id));
    if !ui.is_typing() {
        ui.type_in(field, name);
    }
    let area = area.middle(area.width, 22.0);
    if let Some(new) = ui.text_field(field, area, name, "Name") {
        let change = lindworm_document::Change::Rename { object: id, name: new };
        workspace.document.apply("Rename object", [change]);
    }
    if !ui.is_typing() {
        workspace.view.renaming = None;
    }
}

fn target_at(ui: &mut Ui, line: Rect, row: &Row) -> Option<Target> {
    let id = row.scene_id?;
    let y = ui.input.mouse[1];
    if y < line.top || y >= line.bottom() {
        return None;
    }
    let part = (y - line.top) / line.height;
    let accent = ui.accent;
    let edge = |top: f32| Rect { top: top - 1.0, height: 2.0, ..line.inset(8.0, 0.0) };
    Some(if part < 0.25 {
        ui.fill(edge(line.top), accent);
        Target::Before(id)
    } else if part > 0.75 && !row.has_contents {
        ui.fill(edge(line.bottom()), accent);
        Target::After(id)
    } else {
        let border = ui.shape(line.inset(5.0, 0.0), accent.opacity(0.1));
        ui.push(border.rounded(ui.theme.corner).bordered(1.5, accent));
        Target::Inside(id)
    })
}

fn finish_drag(workspace: &mut Workspace, ui: &Ui, target: Target, area: Rect) {
    if ui.input.held || !std::mem::take(&mut workspace.view.tree.is_dragging) {
        return;
    }
    let document = &workspace.document;
    let moved = document.outermost(&workspace.selection);
    let (parent, before) = match target {
        Target::Inside(id) => (Some(id), None),
        Target::Before(id) => (document.parent(id), Some(id)),
        Target::After(id) => (document.parent(id), next_sibling(document, id)),
        Target::End => (None, None),
    };
    let is_inside_itself =
        |outer: &u32| parent.is_some_and(|parent| document.is_inside(parent, *outer));
    if !area.contains(ui.input.mouse) || moved.iter().any(is_inside_itself) {
        return;
    }
    // Next to one of the moved objects is where they already are.
    let before = before.filter(|before| !moved.contains(before));
    let changes = workspace.stage.put_into(document, &moved, parent, before);
    let name = format!("Move {}", workspace.selection_name());
    workspace.document.apply(&name, changes);
}

fn next_sibling(document: &Document, id: u32) -> Option<u32> {
    let mut siblings = document.children(document.parent(id)).map(|object| object.id);
    siblings.find(|other| *other == id)?;
    siblings.next()
}

fn show_menu(workspace: &mut Workspace, ui: &mut Ui, area: Rect, is_running: bool) {
    if is_running {
        return;
    }
    if ui.hovers(area) && ui.input.right_clicked && !ui.is_open(Id::new("object menu")) {
        let [left, top] = ui.input.mouse;
        workspace.view.tree.menu_at = Rect::new(left, top, 0.0, 0.0);
        ui.open(Id::new("object menu"));
    }
    const LIST: [(Action, bool); 14] = [
        (Action::AddComponent, false),
        (Action::AddInside, false),
        (Action::AddEmpty, false),
        (Action::Rename, true),
        (Action::Duplicate, false),
        (Action::Cut, false),
        (Action::Copy, false),
        (Action::Paste, false),
        (Action::Hide, true),
        (Action::Lock, false),
        (Action::MakeScene, true),
        (Action::Unlink, false),
        (Action::ZoomToSelection, true),
        (Action::Delete, true),
    ];
    let anchor = workspace.view.tree.menu_at;
    if let Some(action) = action_menu(workspace, ui, Id::new("object menu"), anchor, &LIST) {
        actions::perform(workspace, ui, action);
    }
}

fn scene_rows(workspace: &Workspace) -> Vec<Row> {
    let mut rows = Vec::new();
    let filter = workspace.view.tree.filter.to_lowercase();
    let objects = &workspace.document.scene().objects;
    if filter.is_empty() {
        let known: HashSet<u32> = objects.iter().map(|object| object.id).collect();
        let mut contents = Contents::new();
        for object in objects {
            let parent = object.parent.filter(|parent| known.contains(parent));
            contents.entry(parent).or_default().push(object);
        }
        add_scene_rows(workspace, &contents, None, 0, &mut rows);
        return rows;
    }
    for object in objects {
        let has_part = |part: &lindworm_world::Part| fits(&part.component, &filter);
        let whole = workspace.document.whole(object);
        if object.name.to_lowercase().contains(&filter) || whole.parts.iter().any(has_part) {
            rows.push(scene_row(workspace, object, 0, false));
        }
    }
    rows
}

/// The objects directly inside of each object, and those on the outside.
type Contents<'a, K, T> = HashMap<Option<K>, Vec<&'a T>>;

fn add_scene_rows(
    workspace: &Workspace,
    contents: &Contents<u32, SceneObject>,
    parent: Option<u32>,
    depth: usize,
    rows: &mut Vec<Row>,
) {
    for object in contents.get(&parent).into_iter().flatten() {
        let has_contents = contents.contains_key(&Some(object.id));
        rows.push(scene_row(workspace, object, depth, has_contents));
        if has_contents && !workspace.view.tree.closed.contains(&object.id.into()) {
            add_scene_rows(workspace, contents, Some(object.id), depth + 1, rows);
        }
    }
}

fn scene_row(workspace: &Workspace, object: &SceneObject, depth: usize, has_contents: bool) -> Row {
    let (icon, has_own_code) = object_icon(workspace, Some(object));
    Row {
        key: object.id.into(),
        scene_id: Some(object.id),
        name: object.name.clone(),
        depth,
        has_contents,
        icon,
        has_own_code,
        from: object.from.clone(),
        is_written: true,
    }
}

fn running_rows(workspace: &Workspace, moment: &Moment) -> Vec<Row> {
    let filter = workspace.view.tree.filter.to_lowercase();
    let mut rows = Vec::new();
    if filter.is_empty() {
        let mut contents = Contents::new();
        for object in &moment.objects {
            contents.entry(object.parent).or_default().push(object);
        }
        add_running_rows(workspace, moment, &contents, None, 0, &mut rows);
    } else {
        for object in &moment.objects {
            if object.name.to_lowercase().contains(&filter) {
                rows.push(running_row(workspace, moment, object, 0, false));
            }
        }
    }
    rows
}

fn add_running_rows(
    workspace: &Workspace,
    moment: &Moment,
    contents: &Contents<u64, ObjectInfo>,
    parent: Option<u64>,
    depth: usize,
    rows: &mut Vec<Row>,
) {
    for object in contents.get(&parent).into_iter().flatten() {
        let has_contents = contents.contains_key(&Some(object.id));
        rows.push(running_row(workspace, moment, object, depth, has_contents));
        if has_contents && !workspace.view.tree.closed.contains(&object.id) {
            add_running_rows(workspace, moment, contents, Some(object.id), depth + 1, rows);
        }
    }
}

fn running_row(
    workspace: &Workspace,
    moment: &Moment,
    object: &ObjectInfo,
    depth: usize,
    has_contents: bool,
) -> Row {
    let written = workspace.written(moment, object).map(|(_, written)| written);
    let (icon, has_own_code) = object_icon(workspace, written);
    Row {
        key: object.id,
        scene_id: workspace.origin(moment, object),
        name: object.name.clone(),
        depth,
        has_contents,
        icon,
        has_own_code,
        from: written.and_then(|written| written.from.clone()),
        is_written: written.is_some(),
    }
}

/// What the object is most of all, and whether the user wrote code for it.
pub fn object_icon(workspace: &Workspace, object: Option<&SceneObject>) -> (Icon, bool) {
    let Some(object) = object else { return (Icon::Box, false) };
    let object = workspace.document.whole(object);
    let has_own_code = object.parts.iter().any(|part| !workspace.is_block(&part.component));
    let is_round = object.part("shape").and_then(|part| part.field("form")) == Some("Round");
    let icon = if object.from.is_some() {
        Icon::Layers
    } else if object.part("camera").is_some() {
        Icon::Camera
    } else if object.part("text").is_some() {
        Icon::Text
    } else if object.part("sprite").is_some() {
        Icon::Image
    } else if is_round {
        Icon::Circle
    } else if object.part("shape").is_some() {
        Icon::Stop
    } else if has_own_code {
        Icon::Braces
    } else {
        Icon::Box
    };
    (icon, has_own_code)
}
