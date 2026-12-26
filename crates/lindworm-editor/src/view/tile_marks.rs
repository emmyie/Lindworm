//! What the tiles of a picture are, for all maps: which parts of them are solid, which ones
//! belong to the same kind, and which ones move.

use lindworm_draw::Color;
use lindworm_link::number;
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};
use lindworm_world::{Fx, Joints, Sheet, TileForm, TileKind, is_clip_name};

use super::picture::{
    Step, cell, draw_cuts, frame_at, place_picture, show_faint, speed_field, whole_number,
};
use crate::layout::{self, Layout};
use crate::motions::{Motion, motion_of, set_motion};
use crate::stage::decimal;
use crate::workspace::Workspace;

/// What clicking on the frames of a picture changes.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Mode {
    #[default]
    Animations,
    Solid,
    Kinds,
    Moving,
}

pub struct MarkState {
    pub mode: Mode,
    /// The form that a click gives to a tile, or nothing to take it away.
    form: Option<TileForm>,
    /// The kind whose tiles are marked.
    kind: usize,
    /// Marks a whole block of tiles with the next click.
    layout: Option<Layout>,
    /// How the tiles move that are marked next.
    motion: Motion,
    /// Whether the stroke over the picture adds marks, and does not remove them.
    adds: bool,
    last: Option<i32>,
}

impl Default for MarkState {
    fn default() -> MarkState {
        MarkState {
            mode: Mode::default(),
            form: Some(TileForm::FULL),
            kind: 0,
            layout: None,
            motion: Motion { frames: 4, step: 1, speed: Fx::int(8) },
            adds: true,
            last: None,
        }
    }
}

/// The things that can be done with the frames of a picture.
pub fn show_modes(ui: &mut Ui, rest: &mut Rect, state: &mut MarkState) {
    let mut row = rest.cut_top(30.0).inset(12.0, 1.0);
    for (mode, name, tip) in [
        (Mode::Animations, "Animations", "Frames that follow each other"),
        (Mode::Solid, "Solid", "Tiles that things in a map cannot go through"),
        (Mode::Kinds, "Kinds", "Tiles that find their edges by themselves, such as a wall"),
        (Mode::Moving, "Moving", "Tiles that show several frames in turn, such as water"),
    ] {
        let width = ui.text_width(name, Style::Body) + 20.0;
        let button = row.cut_left(width);
        row.cut_left(4.0);
        let look = if state.mode == mode { Button::Raised } else { Button::Plain };
        ui.tip(button, tip);
        if ui.button(button, look, None, name) {
            state.mode = mode;
        }
    }
    rest.cut_top(6.0);
}

/// The picture with its marks, which clicks change.
pub fn show(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &mut Sheet) -> Step {
    let mode = workspace.view.shown_file.picture.marks.mode;
    let (whole, area, spot) = place_picture(workspace, ui, rest, sheet)?;
    ui.picture(whole, spot, workspace.is_smooth(sheet));
    draw_cuts(ui, area, sheet);
    // Marks can be left from when the picture was cut into more tiles. They would be
    // drawn over what is below the picture.
    let count = sheet.count();
    let state = &mut workspace.view.shown_file.picture.marks;
    if mode == Mode::Solid {
        for (number, form) in sheet.forms.iter().filter(|(number, _)| **number < count) {
            fill_form(ui, cell(area, sheet, *number), *form, ui.theme.good.opacity(0.5));
        }
        let step = mark_solid(ui, area, sheet, state);
        return show_forms(ui, rest, state).or(step);
    }
    if mode == Mode::Moving {
        draw_moving(ui, area, sheet);
        let step = mark_moving(ui, area, sheet, state);
        return show_motion(ui, rest, sheet, state).or(step);
    }
    state.kind = state.kind.min(sheet.kinds.len().saturating_sub(1));
    if let Some(kind) = sheet.kinds.get(state.kind) {
        for (number, joints) in kind.tiles.iter().filter(|(number, _)| *number < count) {
            draw_joints(ui, cell(area, sheet, *number), *joints);
        }
    }
    let step = mark_kind(ui, area, sheet, state);
    let is_small = area.width / (sheet.columns as f32) < 20.0;
    show_kinds(ui, rest, sheet, state, is_small).or(step)
}

/// Whether the mouse draws marks now, and the tiles from the last place to this one.
fn stroke(ui: &mut Ui, area: Rect, sheet: &Sheet, state: &mut MarkState) -> Option<Vec<i32>> {
    let is_start = ui.clicks(area);
    if !ui.drags(Id::new("tile marks"), area) {
        state.last = None;
        return None;
    }
    let pointed = frame_at(area, sheet, ui.input.mouse);
    let last = if is_start { pointed } else { state.last.unwrap_or(pointed) };
    state.last = Some(pointed);
    let columns = sheet.columns;
    let between = |a: i32, b: i32| a.min(b)..=a.max(b);
    let rows = between(last / columns, pointed / columns);
    let tiles = rows.flat_map(|row| {
        between(last % columns, pointed % columns).map(move |column| row * columns + column)
    });
    Some(tiles.collect())
}

fn mark_solid(ui: &mut Ui, area: Rect, sheet: &mut Sheet, state: &mut MarkState) -> Step {
    let pointed = frame_at(area, sheet, ui.input.mouse);
    let name = sheet.form(pointed).map_or("not solid", TileForm::name);
    ui.tip(cell(area, sheet, pointed), &format!("Tile {pointed}, {name}"));
    let is_start = ui.clicks(area);
    let tiles = stroke(ui, area, sheet, state)?;
    if is_start {
        // A second click takes the same form away again.
        state.adds = state.form.is_some() && sheet.form(pointed) != state.form;
    }
    let before = sheet.forms.clone();
    for tile in tiles {
        match state.form.filter(|_| state.adds) {
            Some(form) => sheet.forms.insert(tile, form),
            None => sheet.forms.remove(&tile),
        };
    }
    (sheet.forms != before).then_some("Mark solid tiles")
}

/// Strong where a tile moves, and weak where it finds its next frames.
fn draw_moving(ui: &mut Ui, area: Rect, sheet: &Sheet) {
    let count = sheet.count();
    for tile in 0..count {
        let Some(motion) = motion_of(sheet, tile) else { continue };
        ui.fill(cell(area, sheet, tile), ui.accent.opacity(0.55));
        for frame in motion.later(tile).filter(|frame| (0..count).contains(frame)) {
            ui.fill(cell(area, sheet, frame), ui.accent.opacity(0.2));
        }
    }
}

fn mark_moving(ui: &mut Ui, area: Rect, sheet: &mut Sheet, state: &mut MarkState) -> Step {
    let pointed = frame_at(area, sheet, ui.input.mouse);
    let known = motion_of(sheet, pointed);
    let about = known.map_or("does not move".to_owned(), |motion| {
        let Motion { frames, step, speed } = motion;
        let speed = decimal(number(speed), 2);
        format!("{frames} frames, each {step} further than the last, {speed} per second")
    });
    ui.tip(cell(area, sheet, pointed), &format!("Tile {pointed}, {about}"));
    let is_start = ui.clicks(area);
    let tiles = stroke(ui, area, sheet, state)?;
    if is_start {
        // A second click with the same numbers takes it away again.
        state.adds = known != Some(state.motion);
    }
    let before = sheet.motions.clone();
    set_motion(sheet, tiles, state.adds.then_some(state.motion));
    (sheet.motions != before).then_some("Mark moving tiles")
}

/// The numbers that the next tiles get.
fn show_motion(ui: &mut Ui, rest: &mut Rect, sheet: &Sheet, state: &mut MarkState) -> Step {
    let id = Id::new(("tile motion", &sheet.picture));
    let motion = &mut state.motion;
    let mut row = rest.cut_top(26.0).inset(12.0, 0.0);
    let mut right = row.cut_right((row.width - 4.0) / 2.0);
    right.cut_left(4.0);
    ui.tip(row, "How many frames a tile has, together with itself");
    ui.tip(right, "How many tiles further the next frame is. 1 if they are next to each other");
    let most = sheet.count().max(1);
    let frames = whole_number(ui, id.with("frames"), row, Some("frames"), motion.frames, [1, most]);
    let step = whole_number(ui, id.with("step"), right, Some("step"), motion.step, [1, most]);
    motion.frames = frames.unwrap_or(motion.frames);
    motion.step = step.unwrap_or(motion.step);
    rest.cut_top(3.0);
    let row = rest.cut_top(26.0).inset(12.0, 0.0);
    motion.speed = speed_field(ui, id.with("speed"), row, motion.speed);
    rest.cut_top(5.0);
    let text = "Choose the numbers and drag over the first frame of the tiles that move. Their \
                other frames are marked weakly. This counts for every map with the picture.";
    show_faint(ui, rest, text);
    None
}

/// The forms to choose from.
fn show_forms(ui: &mut Ui, rest: &mut Rect, state: &mut MarkState) -> Step {
    const SIDE: f32 = 26.0;
    let mut row = Rect::default();
    let nothing = std::iter::once(None);
    for (place, form) in nothing.chain(TileForm::all().map(Some)).enumerate() {
        if place % 9 == 0 {
            row = rest.cut_top(SIDE + 3.0).inset(12.0, 0.0);
        }
        let button = row.cut_left(SIDE).middle(SIDE, SIDE);
        row.cut_left(3.0);
        let is_on = state.form == form;
        let glow = ui.fade(Id::new(("tile form", place)), ui.hovers(button));
        ui.round(button, ui.theme.field.mix(ui.theme.raised, glow));
        let inside = button.inset(5.0, 5.0);
        match form {
            Some(form) => {
                fill_form(ui, inside, form, ui.theme.good);
                let solid = if form.is_platform() { "Only from above" } else { "Solid" };
                ui.tip(button, &format!("{solid}: {}", form.name()));
            }
            None => {
                ui.icon(inside, Icon::Eraser, 15.0, ui.theme.muted);
                ui.tip(button, "Not solid");
            }
        }
        if is_on {
            let shape = ui.shape(button, Color::CLEAR);
            ui.push(shape.rounded(ui.theme.corner).bordered(1.5, ui.accent));
        }
        if ui.clicks(button) {
            state.form = form;
        }
    }
    rest.cut_top(5.0);
    let text = "Choose a form and drag over the tiles that have it. This counts for every map with \
                the picture.";
    show_faint(ui, rest, text);
    None
}

/// Fills the solid part of a tile, line by line. Of a platform, only the top is strong.
fn fill_form(ui: &mut Ui, area: Rect, form: TileForm, color: Color) {
    let corners = form.corners();
    let strong = color;
    let color = if form.is_platform() { color.opacity(0.4) } else { color };
    let lines = area.height.round().max(1.0);
    for line in 0..lines as i32 {
        // From the bottom, in halves of a tile.
        let y = (line as f32 + 0.5) / lines * 2.0;
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for (place, start) in corners.iter().enumerate() {
            let end = corners[(place + 1) % corners.len()];
            let [[x0, y0], [x1, y1]] = [*start, end].map(|corner| corner.map(f32::from));
            if (y0 - y) * (y1 - y) < 0.0 {
                let x = x0 + (x1 - x0) * (y - y0) / (y1 - y0);
                (left, right) = (left.min(x), right.max(x));
            }
        }
        if left < right {
            let height = area.height / lines;
            let part = Rect {
                left: area.left + left / 2.0 * area.width,
                top: area.bottom() - (line as f32 + 1.0) * height,
                width: (right - left) / 2.0 * area.width,
                height,
            };
            ui.fill(part, color);
        }
    }
    if form.is_platform() {
        draw_top(ui, area, form, strong);
    }
}

/// The side of a platform that holds things.
fn draw_top(ui: &mut Ui, area: Rect, form: TileForm, color: Color) {
    let place = |[x, y]: [i8; 2]| {
        let [x, y] = [x, y].map(|half| f32::from(half) / 2.0);
        [area.left + x * area.width, area.bottom() - y * area.height]
    };
    let corners = form.corners();
    for (start, end) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        // They go around counterclockwise, so the top goes to the left.
        if end[0] < start[0] {
            ui.line(place(*start), place(*end), (area.height / 6.0).max(2.0), color);
        }
    }
}

/// The part of a tile that stands for one of its neighbors, or for itself.
fn part_of(area: Rect, [x, y]: [i32; 2]) -> Rect {
    let [width, height] = [area.width / 3.0, area.height / 3.0];
    let left = area.left + (x + 1) as f32 * width;
    Rect::new(left, area.top + (1 - y) as f32 * height, width, height)
}

fn draw_joints(ui: &mut Ui, area: Rect, joints: Joints) {
    let color = ui.accent.opacity(0.6);
    ui.fill(part_of(area, [0, 0]), color);
    for place in Joints::PLACES.into_iter().filter(|place| joints.has(*place)) {
        ui.fill(part_of(area, place), color);
    }
}

/// A click in the middle of a tile puts it into the kind. One at its edge says that the
/// kind goes on there.
fn mark_kind(ui: &mut Ui, area: Rect, sheet: &mut Sheet, state: &mut MarkState) -> Step {
    if sheet.kinds.is_empty() {
        return None;
    }
    let pointed = frame_at(area, sheet, ui.input.mouse);
    if let Some(layout) = state.layout {
        return place_layout(ui, area, sheet, state, layout);
    }
    let tile = cell(area, sheet, pointed);
    let part = [ui.input.mouse[0] - tile.left, tile.bottom() - ui.input.mouse[1]];
    let third = |at: f32, side: f32| ((at / side * 3.0).floor() as i32 - 1).clamp(-1, 1);
    let place = [third(part[0], tile.width), third(part[1], tile.height)];
    ui.tip(tile, &format!("Tile {pointed}"));
    let is_start = ui.clicks(area);
    let is_marked = |sheet: &Sheet| {
        let joints = sheet.kinds[state.kind].joints(pointed);
        joints.is_some_and(|joints| place == [0, 0] || joints.has(place))
    };
    let was_marked = is_marked(sheet);
    stroke(ui, area, sheet, state)?;
    if is_start {
        state.adds = !was_marked;
    }
    if was_marked == state.adds {
        return None;
    }
    layout::mark(sheet, state.kind, pointed, place, state.adds);
    Some("Mark kinds of tiles")
}

/// The next click marks a whole block of tiles.
fn place_layout(
    ui: &mut Ui,
    area: Rect,
    sheet: &mut Sheet,
    state: &mut MarkState,
    layout: Layout,
) -> Step {
    if !layout.fits(sheet) {
        state.layout = None;
        return None;
    }
    let tiles = layout.tiles(sheet, frame_at(area, sheet, ui.input.mouse));
    if ui.hovers(area) {
        for (tile, joints) in &tiles {
            draw_joints(ui, cell(area, sheet, *tile), *joints);
        }
    }
    if !ui.clicks(area) {
        return None;
    }
    for (tile, joints) in tiles {
        layout::set_joints(sheet, state.kind, tile, joints);
    }
    state.layout = None;
    Some("Mark kinds of tiles")
}

fn show_kinds(
    ui: &mut Ui,
    rest: &mut Rect,
    sheet: &mut Sheet,
    state: &mut MarkState,
    is_small: bool,
) -> Step {
    let mut step = None;
    let mut row = rest.cut_top(32.0).inset(12.0, 2.0);
    let add_width = ui.button_width(Some(Icon::Plus), "Add");
    let add = row.cut_right(add_width).middle(add_width, 25.0);
    if let Some(kind) = sheet.kinds.get(state.kind).map(|kind| kind.name.clone()) {
        row.cut_right(4.0);
        let remove = row.cut_right(24.0).middle(24.0, 24.0);
        row.cut_right(4.0);
        let field = Id::new(("tile kind name", &sheet.picture, state.kind));
        ui.tip(row, "Rules know the kind by this name");
        if let Some(name) = ui.text_field(field, row, &kind, "Name") {
            step = rename(sheet, state.kind, name.trim());
        }
        if ui.icon_button(remove, Icon::Trash, "Remove the kind. The picture stays", false) {
            sheet.kinds.remove(state.kind);
            step = Some("Remove kind of tiles");
        }
    } else {
        ui.text(row, "No kinds yet", Style::Body, ui.theme.faint);
    }
    if ui.button(add, Button::Main, Some(Icon::Plus), "Add") {
        let mut names =
            std::iter::once("wall".to_owned()).chain((2..).map(|number| format!("wall_{number}")));
        let name = names.find(|name| sheet.kind(name).is_none()).unwrap_or_default();
        state.kind = sheet.kinds.len();
        ui.type_in(Id::new(("tile kind name", &sheet.picture, state.kind)), &name);
        sheet.kinds.push(TileKind { name, tiles: Vec::new() });
        step = Some("Add kind of tiles");
    }
    if sheet.kinds.len() > 1 {
        show_kind_list(ui, rest, sheet, state);
    }
    if sheet.kinds.is_empty() {
        let text = "A kind is made of all tiles of a wall, or of a lake. Whoever paints with it \
                    gets the right edges and corners by themselves.";
        show_faint(ui, rest, text);
        return step;
    }
    show_layouts(ui, rest, sheet, state);
    let text = if state.layout.is_some() {
        "Now click where the block begins in the picture, at its upper left tile."
    } else if is_small {
        "The tiles are small here. Drag the edge of this panel to make it wider."
    } else {
        "Click the middle of a tile to add it, and its edges and corners where the kind goes on. \
         Or start with a layout."
    };
    show_faint(ui, rest, text);
    step
}

fn rename(sheet: &mut Sheet, place: usize, name: &str) -> Step {
    let is_free = sheet.kind(name).is_none();
    let kind = sheet.kinds.get_mut(place)?;
    if !is_free || !is_clip_name(name) {
        return None;
    }
    name.clone_into(&mut kind.name);
    Some("Rename kind of tiles")
}

fn show_kind_list(ui: &mut Ui, rest: &mut Rect, sheet: &Sheet, state: &mut MarkState) {
    let (left, right) = (rest.left + 12.0, rest.right() - 12.0);
    let mut place = [left, rest.top];
    for (number, kind) in sheet.kinds.iter().enumerate() {
        let width = ui.text_width(&kind.name, Style::Body) + 20.0;
        if place[0] + width > right && place[0] > left {
            place = [left, place[1] + 29.0];
        }
        let button = Rect::new(place[0], place[1], width, 25.0);
        place[0] += width + 4.0;
        let look = if number == state.kind { Button::Raised } else { Button::Plain };
        if ui.button(button, look, None, &kind.name) {
            state.kind = number;
        }
    }
    rest.cut_top(place[1] + 31.0 - rest.top);
}

fn show_layouts(ui: &mut Ui, rest: &mut Rect, sheet: &Sheet, state: &mut MarkState) {
    let mut row = rest.cut_top(30.0).inset(12.0, 2.0);
    let label = ui.text_width("Layouts", Style::Small) + 8.0;
    ui.text(row.cut_left(label), "Layouts", Style::Small, ui.theme.muted);
    for layout in Layout::ALL.into_iter().filter(|layout| layout.fits(sheet)) {
        let name = layout.name();
        let width = ui.text_width(name, Style::Body) + 16.0;
        let button = row.cut_left(width);
        row.cut_left(4.0);
        ui.tip(button, layout.about());
        let is_on = state.layout == Some(layout);
        if ui.button(button, if is_on { Button::Main } else { Button::Raised }, None, name) {
            state.layout = (!is_on).then_some(layout);
        }
    }
    rest.cut_top(2.0);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, Screen};
    use lindworm_ui::Theme;

    use super::*;
    use crate::pictures::tests::write;
    use crate::trial::Bench;

    /// How many shapes are drawn for a picture of four tiles, of which `marked` is
    /// solid and of a kind.
    fn drawn(workspace: &mut Workspace, mode: Mode, marked: Option<i32>) -> usize {
        let mut sheet = Sheet { columns: 4, ..Sheet::new("land.png") };
        sheet.forms.extend(marked.map(|tile| (tile, TileForm::FULL)));
        let tiles = marked.map(|tile| (tile, Joints::default())).into_iter().collect();
        let motion = Motion { frames: 3, step: 1, speed: Fx::ONE };
        set_motion(&mut sheet, marked, Some(motion));
        sheet.kinds.push(TileKind { name: "wall".to_owned(), tiles });
        workspace.view.shown_file.picture.marks.mode = mode;
        let mut ui = Ui::new(Theme::default());
        let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
        ui.begin(&Controls::default(), screen, Duration::from_millis(16));
        let mut rest = Rect::new(1000.0, 0.0, 280.0, 720.0);
        show(workspace, &mut ui, &mut rest, &mut sheet);
        ui.end().iter().map(|layer| layer.canvas.shapes.len()).sum()
    }

    #[test]
    fn marks_of_tiles_that_are_gone_are_not_drawn() {
        let mut bench = Bench::empty("gone-marks", "Gone marks");
        write(&bench.workspace.folder, "land.png", 64, 16);
        bench.workspace.look_at_files();
        for mode in [Mode::Solid, Mode::Kinds, Mode::Moving] {
            let bare = drawn(&mut bench.workspace, mode, None);
            assert!(drawn(&mut bench.workspace, mode, Some(1)) > bare, "{mode:?}");
            assert_eq!(drawn(&mut bench.workspace, mode, Some(9)), bare, "{mode:?}");
        }
    }
}
