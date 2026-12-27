//! Forms: which ones can be drawn, and the tool that draws a free one, corner by corner
//! or by hand. Lines are drawn in the same way. The corners of a selected free form and the
//! points of a line are moved here as well.

use lindworm_app::CursorIcon;
use lindworm_document::Change;
use lindworm_draw::Color;
use lindworm_ui::{Icon, Id, Key, Rect, Ui};
use lindworm_world::{FieldValue, Form, Fx, Objects, Outline, Points, SceneObject, Vec2};

use super::paint::Sketch;
use super::pick::REACH;
use super::scene::{is_click, snapped};
use crate::actions::{Action, part};
use crate::findings::forget;
use crate::outline::{self, At, MOST_TRACED};
use crate::stage::{Figure, points_text, set, snap, vector};
use crate::workspace::{Tool, Workspace};

/// The tools that draw a form with one drag, and what the new object is called.
pub const DRAWN: [(Action, Form, &str); 7] = [
    (Action::ToolBox, Form::Box, "Box"),
    (Action::ToolRound, Form::Round, "Circle"),
    (Action::ToolCapsule, Form::Capsule, "Capsule"),
    (Action::ToolTriangle, Form::Triangle, "Triangle"),
    (Action::ToolRamp, Form::Ramp, "Ramp"),
    (Action::ToolDiamond, Form::Diamond, "Diamond"),
    (Action::ToolHexagon, Form::Hexagon, "Hexagon"),
];
/// A line drawn by hand is this close to its corners, in points.
const HAND: f64 = 3.0;
/// Between two corners closer than this, in points, there is no room for another handle.
const LEAST_SIDE: f64 = 26.0;
const CROSSED: &str = "The lines of a form cannot cross or touch each other.";

#[derive(Default)]
pub struct Drawing {
    /// The corners so far, in the world.
    corners: Vec<At>,
    /// What was drawn since the button went down.
    line: Vec<At>,
    /// The component of an object that gets the form. Without it, a new object does.
    target: Option<(u32, String)>,
    /// A line is drawn, and not a form.
    is_line: bool,
    /// The component whose corners are moved, if both the shape and the collider of an
    /// object are free forms.
    edited: Option<(u32, String)>,
    /// Where corners were moved to, but cannot stay because lines cross.
    refused: Vec<At>,
}

/// The form that a tool draws, with the name of the new object.
pub fn drawn_by(action: Action) -> Option<(Form, &'static str)> {
    DRAWN.iter().find(|(tool, ..)| *tool == action).map(|(_, form, name)| (*form, *name))
}

pub fn name_of(form: Form) -> &'static str {
    let found = DRAWN.iter().find(|(_, known, _)| *known == form);
    found.map_or("Shape", |(.., name)| name)
}

/// What a click without a drag draws.
pub fn normal_size(form: Form) -> At {
    match form {
        Form::Capsule => [1.0, 2.0],
        Form::Ramp => [2.0, 1.0],
        // All of its sides are equally long.
        Form::Hexagon => [1.155, 1.0],
        _ => [1.0, 1.0],
    }
}

pub fn icon_of(form: Form) -> Icon {
    match form {
        Form::Box => Icon::Stop,
        Form::Round => Icon::Circle,
        Form::Capsule => Icon::Capsule,
        Form::Triangle => Icon::Triangle,
        Form::Ramp => Icon::Ramp,
        Form::Diamond => Icon::Diamond,
        Form::Hexagon => Icon::Hexagon,
        Form::Free => Icon::Free,
    }
}

/// The form of the shape of an object.
pub fn form_of(object: &SceneObject) -> Option<Form> {
    use lindworm_world::{FieldValue, Objects};
    let written = object.part("shape")?.field("form");
    let read = written.and_then(|text| Form::from_text(text, &Objects::new()));
    Some(read.unwrap_or_default())
}

/// Draws a new object, or anew what a component of the selected one goes around.
pub fn start(workspace: &mut Workspace, component: Option<&str>) {
    let object = workspace.selection.first().copied();
    let target = object.zip(component.map(str::to_owned));
    let edited = workspace.view.drawing.edited.take();
    let is_line = component == Some("line");
    workspace.view.drawing = Drawing { target, is_line, edited, ..Drawing::default() };
    workspace.tool = Tool::Free;
}

/// Draws a new object with a line.
pub fn start_line(workspace: &mut Workspace) {
    start(workspace, None);
    workspace.view.drawing.is_line = true;
}

/// Whether what is drawn, or was drawn last, is a line.
pub fn is_line(workspace: &Workspace) -> bool {
    workspace.view.drawing.is_line
}

/// How many points it needs at least.
fn least(is_line: bool) -> usize {
    if is_line { 2 } else { 3 }
}

/// Goes back to selecting. What was drawn so far is gone.
pub fn stop(workspace: &mut Workspace) {
    let drawing = &mut workspace.view.drawing;
    (drawing.corners, drawing.line, drawing.target) = (Vec::new(), Vec::new(), None);
    workspace.tool = Tool::Select;
}

/// Throws away what was drawn so far, to draw it again.
pub fn start_over(workspace: &mut Workspace) {
    workspace.view.drawing.corners.clear();
    workspace.view.drawing.line.clear();
}

/// Whether a form was started that Esc would throw away.
pub fn has_begun(workspace: &Workspace) -> bool {
    workspace.tool == Tool::Free && !workspace.view.drawing.corners.is_empty()
}

/// What the mouse does over the scene while a free form is drawn.
pub fn use_mouse(workspace: &mut Workspace, ui: &mut Ui, area: Rect, at: At) {
    if ui.hovers(area) {
        ui.cursor = CursorIcon::Crosshair;
    }
    // Nothing is clicked any more once something is dragged, so this comes first.
    let is_pressed = ui.clicks(area);
    // Dragging also keeps the mouse from other parts of the window.
    ui.drags(Id::new("scene"), area);
    let has_keys = !ui.is_typing() && workspace.view.dialogs.are_closed();
    if has_keys && ui.input.key(Key::Enter) {
        return finish(workspace, ui, false);
    }
    let takes_back =
        ui.hovers(area) && ui.input.right_clicked || has_keys && ui.input.key(Key::Backspace);
    if takes_back {
        workspace.view.drawing.corners.pop();
        return;
    }
    if is_pressed {
        let closes = is_at_start(workspace, ui, at);
        let count = workspace.view.drawing.corners.len();
        if (closes || ui.input.double_clicked) && count >= least(is_line(workspace)) {
            return finish(workspace, ui, closes);
        }
        workspace.view.drawing.line = vec![at];
        return;
    }
    let zoom = workspace.view.scene.zoom();
    let line = &mut workspace.view.drawing.line;
    let Some(last) = line.last() else { return };
    if (at[0] - last[0]).hypot(at[1] - last[1]) * zoom > 2.0 {
        line.push(at);
    }
    if !ui.input.held {
        let line = std::mem::take(line);
        let is_line = line.iter().any(|on| !is_click(on, &line[0], zoom));
        if is_line {
            add_line(workspace, ui, &line);
        } else {
            add_corner(workspace, snapped(workspace, ui, line[0]));
        }
    }
}

/// Whether the mouse is at the first corner, or snaps to it, so that a click closes the
/// form.
fn is_at_start(workspace: &Workspace, ui: &Ui, at: At) -> bool {
    let corners = &workspace.view.drawing.corners;
    let reach = REACH * 1.5 / workspace.view.scene.zoom();
    let goal = snapped(workspace, ui, at);
    let is_near = |start: &At| goal == *start || (at[0] - start[0]).hypot(at[1] - start[1]) < reach;
    corners.len() >= 3 && corners.first().is_some_and(is_near)
}

fn add_corner(workspace: &mut Workspace, at: At) {
    let Drawing { corners, is_line, .. } = &mut workspace.view.drawing;
    if corners.last() == Some(&at) {
        return;
    }
    corners.push(at);
    let most = Points::MOST as usize;
    if corners.len() > most && !*is_line {
        corners.pop();
        workspace.complain(format!("A form has no more than {most} corners."));
    }
}

/// What is drawn by hand is a whole form or line if nothing was there before. Otherwise it goes
/// on from the last corner.
fn add_line(workspace: &mut Workspace, ui: &Ui, line: &[At]) {
    let closeness = HAND / workspace.view.scene.zoom();
    let (is_first, is_line) = (workspace.view.drawing.corners.is_empty(), is_line(workspace));
    if !is_first || is_line {
        for at in outline::open_simplified(line, closeness) {
            add_corner(workspace, at);
        }
        if is_first {
            finish(workspace, ui, false);
        }
        return;
    }
    let found = outline::few(&outline::largest_loop(line), closeness, Points::MOST as usize);
    match found {
        Some(corners) => {
            workspace.view.drawing.corners = corners;
            finish(workspace, ui, true);
        }
        None => workspace.complain("Draw around something, or click corner by corner."),
    }
}

/// Gives the form or the line to the object that it was drawn for, or makes one. Only lines can
/// stay open.
fn finish(workspace: &mut Workspace, ui: &Ui, closes: bool) {
    let corners = workspace.view.drawing.corners.clone();
    if is_line(workspace) {
        return finish_line(workspace, &corners, closes);
    }
    if corners.len() < 3 {
        return workspace.complain("A form needs at least three corners.");
    }
    let target = workspace.view.drawing.target.clone();
    let target = target.filter(|(id, _)| workspace.document.scene().get(*id).is_some());
    if let Some((id, component)) = target {
        if !workspace.stage.accepts(id, &corners) {
            return workspace.complain(CROSSED);
        }
        let changes = workspace.stage.go_around(id, &component, &corners);
        workspace.document.apply("Draw form", changes);
        workspace.view.drawing.edited = Some((id, component));
        return stop(workspace);
    }
    let step = workspace.view.scene.grid_step();
    let is_snapped = workspace.snap != ui.input.command;
    let middle = outline::middle(&corners);
    let middle = middle.map(|part| snap(part, if is_snapped { step } else { 0.01 }));
    let points: Vec<At> = corners.iter().map(|at| [at[0] - middle[0], at[1] - middle[1]]).collect();
    if !outline::is_form(&points) {
        return workspace.complain(CROSSED);
    }
    let shape = part("shape", &[("form", "Free"), ("points", &points_text(&points))]);
    workspace.add_object(name_of(Form::Free), None, middle, vec![shape]);
    stop(workspace);
}

/// The object of a new line is where it starts.
fn finish_line(workspace: &mut Workspace, points: &[At], closes: bool) {
    let &[start, _, ..] = points else {
        return workspace.complain("A line needs at least two points.");
    };
    let target = workspace.view.drawing.target.clone();
    let target = target.filter(|(id, _)| workspace.document.scene().get(*id).is_some());
    let closed = if closes { "true" } else { "false" };
    if let Some((id, component)) = target {
        let mut changes = workspace.stage.go_through(id, points);
        changes.push(set(id, &component, "closed", closed.to_owned()));
        workspace.document.apply("Draw line", changes);
    } else {
        let inner: Vec<At> = points.iter().map(|at| [at[0] - start[0], at[1] - start[1]]).collect();
        let points = points_text(&inner);
        let line = part("line", &[("points", points.as_str()), ("closed", closed)]);
        workspace.add_object("Line", None, start, vec![line]);
    }
    stop(workspace);
}

/// What was drawn so far, with the line to the mouse.
pub fn draw(sketch: &mut Sketch, workspace: &Workspace, ui: &Ui, at: Option<At>) {
    let Drawing { corners, line, .. } = &workspace.view.drawing;
    for pair in corners.windows(2).chain(line.windows(2)) {
        sketch.line(pair[0], pair[1], 1.5, ui.accent);
    }
    let closes = at.is_some_and(|at| is_at_start(workspace, ui, at));
    if let (Some(last), Some(at)) = (corners.last(), at) {
        let to = match (line.first(), closes) {
            (Some(start), _) => *start,
            (None, true) => corners[0],
            (None, false) => snapped(workspace, ui, at),
        };
        sketch.line(*last, to, 1.5, ui.accent.opacity(0.6));
    }
    for corner in corners {
        draw_corner(sketch, ui, *corner);
    }
    if let Some(first) = corners.first().filter(|_| closes) {
        sketch.ring(*first, 9.0, Color::CLEAR, ui.accent);
    }
}

/// The handle of a corner.
pub fn draw_corner(sketch: &mut Sketch, ui: &Ui, at: At) {
    sketch.ring(at, 4.5, ui.theme.window, ui.accent);
}

/// The smaller handle between two corners, which makes another one.
pub fn draw_between(sketch: &mut Sketch, ui: &Ui, at: At) {
    sketch.dot(at, 2.5, ui.accent.opacity(0.75));
}

/// The free form of an object whose corners can be moved: the component and its corners
/// in the world.
pub fn edited(workspace: &Workspace, id: u32) -> Option<(&'static str, Vec<At>)> {
    let is_chosen = |component: &str| {
        let edited = workspace.view.drawing.edited.as_ref();
        edited.is_some_and(|(object, chosen)| *object == id && chosen == component)
    };
    let mut components = ["shape", "collider", "line"];
    // The shape goes first, unless the collider was chosen.
    components.sort_by_key(|component| !is_chosen(component));
    components.into_iter().find_map(|component| {
        let corners = workspace.stage.corners(id, component)?;
        Some((component, corners))
    })
}

/// Shows the corners of this component from now on.
pub fn choose(workspace: &mut Workspace, component: &str) {
    let object = workspace.selection.first().copied();
    workspace.view.drawing.edited = object.zip(Some(component.to_owned()));
}

/// The places between corners that are far enough from each other, with the number of the
/// corner before.
pub fn between(corners: &[At], zoom: f64) -> Vec<(usize, At)> {
    let next = corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next).enumerate();
    let long = sides.filter(|(_, (a, b))| (a[0] - b[0]).hypot(a[1] - b[1]) * zoom >= LEAST_SIDE);
    long.map(|(place, (a, b))| (place, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])).collect()
}

/// Puts the corners of a component where they were dragged to, if that makes a form.
/// Otherwise they are only drawn.
pub fn move_corners(workspace: &mut Workspace, id: u32, component: &str, corners: &[At]) {
    if component != "line" && !workspace.stage.accepts(id, corners) {
        workspace.view.drawing.refused = corners.to_vec();
        return;
    }
    workspace.view.drawing.refused.clear();
    let (changes, what) = match component {
        "line" => (workspace.stage.move_points(id, corners), "point"),
        _ => (workspace.stage.go_around(id, component, corners), "corner"),
    };
    let name = format!("Move {what} of {}", workspace.selection_name());
    workspace.document.apply_during(workspace.view.gesture, &name, changes);
}

/// Forgets what could not stay, and says why if the button was let go there.
pub fn end_moving(workspace: &mut Workspace, is_let_go: bool) {
    let refused = std::mem::take(&mut workspace.view.drawing.refused);
    if is_let_go && !refused.is_empty() {
        workspace.complain(CROSSED);
    }
}

pub fn draw_refused(sketch: &mut Sketch, workspace: &Workspace, ui: &Ui) {
    let refused = &workspace.view.drawing.refused;
    for (from, to) in refused.iter().zip(refused.iter().cycle().skip(1)) {
        sketch.line(*from, *to, 1.5, ui.theme.bad);
    }
}

/// Takes one corner away.
pub fn remove_corner(workspace: &mut Workspace, id: u32, place: usize) {
    let Some((component, mut corners)) = edited(workspace, id) else { return };
    if component == "line" {
        return remove_point(workspace, id, place);
    }
    if corners.len() <= 3 {
        return workspace.complain("A form needs at least three corners.");
    }
    corners.remove(place);
    if !workspace.stage.accepts(id, &corners) {
        return workspace.complain("Without this corner, lines of the form would cross.");
    }
    let changes = workspace.stage.go_around(id, component, &corners);
    workspace.document.apply(&format!("Remove corner of {}", workspace.selection_name()), changes);
}

fn remove_point(workspace: &mut Workspace, id: u32, place: usize) {
    let Some(mut points) = workspace.stage.points_of_line(id) else { return };
    if points.len() <= 2 {
        return workspace.complain("A line needs at least two points.");
    }
    points.remove(place);
    let changes = workspace.stage.go_through(id, &points);
    workspace.document.apply(&format!("Remove point of {}", workspace.selection_name()), changes);
}

/// Gives the selected objects another form. What is on the screen stays where it is.
pub fn change_form(workspace: &mut Workspace, component: &str, form: &str) {
    let mut changes = Vec::new();
    for id in workspace.selection.clone() {
        changes.extend(match form {
            "Free" => become_free(workspace, id, component),
            _ => become_fixed(workspace, id, component, form),
        });
    }
    workspace.document.apply("Change form", changes);
}

/// A free form begins as what was there before. The points that were left behind come
/// back only if the object still has the form and size that it got from them.
fn become_free(workspace: &Workspace, id: u32, component: &str) -> Vec<Change> {
    let is_kept = form_now(workspace, id, component).as_deref() == Some("Free")
        || has_size_of_points(workspace, id, component);
    let corners = workspace.stage.corners_like(id, component).filter(|_| !is_kept);
    match corners {
        Some(corners) => workspace.stage.go_around(id, component, &corners),
        None => vec![set(id, component, "form", "Free".to_owned())],
    }
}

/// A free form leaves its size behind. Its points are kept until the form changes once
/// more, as they are not what the object looks like then.
fn become_fixed(workspace: &Workspace, id: u32, component: &str, form: &str) -> Vec<Change> {
    let mut changes = vec![set(id, component, "form", form.to_owned())];
    let Some(Figure { bounds, .. }) = workspace.stage.free(id, component) else {
        if form_now(workspace, id, component).is_some_and(|now| now != form) {
            changes.extend(without_points(workspace, id, component));
        }
        return changes;
    };
    let size = workspace.stage.unscaled(id, bounds.half.map(|half| half * 2.0));
    changes.push(set(id, component, "size", vector(size)));
    if can_move(workspace, id, component) {
        let goal = workspace.stage.place_for(id, component, bounds);
        changes.extend(move_to_middle(workspace, id, component, goal));
    }
    changes
}

/// The form that a component of an object has, also if it is the default.
fn form_now(workspace: &Workspace, id: u32, component: &str) -> Option<String> {
    let object = workspace.document.whole(workspace.object(id)?);
    let written = object.part(component)?.field("form");
    Some(written.unwrap_or("Box").to_owned())
}

/// The middle and the size of what the points of a component go around, as far as the
/// object has any.
fn points_outline(object: &SceneObject, component: &str) -> Option<(Points, Outline)> {
    let points = Points::parse(object.part(component)?.field("points")?).ok()?;
    let one = Vec2::new(Fx::ONE, Fx::ONE);
    let outline = Form::Free.outline(one, &points, one);
    (!points.is_empty()).then_some((points, outline))
}

/// Whether width and height are still those of the points.
fn has_size_of_points(workspace: &Workspace, id: u32, component: &str) -> bool {
    let Some(object) = workspace.object(id).filter(|_| workspace.stage.has_points(id, component))
    else {
        return false;
    };
    let object = workspace.document.whole(object);
    let Some((_, outline)) = points_outline(&object, component) else { return false };
    let written = object.part(component).and_then(|part| part.field("size"));
    let size = Vec2::from_text(written.unwrap_or("1 1"), &Objects::new());
    let [size, around] = [size.unwrap_or(Vec2::ZERO), outline.size].map(lindworm_link::exact_point);
    // Both are written with three digits after the point.
    (0..2).all(|axis| (size[axis] - around[axis]).abs() < 0.01)
}

/// Takes the points of a component away. A copy would get those of its scene back, so it
/// gets none.
fn without_points(workspace: &Workspace, id: u32, component: &str) -> Option<Change> {
    let object = workspace.object(id).filter(|_| workspace.stage.has_points(id, component))?;
    Some(if object.from.is_some() {
        set(id, component, "points", String::new())
    } else {
        forget(id, component, "points")
    })
}

/// Whether moving an object moves nothing on the screen that cannot be moved back.
fn can_move(workspace: &Workspace, id: u32, changed: &str) -> bool {
    let Some(object) = workspace.object(id) else { return false };
    let is_outer = workspace.document.scene().objects.iter().any(|other| other.parent == Some(id));
    let seen = [
        "sprite",
        "text",
        "camera",
        "tiles",
        "hinge",
        "rail",
        "rope",
        "acoustics",
        "particles",
        "line",
        "trail",
        "drawing",
    ];
    let is_seen = seen.iter().any(|name| object.part(name).is_some());
    // A free form can be moved back with its points. Other forms are around the object.
    let is_left = ["shape", "collider"].iter().any(|name| {
        *name != changed && object.part(name).is_some() && workspace.stage.free(id, name).is_none()
    });
    // What is inside of a copy comes from its scene.
    object.from.is_none() && !is_outer && !is_seen && !is_left
}

/// Moves an object to the middle of its free form, and all points back by as much, so
/// that free forms stay where they are.
fn move_to_middle(workspace: &Workspace, id: u32, component: &str, middle: At) -> Vec<Change> {
    let Some(object) = workspace.object(id) else { return Vec::new() };
    let shift = points_outline(object, component).map_or(Vec2::ZERO, |(_, outline)| outline.middle);
    if shift == Vec2::ZERO {
        return Vec::new();
    }
    let mut changes = workspace.stage.move_all(&workspace.document, &[(id, middle)], None);
    for name in ["shape", "collider"] {
        let Some((points, _)) = points_outline(object, name) else { continue };
        let moved: Vec<At> =
            points.iter().map(|at| lindworm_link::exact_point(at - shift)).collect();
        changes.push(set(id, name, "points", points_text(&moved)));
    }
    changes
}

/// Goes around what the picture of the selected objects shows. Those for which that
/// cannot be done are named.
pub fn trace(workspace: &mut Workspace, component: &str) {
    let mut changes = Vec::new();
    let mut failed = Vec::new();
    for id in workspace.selection.clone() {
        let found = workspace.stage.traced(id, &workspace.pictures.loaded, MOST_TRACED);
        match found {
            Ok(corners) => changes.extend(workspace.stage.go_around(id, component, &corners)),
            Err(problem) => {
                let name = workspace.object(id).map_or("", |object| object.name.as_str());
                failed.push(format!("{name}: {problem}"));
            }
        }
    }
    workspace.document.apply("Find the outline", changes);
    choose(workspace, component);
    if !failed.is_empty() {
        workspace.complain(format!("No outline for {}.", failed.join("; ")));
    }
}

/// Leaves out the corners that matter least, about a quarter of them.
pub fn fewer_corners(workspace: &mut Workspace, component: &str) {
    let mut changes = Vec::new();
    for id in workspace.selection.clone() {
        let Some(corners) = workspace.stage.corners(id, component) else { continue };
        let most = (corners.len() * 3 / 4).max(3);
        if let Some(fewer) = outline::few(&corners, 0.0, most).filter(|_| most < corners.len()) {
            changes.extend(workspace.stage.go_around(id, component, &fewer));
        }
    }
    workspace.document.apply("Fewer corners", changes);
}

#[cfg(test)]
mod tests {
    use lindworm_ui::Theme;

    use super::*;
    use crate::pictures::tests::write;
    use crate::trial::Bench;

    fn field(workspace: &Workspace, component: &str, field: &str) -> String {
        let object = workspace.first_whole().unwrap();
        object.part(component).unwrap().field(field).unwrap_or_default().to_owned()
    }

    #[test]
    fn corners_make_a_new_object_on_the_grid() {
        let mut bench = Bench::empty("corners", "Corners");
        let (workspace, ui) = (&mut bench.workspace, Ui::new(Theme::default()));
        start(workspace, None);
        for at in [[10.0, 0.0], [14.0, 0.0], [14.0, 0.0], [14.0, 3.0], [10.0, 3.0]] {
            add_corner(workspace, at);
        }
        assert!(has_begun(workspace) && is_at_start(workspace, &ui, [10.1, 0.0]));
        finish(workspace, &ui, false);
        assert_eq!(workspace.tool, Tool::Select);
        assert_eq!(field(workspace, "place", "position"), "12 1.5", "its middle");
        assert_eq!(field(workspace, "shape", "points"), "-2 -1.5, 2 -1.5, 2 1.5, -2 1.5");
    }

    #[test]
    fn a_line_by_hand_becomes_a_form_with_a_few_corners() {
        let mut bench = Bench::empty("by-hand", "By hand");
        let (workspace, ui) = (&mut bench.workspace, Ui::new(Theme::default()));
        start(workspace, None);
        let angle = |step: u8| f64::from(step) / 30.0;
        let line: Vec<At> =
            (0..200).map(|step| [angle(step).cos() * 5.0, angle(step).sin() * 3.0]).collect();
        add_line(workspace, &ui, &line);
        let points = Points::parse(&field(workspace, "shape", "points")).unwrap();
        assert!((8..=30).contains(&points.iter().count()), "{points:?}");
    }

    #[test]
    fn a_line_starts_at_its_object_and_can_be_drawn_anew() {
        let mut bench = Bench::empty("drawn-line", "Drawn line");
        let (workspace, ui) = (&mut bench.workspace, Ui::new(Theme::default()));
        let click = |workspace: &mut Workspace, points: &[At]| {
            points.iter().for_each(|at| add_corner(workspace, *at));
        };
        start_line(workspace);
        click(workspace, &[[3.0, 1.0]]);
        finish(workspace, &ui, false);
        assert!(workspace.document.scene().objects.is_empty(), "one point is no line");
        // It may cross itself.
        click(workspace, &[[5.0, 1.0], [3.0, 3.0], [5.0, 3.0]]);
        finish(workspace, &ui, false);
        assert_eq!(field(workspace, "place", "position"), "3 1");
        assert_eq!(field(workspace, "line", "points"), "0 0, 2 0, 0 2, 2 2");
        assert_eq!(field(workspace, "line", "closed"), "false");

        workspace.update_stage();
        start(workspace, Some("line"));
        click(workspace, &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]);
        assert!(is_at_start(workspace, &ui, [0.0, 0.0]));
        finish(workspace, &ui, true);
        assert_eq!(field(workspace, "place", "position"), "3 1", "the object stays");
        assert_eq!(field(workspace, "line", "points"), "-3 -1, 1 -1, 1 3");
        assert_eq!(field(workspace, "line", "closed"), "true");
        assert_eq!(workspace.document.scene().objects.len(), 1);
    }

    #[test]
    fn a_form_and_a_line_take_different_numbers_of_points() {
        let mut bench = Bench::empty("many-points", "Many points");
        let workspace = &mut bench.workspace;
        let most = Points::MOST as usize;
        for (starts, expected) in [(false, most), (true, most + 9)] {
            start(workspace, None);
            workspace.view.drawing.is_line = starts;
            for x in 0..most + 9 {
                add_corner(workspace, [x as f64, 0.0]);
            }
            assert_eq!(workspace.view.drawing.corners.len(), expected);
        }
    }

    #[test]
    fn lines_that_cross_change_nothing() {
        let mut bench = Bench::empty("crossed", "Crossed");
        let (workspace, ui) = (&mut bench.workspace, Ui::new(Theme::default()));
        start(workspace, None);
        for at in [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 3.0]] {
            add_corner(workspace, at);
        }
        finish(workspace, &ui, false);
        assert_eq!(workspace.tool, Tool::Free, "it can still be repaired");
        assert!(workspace.document.scene().objects.is_empty());
        workspace.view.drawing.corners.pop();
        finish(workspace, &ui, false);
        workspace.update_stage();
        let id = workspace.selection[0];
        let before = field(workspace, "shape", "points");
        let (component, mut corners) = edited(workspace, id).unwrap();
        corners.insert(1, [5.0, -5.0]);
        corners.insert(2, [5.0, 5.0]);
        corners.insert(3, [0.0, -5.0]);
        move_corners(workspace, id, component, &corners);
        assert_eq!(field(workspace, "shape", "points"), before);
        assert!(!workspace.view.drawing.refused.is_empty());
        end_moving(workspace, true);
        remove_corner(workspace, id, 0);
        assert_eq!(field(workspace, "shape", "points"), before, "three have to stay");
    }

    #[test]
    fn a_form_keeps_its_look_when_it_becomes_free_and_back() {
        let mut bench = Bench::empty("become-free", "Become free");
        let workspace = &mut bench.workspace;
        workspace.add_object("Box", None, [1.0, 1.0], vec![part("shape", &[("size", "4 2")])]);
        workspace.add_component("collider");
        workspace.update_stage();
        change_form(workspace, "shape", "Free");
        assert_eq!(field(workspace, "shape", "points"), "-2 1, 2 1, 2 -1, -2 -1");
        assert_eq!(field(workspace, "collider", "points"), "-2 1, 2 1, 2 -1, -2 -1");
        workspace.update_stage();
        let (_, mut corners) = edited(workspace, workspace.selection[0]).unwrap();
        corners[1][0] += 2.0;
        move_corners(workspace, workspace.selection[0], "shape", &corners);
        workspace.update_stage();
        change_form(workspace, "shape", "Ramp");
        assert_eq!(field(workspace, "shape", "size"), "6 2");
        workspace.update_stage();
        change_form(workspace, "shape", "Free");
        // The ramp was put in the middle of the points, and they stayed in place.
        assert_eq!(field(workspace, "place", "position"), "2 1");
        assert_eq!(field(workspace, "shape", "points"), "-3 1, 3 1, 1 -1, -3 -1", "kept");
    }

    /// An object with a free shape that is not centered on it.
    fn lopsided(bench: &mut Bench) -> u32 {
        let workspace = &mut bench.workspace;
        let points = "0 0, 4 0, 4 2";
        let shape = part("shape", &[("form", "Free"), ("points", points)]);
        let id = workspace.add_object("Ramp", None, [10.0, 5.0], vec![shape]);
        workspace.update_stage();
        id
    }

    fn change(bench: &mut Bench, component: &str, form: &str) {
        change_form(&mut bench.workspace, component, form);
        bench.workspace.update_stage();
    }

    #[test]
    fn a_collider_with_an_offset_stays_where_it_is_in_another_form() {
        let mut bench = Bench::empty("offset-form", "Offset form");
        // Not centered on its object, and beside it by the offset.
        let fields = [("form", "Free"), ("points", "0 0, 4 0, 4 2"), ("offset", "0 -1")];
        let workspace = &mut bench.workspace;
        workspace.add_object("Ramp", None, [10.0, 5.0], vec![part("collider", &fields)]);
        workspace.update_stage();
        let id = workspace.selection[0];
        let before = workspace.stage.bounds(id).center;
        change(&mut bench, "collider", "Box");
        let after = bench.workspace.stage.bounds(id).center;
        let is_close = (0..2).all(|axis| (before[axis] - after[axis]).abs() < 0.001);
        assert!(is_close, "{before:?} {after:?}");
    }

    #[test]
    fn old_points_do_not_come_back_once_form_or_size_changed() {
        let mut bench = Bench::empty("old-points", "Old points");
        lopsided(&mut bench);
        change(&mut bench, "shape", "Box");
        let resize = [set(bench.workspace.selection[0], "shape", "size", "1 3".to_owned())];
        bench.workspace.document.apply("Resize", resize);
        bench.workspace.update_stage();
        change(&mut bench, "shape", "Free");
        let points = field(&bench.workspace, "shape", "points");
        assert_eq!(points, "-0.5 1.5, 0.5 1.5, 0.5 -1.5, -0.5 -1.5", "as the box");
        // Another form of the same size.
        change(&mut bench, "shape", "Box");
        change(&mut bench, "shape", "Diamond");
        change(&mut bench, "shape", "Free");
        let points = field(&bench.workspace, "shape", "points");
        assert_eq!(points.split(", ").count(), 4, "{points}");
        assert!(points.contains("0 -1.5"), "as the diamond: {points}");
    }

    #[test]
    fn a_free_form_stays_where_it_is_when_it_gets_another_form() {
        let mut bench = Bench::empty("stays", "Stays");
        let id = lopsided(&mut bench);
        bench.workspace.add_component("collider");
        bench.workspace.update_stage();
        let before = bench.workspace.stage.bounds(id).center;
        let corners = bench.workspace.stage.corners(id, "collider");
        change(&mut bench, "shape", "Box");
        assert_eq!(bench.workspace.stage.bounds(id).center, before);
        assert_eq!(bench.workspace.stage.corners(id, "collider"), corners, "it stays too");

        // What is inside of it would move with it.
        let id = lopsided(&mut bench);
        bench.workspace.add_object("Inside", Some(id), [0.0; 2], Vec::new());
        bench.workspace.select(Some(id));
        bench.workspace.update_stage();
        change(&mut bench, "shape", "Box");
        assert_eq!(bench.workspace.stage.position(id), [10.0, 5.0]);

        // So would its fire.
        let id = lopsided(&mut bench);
        bench.workspace.select(Some(id));
        bench.workspace.add_component("particles");
        bench.workspace.update_stage();
        change(&mut bench, "shape", "Box");
        assert_eq!(bench.workspace.stage.position(id), [10.0, 5.0]);
    }

    /// Writes a picture that nothing can be seen in.
    fn write_blank(path: &std::path::Path) {
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, 16, 16);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[0; 16 * 16 * 4]).unwrap();
    }

    #[test]
    fn a_blank_picture_does_not_keep_the_others_from_being_traced() {
        let mut bench = Bench::empty("trace-some", "Trace some");
        write(&bench.workspace.folder, "rock.png", 16, 16);
        write_blank(&bench.root.join("pictures/blank.png"));
        let workspace = &mut bench.workspace;
        workspace.look_at_files();
        let ids = ["blank.png", "rock.png"].map(|picture| {
            workspace.add_picture_object(picture, [0.0; 2]);
            workspace.add_component("collider");
            workspace.selection[0]
        });
        workspace.selection = ids.to_vec();
        workspace.update_stage();
        trace(workspace, "collider");
        let is_traced = |workspace: &Workspace, id| {
            let collider = workspace.document.scene().get(id).unwrap().part("collider");
            collider.is_some_and(|collider| collider.field("points").is_some())
        };
        assert!(!is_traced(workspace, ids[0]) && is_traced(workspace, ids[1]));
        let notice = workspace.notice.as_ref().expect("it names the other");
        assert!(notice.text.contains("blank"), "{}", notice.text);
        workspace.undo().unwrap();
        assert!(!is_traced(workspace, ids[1]), "one step");
    }

    #[test]
    fn a_new_collider_fits_the_shape() {
        let mut bench = Bench::empty("fits", "Fits");
        let workspace = &mut bench.workspace;
        let mut add = |fields: &[(&str, &str)]| {
            workspace.add_object("It", None, [0.0; 2], vec![part("shape", fields)]);
            workspace.add_component("collider");
            let collider = workspace.first_whole().unwrap().part("collider").unwrap().clone();
            collider.fields.into_iter().map(|(_, value)| value).collect::<Vec<_>>()
        };
        assert_eq!(
            add(&[("form", "Round"), ("size", "2 2"), ("color", "ff0000")]),
            ["Round", "2 2"]
        );
        assert_eq!(add(&[("form", "Round"), ("size", "1 2")]), ["Capsule", "1 2"]);
        let points = "0 0, 2 0, 0 2";
        assert_eq!(add(&[("form", "Free"), ("points", points)]), ["Free", points]);
    }
}
