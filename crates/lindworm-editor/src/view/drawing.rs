//! Forms: which ones can be drawn, and the tool that draws a free one, corner by corner
//! or by hand. The corners of a selected free form are moved here as well.

use lindworm_app::CursorIcon;
use lindworm_draw::{Canvas, Color, Shape};
use lindworm_ui::{Icon, Id, Key, Rect, Ui};
use lindworm_world::{Form, Points, SceneObject};

use super::pick::REACH;
use super::scene::{is_click, snapped};
use crate::actions::{Action, part};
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
const HAND: f32 = 3.0;
/// Between two corners closer than this, in points, there is no room for another handle.
const LEAST_SIDE: f32 = 26.0;
const CROSSED: &str = "The lines of a form cannot cross or touch each other.";

#[derive(Default)]
pub struct Drawing {
    /// The corners so far, in the world.
    corners: Vec<At>,
    /// What was drawn since the button went down.
    line: Vec<At>,
    /// The component of an object that gets the form. Without it, a new object does.
    target: Option<(u32, String)>,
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
    workspace.view.drawing = Drawing { target, edited, ..Drawing::default() };
    workspace.tool = Tool::Free;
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
    if !ui.is_typing() && ui.input.key(Key::Enter) {
        return finish(workspace, ui);
    }
    let takes_back = ui.hovers(area) && ui.input.right_clicked
        || !ui.is_typing() && ui.input.key(Key::Backspace);
    if takes_back {
        workspace.view.drawing.corners.pop();
        return;
    }
    if is_pressed {
        let closes = is_at_start(workspace, ui, at) || ui.input.double_clicked;
        if closes && workspace.view.drawing.corners.len() >= 3 {
            return finish(workspace, ui);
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
    let corners = &mut workspace.view.drawing.corners;
    if corners.last() == Some(&at) {
        return;
    }
    corners.push(at);
    let most = Points::MOST as usize;
    if corners.len() > most {
        corners.pop();
        workspace.complain(format!("A form has no more than {most} corners."));
    }
}

/// A line drawn by hand is a whole form if nothing was there before. Otherwise it goes on
/// from the last corner.
fn add_line(workspace: &mut Workspace, ui: &Ui, line: &[At]) {
    let closeness = HAND / workspace.view.scene.zoom();
    if !workspace.view.drawing.corners.is_empty() {
        for at in outline::open_simplified(line, closeness) {
            add_corner(workspace, at);
        }
        return;
    }
    let found = outline::few(&outline::largest_loop(line), closeness, Points::MOST as usize);
    match found {
        Some(corners) => {
            workspace.view.drawing.corners = corners;
            finish(workspace, ui);
        }
        None => workspace.complain("Draw around something, or click corner by corner."),
    }
}

/// Gives the form to the object that it was drawn for, or makes one.
fn finish(workspace: &mut Workspace, ui: &Ui) {
    let corners = workspace.view.drawing.corners.clone();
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

/// What was drawn so far, with the line to the mouse.
pub fn draw(canvas: &mut Canvas, workspace: &Workspace, ui: &Ui, at: Option<At>, point: f32) {
    let Drawing { corners, line, .. } = &workspace.view.drawing;
    for pair in corners.windows(2).chain(line.windows(2)) {
        canvas.shapes.push(Shape::line(pair[0], pair[1], 1.5 * point, ui.accent));
    }
    let closes = at.is_some_and(|at| is_at_start(workspace, ui, at));
    if let (Some(last), Some(at)) = (corners.last(), at) {
        let to = match (line.first(), closes) {
            (Some(start), _) => *start,
            (None, true) => corners[0],
            (None, false) => snapped(workspace, ui, at),
        };
        canvas.shapes.push(Shape::line(*last, to, 1.5 * point, ui.accent.opacity(0.6)));
    }
    for corner in corners {
        draw_corner(canvas, ui, *corner, point);
    }
    if let Some(first) = corners.first().filter(|_| closes) {
        let ring = Shape::circle(*first, 9.0 * point, Color::CLEAR);
        canvas.shapes.push(ring.bordered(1.5 * point, ui.accent));
    }
}

/// The handle of a corner.
pub fn draw_corner(canvas: &mut Canvas, ui: &Ui, at: At, point: f32) {
    let dot = Shape::circle(at, 4.5 * point, ui.theme.window);
    canvas.shapes.push(dot.bordered(1.5 * point, ui.accent));
}

/// The smaller handle between two corners, which makes another one.
pub fn draw_between(canvas: &mut Canvas, ui: &Ui, at: At, point: f32) {
    canvas.shapes.push(Shape::circle(at, 2.5 * point, ui.accent.opacity(0.75)));
}

/// The free form of an object whose corners can be moved: the component and its corners
/// in the world.
pub fn edited(workspace: &Workspace, id: u32) -> Option<(&'static str, Vec<At>)> {
    let is_chosen = |component: &str| {
        let edited = workspace.view.drawing.edited.as_ref();
        edited.is_some_and(|(object, chosen)| *object == id && chosen == component)
    };
    let mut components = ["shape", "collider"];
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
pub fn between(corners: &[At], zoom: f32) -> Vec<(usize, At)> {
    let next = corners.iter().cycle().skip(1);
    let sides = corners.iter().zip(next).enumerate();
    let long = sides.filter(|(_, (a, b))| (a[0] - b[0]).hypot(a[1] - b[1]) * zoom >= LEAST_SIDE);
    long.map(|(place, (a, b))| (place, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])).collect()
}

/// Puts the corners of a component where they were dragged to, if that makes a form.
/// Otherwise they are only drawn.
pub fn move_corners(workspace: &mut Workspace, id: u32, component: &str, corners: &[At]) {
    if !workspace.stage.accepts(id, corners) {
        workspace.view.drawing.refused = corners.to_vec();
        return;
    }
    workspace.view.drawing.refused.clear();
    let changes = workspace.stage.go_around(id, component, corners);
    let name = format!("Move corner of {}", workspace.selection_name());
    workspace.document.apply_during(workspace.view.gesture, &name, changes);
}

/// Forgets what could not stay, and says why if the button was let go there.
pub fn end_moving(workspace: &mut Workspace, is_let_go: bool) {
    let refused = std::mem::take(&mut workspace.view.drawing.refused);
    if is_let_go && !refused.is_empty() {
        workspace.complain(CROSSED);
    }
}

pub fn draw_refused(canvas: &mut Canvas, workspace: &Workspace, ui: &Ui, point: f32) {
    let refused = &workspace.view.drawing.refused;
    for (from, to) in refused.iter().zip(refused.iter().cycle().skip(1)) {
        canvas.shapes.push(Shape::line(*from, *to, 1.5 * point, ui.theme.bad));
    }
}

/// Takes one corner away.
pub fn remove_corner(workspace: &mut Workspace, id: u32, place: usize) {
    let Some((component, mut corners)) = edited(workspace, id) else { return };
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

/// Gives the selected objects another form. A free form begins as what was there before,
/// and leaves its size behind.
pub fn change_form(workspace: &mut Workspace, component: &str, form: &str) {
    let mut changes = Vec::new();
    for id in workspace.selection.clone() {
        let figure = workspace.stage.entity(id).and_then(|_| workspace.stage.free(id, component));
        let is_new = form == "Free" && !workspace.stage.has_points(id, component);
        let corners = workspace.stage.corners_like(id, component).filter(|_| is_new);
        if let Some(corners) = corners {
            changes.extend(workspace.stage.go_around(id, component, &corners));
            continue;
        }
        changes.push(set(id, component, "form", form.to_owned()));
        if let Some(Figure { bounds, .. }) = figure.filter(|_| form != "Free") {
            let size = workspace.stage.unscaled(id, bounds.half.map(|half| half * 2.0));
            changes.push(set(id, component, "size", vector(size)));
        }
    }
    workspace.document.apply("Change form", changes);
}

/// Goes around what the picture of the selected objects shows.
pub fn trace(workspace: &mut Workspace, component: &str) {
    let mut changes = Vec::new();
    for id in workspace.selection.clone() {
        let found = workspace.stage.traced(id, &workspace.pictures.loaded, MOST_TRACED);
        match found {
            Ok(corners) => changes.extend(workspace.stage.go_around(id, component, &corners)),
            Err(problem) => return workspace.complain(format!("{problem}.")),
        }
    }
    workspace.document.apply("Find the outline", changes);
    choose(workspace, component);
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
        finish(workspace, &ui);
        assert_eq!(workspace.tool, Tool::Select);
        assert_eq!(field(workspace, "place", "position"), "12 1.5", "its middle");
        assert_eq!(field(workspace, "shape", "points"), "-2 -1.5, 2 -1.5, 2 1.5, -2 1.5");
    }

    #[test]
    fn a_line_by_hand_becomes_a_form_with_a_few_corners() {
        let mut bench = Bench::empty("by-hand", "By hand");
        let (workspace, ui) = (&mut bench.workspace, Ui::new(Theme::default()));
        start(workspace, None);
        let angle = |step: u8| f32::from(step) / 30.0;
        let line: Vec<At> =
            (0..200).map(|step| [angle(step).cos() * 5.0, angle(step).sin() * 3.0]).collect();
        add_line(workspace, &ui, &line);
        let points = Points::parse(&field(workspace, "shape", "points")).unwrap();
        assert!((8..=30).contains(&points.iter().count()), "{points:?}");
    }

    #[test]
    fn lines_that_cross_change_nothing() {
        let mut bench = Bench::empty("crossed", "Crossed");
        let (workspace, ui) = (&mut bench.workspace, Ui::new(Theme::default()));
        start(workspace, None);
        for at in [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 3.0]] {
            add_corner(workspace, at);
        }
        finish(workspace, &ui);
        assert_eq!(workspace.tool, Tool::Free, "it can still be repaired");
        assert!(workspace.document.scene().objects.is_empty());
        workspace.view.drawing.corners.pop();
        finish(workspace, &ui);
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
        assert_eq!(field(workspace, "shape", "points"), "-2 1, 4 1, 2 -1, -2 -1", "kept");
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
