//! What the tiles of a picture are, for all maps: which parts of them are solid, which ones
//! belong to the same kind, and which ones move.

use lindworm_draw::{Color, Spot};
use lindworm_link::number;
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};
use lindworm_world::{Fx, Grid, Joints, Sheet, TileForm, TileKind, is_clip_name};

use super::picture::{
    Step, cell, draw_cuts, frame_at, place_picture, show_faint, speed_field, whole_number,
};
use super::tile_cells::{CellArea, draw_cells};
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
    Far,
}

/// What a click on a tile changes about how it is seen far out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FarMark {
    Visible,
    Color,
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
    far: FarMark,
    /// The color that the next tiles get far out.
    color: lindworm_world::Color,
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
            far: FarMark::Visible,
            color: lindworm_world::Color::hex(0x8a_5a2b),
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
        (Mode::Far, "Far out", "How tiles look on a map that is drawn very small"),
    ] {
        let width = ui.text_width(name, Style::Body) + 20.0;
        if width > row.width {
            row = rest.cut_top(30.0).inset(12.0, 1.0);
        }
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
    draw_cells(ui, area, sheet, spot);
    // Marks can be left from when the picture was cut into more tiles. They would be
    // drawn over what is below the picture.
    let count = sheet.count();
    let state = &mut workspace.view.shown_file.picture.marks;
    if mode == Mode::Solid {
        for (number, form) in sheet.forms.iter().filter(|(number, _)| **number < count) {
            let cell = CellArea::of(area, sheet, spot, *number);
            cell.fill_form(ui, *form, ui.theme.good.opacity(0.5));
        }
        let step = mark_solid(ui, area, sheet, state);
        return show_forms(ui, rest, sheet.grid, state).or(step);
    }
    if mode == Mode::Far {
        draw_far(ui, area, sheet);
        let step = mark_far(ui, area, sheet, state);
        return show_far(ui, rest, sheet, state).or(step);
    }
    if mode == Mode::Moving {
        draw_moving(ui, area, sheet);
        let step = mark_moving(ui, area, sheet, state);
        return show_motion(ui, rest, sheet, state).or(step);
    }
    state.kind = state.kind.min(sheet.kinds.len().saturating_sub(1));
    if let Some(kind) = sheet.kinds.get(state.kind) {
        for (number, joints) in kind.tiles.iter().filter(|(number, _)| *number < count) {
            draw_joints(ui, CellArea::of(area, sheet, spot, *number), sheet.grid, *joints);
        }
    }
    let step = mark_kind(ui, area, spot, sheet, state);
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

/// Filled where a tile stays visible, and with a spot of its own color far out.
fn draw_far(ui: &mut Ui, area: Rect, sheet: &Sheet) {
    for tile in 0..sheet.count() {
        let cell = cell(area, sheet, tile);
        if sheet.important.contains(&tile) {
            ui.fill(cell, ui.accent.opacity(0.45));
        }
        if let Some(color) = sheet.map_colors.get(&tile) {
            let side = (cell.width.min(cell.height) * 0.5).max(4.0);
            let spot = Rect::new(cell.right() - side, cell.bottom() - side, side, side);
            ui.fill(spot, Color(color.0));
        }
    }
}

fn mark_far(ui: &mut Ui, area: Rect, sheet: &mut Sheet, state: &mut MarkState) -> Step {
    let pointed = frame_at(area, sheet, ui.input.mouse);
    let mut about = format!("Tile {pointed}");
    if sheet.important.contains(&pointed) {
        about += ", stays visible";
    }
    if let Some(color) = sheet.map_colors.get(&pointed) {
        about += &format!(", color {:06x}", Color(color.0).to_hex());
    }
    ui.tip(cell(area, sheet, pointed), &about);
    let is_start = ui.clicks(area);
    let tiles = stroke(ui, area, sheet, state)?;
    match state.far {
        FarMark::Visible => {
            if is_start {
                state.adds = !sheet.important.contains(&pointed);
            }
            let before = sheet.important.clone();
            for tile in tiles {
                match state.adds {
                    true => sheet.important.insert(tile),
                    false => sheet.important.remove(&tile),
                };
            }
            (sheet.important != before).then_some("Mark tiles that stay visible")
        }
        FarMark::Color => {
            if is_start {
                // A second click with the same color takes it away again.
                state.adds = sheet.map_colors.get(&pointed) != Some(&state.color);
            }
            let before = sheet.map_colors.clone();
            for tile in tiles {
                match state.adds {
                    true => sheet.map_colors.insert(tile, state.color),
                    false => sheet.map_colors.remove(&tile),
                };
            }
            (sheet.map_colors != before).then_some("Change the color far out")
        }
    }
}

/// What the next click gives to a tile.
fn show_far(ui: &mut Ui, rest: &mut Rect, sheet: &Sheet, state: &mut MarkState) -> Step {
    let mut row = rest.cut_top(28.0).inset(12.0, 0.0);
    for (mark, name, tip) in [
        (FarMark::Visible, "Stays visible", "Such as roads: one tile among many is not lost"),
        (FarMark::Color, "Color", "A color in place of the mean of the pixels of a tile"),
    ] {
        let width = ui.text_width(name, Style::Body) + 20.0;
        let button = row.cut_left(width);
        row.cut_left(4.0);
        let look = if state.far == mark { Button::Raised } else { Button::Plain };
        ui.tip(button, tip);
        if ui.button(button, look, None, name) {
            state.far = mark;
        }
    }
    rest.cut_top(5.0);
    let text = match state.far {
        FarMark::Visible => {
            "Drag over the tiles that stay visible on a map that is drawn very small. This counts \
             for every map with the picture."
        }
        FarMark::Color => {
            let id = Id::new(("far color", &sheet.picture));
            let row = rest.cut_top(26.0).inset(12.0, 0.0);
            let shown = Some(Color(state.color.0));
            if let Some(Ok(color)) = ui.color_field(id, row, shown, "") {
                state.color = lindworm_world::Color(color.0);
            }
            rest.cut_top(5.0);
            "Drag over the tiles that have this color on a map that is drawn very small. All others \
             show the mean color of their pixels."
        }
    };
    show_faint(ui, rest, text);
    None
}

/// A hexagon is only solid as a whole.
fn forms_for(grid: Grid) -> impl Iterator<Item = TileForm> {
    let is_whole = |form: &TileForm| ["full", "platform"].contains(&form.name());
    TileForm::all().filter(move |form| !grid.is_hexagon() || is_whole(form))
}

/// The forms to choose from.
fn show_forms(ui: &mut Ui, rest: &mut Rect, grid: Grid, state: &mut MarkState) -> Step {
    const SIDE: f32 = 26.0;
    let mut row = Rect::default();
    let forms = std::iter::once(None).chain(forms_for(grid).map(Some));
    if state.form.is_some_and(|form| forms_for(grid).all(|other| other != form)) {
        state.form = Some(TileForm::FULL);
    }
    for (place, form) in forms.enumerate() {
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
                CellArea::sample(button, grid).fill_form(ui, form, ui.theme.good);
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

fn draw_joints(ui: &mut Ui, cell: CellArea, grid: Grid, joints: Joints) {
    let color = ui.accent.opacity(0.6);
    cell.fill_part(ui, [0, 0], color);
    for place in grid.places().filter(|place| joints.has(*place)) {
        cell.fill_part(ui, place, color);
    }
}

/// A click in the middle of a tile puts it into the kind. One at its edge says that the
/// kind goes on there.
fn mark_kind(
    ui: &mut Ui,
    area: Rect,
    spot: Spot,
    sheet: &mut Sheet,
    state: &mut MarkState,
) -> Step {
    if sheet.kinds.is_empty() {
        return None;
    }
    let pointed = frame_at(area, sheet, ui.input.mouse);
    if let Some(layout) = state.layout {
        return place_layout(ui, area, spot, sheet, state, layout);
    }
    let tile = cell(area, sheet, pointed);
    let place = CellArea::of(area, sheet, spot, pointed).part_at(ui.input.mouse);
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
    spot: Spot,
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
            draw_joints(ui, CellArea::of(area, sheet, spot, *tile), sheet.grid, *joints);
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
    // Pictures for other grids have no usual order.
    let has_layouts = sheet.grid == Grid::Square;
    if has_layouts {
        show_layouts(ui, rest, sheet, state);
    } else {
        state.layout = None;
    }
    let text = if state.layout.is_some() {
        "Now click where the block begins in the picture, at its upper left tile."
    } else if is_small {
        "The tiles are small here. Drag the edge of this panel to make it wider."
    } else if has_layouts {
        "Click the middle of a tile to add it, and its edges and corners where the kind goes on. \
         Or start with a layout."
    } else {
        "Click the middle of a tile to add it, and its edges where the kind goes on."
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
