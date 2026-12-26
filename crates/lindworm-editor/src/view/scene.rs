use std::collections::{HashMap, HashSet};

use lindworm_app::CursorIcon;
use lindworm_draw::{Canvas, Color, Shape};
use lindworm_ui::{Entry, Icon, Id, Key, Rect, Style, Tab, TabClick, Ui};
use lindworm_world::{FieldValue, Form, Fx, Objects, Points, Vec2};

use super::cameras;
use super::hand::Hand;
use super::pick::{self, REACH};
use super::tree::object_icon;
use super::under::{self, Choice};
use super::{
    HEADER, action_button, drawing, entry_for, focus_on_click, inspector, paint, painting,
};
use crate::actions::{self, Action, ActionInfo, part};
use crate::fonts::new_text;
use crate::stage::{Bounds, Figure, Sized, decimal, snap, vector};
use crate::workspace::{Focus, Screen, Tool, Workspace};

/// Points per unit that the zoom calls 100 %. An empty scene is shown so; others
/// are fitted into the view.
const NORMAL_ZOOM: f32 = 40.0;
const ZOOMS: [f32; 2] = [2.0, 2000.0];
/// The distance of the handles from the object, and their size, in points.
const HANDLE_GAP: f32 = 5.0;
/// The same around a free form, whose corners have handles of their own.
const FREE_GAP: f32 = 15.0;
const HANDLE: f32 = 4.0;
const TURN_HANDLE: f32 = 24.0;

pub struct SceneView {
    /// The camera and the zoom of the scenes that are not shown right now.
    others: HashMap<String, ([f32; 2], f32)>,
    /// The middle of the view in the world.
    camera: [f32; 2],
    /// Points per unit.
    zoom: f32,
    gesture: Option<Gesture>,
    /// The selection as the gesture found it.
    before: Vec<u32>,
    /// Where the view was taken hold of in the window, and the camera then.
    pan: Option<([f32; 2], [f32; 2])>,
    /// Space, which takes hold of the view.
    pub hand: Hand,
    /// Where the mouse is in the world, if it is over the scene.
    pub mouse: Option<[f32; 2]>,
    /// The part of the window that shows the scene.
    pub area: Rect,
    /// Where the menu was opened, in the window and in the world.
    menu: Option<(Rect, [f32; 2])>,
    /// The objects that were under the mouse then, which the menu names.
    under_menu: Vec<u32>,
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
        /// What a click was meant for, if the press was on the selection. It is
        /// selected at the end if nothing was moved.
        clicked: Option<u32>,
        /// Whether that click adds to the selection, or takes away from it.
        adds: bool,
    },
    Resize {
        object: u32,
        start: Bounds,
        side: [f32; 2],
        /// From the mouse to the exact corner.
        offset: [f32; 2],
        /// How a free form looked before.
        figure: Option<Figure>,
    },
    /// Moves a corner of a free form.
    Corner {
        object: u32,
        component: &'static str,
        corners: Vec<[f32; 2]>,
        place: usize,
        /// Where the corner was, and the mouse.
        start: [f32; 2],
        from: [f32; 2],
        has_moved: bool,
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
        /// What the box was started on. A click selects it.
        clicked: Option<u32>,
    },
}

impl Default for SceneView {
    fn default() -> SceneView {
        SceneView {
            others: HashMap::new(),
            camera: [0.0; 2],
            zoom: NORMAL_ZOOM,
            gesture: None,
            before: Vec::new(),
            pan: None,
            hand: Hand::default(),
            mouse: None,
            area: Rect::default(),
            menu: None,
            under_menu: Vec::new(),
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

    /// Whether any of a box is in the view.
    pub fn sees(&self, bounds: &Bounds) -> bool {
        let half = [self.area.width, self.area.height].map(|side| side / 2.0 / self.zoom);
        let corners = bounds.corners();
        (0..2).all(|axis| {
            let from_middle = corners.map(|corner| corner[axis] - self.camera[axis]);
            from_middle.iter().any(|at| *at > -half[axis])
                && from_middle.iter().any(|at| *at < half[axis])
        })
    }

    /// Moves to the middle of a box of which nothing is in the view.
    pub fn bring_into_view(&mut self, bounds: &Bounds) {
        if !self.sees(bounds) {
            self.camera = bounds.center;
        }
    }

    /// Whether something is being dragged or drawn.
    pub fn is_dragging(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn draws_box(&self) -> bool {
        matches!(self.gesture, Some(Gesture::Collect { .. }))
    }

    /// Whether the mouse is for moving the view.
    fn holds_view(&self) -> bool {
        self.hand.is_held() || self.pan.is_some()
    }

    /// Points per unit.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn menu_place(&self) -> Option<[f32; 2]> {
        self.menu.map(|(_, at)| at)
    }

    /// The finest grid that is still easy to see.
    pub fn grid_step(&self) -> f32 {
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
        // Places alone have no size to fill the view with, such as the one object of
        // a new scene.
        let has_size = boxes.iter().any(|bounds| bounds.half != [0.0; 2]);
        let most = if has_size { NORMAL_ZOOM * 3.0 } else { NORMAL_ZOOM };
        self.zoom = fits.clamp(ZOOMS[0], most);
    }
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    show_tabs(workspace, ui, area.cut_top(HEADER));

    if let Some(wanted) = workspace.view.zoom_to.take() {
        let boxes = if wanted.is_empty() {
            workspace.stage.whole_space()
        } else {
            let objects = workspace.document.scene().objects.iter().map(|object| object.id);
            let wanted = objects.filter(|id| wanted.contains(id));
            wanted.map(|id| workspace.stage.space_of(id)).collect()
        };
        workspace.view.scene.show_all(area, &boxes);
    }
    let tools = Rect::new(area.left + 10.0, area.top + 10.0, 348.0, 36.0);
    let zoom = Rect::new(area.right() - 112.0, area.top + 10.0, 102.0, 36.0);
    let has_screen = workspace.stage.has_overlay();
    let width = if has_screen { 74.0 } else { 0.0 };
    let window = Rect::new(zoom.left - width - 8.0, zoom.top, width, 36.0);
    let has_languages = !workspace.document.all().languages.is_empty();
    let width = if has_languages { 44.0 } else { 0.0 };
    let next = if has_screen { window } else { zoom };
    let language = Rect::new(next.left - width - 8.0, zoom.top, width, 36.0);
    let mouse = ui.input.mouse;
    let is_free = ![tools, zoom, window, language].iter().any(|area| area.contains(mouse));
    if is_free {
        focus_on_click(workspace, ui, area, Focus::Panels);
    }
    move_view(workspace, ui, area);
    if workspace.tool == Tool::Paint && painting::map(workspace).is_none() {
        workspace.tool = Tool::Select;
    }
    let was_drawing = workspace.tool == Tool::Free;
    workspace.view.scene.area = area;
    let at = workspace.view.scene.to_world(area, mouse);
    let is_over = ui.hovers(area) && is_free;
    workspace.view.scene.mouse = is_over.then_some(at);
    // A drag that has started goes on, also while the view is moved below it.
    let holds_view = workspace.view.scene.holds_view();
    if workspace.tool == Tool::Paint {
        let canvas = if is_free && !holds_view { area } else { Rect::default() };
        painting::use_mouse(workspace, ui, canvas, at);
    } else if workspace.tool == Tool::Free {
        let canvas = if is_free && !holds_view { area } else { Rect::default() };
        drawing::use_mouse(workspace, ui, canvas, at);
    } else if workspace.view.scene.gesture.is_some() || is_free && !holds_view {
        use_mouse(workspace, ui, area, at);
    }
    let has_keys = workspace.focus == Focus::Panels && workspace.view.dialogs.are_closed();
    if workspace.screen == Screen::Scene && has_keys && !ui.is_typing() {
        nudge(workspace, ui);
    }

    let canvas = draw(workspace, ui, area, at, is_over && !holds_view);
    ui.embed(area, canvas);
    ui.clipped(area, |ui| show_markers(workspace, ui, area));
    if workspace.document.scene().objects.is_empty() && workspace.view.scene.gesture.is_none() {
        show_first_steps(workspace, ui, area);
    }
    show_tools(workspace, ui, tools);
    show_zoom(workspace, ui, zoom);
    if has_screen {
        show_window(workspace, ui, window);
    }
    if has_languages {
        show_language(workspace, ui, language);
    }
    let has_own_use = matches!(workspace.tool, Tool::Paint | Tool::Free) || was_drawing;
    if is_over && ui.input.right_clicked && !has_own_use {
        match handle_at(workspace, at) {
            Some((object, _, Handle::Corner(place))) => {
                drawing::remove_corner(workspace, object, place);
            }
            _ => open_menu(workspace, ui, at),
        }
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
    match pick::grabbed_at(workspace, at) {
        Some(object) if workspace.selection.contains(&object) => {}
        found => workspace.select(found),
    }
    workspace.view.scene.under_menu = pick::named_at(workspace, at);
    let at = snapped(workspace, ui, at);
    workspace.view.scene.menu = Some((ui.open_at_mouse(Id::new("scene menu")), at));
}

fn show_menu(workspace: &mut Workspace, ui: &mut Ui) {
    const FOR_OBJECT: [(Action, bool); 14] = [
        (Action::AddComponent, false),
        (Action::Rename, true),
        (Action::Duplicate, false),
        (Action::Cut, false),
        (Action::Copy, false),
        (Action::Paste, false),
        (Action::AddInside, true),
        (Action::AddPart, false),
        (Action::Hide, false),
        (Action::Lock, false),
        (Action::MakeScene, true),
        (Action::Unlink, false),
        (Action::ZoomToSelection, true),
        (Action::Delete, true),
    ];
    const FOR_NOTHING: [(Action, bool); 11] = [
        (Action::AddBox, false),
        (Action::AddRound, false),
        (Action::AddText, false),
        (Action::AddCamera, false),
        (Action::AddMap, false),
        (Action::AddPart, false),
        (Action::AddEffect, false),
        (Action::AddEmpty, false),
        (Action::Paste, true),
        (Action::SelectAll, true),
        (Action::ZoomToAll, false),
    ];
    let menu = Id::new("scene menu");
    let Some((anchor, _)) = workspace.view.scene.menu else { return };
    let is_empty = workspace.selection.is_empty();
    let list: &[(Action, bool)] = if is_empty { &FOR_NOTHING } else { &FOR_OBJECT };
    let under = workspace.view.scene.under_menu.clone();
    match under::menu(workspace, ui, menu, anchor, &under, list) {
        Some(Choice::Select(object)) => workspace.select(Some(object)),
        Some(Choice::Do(action)) => _ = actions::perform(workspace, ui, action),
        None => {}
    }
    if !ui.is_open(menu) {
        workspace.view.scene.menu = None;
    }
}

/// Scrolling zooms toward the mouse. The middle button moves the view, and so does
/// the left one while Space is held.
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
    // Not over the buttons, where the scene does not see the mouse.
    let is_held = view.hand.is_held() && view.mouse.is_some();
    if is_held {
        ui.cursor = CursorIcon::Grab;
    }
    if ui.input.middle_clicked && hovered || ui.input.clicked && is_held {
        view.hand.drag();
        view.pan = Some((mouse, view.camera));
    }
    if let Some((from, camera)) = view.pan {
        view.camera = [
            camera[0] - (mouse[0] - from[0]) / view.zoom,
            camera[1] + (mouse[1] - from[1]) / view.zoom,
        ];
        ui.cursor = CursorIcon::Grabbing;
        // While something else is dragged, the left button does not move the view.
        let by_left = ui.input.held && view.gesture.is_none();
        if !ui.input.middle_held && !by_left {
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
        let goals = selected_places(workspace).into_iter().map(|(id, [left, up])| {
            let goal = workspace.stage.past_next(id, [x, y]);
            (id, goal.unwrap_or([left + x * step, up + y * step]))
        });
        let goals: Vec<(u32, [f32; 2])> = goals.collect();
        let changes = workspace.stage.move_all(&workspace.document, &goals, None);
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
        workspace.view.scene.before.clone_from(&workspace.selection);
    }
    if ui.input.escape && workspace.view.scene.is_dragging() {
        return put_back(workspace);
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

/// Ends a drag without what it changed.
fn put_back(workspace: &mut Workspace) {
    workspace.view.scene.gesture = None;
    drawing::end_moving(workspace, false);
    workspace.document.give_up(workspace.view.gesture);
    workspace.selection = std::mem::take(&mut workspace.view.scene.before);
    workspace.watch_selection();
}

/// A double click on a copy goes to its scene. Returns whether it did.
fn open_source(workspace: &mut Workspace, at: [f32; 2]) -> bool {
    if workspace.tool != Tool::Select || handle_at(workspace, at).is_some() {
        return false;
    }
    let object = pick::object_at(workspace, at).and_then(|id| workspace.document.scene().get(id));
    let Some(from) = object.and_then(|object| object.from.clone()) else { return false };
    workspace.show_scene(&from);
    true
}

/// Whether things stop at the lines of the grid. Ctrl does the opposite of the setting.
fn snaps(workspace: &Workspace, ui: &Ui) -> bool {
    workspace.snap != ui.input.command
}

/// The snapped point if snapping is on.
pub fn snapped(workspace: &Workspace, ui: &Ui, at: [f32; 2]) -> [f32; 2] {
    if snaps(workspace, ui) {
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
                let figure = workspace.stage.free_figure(object);
                Gesture::Resize { object, start, side, offset, figure }
            }
            Handle::Corner(place) => {
                let (component, corners) = drawing::edited(workspace, object)?;
                let start = *corners.get(place)?;
                let (from, has_moved) = (at, false);
                Gesture::Corner { object, component, corners, place, start, from, has_moved }
            }
            Handle::Between(before, start) => {
                let (component, mut corners) = drawing::edited(workspace, object)?;
                let (place, from, has_moved) = (before + 1, at, false);
                corners.insert(place, start);
                Gesture::Corner { object, component, corners, place, start, from, has_moved }
            }
        });
    }
    let adds = ui.input.shift || ui.input.command;
    let grabbed = pick::grabbed_at(workspace, at);
    let Some(object) = grabbed.filter(|id| !pick::starts_box(workspace, *id)) else {
        let before = if adds { workspace.selection.clone() } else { Vec::new() };
        workspace.select(None);
        workspace.selection.clone_from(&before);
        return Some(Gesture::Collect { from: at, before, clicked: grabbed });
    };
    let was_selected = workspace.selection.contains(&object);
    // Something else than what is dragged can be on top at this place.
    let clicked = pick::object_at(workspace, at).filter(|_| was_selected);
    let clicked = clicked.filter(|id| adds || !workspace.selection.contains(id));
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
        clicked,
        adds,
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
                if is_click(&at, from, zoom) {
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
            let goals =
                objects.iter().map(|(id, start)| (*id, [start[0] + way[0], start[1] + way[1]]));
            let goals: Vec<(u32, [f32; 2])> = goals.collect();
            let step = snaps(workspace, ui).then(|| workspace.view.scene.grid_step());
            let changes = workspace.stage.move_all(&workspace.document, &goals, step);
            (if *copies { "Duplicate" } else { "Move" }, changes)
        }
        Gesture::Corner { object, component, corners, place, start, from, has_moved } => {
            let way = [at[0] - from[0], at[1] - from[1]];
            *has_moved |= !is_click(&at, from, zoom);
            if *has_moved {
                corners[*place] = snapped(workspace, ui, [start[0] + way[0], start[1] + way[1]]);
                drawing::move_corners(workspace, *object, component, corners);
            }
            return;
        }
        Gesture::Resize { object, start, side, offset, figure } => {
            let corner = [at[0] + offset[0], at[1] + offset[1]];
            // On a turned object, the lines of the grid mean nothing.
            let corner = if start.angle == 0.0 { snapped(workspace, ui, corner) } else { corner };
            let sized = workspace.stage.sized(*object);
            let is_text = sized == Sized::Text;
            let is_one_side = side.contains(&0.0);
            let keeps_ratio = ui.input.shift && !(is_text && is_one_side)
                || sized == Sized::Camera
                || is_text && !is_one_side;
            let bounds = start.drag(*side, corner, keeps_ratio, ui.input.alt);
            let (stage, document) = (&workspace.stage, &workspace.document);
            if is_text && is_one_side {
                ("Change the width of", stage.widen_text(document, *object, bounds))
            } else {
                ("Resize", stage.resize_to(document, *object, bounds, figure.as_ref()))
            }
        }
        Gesture::Turn { object, start, from } => {
            let around = workspace.stage.position(*object);
            let mut angle = start.angle + angle_to(around, at) - *from;
            if snaps(workspace, ui) {
                angle = snap(angle, 15_f32.to_radians());
            }
            ("Turn", vec![workspace.stage.turn_to(&workspace.document, *object, angle)])
        }
        Gesture::Hinge { object } => {
            let at = snapped(workspace, ui, at);
            ("Move hinge of", vec![workspace.stage.hinge_at(*object, at)])
        }
        Gesture::Collect { from, before, .. } => {
            let area = between(*from, at);
            let inside = pick::objects_inside(workspace, area);
            let objects = workspace.document.scene().objects.iter().map(|object| object.id);
            workspace.selection =
                objects.filter(|id| before.contains(id) || inside.contains(id)).collect();
            return;
        }
        Gesture::Draw { .. } => return,
    };
    let name = format!("{name} {}", workspace.selection_name());
    workspace.document.apply_during(workspace.view.gesture, &name, changes);
}

/// Whether the mouse moved so little that an unsteady hand explains it.
pub fn is_click(at: &[f32; 2], from: &[f32; 2], zoom: f32) -> bool {
    (at[0] - from[0]).hypot(at[1] - from[1]) * zoom <= 4.0
}

fn finish(workspace: &mut Workspace, ui: &mut Ui, gesture: Gesture, at: [f32; 2]) {
    match &gesture {
        Gesture::Move { clicked: Some(object), adds, has_moved: false, .. } => {
            if *adds {
                workspace.toggle_selected(*object);
            } else {
                workspace.select(Some(*object));
            }
        }
        // A box that was hardly drawn was a click on what it started on.
        Gesture::Collect { from, before, clicked: Some(object) }
            if is_click(&at, from, workspace.view.scene.zoom) =>
        {
            workspace.selection.clone_from(before);
            workspace.toggle_selected(*object);
        }
        Gesture::Corner { .. } => drawing::end_moving(workspace, true),
        _ => {}
    }
    let Gesture::Draw { from } = gesture else {
        workspace.watch_selection();
        return;
    };
    let tool = std::mem::replace(&mut workspace.tool, Tool::Select);
    let Tool::Form(form) = tool else {
        let id = workspace.add_object("Text", None, from, vec![new_text()]);
        ui.type_in(inspector::field_id(id, "text", "text"), "Text");
        return;
    };
    let drawn = drawn_box(workspace, ui, from, at);
    let size = drawn.half.map(|half| half * 2.0);
    // A click without dragging gives a normal size.
    let is_click = size.iter().any(|size| size * workspace.view.scene.zoom < 4.0);
    let (center, size) =
        if is_click { (from, drawing::normal_size(form)) } else { (drawn.center, size) };
    let written = form.to_text(&Objects::new());
    let shape = part("shape", &[("form", &written), ("size", &vector(size))]);
    workspace.add_object(drawing::name_of(form), None, center, vec![shape]);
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
    /// A corner of a free form.
    Corner(usize),
    /// The place between a corner of a free form and the next one.
    Between(usize, [f32; 2]),
}

/// A handle and where it is in the world.
type PlacedHandle = (Handle, [f32; 2]);

/// The handles of the selected object, if there is just one.
fn handles(workspace: &Workspace) -> Option<(u32, Bounds, Vec<PlacedHandle>)> {
    let &[object] = workspace.selection.as_slice() else { return None };
    if !pick::is_in_reach(workspace, object) {
        return None;
    }
    let sized = workspace.stage.sized(object);
    if sized == Sized::Nothing {
        return None;
    }
    let bounds = workspace.stage.bounds(object);
    let zoom = workspace.view.scene.zoom;
    let free = drawing::edited(workspace, object);
    let is_open = free.as_ref().is_some_and(|(part, _)| *part == "line")
        && !workspace.stage.is_closed_line(object);
    let has_free_size = workspace.stage.free_figure(object).is_some();
    let gap = if has_free_size { FREE_GAP } else { HANDLE_GAP } / zoom;
    // Handles do not crowd a tiny object, which would leave nothing to move it by.
    let outside = pick::large_enough(workspace, bounds).half.map(|half| half + gap);
    let mut found = Vec::new();
    if let Some((at, _)) = workspace.stage.hinge(object) {
        found.push((Handle::Hinge, at));
    }
    if let Some((_, corners)) = &free {
        found.extend(corners.iter().enumerate().map(|(place, at)| (Handle::Corner(place), *at)));
        let between = drawing::between(corners, zoom).into_iter();
        let between = between.filter(|(place, _)| !is_open || place + 1 < corners.len());
        found.extend(between.map(|(place, at)| (Handle::Between(place, at), at)));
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
        let has_room = bounds.half.iter().all(|half| half * zoom > 14.0) && !has_free_size;
        let has_sides = match sized {
            Sized::Shape | Sized::Collider => has_room,
            // Its lines can be longer or shorter, and are as high as their letters.
            Sized::Text => side[0] != 0.0 && bounds.half[0] * zoom > 14.0,
            _ => false,
        };
        let has_handle = is_corner || has_sides;
        if has_handle && !matches!(sized, Sized::Contents | Sized::Tiles | Sized::Line) {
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

fn cursor_at(workspace: &Workspace, at: [f32; 2]) -> CursorIcon {
    match handle_at(workspace, at) {
        Some((_, _, Handle::Turn | Handle::Hinge | Handle::Corner(_))) => CursorIcon::Grab,
        Some((_, _, Handle::Between(..))) => CursorIcon::Copy,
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
        None => match pick::grabbed_at(workspace, at) {
            Some(id) if !pick::starts_box(workspace, id) => CursorIcon::Move,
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
    canvas.bloom = workspace.stage.scenery.bloom;
    if workspace.view.grid && !painting::shows_own_cells(workspace) {
        draw_grid(&mut canvas, view);
    }
    lindworm_player::paint(&mut canvas, &workspace.stage.scenery, workspace.media());

    let stage = &workspace.stage;
    if workspace.view.colliders {
        for (figure, is_platform) in stage.colliders() {
            let color = ui.theme.good.opacity(if is_platform { paint::OPEN } else { 1.0 });
            paint::outline_figure(&mut canvas, &figure, 1.5 * point, color);
            for [start, end] in figure.tops().into_iter().filter(|_| is_platform) {
                canvas.shapes.push(Shape::line(start, end, 2.5 * point, ui.theme.good));
            }
        }
        painting::draw_solid(&mut canvas, workspace, 1.5 * point, ui.theme.good);
    }
    for camera in pick::objects_with(workspace, "camera").filter(|id| !stage.is_hidden(*id)) {
        let color = cameras::frame_color(workspace, ui, camera);
        paint::outline(&mut canvas, stage.bounds(camera), false, 1.0 * point, color);
    }
    if let Some(screen) = stage.screen() {
        let color = ui.theme.muted.opacity(0.9);
        paint::outline(&mut canvas, screen, false, 1.0 * point, color);
    }
    for id in pick::objects_with(workspace, "hinge").filter(|id| !stage.is_hidden(*id)) {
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
        if let Some(ground) = stage.ground_of(*id).filter(|_| !stage.is_hidden(*id)) {
            let color = ui.theme.muted.opacity(0.9);
            canvas.shapes.push(Shape::line(ground[0], ground[1], 1.0 * point, color));
        }
        if let Some((area, is_round)) = stage.emitting(*id).filter(|_| !stage.is_hidden(*id)) {
            paint::outline(&mut canvas, area, is_round, 1.0 * point, ui.theme.muted);
        }
    }
    let is_idle = view.gesture.is_none() && is_over && workspace.tool == Tool::Select;
    let under_mouse = (is_idle && handle_at(workspace, at).is_none())
        .then(|| pick::object_at(workspace, at))
        .flatten()
        // A map is under the mouse nearly everywhere.
        .filter(|id| stage.sized(*id) != Sized::Tiles);
    // Or what the mouse points at in the list of objects.
    let listed = workspace.view.tree.pointed_at.filter(|id| !stage.is_hidden(*id));
    let hovered = under_mouse.or(listed).filter(|id| !workspace.selection.contains(id));
    if let Some(hovered) = hovered {
        let color = ui.accent.opacity(0.55);
        outline_object(workspace, &mut canvas, hovered, point, color);
    }
    for id in &workspace.selection {
        outline_object(workspace, &mut canvas, *id, 1.5 * point, ui.accent);
        // The collider of a sprite would not be seen otherwise.
        if let Some(figure) = drawing::edited(workspace, *id).and_then(|(part, _)| {
            (part == "collider" && stage.sized(*id) != Sized::Collider && !stage.is_hidden(*id))
                .then(|| stage.free(*id, part))?
        }) {
            paint::outline_figure(&mut canvas, &figure, 1.5 * point, ui.theme.good);
        }
    }
    drawing::draw_refused(&mut canvas, workspace, ui, point);
    // While something is dragged, the handles would only be in the way.
    if view.gesture.is_none() && !matches!(workspace.tool, Tool::Paint | Tool::Free) {
        draw_handles(&mut canvas, workspace, ui, point);
    }
    if workspace.tool == Tool::Paint {
        painting::draw(&mut canvas, workspace, ui, is_over.then_some(at), point);
    }
    if workspace.tool == Tool::Free {
        drawing::draw(&mut canvas, workspace, ui, is_over.then_some(at), point);
    }
    match &view.gesture {
        Some(Gesture::Collect { from, .. }) => {
            let bounds = between(*from, at);
            canvas.rect(bounds.center, bounds.half, ui.accent.opacity(0.1));
            paint::outline(&mut canvas, bounds, false, point, ui.accent);
        }
        Some(Gesture::Draw { from }) => {
            if let Tool::Form(form) = workspace.tool {
                let bounds = drawn_box(workspace, ui, *from, at);
                draw_new(&mut canvas, ui, bounds, form, point);
            }
        }
        _ => {}
    }
    canvas
}

/// A form while it is drawn.
fn draw_new(canvas: &mut Canvas, ui: &Ui, bounds: Bounds, form: Form, point: f32) {
    let is_round = matches!(form, Form::Round | Form::Capsule);
    let one = Vec2::new(Fx::ONE, Fx::ONE);
    let corners = form.outline(one, &Points::default(), one).corners;
    let corners = corners.into_iter().map(lindworm_link::point).collect();
    let figure = Figure { bounds, is_round, corners };
    let corner = if is_round { bounds.half[0].min(bounds.half[1]) } else { 0.0 };
    let fill = Shape::rect(bounds.center, bounds.half, ui.accent.opacity(0.25)).rounded(corner);
    if figure.corners.is_empty() {
        canvas.shapes.push(fill);
    } else {
        canvas.form(fill, &figure.corners);
    }
    paint::outline_figure(canvas, &figure, 1.5 * point, ui.accent);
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
    let bounds = pick::large_enough(workspace, stage.bounds(id));
    if stage.sized(id) == Sized::Nothing {
        let radius = 13.0 / workspace.view.scene.zoom;
        let around = Bounds { half: [radius; 2], ..bounds };
        return paint::outline(canvas, around, true, width, color);
    }
    if stage.sized(id) == Sized::Line {
        for [start, end] in stage.line_sides(id) {
            canvas.shapes.push(Shape::line(start, end, width, color));
        }
        return;
    }
    let figure =
        stage.figure(id).unwrap_or(Figure { bounds, is_round: false, corners: Vec::new() });
    paint::outline_figure(canvas, &Figure { bounds, ..figure }, width, color);
}

fn draw_handles(canvas: &mut Canvas, workspace: &Workspace, ui: &Ui, point: f32) {
    let Some((_, bounds, handles)) = handles(workspace) else { return };
    let (fill, accent) = (ui.theme.window, ui.accent);
    for (handle, at) in handles.into_iter().rev() {
        match handle {
            // `draw_hinge` already draws a ring for every hinge.
            Handle::Hinge => {}
            Handle::Corner(_) => drawing::draw_corner(canvas, ui, at, point),
            Handle::Between(..) => drawing::draw_between(canvas, ui, at, point),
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
    let marks = pick::marks(workspace);
    let squares = pick::Squares::new(workspace, &marks);
    let selection: HashSet<u32> = workspace.selection.iter().copied().collect();
    for &(id, place) in &marks {
        let object = workspace.object(id);
        let is_selected = selection.contains(&id);
        let is_covered = squares.top_at(place).is_some_and(|top| top != id);
        if is_covered && !is_selected {
            continue;
        }
        let [x, y] = workspace.view.scene.to_window(area, place);
        let (icon, _) = object_icon(workspace, object);
        let color = if is_selected { ui.accent } else { ui.theme.muted };
        ui.icon(Rect::new(x - 8.0, y - 8.0, 16.0, 16.0), icon, 16.0, color);
        cameras::show_label(workspace, ui, id, [x, y]);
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
        let text = format!("{name}  {}", workspace.commands.text(action));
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
    show_buttons(
        workspace,
        ui,
        &mut row,
        &[Action::ToolSelect, Action::ToolBox, Action::ToolRound],
    );
    show_more_forms(workspace, ui, row.cut_left(28.0));
    row.cut_left(1.5);
    show_buttons(
        workspace,
        ui,
        &mut row,
        &[Action::ToolFree, Action::ToolLine, Action::ToolText, Action::ToolPaint],
    );
    row.cut_left(5.0);
    let line = row.cut_left(1.0);
    ui.fill(line.inset(0.0, 5.0), ui.theme.raised_hover);
    row.cut_left(5.0);
    show_buttons(workspace, ui, &mut row, &[Action::Snap, Action::Grid, Action::Colliders]);
}

fn show_buttons(workspace: &mut Workspace, ui: &mut Ui, row: &mut Rect, buttons: &[Action]) {
    for action in buttons {
        let button = row.cut_left(28.0);
        row.cut_left(1.5);
        if action_button(workspace, ui, button, *action) {
            actions::perform(workspace, ui, *action);
        }
    }
}

/// A button with a menu of the forms that are used less often. It shows the one that is
/// drawn right now.
fn show_more_forms(workspace: &mut Workspace, ui: &mut Ui, button: Rect) {
    let forms = &drawing::DRAWN[2..];
    let drawn = forms.iter().find(|(_, form, _)| workspace.tool == Tool::Form(*form));
    let icon = drawn.map_or(Icon::Shapes, |(_, form, _)| drawing::icon_of(*form));
    let menu = Id::new("more forms");
    if ui.icon_button(button, icon, "More shapes", drawn.is_some()) {
        ui.open(menu);
    }
    let entries: Vec<Entry> = forms
        .iter()
        .map(|(action, _, name)| {
            let entry = entry_for(workspace, ActionInfo::of(*action));
            Entry { text: (*name).to_owned(), ..entry }
        })
        .collect();
    if let Some(chosen) = ui.menu(menu, button, &entries) {
        actions::perform(workspace, ui, forms[chosen].0);
    }
}

/// The language of all texts, which is only shown if there is more than one.
fn show_language(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    ui.floating_box(area);
    let button = area.inset(4.0, 4.0);
    let code = workspace.shown_language().to_uppercase();
    let menu = Id::new("language of the scene view");
    if ui.button(button, lindworm_ui::Button::Plain, None, &code) {
        ui.open(menu);
    }
    ui.tip(button, "The language of the texts here, and of games that you start");
    if let Some(code) = super::languages::language_menu(workspace, ui, menu, button) {
        workspace.show_language(&code);
    }
}

/// The shape of the window in which interfaces are shown.
fn show_window(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    ui.floating_box(area);
    let button = area.inset(4.0, 4.0);
    let name = workspace.view.window.name();
    if ui.button(button, lindworm_ui::Button::Plain, None, &name) {
        actions::perform(workspace, ui, Action::ChangeWindow);
    }
    ui.tip(button, "The shape of the window. Click to see the interface in another one");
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
    ui.tip(
        row,
        "Scroll to zoom. Drag with the middle mouse button, or with Space held, to move the view",
    );
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::Controls;
    use lindworm_ui::Theme;

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn a_box_is_seen_as_long_as_a_part_of_it_is_in_the_view() {
        // 10 units in each direction at 40 points for a unit.
        let view = SceneView { area: Rect::new(0.0, 0.0, 400.0, 400.0), ..SceneView::default() };
        let sees = |center, half| view.sees(&Bounds { center, angle: 0.0, half });
        assert!(sees([0.0, 0.0], [1.0, 1.0]));
        assert!(sees([5.5, 0.0], [1.0, 1.0]), "half of it");
        assert!(sees([0.0, 0.0], [50.0, 50.0]), "larger than the view");
        assert!(sees([4.0, -4.0], [0.0, 0.0]), "an object with only a place");
        assert!(!sees([7.0, 0.0], [1.0, 1.0]));
        assert!(!sees([0.0, -7.0], [1.0, 1.0]));
    }

    #[test]
    fn the_view_moves_only_to_what_is_outside_of_it() {
        let mut view =
            SceneView { area: Rect::new(0.0, 0.0, 400.0, 400.0), ..SceneView::default() };
        let small = |center| Bounds { center, angle: 0.0, half: [1.0; 2] };
        view.bring_into_view(&small([5.5, 0.0]));
        assert_eq!(view.camera, [0.0; 2], "half of it is in the view");
        view.bring_into_view(&small([30.0, -20.0]));
        assert_eq!((view.camera, view.zoom), ([30.0, -20.0], NORMAL_ZOOM));
    }

    #[test]
    fn a_scene_with_nothing_but_a_place_is_not_zoomed_in() {
        let mut view = SceneView::default();
        let area = Rect::new(0.0, 0.0, 900.0, 600.0);
        let place = |center| Bounds { center, angle: 0.0, half: [0.0; 2] };
        view.show_all(area, &[place([3.0, 2.0])]);
        assert_eq!((view.camera, view.zoom), ([3.0, 2.0], NORMAL_ZOOM));
        view.show_all(area, &[Bounds { half: [0.5; 2], ..place([0.0; 2]) }]);
        assert_eq!(view.zoom, NORMAL_ZOOM * 3.0);
    }

    /// What is selected after the button went down at one place and up at another.
    fn drag(workspace: &mut Workspace, ui: &mut Ui, from: [f32; 2], to: [f32; 2]) -> Vec<u32> {
        workspace.view.gesture = workspace.new_gesture();
        let mut gesture = start_gesture(workspace, ui, from).unwrap();
        follow(workspace, ui, &mut gesture, to);
        finish(workspace, ui, gesture, to);
        workspace.update_stage();
        workspace.selection.clone()
    }

    #[test]
    fn arrows_move_nothing_behind_a_dialog() {
        let mut bench = Bench::empty("nudge", "Nudge");
        let workspace = &mut bench.workspace;
        let id = workspace.add_object("Box", None, [0.0; 2], vec![part("shape", &[])]);
        workspace.focus = Focus::Panels;
        let mut ui = Ui::new(Theme::default());
        let mut press_right = |workspace: &mut Workspace| {
            let screen = lindworm_app::Screen { size: [900.0, 600.0], scale: 1.0 };
            ui.begin(&Controls::default(), screen, Duration::from_millis(16));
            ui.input.keys.push(Key::Right);
            workspace.update_stage();
            show(workspace, &mut ui, Rect::new(0.0, 0.0, 900.0, 600.0));
            ui.end();
            workspace.update_stage();
            workspace.stage.position(id)[0]
        };
        workspace.view.dialogs.are_covered = true;
        assert_eq!(press_right(workspace), 0.0);
        workspace.view.dialogs.are_covered = false;
        assert!(press_right(workspace) > 0.0);
    }

    #[test]
    fn a_drag_on_a_floor_draws_a_box_and_a_click_selects_it() {
        let mut bench = Bench::empty("floor-box", "Floor box");
        let workspace = &mut bench.workspace;
        let mut ui = Ui::new(Theme::default());
        let mut add = |at, size| {
            workspace.add_object("Box", None, at, vec![part("shape", &[("size", size)])])
        };
        let (floor, wall) = (add([0.0; 2], "32 18"), add([5.0, 0.0], "2 2"));
        workspace.select(None);
        workspace.update_stage();

        assert_eq!(drag(workspace, &mut ui, [2.0, -3.0], [8.0, 3.0]), [wall]);
        assert_eq!(workspace.stage.position(floor), [0.0; 2], "the floor stays");

        assert_eq!(drag(workspace, &mut ui, [-5.0, 0.0], [-5.0, 0.05]), [floor], "a click");
        assert_eq!(drag(workspace, &mut ui, [-5.0, 0.0], [-3.0, 0.0]), [floor]);
        assert_eq!(workspace.stage.position(floor), [2.0, 0.0], "selected, it is moved");

        workspace.select(Some(wall));
        ui.input.shift = true;
        assert_eq!(drag(workspace, &mut ui, [-5.0, 0.0], [-5.0, 0.0]), [wall, floor]);
    }

    #[test]
    fn the_view_is_let_go_with_the_button_that_moves_it() {
        let mut bench = Bench::empty("let-go", "Let go");
        let workspace = &mut bench.workspace;
        let mut ui = Ui::new(Theme::default());
        ui.input.held = true;
        let mut is_moving_with = |gesture| {
            workspace.view.scene.gesture = gesture;
            workspace.view.scene.pan = Some(([0.0; 2], [0.0; 2]));
            move_view(workspace, &mut ui, Rect::default());
            workspace.view.scene.pan.is_some()
        };

        assert!(is_moving_with(None), "the left button, as Space lets it");
        // The middle button was let go, and the left one goes on with its drag.
        assert!(!is_moving_with(Some(Gesture::Draw { from: [0.0; 2] })));
    }

    #[test]
    fn a_drag_that_is_given_up_changes_nothing() {
        let mut bench = Bench::empty("put-back", "Put back");
        let workspace = &mut bench.workspace;
        let id = workspace.add_object("Box", None, [1.0, 2.0], Vec::new());
        let before = workspace.document.all().clone();
        (workspace.view.scene.before, workspace.view.gesture) = (vec![id], 7);
        workspace.update_stage();
        for x in [5.0, 9.0] {
            let step = workspace.stage.move_all(&workspace.document, &[(id, [x, 0.0])], None);
            workspace.document.apply_during(7, "Move", step);
        }
        put_back(workspace);
        assert_eq!(*workspace.document.all(), before);
        assert_eq!(workspace.selection, [id]);
        // Ctrl Y does not bring back what was given up.
        assert_eq!(workspace.document.next_redo(), None);
    }
}
