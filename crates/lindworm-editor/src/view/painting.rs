//! Painting a map: the palette in the inspector, and what the mouse does in the scene.

use lindworm_app::CursorIcon;
use lindworm_draw::{Canvas, Color, Shape};
use lindworm_player::TileLook;
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};
use lindworm_world::{Cell, Cells, Paint, Sheet};

use super::paint;
use super::picture::{cell, draw_cuts, frame_at, frame_of, place_picture};
use crate::assets::Asset;
use crate::brush::{Brush, Stamp, Way, alike, all_between, corners, line};
use crate::stage;
use crate::workspace::{Tool, Workspace};

#[derive(Default)]
pub struct PaintState {
    way: Way,
    brush: Option<Brush>,
    /// The corners of the stamp in the picture that it comes from.
    marked: Option<(String, [i32; 2])>,
    stroke: Option<Stroke>,
}

/// From pressing a mouse button to letting go of it.
struct Stroke {
    map: u32,
    does: Does,
    /// The map before, for what is painted anew while the mouse moves.
    before: Cells,
    now: Cells,
    from: Cell,
    last: Cell,
    /// All of it is undone at once.
    gesture: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Paint(Way),
    /// Takes tiles from the map.
    Pick,
}

/// The map that is painted, if exactly one is selected.
pub fn map(workspace: &Workspace) -> Option<u32> {
    let &[id] = workspace.selection.as_slice() else { return None };
    (workspace.stage.map(id).is_some() && !workspace.is_locked(id)).then_some(id)
}

/// Any map of the scene, for whoever wants to paint without having selected one.
pub fn any_map(workspace: &Workspace) -> Option<u32> {
    let objects = workspace.document.scene().objects.iter().map(|object| object.id);
    let is_map = |id: &u32| {
        workspace.stage.map(*id).is_some()
            && !workspace.is_locked(*id)
            && !workspace.stage.is_hidden(*id)
    };
    map(workspace).or_else(|| objects.into_iter().find(is_map))
}

/// Starts to paint, with something in the brush.
pub fn start(workspace: &mut Workspace) {
    let Some(id) = any_map(workspace) else { return };
    if workspace.selection != [id] {
        workspace.select(Some(id));
    }
    workspace.tool = Tool::Paint;
    let Some((_, _, sheet)) = workspace.stage.map(id) else { return };
    let is_known = match &workspace.view.painting.brush {
        Some(Brush::Kind(name)) => sheet.is_some_and(|sheet| sheet.kind(name).is_some()),
        Some(Brush::Stamp(_)) => true,
        None => false,
    };
    if !is_known {
        let kind = sheet.and_then(|sheet| sheet.kinds.iter().find(|kind| !kind.tiles.is_empty()));
        workspace.view.painting.brush = kind.map(|kind| Brush::Kind(kind.name.clone()));
    }
}

pub fn choose_way(workspace: &mut Workspace, way: Way) {
    start(workspace);
    workspace.view.painting.way = way;
}

pub fn is_way(workspace: &Workspace, way: Way) -> bool {
    workspace.tool == Tool::Paint && workspace.view.painting.way == way
}

/// Only a stamp can be turned and flipped. A kind has a tile for every side.
pub fn has_stamp(workspace: &Workspace) -> bool {
    matches!(workspace.view.painting.brush, Some(Brush::Stamp(_)))
}

pub fn change_stamp(workspace: &mut Workspace, change: impl Fn(&Stamp) -> Stamp) {
    if let Some(Brush::Stamp(stamp)) = &mut workspace.view.painting.brush {
        *stamp = change(stamp);
    }
}

fn take(workspace: &mut Workspace, brush: Brush) {
    let painting = &mut workspace.view.painting;
    painting.brush = Some(brush);
    if painting.way == Way::Eraser {
        painting.way = Way::Brush;
    }
    painting.marked = None;
    workspace.tool = Tool::Paint;
}

/// What the mouse does over the scene while something is painted.
pub fn use_mouse(workspace: &mut Workspace, ui: &mut Ui, area: Rect, at: [f32; 2]) {
    let Some((id, map)) = map(workspace).and_then(|id| Some((id, workspace.stage.map(id)?.0)))
    else {
        workspace.view.painting.stroke = None;
        return;
    };
    if ui.hovers(area) || workspace.view.painting.stroke.is_some() {
        ui.cursor = CursorIcon::Crosshair;
    }
    let cell = workspace.stage.cell_at(map, at);
    // Nothing is clicked any more once something is dragged, so this comes first.
    let is_pressed = ui.clicks(area) || ui.hovers(area) && ui.input.right_clicked;
    // Dragging also keeps the mouse from other parts of the window.
    let is_dragged = ui.drags(Id::new("scene"), area);
    if workspace.view.painting.stroke.is_none() && is_pressed {
        let does = what_to_do(workspace, ui);
        let gesture = workspace.new_gesture();
        let Some((_, tiles, _)) = workspace.stage.map(id) else { return };
        let (before, now) = (tiles.cells.clone(), tiles.cells.clone());
        let stroke = Stroke { map: id, does, before, now, from: cell, last: cell, gesture };
        workspace.view.painting.stroke = Some(stroke);
        follow(workspace, cell, true);
    } else if workspace.view.painting.stroke.is_some() {
        follow(workspace, cell, false);
    }
    if !is_dragged && !ui.input.right_held && !ui.input.held {
        finish(workspace);
    }
}

fn what_to_do(workspace: &Workspace, ui: &Ui) -> Does {
    let way = workspace.view.painting.way;
    if ui.input.right_clicked {
        // A rectangle of tiles goes away the same way as it came.
        Does::Paint(Way::Eraser)
    } else if ui.input.alt {
        Does::Pick
    } else if ui.input.shift && way == Way::Brush {
        Does::Paint(Way::Rectangle)
    } else {
        Does::Paint(way)
    }
}

/// Paints up to a cell. `is_first` is right after the button went down.
fn follow(workspace: &mut Workspace, to: Cell, is_first: bool) {
    let Some(mut stroke) = workspace.view.painting.stroke.take() else { return };
    let has_moved = to != stroke.last || is_first;
    let painted = match stroke.does {
        Does::Paint(way) if has_moved => {
            let sheet = workspace.stage.map(stroke.map).and_then(|(_, _, sheet)| sheet.cloned());
            let brush = workspace.view.painting.brush.as_ref();
            let paints = paints(way, brush, &stroke, sheet.as_ref(), to, is_first);
            if way == Way::Rectangle {
                stroke.now = stroke.before.clone();
            }
            paint_cells(&mut stroke.now, sheet.as_ref(), &paints)
        }
        _ => Ok(()),
    };
    stroke.last = to;
    if let Err(kind) = painted {
        workspace.complain(format!("The picture has no tiles for \u{201c}{kind}\u{201d}."));
        return;
    }
    let is_changed =
        workspace.stage.map(stroke.map).is_some_and(|(_, tiles, _)| tiles.cells != stroke.now);
    if is_changed && has_moved && matches!(stroke.does, Does::Paint(_)) {
        let change = stage::set(stroke.map, "tiles", "cells", stroke.now.write());
        let name = format!("Paint {}", workspace.selection_name());
        workspace.document.apply_during(stroke.gesture, &name, vec![change]);
    }
    workspace.view.painting.stroke = Some(stroke);
}

/// Cells beyond the largest possible map are left out.
fn paint_cells(
    cells: &mut Cells,
    sheet: Option<&Sheet>,
    paints: &[(Cell, Paint)],
) -> Result<(), String> {
    let possible: Vec<(Cell, Paint)> =
        paints.iter().filter(|(cell, _)| Cells::is_possible(*cell)).cloned().collect();
    lindworm_world::paint(cells, sheet, &possible)
}

/// What a stroke puts where, now that the mouse is over `to`.
fn paints(
    way: Way,
    brush: Option<&Brush>,
    stroke: &Stroke,
    sheet: Option<&Sheet>,
    to: Cell,
    is_first: bool,
) -> Vec<(Cell, Paint)> {
    if way == Way::Eraser {
        return line(stroke.last, to).into_iter().map(|cell| (cell, Paint::Nothing)).collect();
    }
    let Some(brush) = brush else { return Vec::new() };
    // The tiles of a stamp continue where the stroke began.
    let origin = brush.reach(stroke.from)[0];
    match way {
        Way::Brush => {
            let mut cells: Vec<Cell> = line(stroke.last, to)
                .into_iter()
                .flat_map(|cell| all_between(brush.reach(cell)))
                .collect();
            cells.sort();
            cells.dedup();
            brush.paint(origin, cells)
        }
        Way::Rectangle => {
            let area = corners(stroke.from, to);
            brush.paint(area[0], all_between(area))
        }
        Way::Fill if is_first => {
            let none = Sheet::new("");
            brush.paint(origin, alike(&stroke.now, sheet.unwrap_or(&none), to))
        }
        Way::Fill | Way::Eraser => Vec::new(),
    }
}

/// The button was let go of.
fn finish(workspace: &mut Workspace) {
    let Some(stroke) = workspace.view.painting.stroke.take() else { return };
    if stroke.does != Does::Pick {
        return;
    }
    let sheet = workspace.stage.map(stroke.map).and_then(|(_, _, sheet)| sheet);
    let single = stroke.now.get(stroke.from).filter(|_| stroke.from == stroke.last);
    let kind = single.and_then(|tile| sheet?.kind_of(tile.number));
    let brush = match kind {
        Some(kind) => Brush::Kind(kind.name.clone()),
        None => Brush::Stamp(Stamp::of_map(&stroke.now, stroke.from, stroke.last)),
    };
    let is_empty = matches!(&brush, Brush::Stamp(stamp) if stamp.is_empty());
    if is_empty {
        workspace.complain("There are no tiles to take.");
    } else {
        take(workspace, brush);
    }
}

/// Shows what a click would do, or the area of the rectangle that is dragged.
pub fn draw(canvas: &mut Canvas, workspace: &Workspace, ui: &Ui, at: Option<[f32; 2]>, point: f32) {
    let Some((map, tiles, sheet)) = map(workspace).and_then(|id| workspace.stage.map(id)) else {
        return;
    };
    let painting = &workspace.view.painting;
    let mut show = |area: [Cell; 2], color: Color| {
        let bounds = workspace.stage.around_cells(map, area);
        paint::outline(canvas, bounds, false, 1.5 * point, color);
    };
    if let Some(stroke) = &painting.stroke {
        let is_area = matches!(stroke.does, Does::Pick | Does::Paint(Way::Rectangle));
        if is_area {
            show(corners(stroke.from, stroke.last), ui.accent);
        }
        return;
    }
    let Some(at) = at else { return };
    let cell = workspace.stage.cell_at(map, at);
    if ui.input.alt {
        return show([cell, cell], ui.theme.text);
    }
    if painting.way == Way::Eraser {
        return show([cell, cell], ui.theme.bad);
    }
    let Some(brush) = &painting.brush else {
        return show([cell, cell], ui.theme.muted);
    };
    let area = if painting.way == Way::Fill { [cell, cell] } else { brush.reach(cell) };
    show(area, ui.accent);
    // The tiles as they would be, over those that are there.
    let mut after = tiles.cells.clone();
    let paints = brush.paint(area[0], all_between(area));
    if paint_cells(&mut after, sheet, &paints).is_err() {
        return;
    }
    let plain = Sheet::new(&tiles.picture.0);
    let frame = frame_of(sheet.unwrap_or(&plain), 0);
    for cell in all_between(area) {
        let Some(tile) = after.get(cell) else { continue };
        let bounds = workspace.stage.around_cells(map, [cell, cell]);
        let color = Color::hex(0xff_ff_ff).opacity(0.75);
        let look =
            TileLook { center: bounds.center, half: bounds.half, angle: bounds.angle, color };
        canvas.shapes.push(workspace.pictures.loaded.tile(look, &frame, tile));
    }
}

/// The sides of solid tiles, next to the outlines of colliders.
pub fn draw_solid(canvas: &mut Canvas, workspace: &Workspace, width: f32, color: Color) {
    let view = stage::Bounds { center: canvas.camera, angle: 0.0, half: canvas.view_half };
    for [start, end] in workspace.stage.solid_sides(view) {
        canvas.shapes.push(Shape::line(start, end, width, color));
    }
}

/// The tools and tiles for a map, above its fields in the inspector.
pub fn show_palette(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect) {
    let Some(id) = map(workspace) else { return };
    let Some((_, tiles, sheet)) = workspace.stage.map(id) else { return };
    let picture = tiles.picture.0.clone();
    let sheet = sheet.cloned().unwrap_or_else(|| Sheet::new(&picture));
    if picture.is_empty() {
        show_faint(ui, rest, "Choose a picture with tiles below. Then paint them into the scene.");
        return;
    }
    if sheet.count() == 1 {
        show_faint(ui, rest, "The picture is not cut into tiles yet.");
        let row = rest.cut_top(30.0).inset(12.0, 1.0);
        let button = Rect { width: ui.button_width(None, "Cut the picture"), ..row };
        if ui.button(button, Button::Main, None, "Cut the picture") {
            let selection = workspace.selection.clone();
            workspace.view.shown_file.open(Asset::Picture, &picture, &selection);
        }
        rest.cut_top(6.0);
        return;
    }
    show_ways(workspace, ui, rest);
    show_kinds(workspace, ui, rest, &sheet);
    show_tiles(workspace, ui, rest, &sheet);
}

fn show_faint(ui: &mut Ui, rest: &mut Rect, text: &str) {
    let mut area = Rect { height: 100.0, ..*rest }.inset(12.0, 0.0);
    let top = area.top;
    ui.paragraph(&mut area, text, Style::Small, ui.theme.faint);
    rest.cut_top(area.top - top + 6.0);
}

fn show_ways(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect) {
    let mut row = rest.cut_top(34.0).inset(12.0, 3.0);
    for (way, icon, tip) in [
        (Way::Brush, Icon::Brush, "Paint (P). Hold Shift for a rectangle"),
        (Way::Rectangle, Icon::Stop, "Paint a rectangle"),
        (Way::Fill, Icon::Bucket, "Fill everything next to it that is the same"),
        (Way::Eraser, Icon::Eraser, "Erase (E). The right button always does"),
    ] {
        let is_on = is_way(workspace, way);
        if ui.icon_button(row.cut_left(28.0), icon, tip, is_on) {
            choose_way(workspace, way);
        }
        row.cut_left(2.0);
    }
    if !has_stamp(workspace) {
        return;
    }
    let line = row.cut_left(11.0).middle(1.0, 18.0);
    ui.fill(line, ui.theme.raised_hover);
    if ui.icon_button(row.cut_left(28.0), Icon::Flip, "Mirror the tiles (X)", false) {
        change_stamp(workspace, Stamp::flipped);
    }
    row.cut_left(2.0);
    if ui.icon_button(row.cut_left(28.0), Icon::Turn, "Turn the tiles (R)", false) {
        change_stamp(workspace, Stamp::turned);
    }
}

/// A button for each kind, with one of its tiles.
fn show_kinds(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &Sheet) {
    const HEIGHT: f32 = 30.0;
    let left = rest.left + 12.0;
    let right = rest.right() - 12.0;
    let mut place = [left, rest.top + 2.0];
    let kinds: Vec<_> = sheet.kinds.iter().filter(|kind| !kind.tiles.is_empty()).collect();
    if kinds.is_empty() {
        return;
    }
    for kind in &kinds {
        let width = ui.text_width(&kind.name, Style::Body) + 44.0;
        if place[0] + width > right && place[0] > left {
            place = [left, place[1] + HEIGHT + 4.0];
        }
        let chip = Rect::new(place[0], place[1], width, HEIGHT);
        place[0] += width + 4.0;
        let is_on = workspace.tool == Tool::Paint
            && matches!(&workspace.view.painting.brush, Some(Brush::Kind(name)) if *name == kind.name);
        let glow = ui.fade(Id::new(("tile kind", &kind.name)), ui.hovers(chip) || is_on);
        let fill = if is_on { ui.accent.opacity(0.24) } else { ui.theme.field };
        ui.round(chip, fill.mix(ui.theme.raised, if is_on { 0.0 } else { glow }));
        let mut inside = chip.inset(7.0, 0.0);
        let preview = inside.cut_left(20.0).middle(20.0, 20.0);
        // The one that stands alone shows best what it is.
        let alone = kind.tiles.iter().min_by_key(|(_, joints)| joints.0.count_ones());
        let spot =
            alone.and_then(|(number, _)| workspace.pictures.loaded.spot(&frame_of(sheet, *number)));
        if let Some(spot) = spot {
            ui.picture(preview, spot, sheet.smooth);
        }
        inside.cut_left(7.0);
        ui.text(inside, &kind.name, Style::Body, ui.theme.text);
        ui.tip(chip, "Edges and corners find their places by themselves");
        if ui.clicks(chip) {
            take(workspace, Brush::Kind(kind.name.clone()));
        }
    }
    rest.cut_top(place[1] + HEIGHT + 8.0 - rest.top);
}

/// The whole picture. Dragging over it takes several tiles at once.
fn show_tiles(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &Sheet) {
    let Some((whole, area, spot)) = place_picture(workspace, ui, rest, sheet) else { return };
    ui.picture(whole, spot, sheet.smooth);
    draw_cuts(ui, area, sheet);
    let painting = &workspace.view.painting;
    let marked = painting.marked.as_ref().filter(|(picture, _)| *picture == sheet.picture);
    if let Some((_, [a, b])) = marked.filter(|_| workspace.tool == Tool::Paint) {
        let [one, other] = [cell(area, sheet, *a), cell(area, sheet, *b)];
        let (left, top) = (one.left.min(other.left), one.top.min(other.top));
        let (right, bottom) = (one.right().max(other.right()), one.bottom().max(other.bottom()));
        let around = Rect::new(left, top, right - left, bottom - top);
        let shape = ui.shape(around, ui.accent.opacity(0.18));
        ui.push(shape.bordered(1.5, ui.accent));
    }
    let pointed = frame_at(area, sheet, ui.input.mouse);
    let form = sheet.form(pointed).map(|form| format!(", solid {}", form.name()));
    ui.tip(cell(area, sheet, pointed), &format!("Tile {pointed}{}", form.unwrap_or_default()));
    let is_start = ui.clicks(area);
    if !ui.drags(Id::new("palette"), area) {
        return;
    }
    let first = match &workspace.view.painting.marked {
        Some((_, [first, _])) if !is_start => *first,
        _ => pointed,
    };
    take(workspace, Brush::Stamp(Stamp::of_picture(sheet, first, pointed)));
    workspace.view.painting.marked = Some((sheet.picture.clone(), [first, pointed]));
}
