use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use lindworm_document::Document;
use lindworm_link::{Moment, ObjectInfo};
use lindworm_ui::{Icon, Id, Key, ROW, Rect, Style, Tab, Ui};
use lindworm_world::{Part, SceneObject};

use super::{HEADER, action_menu, drawing, focus_on_click};
use crate::actions::{self, Action};
use crate::marks::Mark;
use crate::names::fits;
use crate::scenes::Origins;
use crate::workspace::{Focus, Screen, Workspace};

const INDENT: f32 = 16.0;

#[derive(Default)]
pub struct TreeState {
    filter: String,
    /// The rows whose contents are hidden. The scene and the running game number
    /// their objects apart, so each row says whether it is of the running game.
    closed: HashSet<(bool, u64)>,
    /// Whether the pressed mouse button moves the selected objects.
    is_dragging: bool,
    menu_at: Rect,
    /// The row that the arrow keys start from.
    current: Option<u64>,
    /// The rows of the scene as they were made last.
    listed: Option<Listed>,
    /// The other end of a range that is selected with Shift.
    anchor: Option<u64>,
    /// What was selected when the tree was drawn the last time.
    seen: Vec<u32>,
    /// Whether it showed the running game then.
    showed_running: bool,
    /// Scroll to the current row when the tree is drawn next.
    must_show: bool,
    /// Whether a scene is being dragged out of the list of files.
    pub incoming: bool,
    /// Where it would go: into an object, or to the end of the list.
    pub dropped_on: Option<Option<u32>>,
    /// The object whose row the mouse is on, which the scene shows.
    pub pointed_at: Option<u32>,
}

/// The rows of the list, which stay as they are while none of what they are made of changes.
/// With many objects, to make them in every frame takes long.
struct Listed {
    made: Made,
    rows: Rc<Vec<Row>>,
}

/// What the rows are made of.
#[derive(PartialEq)]
struct Made {
    /// Of the document, and the name of the scene.
    scene: (u64, String),
    /// A fingerprint of which rows are closed, to avoid cloning the set every frame.
    closed: u64,
    search: String,
    /// How many objects the scene has.
    objects: usize,
    /// Of the running game, if the rows are about that.
    running: Option<Running>,
}

/// A fingerprint of a set of closed rows, for cheap comparison.
fn fingerprint(closed: &HashSet<(bool, u64)>) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut entries: Vec<_> = closed.iter().collect();
    entries.sort();
    entries.hash(&mut hasher);
    hasher.finish()
}

/// The objects of a running game.
struct Running {
    level: Option<u64>,
    objects: Arc<Vec<ObjectInfo>>,
}

impl PartialEq for Running {
    /// Whether the rows are the same. That an object is far away does not show in them.
    fn eq(&self, other: &Running) -> bool {
        let shown = |one: &ObjectInfo, two: &ObjectInfo| {
            (one.id, one.scene_id, one.part_of, one.parent, &one.name)
                == (two.id, two.scene_id, two.part_of, two.parent, &two.name)
        };
        let are_alike = || {
            self.objects.len() == other.objects.len()
                && self.objects.iter().zip(other.objects.iter()).all(|(one, two)| shown(one, two))
        };
        self.level == other.level && (Arc::ptr_eq(&self.objects, &other.objects) || are_alike())
    }
}

impl Made {
    /// Whether only the document differs, and not which scene, or what is looked for.
    fn is_but_for_edits(&self, other: &Made) -> bool {
        (&self.scene.1, &self.closed, &self.search, self.objects, &self.running)
            == (&other.scene.1, &other.closed, &other.search, other.objects, &other.running)
    }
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
    follow_selection(workspace, is_running);
    workspace.view.tree.pointed_at = None;

    let mut top = area.cut_top(37.0).inset(8.0, 0.0);
    top.top += 6.0;
    top.height = 26.0;
    let mut filter = std::mem::take(&mut workspace.view.tree.filter);
    ui.live_field(filter_field(), top, &mut filter, "Find by name or component");
    if ui.input.escape && ui.is_typing_in(filter_field()) {
        filter.clear();
        ui.finish_typing();
    }
    workspace.view.tree.filter = filter;

    let takes_scenes = workspace.view.tree.incoming && !is_running && area.contains(ui.input.mouse);
    workspace.view.tree.dropped_on = takes_scenes.then_some(None);
    let rows = listed_rows(workspace, is_running);
    if rows.is_empty() {
        show_empty(workspace, ui, area, is_running);
        // The menu adds the first object.
        return show_menu(workspace, ui, area, is_running);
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
        let mut rest = content;
        for (place, row) in rows.iter().enumerate() {
            let line = rest.cut_top(ROW);
            // A long list is mostly out of sight, where nothing of a row can be seen
            // or clicked.
            let is_seen = line.bottom() >= area.top && line.top <= area.bottom();
            if !is_seen && !is_held(workspace, ui, row) {
                continue;
            }
            show_row(workspace, ui, line, &rows, place, is_running);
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

/// Follows the mouse that was pressed on a row.
fn row_drag(id: u32) -> Id {
    Id::new(("row", id))
}

/// Whether a row has something to do although it is scrolled out of sight: its name
/// is being typed, or the mouse button that was pressed on it is not done with.
fn is_held(workspace: &Workspace, ui: &Ui, row: &Row) -> bool {
    let Some(id) = row.scene_id else { return false };
    workspace.view.renaming == Some(id) || ui.is_dragging(row_drag(id))
}

/// Shows an object that was selected somewhere else, even in a closed one.
fn follow_selection(workspace: &mut Workspace, is_running: bool) {
    let state = &mut workspace.view.tree;
    if state.showed_running != is_running {
        state.showed_running = is_running;
        (state.current, state.anchor) = (None, None);
    } else if state.seen == workspace.selection {
        return;
    }
    state.seen.clone_from(&workspace.selection);
    let moment = workspace.run.moment().filter(|_| is_running);
    let Some((row, around)) = selected_row(workspace, moment) else { return };
    let state = &mut workspace.view.tree;
    for outer in around {
        state.closed.remove(&(is_running, outer));
    }
    (state.current, state.anchor) = (Some(row), Some(row));
    state.must_show = true;
}

/// The row of what was selected last, and the rows around it. Nothing if the
/// current row is about that object already. `moment` is what the list shows while
/// a game runs.
fn selected_row(workspace: &Workspace, moment: Option<&Moment>) -> Option<(u64, Vec<u64>)> {
    let last = *workspace.selection.last()?;
    let find = |key| moment?.objects.iter().find(|object| object.id == key);
    // Several objects of a running game can come from one of the scene.
    let origin = |key: u64| match moment {
        Some(moment) => workspace.origin(moment, find(key)?),
        None => u32::try_from(key).ok(),
    };
    if workspace.view.tree.current.and_then(origin) == Some(last) {
        return None;
    }
    let row = match moment {
        Some(moment) => {
            let origins = Origins::new(&workspace.document, moment);
            let is_it = |object: &&ObjectInfo| origins.origin(object) == Some(last);
            moment.objects.iter().find(is_it)?.id
        }
        None => last.into(),
    };
    let parent = |key: u64| match moment {
        Some(_) => find(key)?.parent,
        None => workspace.document.parent(u32::try_from(key).ok()?).map(u64::from),
    };
    // A damaged file could have objects inside of each other.
    let objects = &workspace.document.scene().objects;
    let most = moment.map_or(objects.len(), |moment| moment.objects.len());
    let around = std::iter::successors(parent(row), |key| parent(*key)).take(most);
    Some((row, around.collect()))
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
    let is_closed = workspace.view.tree.closed.contains(&(is_running, row.key));
    if ui.input.key(Key::Up) {
        choose(workspace, ui, rows, place.saturating_sub(1), is_running);
    } else if ui.input.key(Key::Down) {
        choose(workspace, ui, rows, (place + 1).min(rows.len() - 1), is_running);
    } else if ui.input.key(Key::Left) {
        if row.has_contents && !is_closed {
            workspace.view.tree.closed.insert((is_running, row.key));
        } else if let Some(outer) = rows[..place].iter().rposition(|other| other.depth < row.depth)
        {
            choose(workspace, ui, rows, outer, is_running);
        }
    } else if ui.input.key(Key::Right) && row.has_contents {
        // It opens first, and then goes to what is inside.
        if is_closed {
            workspace.view.tree.closed.remove(&(is_running, row.key));
        } else {
            choose(workspace, ui, rows, place + 1, is_running);
        }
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

fn show_empty(workspace: &mut Workspace, ui: &mut Ui, area: Rect, is_running: bool) {
    let mut lines = area.inset(16.0, 14.0);
    let text = if !searched(workspace).is_empty() {
        "No object fits."
    } else if is_running {
        "There are no objects in the game now."
    } else {
        "Nothing here yet. Draw a shape in the scene, or press + for an empty object."
    };
    ui.paragraph(&mut lines, text, Style::Body, ui.theme.faint);
}

fn show_row(
    workspace: &mut Workspace,
    ui: &mut Ui,
    line: Rect,
    rows: &[Row],
    place: usize,
    is_running: bool,
) {
    let row = &rows[place];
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
    if ui.hovers(line) && !is_running {
        workspace.view.tree.pointed_at = row.scene_id;
    }
    let Some(arrow) = draw_row(workspace, ui, line, row, is_running) else { return };
    use_row(workspace, ui, [line, arrow], rows, place, is_selected, is_running);
}

/// Draws what is in a row. Returns the place of its arrow, or nothing if the
/// mouse is not for the row in this frame.
fn draw_row(
    workspace: &mut Workspace,
    ui: &mut Ui,
    line: Rect,
    row: &Row,
    is_running: bool,
) -> Option<Rect> {
    let mut inside = line.inset(8.0, 0.0);
    inside.cut_left(row.depth as f32 * INDENT);
    let arrow = inside.cut_left(16.0);
    let is_closed = workspace.view.tree.closed.contains(&(is_running, row.key));
    if row.has_contents {
        let icon = if is_closed { Icon::ChevronRight } else { Icon::ChevronDown };
        ui.icon(arrow, icon, 13.0, ui.theme.muted);
    }
    let color = if row.has_own_code { ui.accent } else { ui.theme.muted };
    inside.cut_left(2.0);
    ui.icon(inside.cut_left(16.0), row.icon, 15.0, color);
    inside.cut_left(7.0);
    if let Some(id) = row.scene_id.filter(|id| workspace.view.renaming == Some(*id)) {
        rename(workspace, ui, inside, id, &row.name);
        return None;
    }
    if !is_running && let Some(id) = row.scene_id {
        let is_off = workspace.stage.is_hidden(id);
        if show_marks(workspace, ui, line, &mut inside, id) {
            return None;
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
    Some(arrow)
}

/// Does what the mouse asks of a row.
fn use_row(
    workspace: &mut Workspace,
    ui: &mut Ui,
    [line, arrow]: [Rect; 2],
    rows: &[Row],
    place: usize,
    is_selected: bool,
    is_running: bool,
) {
    let row = &rows[place];
    if row.has_contents && ui.clicks(arrow) {
        if !workspace.view.tree.closed.remove(&(is_running, row.key)) {
            workspace.view.tree.closed.insert((is_running, row.key));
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
            choose(workspace, ui, rows, place, false);
            return;
        } else if !is_selected {
            workspace.select(Some(id));
        }
        if ui.input.double_clicked {
            workspace.view.renaming = Some(id);
        }
    }
    if ui.drags(row_drag(id), line) {
        workspace.view.tree.is_dragging |= went_far(ui);
        // Only now it is clear that the other selected objects were not meant.
        if !ui.input.held && !workspace.view.tree.is_dragging && !ui.input.command {
            workspace.select(Some(id));
            let bounds = workspace.stage.bounds(id);
            workspace.view.scene.bring_into_view(&bounds);
        }
    }
    if ui.hovers(line) && ui.input.right_clicked {
        if !is_selected {
            workspace.select(Some(id));
        }
        workspace.view.tree.menu_at = ui.open_at_mouse(Id::new("object menu"));
    }
}

/// Whether the pressed mouse moved far enough to drag something, and not only to
/// click it.
pub fn went_far(ui: &Ui) -> bool {
    let [x, y] = ui.drag_distance();
    x.hypot(y) > 5.0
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
    if area.contains(ui.input.mouse) {
        drop_selected(workspace, target);
    }
}

/// Moves the selected objects to where they were dropped.
fn drop_selected(workspace: &mut Workspace, target: Target) {
    let document = &workspace.document;
    let moved = document.outermost(&workspace.selection);
    let Some((parent, before)) = place_of_drop(document, &moved, target) else { return };
    let changes = workspace.stage.put_into(document, &moved, parent, before);
    let name = format!("Move {}", workspace.selection_name());
    workspace.document.apply(&name, changes);
}

/// The object that dropped objects go into, and the one that they come before.
/// Nothing if the tree would stay as it is, or an object would be inside itself.
fn place_of_drop(
    document: &Document,
    moved: &[u32],
    target: Target,
) -> Option<(Option<u32>, Option<u32>)> {
    let (parent, first) = match target {
        Target::Inside(id) => (Some(id), None),
        Target::Before(id) => (document.parent(id), Some(id)),
        Target::After(id) => (document.parent(id), next_sibling(document, id)),
        Target::End => (None, None),
    };
    let is_around = |outer: &u32| parent.is_some_and(|parent| document.is_inside(parent, *outer));
    let is_moved: HashSet<u32> = moved.iter().copied().collect();
    if moved.iter().any(is_around) {
        return None;
    }
    let siblings: Vec<u32> = document.children(parent).map(|object| object.id).collect();
    let stays = |id: &&u32| !is_moved.contains(id);
    // Next to a moved object means before the next one that stays.
    let from_target = siblings.iter().skip_while(|id| Some(**id) != first);
    let before = from_target.copied().find(|id| stays(&id));
    let mut after: Vec<u32> = siblings.iter().filter(stays).copied().collect();
    let place = after.iter().position(|id| Some(*id) == before).unwrap_or(after.len());
    after.splice(place..place, moved.iter().copied());
    (after != siblings).then_some((parent, before))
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
        workspace.view.tree.menu_at = ui.open_at_mouse(Id::new("object menu"));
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

/// What the list is searched for. Spaces around it are not meant.
fn searched(workspace: &Workspace) -> String {
    workspace.view.tree.filter.trim().to_lowercase()
}

fn listed_rows(workspace: &mut Workspace, is_running: bool) -> Rc<Vec<Row>> {
    let document = &workspace.document;
    let moment = workspace.run.moment().filter(|_| is_running);
    let made = Made {
        scene: (document.revision(), document.name().to_owned()),
        closed: fingerprint(&workspace.view.tree.closed),
        search: searched(workspace),
        objects: document.scene().objects.len(),
        running: moment
            .map(|moment| Running { level: moment.level, objects: moment.objects.clone() }),
    };
    if let Some(listed) = workspace.view.tree.listed.as_mut() {
        if listed.made == made {
            // The game may have sent the same objects anew.
            listed.made = made;
            return listed.rows.clone();
        }
        // While something is dragged in the scene, only its place changes, which no row
        // shows.
        if workspace.is_mouse_held && listed.made.is_but_for_edits(&made) {
            return listed.rows.clone();
        }
    }
    let rows = Rc::new(match moment {
        Some(moment) => running_rows(workspace, moment),
        None => scene_rows(workspace),
    });
    workspace.view.tree.listed = Some(Listed { made, rows: rows.clone() });
    rows
}

fn scene_rows(workspace: &Workspace) -> Vec<Row> {
    let objects = &workspace.document.scene().objects;
    let filter = searched(workspace);
    if filter.is_empty() {
        let keys: Vec<_> = objects
            .iter()
            .map(|object| (u64::from(object.id), object.parent.map(u64::from)))
            .collect();
        let is_closed = |key| workspace.view.tree.closed.contains(&(false, key));
        let row = |(place, depth, has_contents): (usize, usize, bool)| {
            scene_row(workspace, &objects[place], depth, has_contents)
        };
        return nest(&keys, is_closed).into_iter().map(row).collect();
    }
    let found =
        objects.iter().filter(|object| is_found(workspace, &object.name, Some(object), &filter));
    found.map(|object| scene_row(workspace, object, 0, false)).collect()
}

/// Whether a search means an object. `written` is what it is in a scene.
fn is_found(
    workspace: &Workspace,
    name: &str,
    written: Option<&SceneObject>,
    filter: &str,
) -> bool {
    // A `-` or `_` alone would fit every component.
    let fits_part =
        |part: &Part| filter.contains(char::is_alphanumeric) && fits(&part.component, filter);
    name.to_lowercase().contains(filter)
        || written
            .is_some_and(|object| workspace.document.whole(object).parts.iter().any(fits_part))
}

/// The order of a tree: the places of the objects in the list, how deep each one
/// is and whether it has contents. `keys` are each object and what it is inside
/// of. What is inside of a missing object is on the outside.
fn nest(keys: &[(u64, Option<u64>)], is_closed: impl Fn(u64) -> bool) -> Vec<(usize, usize, bool)> {
    let known: HashSet<u64> = keys.iter().map(|(key, _)| *key).collect();
    let mut contents: HashMap<Option<u64>, Vec<usize>> = HashMap::new();
    for (place, (_, parent)) in keys.iter().enumerate() {
        let parent = parent.filter(|parent| known.contains(parent));
        contents.entry(parent).or_default().push(place);
    }
    // Find all places reachable from the root, ignoring whether rows are closed.
    // What is not reachable is in a cycle and would silently vanish.
    let mut reachable = vec![false; keys.len()];
    let mut stack: Vec<usize> = contents.get(&None).into_iter().flatten().copied().collect();
    while let Some(place) = stack.pop() {
        if reachable[place] {
            continue;
        }
        reachable[place] = true;
        let key = keys[place].0;
        if let Some(inside) = contents.get(&Some(key)) {
            stack.extend(inside.iter().copied());
        }
    }
    // What comes next is at the end.
    let mut next = Vec::new();
    let outermost = contents.get(&None).into_iter().flatten();
    next.extend(outermost.rev().map(|place| (*place, 0)));
    let mut found = Vec::new();
    while let Some((place, depth)) = next.pop() {
        let key = keys[place].0;
        let inside = contents.get(&Some(key));
        found.push((place, depth, inside.is_some()));
        if let Some(inside) = inside.filter(|_| !is_closed(key)) {
            next.extend(inside.iter().rev().map(|place| (*place, depth + 1)));
        }
    }
    // Objects in cycles are not reached from the root. They are shown at the end,
    // so that they do not silently vanish.
    for (place, _) in keys.iter().enumerate() {
        if !reachable[place] {
            let key = keys[place].0;
            let inside = contents.get(&Some(key));
            found.push((place, 0, inside.is_some()));
        }
    }
    found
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
    let filter = searched(workspace);
    let origins = Origins::new(&workspace.document, moment);
    if filter.is_empty() {
        let keys: Vec<_> = moment.objects.iter().map(|object| (object.id, object.parent)).collect();
        let is_closed = |key| workspace.view.tree.closed.contains(&(true, key));
        let row = |(place, depth, has_contents): (usize, usize, bool)| {
            running_row(workspace, &origins, &moment.objects[place], depth, has_contents)
        };
        return nest(&keys, is_closed).into_iter().map(row).collect();
    }
    let is_it = |object: &&ObjectInfo| {
        let written = origins.written(object).map(|(_, written)| written);
        is_found(workspace, &object.name, written, &filter)
    };
    let found = moment.objects.iter().filter(is_it);
    found.map(|object| running_row(workspace, &origins, object, 0, false)).collect()
}

fn running_row(
    workspace: &Workspace,
    origins: &Origins,
    object: &ObjectInfo,
    depth: usize,
    has_contents: bool,
) -> Row {
    let written = origins.written(object).map(|(_, written)| written);
    let (icon, has_own_code) = object_icon(workspace, written);
    Row {
        key: object.id,
        scene_id: origins.origin(object),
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
    let form = drawing::form_of(&object);
    let icon = if object.from.is_some() {
        Icon::Layers
    } else if object.part("camera").is_some() {
        Icon::Camera
    } else if object.part("text").is_some() {
        Icon::Text
    } else if object.part("sprite").is_some() {
        Icon::Image
    } else if object.part("tiles").is_some() {
        Icon::Tiles
    } else if let Some(form) = form {
        drawing::icon_of(form)
    } else if object.part("line").is_some() {
        Icon::Line
    } else if object.part("backdrop").is_some() {
        Icon::Backdrop
    } else if object.part("particles").is_some() {
        Icon::Sparkles
    } else if object.part("sound").is_some() {
        Icon::Volume
    } else if has_own_code {
        Icon::Braces
    } else {
        Icon::Box
    };
    (icon, has_own_code)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use lindworm_document::Change;

    use super::*;
    use crate::project::{Builder, Folder};

    const PANEL: Rect = Rect::new(0.0, 0.0, 300.0, 300.0);

    /// A project with four objects next to each other, saved.
    fn four(name: &str) -> (Workspace, [u32; 4]) {
        let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
        Folder::create(&root, "Tree").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let ids =
            ["A", "B", "C", "D"].map(|name| workspace.add_object(name, None, [0.0; 2], Vec::new()));
        workspace.save();
        (workspace, ids)
    }

    /// The names of the four in the order of the scene.
    fn order(workspace: &Workspace, ids: &[u32]) -> String {
        let objects = workspace.document.scene().objects.iter();
        let four = objects.filter(|object| ids.contains(&object.id));
        four.map(|object| object.name.as_str()).collect()
    }

    #[test]
    fn dropping_objects_onto_their_own_place_changes_nothing() {
        use Target::{After, Before};
        let (mut workspace, ids) = four("own-place");
        let [a, b, c, _] = ids;
        let revision = workspace.document.revision();
        let cases: [(&[u32], &[Target]); 3] = [
            (&[b], &[Before(b), After(b), After(a), Before(c)]),
            (&[b, c], &[Before(b), Before(c), After(c), After(a)]),
            (&[a], &[Before(a), Before(b)]),
        ];
        for (selection, targets) in cases {
            for target in targets {
                workspace.selection = selection.to_vec();
                drop_selected(&mut workspace, *target);
                assert_eq!(order(&workspace, &ids), "ABCD");
            }
        }
        assert_eq!(workspace.document.revision(), revision, "nothing to undo");
        assert!(workspace.is_saved());
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    #[test]
    fn a_circle_of_parents_does_not_hang() {
        let (mut workspace, [a, b, ..]) = four("circle");
        let inside = |object, parent| Change::Move { object, parent: Some(parent), place: 0 };
        workspace.document.apply("Make a circle", [inside(a, b), inside(b, a)]);
        workspace.selection = vec![a];
        follow_selection(&mut workspace, false);
        assert_eq!(workspace.view.tree.current, Some(a.into()));
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    #[test]
    fn the_rows_of_a_running_game_keep_their_own_numbers() {
        let (mut workspace, [a, b, ..]) = four("running-rows");
        let object = |id, scene_id, parent| ObjectInfo {
            id,
            scene_id,
            part_of: None,
            name: String::new(),
            parent,
            far_away: false,
        };
        let objects = vec![
            object(100, Some(a), None),
            object(101, Some(b), Some(100)),
            object(102, None, None),
        ];
        let moment = Moment { objects: Arc::new(objects), ..Moment::default() };
        workspace.selection = vec![b];
        assert_eq!(selected_row(&workspace, Some(&moment)), Some((101, vec![100])));
        // After a click on it, the arrow keys go on from there.
        workspace.view.tree.current = Some(101);
        assert_eq!(selected_row(&workspace, Some(&moment)), None);
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    #[test]
    fn the_rows_of_a_running_game_are_only_made_anew_for_what_they_show() {
        let (mut workspace, [a, ..]) = four("running-kept");
        let moment = |name: &str, far_away| {
            let (id, scene_id, part_of, parent) = (100, Some(a), None, None);
            let name = name.to_owned();
            let object = ObjectInfo { id, scene_id, part_of, name, parent, far_away };
            Moment { objects: Arc::new(vec![object]), ..Moment::default() }
        };
        workspace.run.show_moment(moment("A", false));
        let first = listed_rows(&mut workspace, true);
        // Another list with the same in it, but for an object that is far away now.
        workspace.run.show_moment(moment("A", true));
        assert!(Rc::ptr_eq(&first, &listed_rows(&mut workspace, true)));
        workspace.run.show_moment(moment("Renamed", true));
        assert_eq!(listed_rows(&mut workspace, true)[0].name, "Renamed");
        // The list of the scene is another one.
        assert_eq!(listed_rows(&mut workspace, false).len(), 4);
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    #[test]
    fn a_search_for_nothing_but_spaces_shows_the_tree() {
        let (mut workspace, [a, b, ..]) = four("spaces");
        let inside = Change::Move { object: b, parent: Some(a), place: 1 };
        workspace.document.apply("Put inside", [inside]);
        let depths = |workspace: &Workspace| {
            scene_rows(workspace).iter().map(|row| row.depth).sum::<usize>()
        };
        for (filter, depth) in [(" ", 1), ("-", 0), (" b ", 0)] {
            workspace.view.tree.filter = filter.to_owned();
            assert_eq!(depths(&workspace), depth, "{filter:?}");
        }
        workspace.view.tree.filter = "-".to_owned();
        assert!(scene_rows(&workspace).is_empty(), "no name has one");
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    #[test]
    fn a_running_object_is_found_by_the_components_that_it_has_in_the_scene() {
        let (mut workspace, [a, b, ..]) = four("running-search");
        workspace.selection = vec![b];
        workspace.add_component("shape");
        let object = |id, scene_id| ObjectInfo {
            id,
            scene_id: Some(scene_id),
            part_of: None,
            name: String::new(),
            parent: None,
            far_away: false,
        };
        let objects = vec![object(100, a), object(101, b)];
        let moment = Moment { objects: Arc::new(objects), ..Moment::default() };
        workspace.view.tree.filter = "shape".to_owned();
        let keys: Vec<u64> = running_rows(&workspace, &moment).iter().map(|row| row.key).collect();
        assert_eq!(keys, [101]);
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    /// One frame of the tree, in a panel that only a few rows fit into.
    fn frame(workspace: &mut Workspace, ui: &mut Ui, input: impl FnOnce(&mut lindworm_ui::Input)) {
        let screen = lindworm_app::Screen { size: [300.0, 300.0], scale: 1.0 };
        ui.begin(&Default::default(), screen, Default::default());
        input(&mut ui.input);
        show(workspace, ui, PANEL);
        ui.end();
    }

    #[test]
    fn rows_that_are_scrolled_out_of_sight_still_work() {
        let (mut workspace, [a, b, ..]) = four("out-of-sight");
        for _ in 0..100 {
            workspace.add_object("More", None, [0.0; 2], Vec::new());
        }
        let last = *workspace.selection.last().unwrap();
        let mut ui = Ui::new(lindworm_ui::Theme::default());
        let list = Id::new(("tree", false));
        workspace.focus = Focus::Tree;

        // It goes to what was selected, and walks on from there.
        frame(&mut workspace, &mut ui, |_| {});
        let end = ui.scrolled(list);
        assert!(end > 100.0 * ROW - PANEL.height, "{end}");
        workspace.select(Some(a));
        frame(&mut workspace, &mut ui, |_| {});
        assert_eq!(ui.scrolled(list), 0.0);
        ui.scroll_to(list, 100.0, end, 100.0);
        frame(&mut workspace, &mut ui, |input| input.keys = vec![Key::Down]);
        assert_eq!(workspace.selection, [b]);
        assert!(ui.scrolled(list) <= ROW, "{}", ui.scrolled(list));

        // A name is typed on while its row is away.
        workspace.view.renaming = Some(a);
        frame(&mut workspace, &mut ui, |_| {});
        ui.scroll_to(list, 100.0, end, 100.0);
        frame(&mut workspace, &mut ui, |_| {});
        frame(&mut workspace, &mut ui, |input| input.text = "Far".to_owned());
        frame(&mut workspace, &mut ui, |input| input.keys = vec![Key::Enter]);
        frame(&mut workspace, &mut ui, |_| {});
        assert_eq!(workspace.document.scene().get(a).unwrap().name, "Far");
        assert_eq!(workspace.view.renaming, None);

        // The row that the mouse was pressed on moves away, and the drag goes on.
        workspace.select(Some(last));
        frame(&mut workspace, &mut ui, |_| {});
        ui.scroll_to(list, 100.0, 0.0, ROW);
        frame(&mut workspace, &mut ui, |_| {});
        let first_row = [150.0, HEADER + 37.0 + ROW / 2.0];
        frame(&mut workspace, &mut ui, |input| {
            (input.mouse, input.clicked, input.held) = (first_row, true, true);
        });
        assert_eq!(workspace.selection, [a]);
        ui.scroll_to(list, 100.0, end, 100.0);
        let below = [150.0, PANEL.height - 3.0];
        frame(&mut workspace, &mut ui, |input| (input.mouse, input.held) = (below, true));
        assert!(workspace.view.tree.is_dragging);
        frame(&mut workspace, &mut ui, |input| input.mouse = below);
        assert!(!workspace.view.tree.is_dragging);
        let objects = &workspace.document.scene().objects;
        let place = objects.iter().position(|object| object.id == a).unwrap();
        assert!(place > 90, "{place}");
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }

    #[test]
    fn contents_follow_what_they_are_in_unless_that_is_closed() {
        let keys = [(1, Some(3)), (2, None), (3, None), (4, Some(9)), (5, Some(3))];
        let all = [(1, 0, false), (2, 0, true), (0, 1, false), (4, 1, false), (3, 0, false)];
        assert_eq!(nest(&keys, |_| false), all);
        assert_eq!(nest(&keys, |_| true), [(1, 0, false), (2, 0, true), (3, 0, false)]);
    }

    #[test]
    fn a_drop_next_to_moved_objects_takes_the_next_one_that_stays() {
        use Target::{After, Before};
        let (mut workspace, ids) = four("next-to");
        let [a, b, c, d] = ids;
        for (selection, target, expected) in [
            (vec![a, c], Before(a), "ACBD"),
            (vec![a, c], After(a), "ACBD"),
            (vec![b, d], Before(a), "BDAC"),
            (vec![a], After(c), "BCAD"),
            (vec![a], Target::End, "BCDA"),
        ] {
            workspace.selection = selection;
            drop_selected(&mut workspace, target);
            assert_eq!(order(&workspace, &ids), expected);
            workspace.undo();
        }
        fs::remove_dir_all(workspace.folder.root()).unwrap();
    }
}
