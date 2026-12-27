//! Painting a map: the palette in the inspector, and what the mouse does in the scene.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use lindworm_app::CursorIcon;
use lindworm_draw::Color;
use lindworm_link::{FrameInfo, number};
use lindworm_player::TileLook;
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};
use lindworm_world::{Cell, Cells, CellsWriter, EntityId, Grid, Paint, Sheet};

use super::paint::{OPEN, Sketch};
use super::picture::{cell, draw_cuts, frame_at, frame_of, place_picture};
use super::tile_cells;
use crate::assets::Asset;
use crate::brush::{
    Brush, MOST_AT_ONCE, Stamp, Way, alike, all_between, corners, count_between, line,
};
use crate::outline::At;
use crate::stage::{self, Bounds, Side, decimal};
use crate::workspace::{Tool, Workspace};

#[derive(Default)]
pub struct PaintState {
    way: Way,
    brush: Option<Brush>,
    /// The corners of the stamp in the picture that it comes from.
    marked: Option<(String, [i32; 2])>,
    stroke: Option<Stroke>,
    /// The text of the map that was painted last, to write only what changed.
    writer: CellsWriter,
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
    /// Whether the last frame went on with it.
    is_followed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Paint(Way),
    /// Erases a rectangle.
    Empty,
    /// Takes tiles from the map.
    Pick,
}

impl Stroke {
    /// Whether it changes or takes a whole area, and not what the mouse went over.
    fn is_area(&self) -> bool {
        matches!(self.does, Does::Pick | Does::Empty | Does::Paint(Way::Rectangle))
    }

    /// Whether its area up to `to` has more cells than can be handled at once.
    fn is_too_large(&self, to: Cell) -> bool {
        self.is_area() && count_between(corners(self.from, to)) > MOST_AT_ONCE as u64
    }
}

/// The map that is painted, if exactly one is selected.
pub fn map(workspace: &Workspace) -> Option<u32> {
    let &[id] = workspace.selection.as_slice() else { return None };
    (workspace.stage.map(id).is_some() && !workspace.is_locked(id)).then_some(id)
}

/// Any map of the scene, for whoever wants to paint without having selected one.
pub fn any_map(workspace: &Workspace) -> Option<u32> {
    let find = || {
        let objects = workspace.document.scene().objects.iter().map(|object| object.id);
        objects.filter(|id| workspace.stage.map(*id).is_some()).collect()
    };
    let maps: &Vec<u32> = workspace.stage.lists.maps.get_or_init(find);
    let is_free = |id: &u32| !workspace.is_locked(*id) && !workspace.stage.is_hidden(*id);
    map(workspace).or_else(|| maps.iter().copied().find(is_free))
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

/// How the cells of the map lie that is painted.
fn grid(workspace: &Workspace) -> Grid {
    let sheet = map(workspace).and_then(|id| workspace.stage.map(id)?.2);
    sheet.map_or(Grid::Square, |sheet| sheet.grid)
}

/// Whether the lines between the cells of a map are drawn, and those of the scene would only be in
/// the way.
pub fn shows_own_cells(workspace: &Workspace) -> bool {
    workspace.tool == Tool::Paint && grid(workspace) != Grid::Square
}

/// Diamonds are only seen from one side.
pub fn can_turn(workspace: &Workspace) -> bool {
    has_stamp(workspace) && !grid(workspace).is_isometric()
}

/// Only a stamp can be turned and flipped. A kind has a tile for every side.
pub fn has_stamp(workspace: &Workspace) -> bool {
    matches!(workspace.view.painting.brush, Some(Brush::Stamp(_)))
}

pub fn change_stamp(workspace: &mut Workspace, change: impl Fn(&Stamp, Grid) -> Stamp) {
    let grid = grid(workspace);
    if let Some(Brush::Stamp(stamp)) = &mut workspace.view.painting.brush {
        *stamp = change(stamp, grid);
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
pub fn use_mouse(workspace: &mut Workspace, ui: &mut Ui, area: Rect, at: At) {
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
        let (from, last, is_followed) = (cell, cell, false);
        let stroke = Stroke { map: id, does, before, now, from, last, gesture, is_followed };
        workspace.view.painting.stroke = Some(stroke);
        follow(workspace, cell, true);
    } else if workspace.view.painting.stroke.is_some() {
        follow(workspace, cell, false);
    }
    if let Some(stroke) = &mut workspace.view.painting.stroke {
        stroke.is_followed = true;
    }
    if !is_dragged && !ui.input.right_held && !ui.input.held {
        finish(workspace);
    }
}

/// Ends a stroke that the last frame did not go on with, because another tool or screen
/// took over. What is painted stays. Without this, the stroke would go on later, and
/// write the map as it was over what was done since.
pub fn end_left_stroke(painting: &mut PaintState) {
    let stroke = painting.stroke.as_mut();
    if !stroke.is_some_and(|stroke| std::mem::take(&mut stroke.is_followed)) {
        painting.stroke = None;
    }
}

/// Puts back what the stroke that goes on right now has changed. Returns whether there
/// was one.
pub fn give_up(workspace: &mut Workspace) -> bool {
    if workspace.tool != Tool::Paint {
        return false;
    }
    let Some(stroke) = workspace.view.painting.stroke.take() else { return false };
    workspace.document.give_up(stroke.gesture);
    true
}

fn what_to_do(workspace: &Workspace, ui: &Ui) -> Does {
    let way = workspace.view.painting.way;
    if ui.input.right_clicked {
        // A rectangle of tiles goes away the same way as it came.
        let is_area = ui.input.shift || way == Way::Rectangle;
        if is_area { Does::Empty } else { Does::Paint(Way::Eraser) }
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
    if stroke.is_too_large(to) {
        // Nothing is collected for it, which could freeze the editor.
        if has_moved {
            workspace.document.give_up(stroke.gesture);
            workspace.complain(format!("A rectangle has no more than {MOST_AT_ONCE} cells."));
        }
        stroke.last = to;
        workspace.view.painting.stroke = Some(stroke);
        return;
    }
    let painted = match stroke.does {
        Does::Empty if has_moved => {
            let sheet = workspace.stage.map(stroke.map).and_then(|(_, _, sheet)| sheet.cloned());
            let area = all_between(corners(stroke.from, to));
            let nothing: Vec<_> = area.map(|cell| (cell, Paint::Nothing)).collect();
            stroke.now = stroke.before.clone();
            paint_cells(&mut stroke.now, sheet.as_ref(), &nothing)
        }
        Does::Paint(way) if has_moved => {
            let sheet = workspace.stage.map(stroke.map).and_then(|(_, _, sheet)| sheet.cloned());
            let brush = workspace.view.painting.brush.as_ref();
            let paints = paints(way, brush, &stroke, sheet.as_ref(), to, is_first);
            if way == Way::Rectangle {
                stroke.now = stroke.before.clone();
            }
            if way == Way::Fill && paints.len() >= MOST_AT_ONCE {
                workspace.say(format!("The bucket stopped after {MOST_AT_ONCE} cells."));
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
    if is_changed && has_moved && stroke.does != Does::Pick {
        let writer = &mut workspace.view.painting.writer;
        let text = writer.write(&stroke.now);
        // The inspector would otherwise read it all again only to count the tiles.
        workspace.view.inspector.counted.keep(text.clone(), writer.tiles());
        let change = stage::set(stroke.map, "tiles", "cells", text);
        let name = format!("Paint {}", workspace.selection_name());
        let before = workspace.document.revision();
        workspace.document.apply_during(stroke.gesture, &name, vec![change]);
        workspace.show_painted(before, stroke.map, &stroke.now);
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
    let grid = sheet.map_or(Grid::Square, |sheet| sheet.grid);
    if way == Way::Eraser {
        return line(grid, stroke.last, to)
            .into_iter()
            .map(|cell| (cell, Paint::Nothing))
            .collect();
    }
    let Some(brush) = brush else { return Vec::new() };
    // The tiles of a stamp continue where the stroke began.
    let origin = brush.origin(grid, stroke.from);
    match way {
        Way::Brush => {
            let mut cells: Vec<Cell> = line(grid, stroke.last, to)
                .into_iter()
                .flat_map(|cell| brush.reach(grid, cell))
                .collect();
            cells.sort();
            cells.dedup();
            brush.paint(grid, origin, cells)
        }
        Way::Rectangle => {
            let area = corners(stroke.from, to);
            brush.paint(grid, area[0], all_between(area))
        }
        Way::Fill if is_first => {
            let none = Sheet::new("");
            brush.paint(grid, origin, alike(&stroke.now, sheet.unwrap_or(&none), to))
        }
        Way::Fill | Way::Eraser => Vec::new(),
    }
}

/// The button was let go of.
fn finish(workspace: &mut Workspace) {
    let Some(stroke) = workspace.view.painting.stroke.take() else { return };
    if stroke.does != Does::Pick || stroke.is_too_large(stroke.last) {
        return;
    }
    let sheet = workspace.stage.map(stroke.map).and_then(|(_, _, sheet)| sheet);
    let grid = sheet.map_or(Grid::Square, |sheet| sheet.grid);
    let single = stroke.now.get(stroke.from).filter(|_| stroke.from == stroke.last);
    let kind = single.and_then(|tile| sheet?.kind_of(tile.number));
    let brush = match kind {
        Some(kind) => Brush::Kind(kind.name.clone()),
        None => Brush::Stamp(Stamp::of_map(&stroke.now, grid, stroke.from, stroke.last)),
    };
    let is_empty = matches!(&brush, Brush::Stamp(stamp) if stamp.is_empty());
    if is_empty {
        workspace.complain("There are no tiles to take.");
    } else {
        take(workspace, brush);
    }
}

/// Shows what a click would do, or the area of the rectangle that is dragged.
pub fn draw(sketch: &mut Sketch, workspace: &Workspace, ui: &Ui, at: Option<At>) {
    let Some((map, tiles, sheet)) = map(workspace).and_then(|id| workspace.stage.map(id)) else {
        return;
    };
    let painting = &workspace.view.painting;
    let grid = sheet.map_or(Grid::Square, |sheet| sheet.grid);
    if grid != Grid::Square && workspace.view.grid {
        draw_cells(sketch, workspace, map);
    }
    let mut show = |cells: [Cell; 2], color: Color| {
        for [start, end] in workspace.stage.around_cells(map, cells) {
            sketch.line(start, end, 1.5, color);
        }
    };
    if let Some(stroke) = &painting.stroke {
        if stroke.is_area() {
            let is_bad = stroke.does == Does::Empty || stroke.is_too_large(stroke.last);
            let color = if is_bad { ui.theme.bad } else { ui.accent };
            show(corners(stroke.from, stroke.last), color);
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
    let origin = brush.origin(grid, cell);
    let cells: BTreeSet<Cell> = match painting.way {
        Way::Fill => [cell].into(),
        _ => brush.reach(grid, cell).collect(),
    };
    for cell in &cells {
        for [start, end] in workspace.stage.cell_sides(map, *cell, |next| !cells.contains(&next)) {
            sketch.line(start, end, 1.5, ui.accent);
        }
    }
    // The tiles as they would be, over those that are there.
    let mut after = tiles.cells.clone();
    let paints = brush.paint(grid, origin, cells.iter().copied());
    if paint_cells(&mut after, sheet, &paints).is_err() {
        return;
    }
    let plain = Sheet::new(&tiles.picture.0);
    let sheet = sheet.unwrap_or(&plain);
    let (smooth, sharp_when_small) = (workspace.is_smooth(sheet), sheet.sharp_when_small);
    let frame = FrameInfo { smooth, sharp_when_small, ..frame_of(sheet, 0) };
    // What sticks out of a cell covers those behind it.
    let mut cells: Vec<Cell> = cells.into_iter().collect();
    cells.sort_by_key(|cell| Reverse(grid.middle(*cell)[1]));
    let ground = sheet.ground.map(|it| [it.left, it.bottom, it.width, it.height]);
    for cell in cells {
        let Some(tile) = after.get(cell) else { continue };
        let Bounds { center, half, angle } = workspace.stage.around_cell(map, cell);
        let color = Color::hex(0xff_ff_ff).opacity(0.75);
        let (center, half, angle) = (sketch.at(center), half.map(|it| it as f32), angle as f32);
        let look = TileLook { center, half, angle, color, grid, ground };
        sketch.canvas.shapes.push(workspace.pictures.loaded.tile(look, &frame, tile));
    }
}

/// The lines between the cells of a map, which are not those of the scene.
fn draw_cells(sketch: &mut Sketch, workspace: &Workspace, map: EntityId) {
    /// Smaller cells, in points, would only be gray.
    const LEAST: f64 = 8.0;
    let least = LEAST / workspace.view.scene.zoom();
    let ink = if sketch.canvas.background.brightness() < 0.5 { 0xff_ff_ff } else { 0 };
    for [start, end] in workspace.stage.cell_lines(map, sketch.view(), least) {
        sketch.line(start, end, 1.0, Color::hex(ink).opacity(0.13));
    }
}

/// The sides of solid tiles, next to the outlines of colliders.
pub fn draw_solid(sketch: &mut Sketch, workspace: &Workspace, width: f32, color: Color) {
    for Side { ends: [start, end], is_open } in workspace.stage.solid_sides(sketch.view()) {
        let color = color.opacity(if is_open { OPEN } else { 1.0 });
        sketch.line(start, end, width, color);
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
    show_fit(workspace, ui, rest, &sheet);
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
    if can_turn(workspace)
        && ui.icon_button(row.cut_left(28.0), Icon::Turn, "Turn the tiles (R)", false)
    {
        change_stamp(workspace, Stamp::turned);
    }
}

/// Hexagons and diamonds only look right if the cells have the form of those in the picture.
fn show_fit(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, sheet: &Sheet) {
    let Some(map) = map(workspace) else { return };
    let Some((_, tiles, _)) = workspace.stage.map(map) else { return };
    let Some(size) = workspace.pictures.loaded.size(&sheet.picture) else { return };
    let [width, height] = [tiles.size.x, tiles.size.y].map(number);
    let wanted = width * tile_cells::proportion(sheet, size);
    let is_plain = sheet.grid == Grid::Square && sheet.ground.is_none();
    if is_plain || (height - wanted).abs() < wanted.abs() * 0.02 {
        return;
    }
    let mut row = rest.cut_top(30.0).inset(12.0, 1.0);
    ui.round(row, ui.accent.opacity(0.13));
    row.cut_left(9.0);
    let button = ui.button_width(None, "Fit") - 6.0;
    let button = row.cut_right(button + 4.0).middle(button, 22.0);
    ui.text(row, "The cells are stretched", Style::Body, ui.theme.text);
    ui.tip(row, "Their width and height do not fit to the tiles in the picture");
    if ui.button(button, Button::Main, None, "Fit") {
        let size = format!("{} {}", decimal(width, 4), decimal(wanted, 4));
        workspace.document.apply("Fit cells", vec![stage::set(map, "tiles", "size", size)]);
    }
    rest.cut_top(6.0);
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
            ui.picture(preview, spot, workspace.is_smooth(sheet));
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
    ui.picture(whole, spot, workspace.is_smooth(sheet));
    draw_cuts(ui, area, sheet);
    tile_cells::draw_cells(ui, area, sheet, spot);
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, Screen};
    use lindworm_ui::{Input, Theme};

    use super::*;
    use crate::actions::{self, Action, part};
    use crate::plugins::Plugins;
    use crate::themes::ThemeFiles;
    use crate::trial::Bench;
    use crate::view::{self, Around, pick};

    /// The whole window with a map that is painted with one tile.
    struct Painter {
        bench: Bench,
        ui: Ui,
    }

    impl Painter {
        /// `side` is how wide and high a cell of the map is.
        fn new(name: &str, side: &str) -> Painter {
            let mut bench = Bench::empty(name, "Painted");
            let size = format!("{side} {side}");
            let tiles = part("tiles", &[("size", &size)]);
            bench.workspace.add_object("Map", None, [0.0; 2], vec![tiles]);
            bench.workspace.update_stage();
            start(&mut bench.workspace);
            let stamp = Stamp::of_picture(&Sheet::new(""), 0, 0);
            bench.workspace.view.painting.brush = Some(Brush::Stamp(stamp));
            let mut painter = Painter { bench, ui: Ui::new(Theme::default()) };
            painter.frame(|_| {});
            painter
        }

        fn frame(&mut self, input: impl FnOnce(&mut Input)) {
            let controls = Controls::default();
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            let window = self.ui.begin(&controls, screen, Duration::from_millis(16));
            input(&mut self.ui.input);
            let mut themes = ThemeFiles::built_in();
            let mut plugins = Plugins::default();
            let mut around = Around { themes: &mut themes, plugins: &mut plugins, recent: &[] };
            view::show(&mut self.bench.workspace, &mut self.ui, &controls, &mut around, window);
            self.ui.end();
            self.bench.workspace.update_stage();
        }

        /// A place in the window, seen from the middle of the scene.
        fn at(&self, [x, y]: [f32; 2]) -> [f32; 2] {
            let [left, top] = self.bench.workspace.view.scene.area.center();
            [left + x, top + y]
        }

        /// Presses the left button, or the right one, and keeps it down.
        fn press(&mut self, at: [f32; 2], right: bool, shift: bool) {
            let mouse = self.at(at);
            self.frame(|input| {
                (input.mouse, input.shift) = (mouse, shift);
                (input.clicked, input.held) = (!right, !right);
                (input.right_clicked, input.right_held) = (right, right);
            });
        }

        fn drag(&mut self, at: [f32; 2], right: bool) {
            let mouse = self.at(at);
            self.frame(|input| {
                (input.mouse, input.held, input.right_held) = (mouse, !right, right);
            });
        }

        /// Two frames, as the release itself still belongs to the drag.
        fn release(&mut self, at: [f32; 2]) {
            let mouse = self.at(at);
            self.frame(|input| input.mouse = mouse);
            self.frame(|input| input.mouse = mouse);
        }

        fn perform(&mut self, action: Action) {
            actions::perform(&mut self.bench.workspace, &mut self.ui, action);
        }

        fn painted(&self) -> usize {
            let workspace = &self.bench.workspace;
            let id = workspace.document.scene().objects[0].id;
            workspace.stage.map(id).unwrap().1.cells.iter().count()
        }
    }

    #[test]
    fn a_hexagon_is_painted_where_the_mouse_is() {
        let mut painter = Painter::new("hexagons", "1");
        let grid = Grid::HexagonRows;
        let sheet = Sheet { columns: 2, grid, ..Sheet::new("land.png") };
        painter.bench.workspace.set_sheet("Cut", sheet, None);
        let map = painter.bench.workspace.selection[0];
        let picture = vec![stage::set(map, "tiles", "picture", "land.png".to_owned())];
        painter.bench.workspace.apply("Picture", picture, None);
        painter.frame(|_| {});
        let zoom = painter.bench.workspace.view.scene.zoom();
        // The second row begins half a cell further right, and lies three quarters higher.
        let at = [2.0, -1.25].map(|cells| (cells * zoom) as f32);
        painter.press(at, false, false);
        painter.release(at);
        let entity = painter.bench.workspace.stage.map(map).unwrap().1;
        let cells: Vec<Cell> = entity.cells.iter().map(|(cell, _)| cell).collect();
        assert_eq!(cells, [Cell::new(1, 1)]);
    }

    #[test]
    fn escape_gives_up_what_is_being_painted() {
        let mut painter = Painter::new("paint-escape", "1");
        painter.press([0.0, 0.0], false, false);
        painter.drag([200.0, 0.0], false);
        assert!(painter.painted() > 1);
        painter.perform(Action::SelectNothing);
        painter.drag([200.0, 80.0], false);
        painter.release([200.0, 80.0]);
        assert_eq!(painter.painted(), 0);
        assert!(painter.bench.workspace.document.next_redo().is_none(), "as if never painted");
        assert_eq!(painter.bench.workspace.tool, Tool::Paint);
        painter.perform(Action::SelectNothing);
        assert_eq!(painter.bench.workspace.tool, Tool::Select, "now it ends painting");
    }

    #[test]
    fn undo_during_a_stroke_takes_it_back_and_ends_it() {
        let mut painter = Painter::new("paint-undo", "1");
        painter.press([0.0, 0.0], false, false);
        painter.drag([200.0, 0.0], false);
        painter.perform(Action::Undo);
        painter.drag([200.0, 80.0], false);
        painter.release([200.0, 80.0]);
        assert_eq!(painter.painted(), 0);
        assert_eq!(painter.bench.workspace.document.scene().objects.len(), 1, "the map stays");
    }

    /// A stroke tells the inspector how many tiles its text has, instead of letting it
    /// read the text.
    #[test]
    fn what_is_painted_shows_the_same_as_a_stage_built_anew() {
        let mut painter = Painter::new("painting-shown", "1");
        let workspace = &painter.bench.workspace;
        assert_eq!(pick::marks(workspace).len(), 1, "a map without tiles has a mark");
        painter.press([0.0, 0.0], false, false);
        painter.drag([120.0, 60.0], false);
        painter.release([120.0, 60.0]);
        let workspace = &mut painter.bench.workspace;
        assert!(pick::marks(workspace).is_empty());
        let shown = format!("{:?}", workspace.stage.scenery);
        workspace.look_again();
        assert_eq!(format!("{:?}", workspace.stage.scenery), shown);
    }

    #[test]
    fn a_stroke_leaves_the_right_count_of_tiles() {
        let mut painter = Painter::new("paint-count", "1");
        painter.press([0.0, 0.0], false, false);
        painter.drag([200.0, 0.0], false);
        painter.release([200.0, 0.0]);
        let painted = painter.painted();
        assert!(painted > 1);
        let workspace = &mut painter.bench.workspace;
        let object = &workspace.document.scene().objects[0];
        let text = object.part("tiles").and_then(|part| part.field("cells")).unwrap().to_owned();
        assert_eq!(workspace.view.inspector.counted.count(&text), painted);
    }

    #[test]
    fn another_tool_ends_a_stroke_and_keeps_it() {
        let mut painter = Painter::new("paint-tool", "1");
        painter.press([0.0, 0.0], false, false);
        painter.drag([200.0, 0.0], false);
        let painted = painter.painted();
        painter.perform(Action::ToolSelect);
        painter.drag([200.0, 0.0], false);
        painter.release([200.0, 0.0]);
        painter.perform(Action::ToolPaint);
        painter.release([200.0, 160.0]);
        painter.release([0.0, 160.0]);
        assert_eq!(painter.painted(), painted);
    }

    #[test]
    fn the_right_button_empties_a_rectangle() {
        let mut painter = Painter::new("paint-empty", "1");
        for (way, shift) in [(Way::Brush, true), (Way::Rectangle, false)] {
            choose_way(&mut painter.bench.workspace, way);
            painter.press([0.0, 0.0], false, true);
            painter.drag([120.0, 120.0], false);
            painter.release([120.0, 120.0]);
            assert!(painter.painted() >= 9, "{}", painter.painted());
            painter.press([0.0, 0.0], true, shift);
            painter.drag([120.0, 120.0], true);
            painter.release([120.0, 120.0]);
            assert_eq!(painter.painted(), 0);
        }
    }

    #[test]
    fn a_rectangle_has_a_largest_size() {
        // So small that a part of the view has more cells than allowed.
        let mut painter = Painter::new("paint-huge", "0.02");
        painter.press([-200.0, -150.0], false, true);
        painter.drag([-190.0, -140.0], false);
        assert!(painter.painted() > 0);
        painter.drag([200.0, 150.0], false);
        assert_eq!(painter.painted(), 0);
        let notice = painter.bench.workspace.notice.as_ref().expect("it says why");
        assert!(notice.text.contains("100000 cells"), "{}", notice.text);
        painter.release([200.0, 150.0]);
        assert_eq!(painter.painted(), 0);
    }
}
