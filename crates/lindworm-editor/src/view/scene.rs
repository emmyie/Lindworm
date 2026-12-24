use std::collections::HashMap;

use lindworm_app::CursorIcon;
use lindworm_draw::{Canvas, Color, Shape};
use lindworm_ui::{Icon, Id, Key, Rect, Style, Tab, TabClick, Ui};
use lindworm_world::SceneObject;

use super::tree::{is_round, object_icon};
use super::{HEADER, action_button, action_menu, focus_on_click, inspector, paint, painting};
use crate::actions::{self, Action, ActionInfo, part};
use crate::stage::{Bounds, Sized, decimal, snap, vector};
use crate::workspace::{Focus, Screen, Tool, Workspace};

/// Points per unit that the zoom calls 100 %. An empty scene is shown so; others
/// are fitted into the view.
const NORMAL_ZOOM: f32 = 40.0;
const ZOOMS: [f32; 2] = [2.0, 2000.0];
/// The distance of the handles from the object, and their size, in points.
const HANDLE_GAP: f32 = 5.0;
const HANDLE: f32 = 4.0;
const TURN_HANDLE: f32 = 24.0;
/// How far away a click still counts, in points.
const REACH: f32 = 7.0;
/// Whatever is larger on the screen is a background, and leaves the mouse to marks.
const BACKGROUND: f32 = 160.0;

pub struct SceneView {
    /// The camera and the zoom of the scenes that are not shown right now.
    others: HashMap<String, ([f32; 2], f32)>,
    /// The middle of the view in the world.
    camera: [f32; 2],
    /// Points per unit.
    zoom: f32,
    gesture: Option<Gesture>,
    /// Where the middle button went down in the window, and the camera then.
    pan: Option<([f32; 2], [f32; 2])>,
    /// Where the mouse is in the world, if it is over the scene.
    pub mouse: Option<[f32; 2]>,
    /// The part of the window that shows the scene.
    pub area: Rect,
    /// Where the menu was opened, in the window and in the world.
    menu: Option<(Rect, [f32; 2])>,
}

/// What the pressed mouse button does.
enum Gesture {
    Move {
        /// Every moved object with its place at the beginning.
        objects: Vec<(u32, [f32; 2])>,
        from: [f32; 2],
        has_moved: bool,
        /// Leaves the objects where they are, and moves copies of them.
        copies: bool,
        /// Deselected at the end if nothing was moved.
        clicked_again: Option<u32>,
    },
    Resize {
        object: u32,
        start: Bounds,
        side: [f32; 2],
        /// From the mouse to the exact corner.
        offset: [f32; 2],
    },
    Turn {
        object: u32,
        start: Bounds,
        from: f32,
    },
    /// Moves the point where a hinge holds the object.
    Hinge {
        object: u32,
    },
    Draw {
        from: [f32; 2],
    },
    /// Selects everything in a box, next to what was selected before.
    Collect {
        from: [f32; 2],
        before: Vec<u32>,
    },
}

impl Default for SceneView {
    fn default() -> SceneView {
        SceneView {
            others: HashMap::new(),
            camera: [0.0; 2],
            zoom: NORMAL_ZOOM,
            gesture: None,
            pan: None,
            mouse: None,
            area: Rect::default(),
            menu: None,
        }
    }
}

impl SceneView {
    /// Looks at another scene as it was left. Returns whether it was open before.
    pub fn change(&mut self, old: &str, new: &str) -> bool {
        self.others.insert(old.to_owned(), (self.camera, self.zoom));
        (self.gesture, self.pan, self.menu) = (None, None, None);
        let left = self.others.remove(new);
        (self.camera, self.zoom) = left.unwrap_or((self.camera, self.zoom));
        left.is_some()
    }

    pub fn middle(&self, snapped: bool) -> [f32; 2] {
        if snapped { self.camera.map(|value| snap(value, self.grid_step())) } else { self.camera }
    }

    pub fn menu_place(&self) -> Option<[f32; 2]> {
        self.menu.map(|(_, at)| at)
    }

    /// The finest grid that is still easy to see.
    fn grid_step(&self) -> f32 {
        let steps = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];
        steps.into_iter().find(|step| step * self.zoom >= 12.0).unwrap_or(100.0)
    }

    pub fn to_world(&self, area: Rect, point: [f32; 2]) -> [f32; 2] {
        let [x, y] = area.center();
        [self.camera[0] + (point[0] - x) / self.zoom, self.camera[1] - (point[1] - y) / self.zoom]
    }

    fn to_window(&self, area: Rect, point: [f32; 2]) -> [f32; 2] {
        let [x, y] = area.center();
        [x + (point[0] - self.camera[0]) * self.zoom, y - (point[1] - self.camera[1]) * self.zoom]
    }

    /// Makes everything in these boxes fit into the view.
    fn show_all(&mut self, area: Rect, boxes: &[Bounds]) {
        let corners = || boxes.iter().flat_map(Bounds::corners);
        let least = |axis: usize| corners().map(|at| at[axis]).fold(f32::MAX, f32::min);
        let most = |axis: usize| corners().map(|at| at[axis]).fold(f32::MIN, f32::max);
        if boxes.is_empty() {
            (self.camera, self.zoom) = ([0.0; 2], NORMAL_ZOOM);
            return;
        }
        self.camera = [0, 1].map(|axis| (least(axis) + most(axis)) / 2.0);
        let size = [0, 1].map(|axis| (most(axis) - least(axis)).max(1.0));
        let fits = (area.width / size[0]).min(area.height / size[1]) * 0.8;
        self.zoom = fits.clamp(ZOOMS[0], NORMAL_ZOOM * 3.0);
    }
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    show_tabs(workspace, ui, area.cut_top(HEADER));

    if let Some(wanted) = workspace.view.zoom_to.take() {
        let objects = workspace.document.scene().objects.iter().map(|object| object.id);
        let wanted = objects.filter(|id| wanted.is_empty() || wanted.contains(id));
        let boxes: Vec<Bounds> = wanted.map(|id| workspace.stage.bounds(id)).collect();
        workspace.view.scene.show_all(area, &boxes);
    }
    let tools = Rect::new(area.left + 10.0, area.top + 10.0, 259.5, 36.0);
    let zoom = Rect::new(area.right() - 112.0, area.top + 10.0, 102.0, 36.0);
    let mouse = ui.input.mouse;
    let is_free = !tools.contains(mouse) && !zoom.contains(mouse);
    if is_free {
        focus_on_click(workspace, ui, area, Focus::Panels);
    }
    move_view(workspace, ui, area);
    if workspace.tool == Tool::Paint && painting::map(workspace).is_none() {
        workspace.tool = Tool::Select;
    }
    workspace.view.scene.area = area;
    let at = workspace.view.scene.to_world(area, mouse);
    let is_over = ui.hovers(area) && is_free;
    workspace.view.scene.mouse = is_over.then_some(at);
    if workspace.tool == Tool::Paint {
        painting::use_mouse(workspace, ui, if is_free { area } else { Rect::default() }, at);
    } else if is_free || workspace.view.scene.gesture.is_some() {
        use_mouse(workspace, ui, area, at);
    }
    if workspace.screen == Screen::Scene && workspace.focus == Focus::Panels && !ui.is_typing() {
        nudge(workspace, ui);
    }

    let canvas = draw(workspace, ui, area, at, is_over);
    ui.embed(area, canvas);
    ui.clipped(area, |ui| show_markers(workspace, ui, area));
    if workspace.document.scene().objects.is_empty() && workspace.view.scene.gesture.is_none() {
        show_first_steps(workspace, ui, area);
    }
    show_tools(workspace, ui, tools);
    show_zoom(workspace, ui, zoom);
    if is_over && ui.input.right_clicked && workspace.tool != Tool::Paint {
        open_menu(workspace, ui, at);
    }
    show_menu(workspace, ui);
}

fn show_tabs(workspace: &mut Workspace, ui: &mut Ui, mut header: Rect) {
    let scene = |name: &String| (name.clone(), !workspace.is_scene_saved(name));
    let scenes: Vec<(String, bool)> = workspace.open_scenes.iter().map(scene).collect();
    let mut tabs = Vec::new();
    for (name, is_changed) in &scenes {
        let icon = Some(Icon::Layers);
        tabs.push(Tab { icon, is_changed: *is_changed, ..Tab::new(name) });
    }
    let mut buttons = header.cut_right(68.0);
    ui.fill(buttons, ui.theme.bar);
    let current = scenes.iter().position(|(name, _)| name == workspace.document.name());
    match ui.file_tabs(Id::new("scene tabs"), header, &tabs, current.unwrap_or(0)) {
        Some(TabClick::Show(place)) => workspace.show_scene(&scenes[place].0),
        Some(TabClick::Close(place)) => workspace.close_scene(place),
        None => {}
    }
    buttons.cut_right(6.0);
    for action in [Action::NewScene, Action::PlayScene] {
        let button = buttons.cut_right(28.0).middle(26.0, 26.0);
        if action_button(workspace, ui, button, action) {
            actions::perform(workspace, ui, action);
        }
    }
}

fn open_menu(workspace: &mut Workspace, ui: &mut Ui, at: [f32; 2]) {
    workspace.focus = Focus::Panels;
    workspace.tool = Tool::Select;
    match object_at(workspace, at) {
        Some(object) if workspace.selection.contains(&object) => {}
        found => workspace.select(found),
    }
    let at = snapped(workspace, ui, at);
    workspace.view.scene.menu = Some((ui.open_at_mouse(Id::new("scene menu")), at));
}

fn show_menu(workspace: &mut Workspace, ui: &mut Ui) {
    const FOR_OBJECT: [(Action, bool); 14] = [
        (Action::AddComponent, false),
        (Action::SelectBelow, false),
        (Action::Rename, true),
        (Action::Duplicate, false),
        (Action::Cut, false),
        (Action::Copy, false),
        (Action::Paste, false),
        (Action::AddInside, true),
        (Action::Hide, false),
        (Action::Lock, false),
        (Action::MakeScene, true),
        (Action::Unlink, false),
        (Action::ZoomToSelection, true),
        (Action::Delete, true),
    ];
    const FOR_NOTHING: [(Action, bool); 9] = [
        (Action::AddBox, false),
        (Action::AddRound, false),
        (Action::AddText, false),
        (Action::AddCamera, false),
        (Action::AddMap, false),
        (Action::AddEmpty, false),
        (Action::Paste, true),
        (Action::SelectAll, true),
        (Action::ZoomToAll, false),
    ];
    let menu = Id::new("scene menu");
    let Some((anchor, _)) = workspace.view.scene.menu else { return };
    let is_empty = workspace.selection.is_empty();
    let list: &[(Action, bool)] = if is_empty { &FOR_NOTHING } else { &FOR_OBJECT };
    if let Some(action) = action_menu(workspace, ui, menu, anchor, list) {
        actions::perform(workspace, ui, action);
    }
    if !ui.is_open(menu) {
        workspace.view.scene.menu = None;
    }
}

/// What is below the selected object at the place of the menu.
pub fn object_below(workspace: &Workspace) -> Option<u32> {
    let found = objects_at(workspace, workspace.view.scene.menu_place()?);
    let place = found.iter().position(|id| workspace.selection.contains(id))?;
    // After the lowest one, it starts at the top again.
    let below = found[(place + 1) % found.len()];
    (found.len() > 1).then_some(below)
}

/// Scrolling zooms toward the mouse, and the middle button moves the view.
fn move_view(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let mouse = ui.input.mouse;
    let hovered = ui.hovers(area);
    let view = &mut workspace.view.scene;
    if hovered && ui.input.scrolled != 0.0 {
        let before = view.to_world(area, mouse);
        let zoom = view.zoom * 1.15_f32.powf(ui.input.scrolled);
        view.zoom = zoom.clamp(ZOOMS[0], ZOOMS[1]);
        let after = view.to_world(area, mouse);
        view.camera = [0, 1].map(|axis| view.camera[axis] + before[axis] - after[axis]);
    }
    if ui.input.middle_clicked && hovered {
        view.pan = Some((mouse, view.camera));
    }
    if let Some((from, camera)) = view.pan {
        view.camera = [
            camera[0] - (mouse[0] - from[0]) / view.zoom,
            camera[1] + (mouse[1] - from[1]) / view.zoom,
        ];
        ui.cursor = CursorIcon::Grabbing;
        if !ui.input.middle_held {
            view.pan = None;
        }
    }
}

fn nudge(workspace: &mut Workspace, ui: &Ui) {
    let step = workspace.view.scene.grid_step() * if ui.input.shift { 10.0 } else { 1.0 };
    for (key, x, y) in [
        (Key::Left, -1.0, 0.0),
        (Key::Right, 1.0, 0.0),
        (Key::Up, 0.0, 1.0),
        (Key::Down, 0.0, -1.0),
    ] {
        if !ui.input.key(key) || workspace.selection.is_empty() {
            continue;
        }
        let changes: Vec<_> = selected_places(workspace)
            .into_iter()
            .map(|(id, [left, up])| {
                workspace.stage.move_to(&workspace.document, id, [left + x * step, up + y * step])
            })
            .collect();
        let name = format!("Move {}", workspace.selection_name());
        workspace.document.apply(&name, changes);
    }
}

fn use_mouse(workspace: &mut Workspace, ui: &mut Ui, area: Rect, at: [f32; 2]) {
    if workspace.tool != Tool::Select && ui.hovers(area) {
        ui.cursor = CursorIcon::Crosshair;
    }
    if ui.clicks(area) && workspace.view.scene.gesture.is_none() {
        if ui.input.double_clicked && open_source(workspace, at) {
            return;
        }
        workspace.view.scene.gesture = start_gesture(workspace, ui, at);
    }
    if !ui.drags(Id::new("scene"), area) {
        workspace.view.scene.gesture = None;
        if workspace.tool == Tool::Select && ui.hovers(area) {
            ui.cursor = cursor_at(workspace, at);
        }
        return;
    }
    let Some(mut gesture) = workspace.view.scene.gesture.take() else { return };
    follow(workspace, ui, &mut gesture, at);
    if ui.input.held {
        workspace.view.scene.gesture = Some(gesture);
    } else {
        finish(workspace, ui, gesture, at);
    }
}

/// A double click on a copy goes to its scene. Returns whether it did.
fn open_source(workspace: &mut Workspace, at: [f32; 2]) -> bool {
    if workspace.tool != Tool::Select || handle_at(workspace, at).is_some() {
        return false;
    }
    let object = object_at(workspace, at).and_then(|id| workspace.document.scene().get(id));
    let Some(from) = object.and_then(|object| object.from.clone()) else { return false };
    workspace.show_scene(&from);
    true
}

/// The snapped point if snapping is on. Ctrl does the opposite of the setting.
fn snapped(workspace: &Workspace, ui: &Ui, at: [f32; 2]) -> [f32; 2] {
    if workspace.snap != ui.input.command {
        at.map(|value| snap(value, workspace.view.scene.grid_step()))
    } else {
        at
    }
}

fn start_gesture(workspace: &mut Workspace, ui: &mut Ui, at: [f32; 2]) -> Option<Gesture> {
    if workspace.tool != Tool::Select {
        return Some(Gesture::Draw { from: snapped(workspace, ui, at) });
    }
    if let Some((object, start, handle)) = handle_at(workspace, at) {
        return Some(match handle {
            Handle::Turn => {
                let from = angle_to(workspace.stage.position(object), at);
                Gesture::Turn { object, start, from }
            }
            Handle::Hinge => Gesture::Hinge { object },
            Handle::Side(side) => {
                let corner = start.outer([side[0] * start.half[0], side[1] * start.half[1]]);
                let offset = [corner[0] - at[0], corner[1] - at[1]];
                Gesture::Resize { object, start, side, offset }
            }
        });
    }
    let adds = ui.input.shift || ui.input.command;
    let Some(object) = object_at(workspace, at) else {
        let before = if adds { workspace.selection.clone() } else { Vec::new() };
        workspace.select(None);
        workspace.selection.clone_from(&before);
        return Some(Gesture::Collect { from: at, before });
    };
    let was_selected = workspace.selection.contains(&object);
    if !adds && is_unselected_map(workspace, object) {
        // A map lies under everything else. It should not move before it was chosen.
        workspace.select(None);
        return Some(Gesture::Collect { from: at, before: Vec::new() });
    }
    if !was_selected {
        if adds {
            workspace.toggle_selected(object);
        } else {
            workspace.select(Some(object));
        }
    }
    Some(Gesture::Move {
        objects: selected_places(workspace),
        from: at,
        has_moved: false,
        copies: ui.input.alt,
        clicked_again: (adds && was_selected).then_some(object),
    })
}

/// Every object that a move of the selection takes along by itself.
fn selected_places(workspace: &Workspace) -> Vec<(u32, [f32; 2])> {
    let moved = workspace.document.outermost(&workspace.selection).into_iter();
    let moved = moved.filter(|id| !workspace.is_locked(*id));
    moved.map(|id| (id, workspace.stage.position(id))).collect()
}

fn follow(workspace: &mut Workspace, ui: &Ui, gesture: &mut Gesture, at: [f32; 2]) {
    let zoom = workspace.view.scene.zoom;
    let (name, changes) = match gesture {
        Gesture::Move { objects, from, has_moved, copies, .. } => {
            let mut way = [at[0] - from[0], at[1] - from[1]];
            // A click with an unsteady hand is not a move.
            if !*has_moved {
                if way[0].hypot(way[1]) * zoom <= 4.0 {
                    return;
                }
                *has_moved = true;
                if *copies {
                    workspace.duplicate_selected(Some(workspace.view.gesture));
                    workspace.update_stage();
                    *objects = selected_places(workspace);
                }
            }
            let Some((_, first)) = objects.first() else { return };
            if ui.input.shift {
                let straight = usize::from(way[0].abs() > way[1].abs());
                way[straight] = 0.0;
            }
            let goal = snapped(workspace, ui, [first[0] + way[0], first[1] + way[1]]);
            let way = [goal[0] - first[0], goal[1] - first[1]];
            let moved = objects.iter().map(|(id, start)| {
                let position = [start[0] + way[0], start[1] + way[1]];
                workspace.stage.move_to(&workspace.document, *id, position)
            });
            (if *copies { "Duplicate" } else { "Move" }, moved.collect())
        }
        Gesture::Resize { object, start, side, offset } => {
            let corner = [at[0] + offset[0], at[1] + offset[1]];
            // On a turned object, the lines of the grid mean nothing.
            let corner = if start.angle == 0.0 { snapped(workspace, ui, corner) } else { corner };
            let keeps_ratio = ui.input.shift || workspace.stage.sized(*object) == Sized::Camera;
            let bounds = start.drag(*side, corner, keeps_ratio, ui.input.alt);
            ("Resize", workspace.stage.resize_to(&workspace.document, *object, bounds))
        }
        Gesture::Turn { object, start, from } => {
            let around = workspace.stage.position(*object);
            let mut angle = start.angle + angle_to(around, at) - *from;
            if workspace.snap != ui.input.command {
                angle = snap(angle, 15_f32.to_radians());
            }
            ("Turn", vec![workspace.stage.turn_to(&workspace.document, *object, angle)])
        }
        Gesture::Hinge { object } => {
            let at = snapped(workspace, ui, at);
            ("Move hinge of", vec![workspace.stage.hinge_at(*object, at)])
        }
        Gesture::Collect { from, before } => {
            let area = between(*from, at);
            let objects = workspace.document.scene().objects.iter().map(|object| object.id);
            let is_inside = |id: &u32| {
                let sized = workspace.stage.sized(*id);
                sized != Sized::Camera
                    && is_in_reach(workspace, *id)
                    && workspace
                        .stage
                        .bounds(*id)
                        .corners()
                        .iter()
                        .all(|at| area.contains(*at, 0.0))
            };
            let found: Vec<u32> =
                objects.filter(|id| before.contains(id) || is_inside(id)).collect();
            workspace.selection = found;
            return;
        }
        Gesture::Draw { .. } => return,
    };
    let name = format!("{name} {}", workspace.selection_name());
    workspace.document.apply_during(workspace.view.gesture, &name, changes);
}

fn finish(workspace: &mut Workspace, ui: &mut Ui, gesture: Gesture, at: [f32; 2]) {
    if let Gesture::Move { clicked_again: Some(object), has_moved: false, .. } = gesture {
        workspace.toggle_selected(object);
    }
    let Gesture::Draw { from } = gesture else {
        if let Gesture::Collect { from, before } = gesture
            && before.is_empty()
            && workspace.selection.is_empty()
            && (at[0] - from[0]).hypot(at[1] - from[1]) * workspace.view.scene.zoom <= 4.0
        {
            workspace.select(object_at(workspace, at));
        }
        workspace.watch_selection();
        return;
    };
    let tool = std::mem::replace(&mut workspace.tool, Tool::Select);
    if tool == Tool::Text {
        let id = workspace.add_object("Text", None, from, vec![part("text", &[])]);
        ui.type_in(inspector::field_id(id, "text", "text"), "Text");
        return;
    }
    let drawn = drawn_box(workspace, ui, from, at);
    let size = drawn.half.map(|half| half * 2.0);
    // A click without dragging gives a normal size.
    let is_click = size.iter().any(|size| size * workspace.view.scene.zoom < 4.0);
    let (center, size) = if is_click { (from, [1.0, 1.0]) } else { (drawn.center, size) };
    let size = vector(size);
    let (name, form) = if tool == Tool::Box { ("Box", "Box") } else { ("Circle", "Round") };
    let shape = part("shape", &[("form", form), ("size", &size)]);
    workspace.add_object(name, None, center, vec![shape]);
}

/// What dragging with a drawing tool makes. Shift keeps it square.
fn drawn_box(workspace: &Workspace, ui: &Ui, from: [f32; 2], at: [f32; 2]) -> Bounds {
    let mut to = snapped(workspace, ui, at);
    if ui.input.shift {
        let size = (to[0] - from[0]).abs().max((to[1] - from[1]).abs());
        to = [0, 1].map(|axis| from[axis] + size.copysign(to[axis] - from[axis]));
    }
    between(from, to)
}

fn between(a: [f32; 2], b: [f32; 2]) -> Bounds {
    Bounds {
        center: [0, 1].map(|axis| (a[axis] + b[axis]) / 2.0),
        angle: 0.0,
        half: [0, 1].map(|axis| (a[axis] - b[axis]).abs() / 2.0),
    }
}

fn angle_to(from: [f32; 2], to: [f32; 2]) -> f32 {
    (to[1] - from[1]).atan2(to[0] - from[0])
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Turn,
    /// Where a hinge holds the object.
    Hinge,
    Side([f32; 2]),
}

/// A handle and where it is in the world.
type PlacedHandle = (Handle, [f32; 2]);

/// The handles of the selected object, if there is just one.
fn handles(workspace: &Workspace) -> Option<(u32, Bounds, Vec<PlacedHandle>)> {
    let &[object] = workspace.selection.as_slice() else { return None };
    if !is_in_reach(workspace, object) {
        return None;
    }
    let sized = workspace.stage.sized(object);
    if sized == Sized::Nothing {
        return None;
    }
    let bounds = workspace.stage.bounds(object);
    let zoom = workspace.view.scene.zoom;
    let gap = HANDLE_GAP / zoom;
    let outside = bounds.half.map(|half| half + gap);
    let mut found = Vec::new();
    if let Some((at, _)) = workspace.stage.hinge(object) {
        found.push((Handle::Hinge, at));
    }
    for side in [
        [-1.0, 1.0],
        [1.0, 1.0],
        [1.0, -1.0],
        [-1.0, -1.0],
        [0.0, 1.0],
        [1.0, 0.0],
        [0.0, -1.0],
        [-1.0, 0.0],
    ] {
        let is_corner = side[0] != 0.0 && side[1] != 0.0;
        // Next to small objects there is no room for more than corners.
        let has_room = bounds.half.iter().all(|half| half * zoom > 14.0);
        let has_handle = is_corner || has_room && matches!(sized, Sized::Shape | Sized::Collider);
        if has_handle && !matches!(sized, Sized::Contents | Sized::Tiles) {
            let at = bounds.outer([side[0] * outside[0], side[1] * outside[1]]);
            found.push((Handle::Side(side), at));
        }
    }
    if sized != Sized::Camera {
        let above = bounds.outer([0.0, outside[1] + TURN_HANDLE / zoom]);
        found.push((Handle::Turn, above));
    }
    Some((object, bounds, found))
}

fn handle_at(workspace: &Workspace, at: [f32; 2]) -> Option<(u32, Bounds, Handle)> {
    let (object, bounds, handles) = handles(workspace)?;
    let reach = REACH / workspace.view.scene.zoom;
    let distance = |place: &[f32; 2]| (place[0] - at[0]).hypot(place[1] - at[1]);
    let found = handles.into_iter().find(|(_, place)| distance(place) < reach);
    found.map(|(handle, _)| (object, bounds, handle))
}

/// Whether the mouse can do anything with it in the scene.
fn is_in_reach(workspace: &Workspace, id: u32) -> bool {
    !workspace.stage.is_hidden(id) && !workspace.is_locked(id)
}

/// The object under the mouse. A selected one goes first, so that it can be
/// moved even below others.
fn object_at(workspace: &Workspace, at: [f32; 2]) -> Option<u32> {
    let stage = &workspace.stage;
    let is_solid = |id: &u32| {
        !matches!(stage.sized(*id), Sized::Camera | Sized::Tiles | Sized::Nothing)
            && is_in_reach(workspace, *id)
    };
    let selected = workspace.selection.iter().copied().filter(is_solid);
    if let Some(selected) = selected.into_iter().find(|id| stage.bounds(*id).contains(at, 0.0)) {
        return Some(selected);
    }
    objects_at(workspace, at).first().copied()
}

/// All objects at a point, the topmost first.
fn objects_at(workspace: &Workspace, at: [f32; 2]) -> Vec<u32> {
    objects_among(workspace, &marks(workspace), at)
}

/// Like [`objects_at`], if the [`marks`] are known already.
fn objects_among(workspace: &Workspace, marks: &[Mark], at: [f32; 2]) -> Vec<u32> {
    let stage = &workspace.stage;
    let reach = REACH * 1.5 / workspace.view.scene.zoom;
    let is_near = |(_, [x, y]): &&Mark| (x - at[0]).hypot(y - at[1]) < reach;
    let mut drawn = Vec::new();
    let mut backgrounds = Vec::new();
    for item in stage.scenery.items.iter().rev() {
        let bounds = paint::bounds(item);
        let Some(id) = stage.object(item.object).filter(|_| paint::is_at(item, at, 0.0)) else {
            continue;
        };
        let smaller_side = bounds.half[0].min(bounds.half[1]) * 2.0;
        // What is behind a background cannot be seen there.
        if backgrounds.is_empty() && smaller_side * workspace.view.scene.zoom < BACKGROUND {
            drawn.push(id);
        } else {
            backgrounds.push(id);
        }
    }
    let marked = marks.iter().filter(is_near).map(|(id, _)| *id);
    let mut found: Vec<u32> = Vec::new();
    for id in drawn.into_iter().chain(marked).chain(backgrounds) {
        if !found.contains(&id) && !workspace.is_locked(id) {
            found.push(id);
        }
    }
    found
}

/// An object that would be invisible without a mark, and where that mark is.
type Mark = (u32, [f32; 2]);

/// Finding the marks takes a while in a large scene, so that they are found once
/// for all the places that are asked about.
fn marks(workspace: &Workspace) -> Vec<Mark> {
    let marked = marked_objects(workspace).into_iter();
    marked.map(|id| (id, mark_place(workspace, id))).collect()
}

/// Where the mark of an object is. A camera has it at the corner of its frame,
/// because its center is often where the player is.
fn mark_place(workspace: &Workspace, id: u32) -> [f32; 2] {
    let bounds = workspace.stage.bounds(id);
    if !matches!(workspace.stage.sized(id), Sized::Camera) {
        return bounds.center;
    }
    let [x, y] = bounds.corners()[0];
    let point = 1.0 / workspace.view.scene.zoom;
    [x + 10.0 * point, y + 16.0 * point]
}

/// Objects that would be invisible without a mark.
fn marked_objects(workspace: &Workspace) -> Vec<u32> {
    let stage = &workspace.stage;
    let is_drawn =
        |id: u32| stage.scenery.items.iter().any(|item| stage.object(item.object) == Some(id));
    let needs_mark = |id: &u32| {
        let is_unseen = match stage.sized(*id) {
            Sized::Nothing | Sized::Camera | Sized::Collider => true,
            Sized::Contents => !is_drawn(*id),
            _ => false,
        };
        is_unseen && !stage.is_hidden(*id)
    };
    objects_with(workspace, "place").filter(needs_mark).collect()
}

/// The objects that have a component, also if a copy takes it from its scene.
fn objects_with<'a>(
    workspace: &'a Workspace,
    component: &'a str,
) -> impl Iterator<Item = u32> + 'a {
    let has = |object: &&SceneObject| workspace.document.whole(object).part(component).is_some();
    workspace.document.scene().objects.iter().filter(has).map(|object| object.id)
}

/// Clicking selects it, but dragging does something else.
fn is_unselected_map(workspace: &Workspace, id: u32) -> bool {
    workspace.stage.sized(id) == Sized::Tiles && !workspace.selection.contains(&id)
}

fn cursor_at(workspace: &Workspace, at: [f32; 2]) -> CursorIcon {
    match handle_at(workspace, at) {
        Some((_, _, Handle::Turn | Handle::Hinge)) => CursorIcon::Grab,
        Some((_, bounds, Handle::Side(side))) => {
            // The direction on the screen, in eighths of a turn.
            let angle = side[1].atan2(side[0]) + bounds.angle;
            match (angle / std::f32::consts::FRAC_PI_4).round().rem_euclid(4.0) as u32 {
                0 => CursorIcon::EwResize,
                1 => CursorIcon::NeswResize,
                2 => CursorIcon::NsResize,
                _ => CursorIcon::NwseResize,
            }
        }
        None => match object_at(workspace, at) {
            Some(id) if !is_unselected_map(workspace, id) => CursorIcon::Move,
            _ => CursorIcon::Default,
        },
    }
}

fn draw(workspace: &Workspace, ui: &Ui, area: Rect, at: [f32; 2], is_over: bool) -> Canvas {
    let view = &workspace.view.scene;
    let point = 1.0 / view.zoom;
    let mut canvas = Canvas::new([area.width / 2.0 * point, area.height / 2.0 * point]);
    canvas.camera = view.camera;
    // The same as in the game, so that colors can be judged here.
    canvas.background = Color(workspace.stage.scenery.background);
    if workspace.view.grid {
        draw_grid(&mut canvas, view);
    }
    lindworm_player::paint(&mut canvas, &workspace.stage.scenery, &workspace.pictures.loaded);

    let stage = &workspace.stage;
    if workspace.view.colliders {
        for (bounds, is_round) in stage.colliders() {
            paint::outline(&mut canvas, bounds, is_round, 1.5 * point, ui.theme.good);
        }
        painting::draw_solid(&mut canvas, workspace, 1.5 * point, ui.theme.good);
    }
    for camera in objects_with(workspace, "camera").filter(|id| !stage.is_hidden(*id)) {
        let bounds = stage.bounds(camera);
        paint::outline(&mut canvas, bounds, false, 1.0 * point, ui.theme.muted.opacity(0.7));
    }
    for id in objects_with(workspace, "hinge").filter(|id| !stage.is_hidden(*id)) {
        let is_selected = workspace.selection.contains(&id);
        let color = if is_selected { ui.accent } else { ui.theme.muted };
        draw_hinge(&mut canvas, workspace, ui, id, color);
    }
    for id in &workspace.selection {
        if let Some(reach) = workspace.reach_of(*id).filter(|_| !stage.is_hidden(*id)) {
            let bounds = Bounds { angle: 0.0, half: [reach; 2], ..stage.bounds(*id) };
            paint::outline(&mut canvas, bounds, true, 1.0 * point, ui.theme.muted.opacity(0.7));
        }
        if let Some(area) = stage.area_of(*id).filter(|_| !stage.is_hidden(*id)) {
            paint::outline(&mut canvas, area, false, 1.0 * point, ui.theme.muted);
        }
    }
    let is_idle = view.gesture.is_none() && is_over && workspace.tool == Tool::Select;
    if is_idle
        && let Some(hovered) = object_at(workspace, at)
        && !workspace.selection.contains(&hovered)
        && !is_unselected_map(workspace, hovered)
        && handle_at(workspace, at).is_none()
    {
        let color = ui.accent.opacity(0.55);
        outline_object(workspace, &mut canvas, hovered, point, color);
    }
    for id in &workspace.selection {
        outline_object(workspace, &mut canvas, *id, 1.5 * point, ui.accent);
    }
    // While something is dragged, the handles would only be in the way.
    if view.gesture.is_none() && workspace.tool != Tool::Paint {
        draw_handles(&mut canvas, workspace, ui, point);
    }
    if workspace.tool == Tool::Paint {
        painting::draw(&mut canvas, workspace, ui, is_over.then_some(at), point);
    }
    match &view.gesture {
        Some(Gesture::Collect { from, .. }) => {
            let bounds = between(*from, at);
            canvas.rect(bounds.center, bounds.half, ui.accent.opacity(0.1));
            paint::outline(&mut canvas, bounds, false, point, ui.accent);
        }
        Some(Gesture::Draw { from }) if workspace.tool != Tool::Text => {
            let bounds = drawn_box(workspace, ui, *from, at);
            let is_round = workspace.tool == Tool::Round;
            let corner = if is_round { bounds.half[0].min(bounds.half[1]) } else { 0.0 };
            let fill = Shape::rect(bounds.center, bounds.half, ui.accent.opacity(0.25));
            canvas.shapes.push(fill.rounded(corner));
            paint::outline(&mut canvas, bounds, is_round, 1.5 * point, ui.accent);
        }
        _ => {}
    }
    canvas
}

fn draw_grid(canvas: &mut Canvas, view: &SceneView) {
    let step = view.grid_step();
    let point = 1.0 / view.zoom;
    let [half_width, half_height] = canvas.view_half;
    let [x, y] = view.camera;
    let lines = |middle: f32, half: f32| {
        let first = ((middle - half) / step).floor() as i32;
        let last = ((middle + half) / step).ceil() as i32;
        first..=last
    };
    let back = canvas.background;
    let ink = Color::hex(if back.brightness() < 0.5 { 0xffffff } else { 0 });
    let color = |line: i32| match line {
        0 => back.mix(ink, 0.28),
        // Every fifth line helps to count.
        _ if line % 5 == 0 => back.mix(ink, 0.095),
        _ => back.mix(ink, 0.045),
    };
    for line in lines(x, half_width) {
        let at = line as f32 * step;
        canvas.rect([at, y], [point / 2.0, half_height], color(line));
    }
    for line in lines(y, half_height) {
        let at = line as f32 * step;
        canvas.rect([x, at], [half_width, point / 2.0], color(line));
    }
}

fn outline_object(workspace: &Workspace, canvas: &mut Canvas, id: u32, width: f32, color: Color) {
    let stage = &workspace.stage;
    let bounds = stage.bounds(id);
    if stage.sized(id) == Sized::Nothing {
        let radius = 13.0 / workspace.view.scene.zoom;
        let around = Bounds { half: [radius; 2], ..bounds };
        return paint::outline(canvas, around, true, width, color);
    }
    let object = workspace.document.scene().get(id);
    let is_round = object.is_some_and(|object| is_round(&workspace.document.whole(object)));
    paint::outline(canvas, bounds, is_round, width, color);
}

fn draw_handles(canvas: &mut Canvas, workspace: &Workspace, ui: &Ui, point: f32) {
    let Some((_, bounds, handles)) = handles(workspace) else { return };
    let (fill, accent) = (ui.theme.window, ui.accent);
    for (handle, at) in handles {
        match handle {
            // `draw_hinge` already draws a ring for every hinge.
            Handle::Hinge => {}
            Handle::Turn => {
                let top = bounds.outer([0.0, bounds.half[1] + HANDLE_GAP * point]);
                canvas.shapes.push(Shape::line(top, at, point, accent));
                let circle = Shape::circle(at, 5.0 * point, fill).bordered(1.5 * point, accent);
                canvas.shapes.push(circle);
            }
            Handle::Side(_) => {
                let square = Shape::rect(at, [HANDLE * point; 2], fill)
                    .rounded(1.5 * point)
                    .bordered(1.5 * point, accent)
                    .turned(bounds.angle);
                canvas.shapes.push(square);
            }
        }
    }
}

/// A ring at the point that is held, and a line to what it hangs on.
fn draw_hinge(canvas: &mut Canvas, workspace: &Workspace, ui: &Ui, id: u32, color: Color) {
    let Some((at, other)) = workspace.stage.hinge(id) else { return };
    let point = 1.0 / workspace.view.scene.zoom;
    if let Some(other) = other {
        canvas.shapes.push(Shape::line(at, other, point, color.opacity(0.6)));
    }
    let ring = Shape::circle(at, 6.0 * point, ui.theme.window).bordered(1.5 * point, color);
    canvas.shapes.push(ring);
    canvas.shapes.push(Shape::circle(at, 2.0 * point, color));
}

/// Icons for what cannot be seen in the game.
fn show_markers(workspace: &Workspace, ui: &mut Ui, area: Rect) {
    let marks = marks(workspace);
    for &(id, place) in &marks {
        let object = workspace.document.scene().get(id);
        let is_selected = workspace.selection.contains(&id);
        let top = objects_among(workspace, &marks, place).first().copied();
        let is_covered = top.is_some_and(|top| top != id);
        if is_covered && !is_selected {
            continue;
        }
        let [x, y] = workspace.view.scene.to_window(area, place);
        let (icon, _) = object_icon(workspace, object);
        let color = if is_selected { ui.accent } else { ui.theme.muted };
        ui.icon(Rect::new(x - 8.0, y - 8.0, 16.0, 16.0), icon, 16.0, color);
    }
}

fn show_first_steps(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let card = area.middle(420.0, 118.0);
    let mut lines = card;
    ui.text_at(lines.cut_top(28.0), "An empty scene", Style::Title, ui.theme.text, 0.5);
    let text = "Draw a box or a circle, and give it a component of your own.";
    ui.text_at(lines.cut_top(24.0), text, Style::Body, ui.theme.muted, 0.5);
    lines.cut_top(12.0);
    let mut buttons = lines.cut_top(30.0).middle(264.0, 30.0);
    for (action, name) in [(Action::ToolBox, "Box"), (Action::ToolRound, "Circle")] {
        let info = ActionInfo::of(action);
        let text = format!("{name}  {}", info.shortcut.text());
        let button = buttons.cut_left(128.0);
        buttons.cut_left(8.0);
        if ui.button(button, lindworm_ui::Button::Raised, info.icon, &text) {
            actions::perform(workspace, ui, action);
        }
    }
}

fn show_tools(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    ui.floating_box(area);
    let mut row = area.inset(5.0, 4.0);
    let groups: [&[Action]; 2] = [
        &[
            Action::ToolSelect,
            Action::ToolBox,
            Action::ToolRound,
            Action::ToolText,
            Action::ToolPaint,
        ],
        &[Action::Snap, Action::Grid, Action::Colliders],
    ];
    for (place, group) in groups.into_iter().enumerate() {
        if place > 0 {
            row.cut_left(5.0);
            let line = row.cut_left(1.0);
            ui.fill(line.inset(0.0, 5.0), ui.theme.raised_hover);
            row.cut_left(5.0);
        }
        for action in group {
            let button = row.cut_left(28.0);
            row.cut_left(1.5);
            if action_button(workspace, ui, button, *action) {
                actions::perform(workspace, ui, *action);
            }
        }
    }
}

fn show_zoom(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    ui.floating_box(area);
    let mut row = area.inset(5.0, 4.0);
    if action_button(workspace, ui, row.cut_left(28.0), Action::ZoomToAll) {
        actions::perform(workspace, ui, Action::ZoomToAll);
    }
    let zoom = workspace.view.scene.zoom / NORMAL_ZOOM * 100.0;
    let text = format!("{} %", decimal(zoom, 0));
    ui.text_at(row, &text, Style::Small, ui.theme.muted, 0.5);
    ui.tip(row, "Scroll to zoom, and drag with the middle mouse button to move the view");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Builder, Folder};

    #[test]
    fn marks_leave_the_player_to_the_mouse() {
        let root = std::env::temp_dir().join(format!("lindworm-marks-{}", std::process::id()));
        Folder::create(&root, "Marks").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let mut add = |name: &str, component: &str| {
            let id = workspace.add_object(name, None, [0.0; 2], Vec::new());
            workspace.add_component(component);
            id
        };
        let camera = add("Camera", "camera");
        let floor = add("Floor", "shape");
        let player = add("Player", "shape");
        let walls = add("Walls", "place");
        workspace.set_fields("shape", "size", vec![(floor, "32 18".to_owned())], None);
        workspace.select(None);
        workspace.update(std::time::Duration::ZERO, lindworm_world::PadBits::default());

        assert_eq!(object_at(&workspace, mark_place(&workspace, camera)), Some(camera));
        assert_eq!(objects_at(&workspace, [0.0; 2]), [player, walls, floor]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
