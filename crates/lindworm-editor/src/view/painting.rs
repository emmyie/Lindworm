//! Painting a map: the palette in the inspector, and what the mouse does in the scene.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use lindworm_app::CursorIcon;
use lindworm_draw::Color;
use lindworm_link::{FrameInfo, number};
use lindworm_player::TileLook;
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};
use lindworm_world::{Cell, Cells, CellsWriter, EntityId, Grid, Paint, Sheet, paint_while};

use super::dialogs::{Dialog, buttons, dialog};
use super::paint::{OPEN, Sketch};
use super::picture::{cell, draw_cuts, frame_at, frame_of, place_picture};
use super::tile_cells;
use crate::assets::Asset;
use crate::behind::{self, Behind, Watch};
use crate::brush::{Brush, Stamp, Way, alike, all_between, corners, count_between, has_room, line};
use crate::outline::At;
use crate::stage::{self, Bounds, Side, decimal};
use crate::workspace::{Tool, Workspace};

/// Up to this many cells are painted while the mouse moves. More of them are painted on
/// a thread of their own, with a window that tells how far it is.
const WHILE_MOVING: u64 = 100_000;
/// A stamp with more tiles than this is only shown as an outline before it is put down.
const LARGEST_SHOWN: u64 = 10_000;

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
    /// Whether it has changed the map in the document yet.
    has_written: bool,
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

    /// What it does to the cells up to `to`. `brush` is what it paints with.
    fn step(&self, brush: Option<&Brush>, to: Cell, is_first: bool) -> Option<Step> {
        let (way, brush) = match self.does {
            Does::Pick => return None,
            Does::Empty => (Way::Rectangle, None),
            Does::Paint(Way::Eraser) => (Way::Eraser, None),
            Does::Paint(way) => (way, Some(brush?.clone())),
        };
        // The bucket fills once, where it was put down.
        if way == Way::Fill && !is_first {
            return None;
        }
        Some(Step { way, brush, from: self.from, last: self.last, to })
    }
}

/// Why cells cannot be painted.
enum Refused {
    /// The picture has no tiles for the kind of this name.
    NoTiles(String),
    /// There is not enough memory for so many cells.
    NoRoom(u64),
}

/// One change of the cells of a map by the mouse.
struct Step {
    way: Way,
    /// Nothing empties the cells.
    brush: Option<Brush>,
    /// Where the stroke began, where it was last, and where it is now.
    from: Cell,
    last: Cell,
    to: Cell,
}

impl Step {
    /// How many cells it may reach, without going through them.
    fn size(&self, cells: &Cells, grid: Grid) -> u64 {
        let length = || u64::from(grid.distance(self.last, self.to).unsigned_abs()) + 1;
        match self.way {
            Way::Rectangle => count_between(corners(self.from, self.to)),
            Way::Eraser => length(),
            Way::Brush => {
                let block = self.brush.as_ref().map_or(1, |brush| brush.count());
                length().saturating_mul(block)
            }
            Way::Fill => cells.room().map_or(0, count_between),
        }
    }

    /// Paints `cells`. Returns whether all of it was done, which it is not once `watch`
    /// says to stop.
    fn paint(
        &self,
        cells: &mut Cells,
        sheet: Option<&Sheet>,
        watch: &Watch,
    ) -> Result<bool, Refused> {
        let grid = sheet.map_or(Grid::Square, |sheet| sheet.grid);
        let mut go_on = |done: u64, all: u64| watch.go_on(done as usize, all as usize);
        let brush = self.brush.as_ref();
        // A rectangle and a bucket check later, as they need less than they may reach.
        if matches!(self.way, Way::Brush | Way::Eraser) {
            let count = self.size(cells, grid);
            if !has_room(count) {
                return Err(Refused::NoRoom(count));
            }
        }
        // The tiles of a stamp continue where the stroke began.
        let origin = brush.map(|brush| brush.origin(grid, self.from));
        let what = (brush, origin.unwrap_or(self.from), grid);
        match self.way {
            Way::Eraser => put(cells, sheet, what, line(grid, self.last, self.to), &mut go_on),
            Way::Brush => {
                let reach = |cell| brush.into_iter().flat_map(move |it| it.reach(grid, cell));
                let line = line(grid, self.last, self.to);
                let mut reached: Vec<Cell> = line.into_iter().flat_map(reach).collect();
                reached.sort();
                reached.dedup();
                put(cells, sheet, what, reached, &mut go_on)
            }
            Way::Rectangle => {
                let area = corners(self.from, self.to);
                // The tiles of a stamp in a rectangle begin at its lower left corner.
                let what = (brush, area[0], grid);
                // Only the cells with a tile can be emptied, however large the rectangle is.
                if brush.is_none() {
                    let there = cells.within(area[0], area[1]).map(|(cell, _)| cell);
                    let there: Vec<Cell> = there.collect();
                    return put(cells, sheet, what, there, &mut go_on);
                }
                let count = count_between(area);
                if !has_room(count) {
                    return Err(Refused::NoRoom(count));
                }
                put(cells, sheet, what, all_between(area), &mut go_on)
            }
            Way::Fill => {
                let none = Sheet::new("");
                let mut too_many = None;
                let mut found = |done| {
                    // Room for as many again, before the search goes on to find them.
                    too_many = (!has_room(2 * done as u64)).then_some(done as u64);
                    too_many.is_none() && watch.go_on(done, 0)
                };
                let Some(found) = alike(cells, sheet.unwrap_or(&none), self.to, &mut found) else {
                    return too_many.map_or(Ok(false), |count| Err(Refused::NoRoom(count)));
                };
                put(cells, sheet, what, found, &mut go_on)
            }
        }
    }
}

/// Puts into each of these cells what the brush has there, or empties them without one.
/// Cells beyond the largest possible map are left out.
fn put(
    cells: &mut Cells,
    sheet: Option<&Sheet>,
    (brush, origin, grid): (Option<&Brush>, Cell, Grid),
    at: impl IntoIterator<Item = Cell>,
    go_on: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<bool, Refused> {
    let at = at.into_iter().filter(|cell| Cells::is_possible(*cell));
    let one = match brush {
        // Each cell has another tile of it.
        Some(stamp @ Brush::Stamp(_)) => {
            let painted = stamp.paint(grid, origin, at);
            return paint_while(cells, sheet, &painted, go_on).map_err(Refused::NoTiles);
        }
        Some(Brush::Kind(name)) => Paint::Kind(name.clone()),
        None => Paint::Nothing,
    };
    // All share it, which saves memory in large areas.
    let painted: Vec<(Cell, &Paint)> = at.map(|cell| (cell, &one)).collect();
    paint_while(cells, sheet, &painted, go_on).map_err(Refused::NoTiles)
}

/// Paint that takes longer than a frame.
pub struct Painting {
    map: u32,
    /// The revision of the document that it began with.
    revision: u64,
    gesture: u64,
    work: Behind<Result<Cells, Refused>>,
}

impl PaintState {
    /// Whether a stroke goes on right now, from pressing the button to letting go of it.
    /// While it does, the game is sent the scene once when the stroke ends, and not
    /// with every step of it.
    pub fn is_stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// How many tiles a map has, while a stroke changes it.
    pub fn tiles_while_painting(&self, map: u32) -> Option<usize> {
        let stroke = self.stroke.as_ref()?;
        (stroke.map == map && stroke.has_written).then(|| self.writer.tiles())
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
        let has_written = false;
        let stroke =
            Stroke { map: id, does, before, now, from, last, gesture, is_followed, has_written };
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
    let brush = workspace.view.painting.brush.as_ref();
    let Some(step) = stroke.step(brush, to, is_first).filter(|_| has_moved) else {
        stroke.last = to;
        workspace.view.painting.stroke = Some(stroke);
        return;
    };
    let Some((_, tiles, sheet)) = workspace.stage.map(stroke.map) else { return };
    let grid = sheet.map_or(Grid::Square, |sheet| sheet.grid);
    let is_large = step.size(&tiles.cells, grid) > WHILE_MOVING;
    let sheet = sheet.cloned();
    if step.way == Way::Rectangle {
        stroke.now = stroke.before.clone();
    }
    if is_large && !stroke.is_area() {
        // The stroke ends with this.
        return paint_behind(workspace, stroke, step);
    }
    // A large rectangle is only shown as an outline until the button is let go of.
    if !is_large && let Err(why) = step.paint(&mut stroke.now, sheet.as_ref(), &Watch::default()) {
        return complain_about(workspace, &why);
    }
    stroke.last = to;
    let is_changed =
        workspace.stage.map(stroke.map).is_some_and(|(_, tiles, _)| tiles.cells != stroke.now);
    if is_changed {
        write_map(workspace, stroke.map, stroke.gesture, &stroke.now);
        stroke.has_written = true;
    }
    workspace.view.painting.stroke = Some(stroke);
}

fn complain_about(workspace: &mut Workspace, why: &Refused) {
    workspace.complain(match why {
        Refused::NoTiles(kind) => format!("The picture has no tiles for \u{201c}{kind}\u{201d}."),
        Refused::NoRoom(cells) => format!("There is not enough memory for {cells} cells."),
    });
}

/// Changes the document and what is shown, all of a stroke as one change.
fn write_map(workspace: &mut Workspace, map: u32, gesture: u64, cells: &Cells) {
    let text = workspace.view.painting.writer.write(cells);
    let change = stage::set(map, "tiles", "cells", text);
    let name = format!("Paint {}", workspace.selection_name());
    let before = workspace.document.revision();
    workspace.document.apply_during(gesture, &name, vec![change]);
    workspace.show_painted(before, map, cells);
}

/// Tells the inspector how many tiles a map has that was just painted, so that it does not
/// read all of it again. Once a stroke is over, since this copies the whole text.
fn keep_count(workspace: &mut Workspace, map: u32) {
    let object = workspace.document.object(map);
    let text = object.and_then(|object| object.part("tiles")?.field("cells"));
    if let Some(text) = text.map(str::to_owned) {
        let tiles = workspace.view.painting.writer.tiles();
        workspace.view.inspector.counted.keep(text, tiles);
    }
}

/// Paints on a thread of its own, while a window tells how far it is.
fn paint_behind(workspace: &mut Workspace, stroke: Stroke, step: Step) {
    let Some((_, _, sheet)) = workspace.stage.map(stroke.map) else { return };
    let (sheet, mut cells) = (sheet.cloned(), stroke.now);
    let work = behind::start(move |watch| match step.paint(&mut cells, sheet.as_ref(), watch) {
        Ok(true) => Some(Ok(cells)),
        Ok(false) => None,
        Err(why) => Some(Err(why)),
    });
    let (map, gesture, revision) = (stroke.map, stroke.gesture, workspace.document.revision());
    let painting = Painting { map, revision, gesture, work };
    workspace.view.dialogs.open(Dialog::Painting(painting));
}

/// Tells how far the painting is, until it is done or stopped.
pub fn show_behind(workspace: &mut Workspace, ui: &mut Ui, painting: Painting) -> Option<Painting> {
    let result = painting.work.result();
    let (done, all) = painting.work.so_far();
    let text = match all {
        0 => format!("Looking for the cells. {done} found so far."),
        _ => format!("{} % painted.", done * 100 / all),
    };
    let is_stopped = dialog(ui, "Painting", [360.0, 130.0], |ui, mut area| {
        ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
        buttons(ui, area, &["Stop"]).is_some()
    });
    // Dropping the work stops it. That counts also if it was just done.
    if is_stopped || ui.input.escape {
        return None;
    }
    match result {
        Some(result) => {
            take_over(workspace, &painting, result);
            None
        }
        None => Some(painting),
    }
}

fn take_over(
    workspace: &mut Workspace,
    painting: &Painting,
    result: Option<Result<Cells, Refused>>,
) {
    match result {
        // Only if the thread of the work broke down.
        None => workspace.complain("Painting failed."),
        Some(Err(why)) => complain_about(workspace, &why),
        // Such as a file that another program wrote meanwhile.
        Some(Ok(_)) if workspace.document.revision() != painting.revision => {
            workspace.complain("The scene changed meanwhile, so nothing was painted.");
        }
        Some(Ok(cells)) => {
            write_map(workspace, painting.map, painting.gesture, &cells);
            keep_count(workspace, painting.map);
        }
    }
}

/// The button was let go of.
fn finish(workspace: &mut Workspace) {
    let Some(stroke) = workspace.view.painting.stroke.take() else { return };
    if stroke.has_written {
        keep_count(workspace, stroke.map);
    }
    if stroke.does != Does::Pick {
        // A large rectangle was only shown as an outline, and is painted now.
        let brush = workspace.view.painting.brush.as_ref();
        let step = stroke.step(brush, stroke.last, true);
        let area = step.filter(|step| step.way == Way::Rectangle);
        if let Some(step) =
            area.filter(|step| count_between(corners(step.from, step.to)) > WHILE_MOVING)
        {
            paint_behind(workspace, stroke, step);
        }
        return;
    }
    let sheet = workspace.stage.map(stroke.map).and_then(|(_, _, sheet)| sheet);
    let grid = sheet.map_or(Grid::Square, |sheet| sheet.grid);
    let single = stroke.now.get(stroke.from).filter(|_| stroke.from == stroke.last);
    let kind = single.and_then(|tile| sheet?.kind_of(tile.number));
    let count = count_between(corners(stroke.from, stroke.last));
    let brush = match kind {
        Some(kind) => Brush::Kind(kind.name.clone()),
        None if !has_room(count) => return complain_about(workspace, &Refused::NoRoom(count)),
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
            let color = if stroke.does == Does::Empty { ui.theme.bad } else { ui.accent };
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
    // The tiles of a huge stamp would take too long to show.
    if painting.way != Way::Fill && brush.count() > LARGEST_SHOWN {
        return show(brush.corners(grid, cell), ui.accent);
    }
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
    let what = (Some(brush), origin, grid);
    if put(&mut after, sheet, what, cells.iter().copied(), &mut |_, _| true).is_err() {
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
    use lindworm_link::Inputs;
    use lindworm_ui::{Input, Theme};

    use super::*;
    use crate::actions::{self, Action, part};
    use crate::plugins::Plugins;
    use crate::themes::ThemeFiles;
    use crate::trial::Bench;
    use crate::view::{self, Around, pick};
    use lindworm_world::Tile;

    /// The whole window with a map that is painted with one tile.
    struct Painter {
        bench: Bench,
        ui: Ui,
        /// Whether the workspace updates before the window is shown, as the application
        /// does it, so that what is sent to the game can be counted.
        live: bool,
        /// What was sent to the game since it was last taken away.
        sent: Vec<String>,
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
            let mut painter =
                Painter { bench, ui: Ui::new(Theme::default()), live: false, sent: Vec::new() };
            painter.frame(|_| {});
            painter
        }

        /// The same, with a game that is connected, so that sends to it can be counted.
        fn live(name: &str, side: &str) -> Painter {
            let mut painter = Painter::new(name, side);
            painter.live = true;
            painter.bench.workspace.run.pretend_game();
            painter
        }

        fn frame(&mut self, input: impl FnOnce(&mut Input)) {
            let controls = Controls::default();
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            let window = self.ui.begin(&controls, screen, Duration::from_millis(16));
            input(&mut self.ui.input);
            if self.live {
                // As the application does it: the workspace updates first.
                self.bench.workspace.update(Duration::from_millis(16), |_| Inputs::default());
            }
            let mut themes = ThemeFiles::built_in();
            let mut plugins = Plugins::default();
            let mut around = Around { themes: &mut themes, plugins: &mut plugins, recent: &[] };
            view::show(&mut self.bench.workspace, &mut self.ui, &controls, &mut around, window);
            self.ui.end();
            self.bench.workspace.update_stage();
            if self.live {
                // As if the game answered every question within the frame.
                self.sent.extend(self.bench.workspace.run.take_sent_scenes());
            }
        }

        /// What was sent to the game since the last call.
        fn take_sent(&mut self) -> Vec<String> {
            std::mem::take(&mut self.sent)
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

        /// Frames until nothing is painted behind the window any more.
        fn wait(&mut self) {
            let start = std::time::Instant::now();
            while !self.bench.workspace.view.dialogs.are_closed() {
                assert!(start.elapsed() < Duration::from_secs(60), "it takes too long");
                self.frame(|_| {});
                std::thread::yield_now();
            }
        }

        fn painted(&self) -> usize {
            let workspace = &self.bench.workspace;
            let id = workspace.document.scene().objects[0].id;
            workspace.stage.map(id).unwrap().1.cells.iter().count()
        }
    }

    /// `cargo test --release -p lindworm-editor -- --ignored --nocapture bench_`
    #[test]
    #[ignore = "a measurement"]
    fn bench_painting() {
        use std::time::Instant;
        let memory = || {
            let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let line = status.lines().find(|line| line.starts_with("VmRSS"));
            let kilobytes = line.and_then(|line| line.split_whitespace().nth(1));
            kilobytes.and_then(|number| number.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0
        };
        println!(
            "side | idle frame ms | paint step ms (middle, worst) | MB after 0, 20, 40 strokes"
        );
        for side in [1000_i32, 4000] {
            let mut painter = Painter::new(&format!("bench-painting-{side}"), "0.1");
            let mut cells = Cells::default();
            let tiles = ["0", "1", "2", "3"].map(|tile| Tile::parse(tile).expect("a tile"));
            let mut random = 1_u64;
            for y in -side / 2..side / 2 {
                for x in -side / 2..side / 2 {
                    random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    cells.set(Cell { x, y }, Some(tiles[(random >> 62) as usize]));
                }
            }
            let map = painter.bench.workspace.document.scene().objects[0].id;
            let change = vec![stage::set(map, "tiles", "cells", cells.write())];
            painter.bench.workspace.apply("Fill", change, None);
            painter.frame(|_| {});
            painter.frame(|_| {});
            let start = Instant::now();
            for _ in 0..10 {
                painter.frame(|_| {});
            }
            let idle = start.elapsed().as_secs_f64() * 100.0;
            let before = memory();
            let (mut steps, mut after) = (Vec::new(), Vec::new());
            for stroke in 0..40 {
                // The right button takes tiles away, so that every step changes the map.
                let y = -200.0 + stroke as f32 * 9.0;
                painter.press([-200.0, y], true, false);
                for step in 1..8 {
                    let start = Instant::now();
                    painter.drag([-200.0 + step as f32 * 45.0, y], true);
                    steps.push(start.elapsed().as_secs_f64() * 1e3);
                }
                painter.release([115.0, y]);
                if stroke == 19 || stroke == 39 {
                    after.push(memory());
                }
            }
            steps.sort_by(f64::total_cmp);
            let (middle, worst) = (steps[steps.len() / 2], steps[steps.len() - 1]);
            println!(
                "{side} | {idle:.2} | {middle:.1}, {worst:.1} | {before:.0}, {:.0}, {:.0}",
                after[0], after[1]
            );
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
    fn a_huge_rectangle_is_painted_behind_the_window_and_can_be_stopped() {
        let mut painter = Painter::new("paint-huge", "0.01");
        choose_way(&mut painter.bench.workspace, Way::Rectangle);
        let paint = |painter: &mut Painter| {
            painter.press([-200.0, -150.0], false, false);
            painter.drag([200.0, 150.0], false);
            assert_eq!(painter.painted(), 0, "only its outline shows meanwhile");
        };
        paint(&mut painter);
        painter.release([200.0, 150.0]);
        painter.wait();
        let count = painter.painted();
        assert!(count > WHILE_MOVING as usize, "{count}");
        painter.perform(Action::Undo);
        painter.bench.workspace.update_stage();
        assert_eq!(painter.painted(), 0, "all of it is one change");

        paint(&mut painter);
        let end = painter.at([200.0, 150.0]);
        painter.frame(|input| input.mouse = end);
        painter.frame(|input| (input.mouse, input.escape) = (end, true));
        assert!(painter.bench.workspace.view.dialogs.are_closed());
        assert_eq!(painter.painted(), 0);
    }

    #[test]
    fn what_memory_cannot_hold_is_refused_and_still_erased() {
        // Cells so small that a drag across the window goes over billions of them.
        let mut painter = Painter::new("paint-too-much", "0.00002");
        painter.press([0.0, 0.0], false, false);
        painter.release([0.0, 0.0]);
        choose_way(&mut painter.bench.workspace, Way::Rectangle);
        let drag = |painter: &mut Painter, right| {
            // The window of the painting before is gone only after a frame.
            painter.frame(|_| {});
            painter.press([-200.0, -150.0], right, false);
            painter.drag([200.0, 150.0], right);
            painter.release([200.0, 150.0]);
            painter.wait();
        };
        drag(&mut painter, false);
        let said = painter.bench.workspace.notice.as_ref().map(|notice| notice.text.clone());
        assert!(said.is_some_and(|said| said.starts_with("There is not enough memory")));
        assert_eq!(painter.painted(), 1, "the one from before is all");
        // Emptying only has to do with the cells that have a tile.
        drag(&mut painter, true);
        assert_eq!(painter.painted(), 0);
    }

    #[test]
    fn a_large_stamp_dragged_far_is_refused() {
        let mut cells = Cells::default();
        let corner = Cell::new(999, 999);
        let stamp = Stamp::of_map(&cells, Grid::Square, Cell::new(0, 0), corner);
        let step = Step {
            way: Way::Brush,
            brush: Some(Brush::Stamp(stamp)),
            from: Cell::new(0, 0),
            last: Cell::new(0, 0),
            to: Cell::new(40_000_000, 0),
        };
        let done = step.paint(&mut cells, None, &Watch::default());
        assert!(matches!(done, Err(Refused::NoRoom(count)) if count > 1_000_000_000_000));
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

    /// A stroke changes the document with every step, but the game is sent the whole
    /// scene only once, when the stroke ends.
    #[test]
    fn a_stroke_sends_the_scene_once_when_it_ends() {
        let mut painter = Painter::live("paint-send-once", "1");
        painter.press([0.0, 0.0], false, false);
        assert!(painter.take_sent().is_empty(), "the press is not sent yet");
        for step in 1..8 {
            painter.drag([step as f32 * 30.0, 0.0], false);
            assert!(painter.take_sent().is_empty(), "step {step} is not sent yet");
        }
        assert!(painter.painted() > 1, "the stroke did paint");
        painter.release([210.0, 0.0]);
        // The send follows in the next frame, once the release has been shown.
        painter.frame(|_| {});
        let sent = painter.take_sent();
        assert_eq!(sent.len(), 1, "one send when the button is let go of");
        let workspace = &painter.bench.workspace;
        let expected = workspace.scene_to_play(workspace.run.chosen_before());
        assert_eq!(sent[0], expected, "the game gets the map as the document has it");

        // A second stroke is one send again, and not one for every step.
        painter.press([0.0, 100.0], false, false);
        painter.drag([100.0, 100.0], false);
        assert!(painter.take_sent().is_empty(), "nothing is sent while it goes on");
        painter.release([100.0, 100.0]);
        // The send follows in the next frame, once the release has been shown.
        painter.frame(|_| {});
        assert_eq!(painter.take_sent().len(), 1, "one send for the second stroke too");
    }

    /// Giving a stroke up puts the document back as it was, so there is nothing new
    /// to send, and the game never saw the stroke.
    #[test]
    fn giving_a_stroke_up_sends_nothing() {
        let mut painter = Painter::live("paint-send-cancel", "1");
        // A first stroke brings the game up to date, so that only the next ones count.
        painter.press([0.0, 0.0], false, false);
        painter.release([0.0, 0.0]);
        // The send follows in the next frame, once the release has been shown.
        painter.frame(|_| {});
        assert_eq!(painter.take_sent().len(), 1, "the first stroke is sent once");
        let painted = painter.painted();

        for action in [Action::SelectNothing, Action::Undo] {
            painter.press([0.0, 200.0], false, false);
            painter.drag([200.0, 200.0], false);
            assert!(painter.take_sent().is_empty(), "nothing is sent while the stroke goes on");
            assert!(painter.painted() > painted, "the stroke did paint");
            painter.perform(action);
            painter.frame(|_| {});
            painter.frame(|_| {});
            assert!(painter.take_sent().is_empty(), "giving the stroke up sends nothing");
            assert_eq!(painter.painted(), painted, "what was painted is put back");
        }
    }

    /// Another tool ends the stroke and keeps what it painted, and that goes out once.
    #[test]
    fn another_tool_sends_what_was_painted_once() {
        let mut painter = Painter::live("paint-send-tool", "1");
        painter.press([0.0, 0.0], false, false);
        painter.drag([200.0, 0.0], false);
        assert!(painter.take_sent().is_empty(), "nothing is sent while the stroke goes on");
        let painted = painter.painted();
        assert!(painted > 1, "the stroke did paint");
        painter.perform(Action::ToolSelect);
        // The stroke ends only once the window is shown without the paint tool.
        painter.frame(|_| {});
        painter.frame(|_| {});
        painter.frame(|_| {});
        let sent = painter.take_sent();
        assert_eq!(sent.len(), 1, "one send when the stroke ends");
        let workspace = &painter.bench.workspace;
        assert_eq!(sent[0], workspace.scene_to_play(workspace.run.chosen_before()));
        assert_eq!(painter.painted(), painted, "what was painted stays");
    }

    /// A rectangle too large to paint while the mouse moves is painted on a thread of
    /// its own, and goes out once it is done.
    #[test]
    fn a_large_rectangle_is_sent_once_it_is_painted() {
        let mut painter = Painter::live("paint-send-large", "0.01");
        // A first stroke brings the game up to date, so that only what follows counts.
        painter.press([0.0, 0.0], false, false);
        painter.release([0.0, 0.0]);
        // The send follows in the next frame, once the release has been shown.
        painter.frame(|_| {});
        assert_eq!(painter.take_sent().len(), 1, "the first stroke is sent once");
        choose_way(&mut painter.bench.workspace, Way::Rectangle);
        painter.press([-200.0, -150.0], false, false);
        painter.drag([200.0, 150.0], false);
        assert!(painter.take_sent().is_empty(), "nothing is sent while it is dragged");
        assert_eq!(painter.painted(), 1, "only its outline shows meanwhile");
        painter.release([200.0, 150.0]);
        assert!(painter.take_sent().is_empty(), "the outline alone changes nothing");
        painter.wait();
        // The window that tells how far it is closes in the frame that takes it over.
        painter.frame(|_| {});
        let sent = painter.take_sent();
        assert_eq!(sent.len(), 1, "the painted rectangle goes out once");
        let workspace = &painter.bench.workspace;
        assert_eq!(sent[0], workspace.scene_to_play(workspace.run.chosen_before()));
        assert!(painter.painted() > WHILE_MOVING as usize, "{}", painter.painted());
    }

    /// A brush stroke with small steps and then one step over WHILE_MOVING cells:
    /// the large step is painted in a thread behind its window and consumes the
    /// stroke mid-drag. Nothing is sent while the button is held, and what was
    /// painted goes out once, after the threaded paint is over.
    #[test]
    fn a_mixed_brush_stroke_sends_once_the_threaded_paint_ends() {
        let mut painter = Painter::live("paint-send-mixed", "0.001");
        // A first stroke brings the game up to date, so that only what follows counts.
        painter.press([0.0, 0.0], false, false);
        painter.release([0.0, 0.0]);
        // The send follows in the next frame, once the release has been shown.
        painter.frame(|_| {});
        assert_eq!(painter.take_sent().len(), 1, "the first stroke is sent once");
        // Small steps with the button held paint, and nothing is sent.
        let zoom = painter.bench.workspace.view.scene.zoom() as f32;
        let px_per_cell = 0.001 * zoom;
        let from = [100.0 * px_per_cell, 0.0];
        painter.press(from, false, false);
        painter.drag([from[0] + 3.0 * px_per_cell, 0.0], false);
        painter.drag([from[0] + 6.0 * px_per_cell, 0.0], false);
        assert!(painter.take_sent().is_empty(), "no small step is sent");
        // One step over WHILE_MOVING cells goes to a thread behind its window and
        // consumes the stroke mid-drag.
        let to = [from[0] + (6.0 + 110_000.0) * px_per_cell, 0.0];
        painter.drag(to, false);
        assert!(
            !painter.bench.workspace.view.dialogs.are_closed(),
            "the large step is painted in a thread"
        );
        assert!(painter.take_sent().is_empty(), "the diversion sends nothing");
        // The button is still held while the thread paints: still nothing is sent.
        for _ in 0..3 {
            let mouse = painter.at(to);
            painter.frame(|input| (input.mouse, input.held) = (mouse, true));
            assert!(painter.take_sent().is_empty(), "nothing is sent while the button is held");
        }
        painter.release(to);
        assert!(painter.take_sent().is_empty(), "the release alone sends nothing");
        painter.wait();
        // The window that tells how far it is closes in the frame that takes it over.
        painter.frame(|_| {});
        let sent = painter.take_sent();
        assert_eq!(sent.len(), 1, "what was painted goes out once");
        let workspace = &painter.bench.workspace;
        assert_eq!(sent[0], workspace.scene_to_play(workspace.run.chosen_before()));
        assert!(painter.painted() > WHILE_MOVING as usize, "{}", painter.painted());
    }
}
