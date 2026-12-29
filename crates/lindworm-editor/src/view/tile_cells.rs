//! The cells of a map as a part of its picture: how they lie next to each other, and which part
//! of a tile lies in its cell.

use lindworm_draw::{Color, Spot};
use lindworm_ui::{Entry, Icon, Id, Rect, Ui};
use lindworm_world::{Cell, Grid, Ground, Sheet, TileForm};

use super::inspector::drop_down;
use super::picture::{Step, cell, labeled, whole_number};

/// A point in quarters of the width and height of a cell, seen from its middle.
type Point = [f32; 2];

/// The cell of a tile in its picture.
#[derive(Clone, Copy)]
pub struct CellArea {
    area: Rect,
    grid: Grid,
}

impl CellArea {
    /// `area` is where all frames of the picture are, and `spot` says how many pixels it has.
    pub fn of(area: Rect, sheet: &Sheet, spot: Spot, tile: i32) -> CellArea {
        let (frame, grid) = (cell(area, sheet, tile), sheet.grid);
        let Some(ground) = sheet.ground else { return CellArea { area: frame, grid } };
        let [width, height] = frame_size([spot.width, spot.height], sheet);
        let pixel = [frame.width / width as f32, frame.height / height as f32];
        let area = Rect {
            left: frame.left + ground.left as f32 * pixel[0],
            top: frame.bottom() - (ground.bottom + ground.height) as f32 * pixel[1],
            width: ground.width as f32 * pixel[0],
            height: ground.height as f32 * pixel[1],
        };
        CellArea { area, grid }
    }

    /// One that shows a form on a square button.
    pub fn sample(button: Rect, grid: Grid) -> CellArea {
        let side = button.width;
        let area = match grid.is_isometric() {
            true => button.middle(side - 4.0, side / 2.0 - 2.0),
            false => button.middle(side - 10.0, side - 10.0),
        };
        CellArea { area, grid }
    }

    fn at(self, [x, y]: Point) -> [f32; 2] {
        let [left, top] = self.area.center();
        [left + x / 4.0 * self.area.width, top - y / 4.0 * self.area.height]
    }

    fn point(self, [x, y]: [f32; 2]) -> Point {
        let [left, top] = self.area.center();
        [(x - left) / self.area.width * 4.0, (top - y) / self.area.height * 4.0]
    }

    /// The line around the cell.
    pub fn outline(self, ui: &mut Ui, color: Color) {
        let corners = self.grid.sides().iter().map(|(corner, _)| corner.map(f32::from));
        for [start, end] in around(&corners.collect::<Vec<_>>()) {
            ui.line(self.at(start), self.at(end), 1.0, color);
        }
    }

    /// Fills the solid part of a tile. Of a platform, only the top is strong.
    pub fn fill_form(self, ui: &mut Ui, form: TileForm, color: Color) {
        let corners = form.outline(lindworm_world::Tile::new(0), self.grid);
        let corners: Vec<Point> = corners.iter().map(|corner| corner.map(f32::from)).collect();
        if !form.is_platform() {
            return self.fill(ui, &corners, color);
        }
        self.fill(ui, &corners, color.opacity(0.4));
        let width = (self.area.height / 6.0).max(2.0);
        // They go around counterclockwise, so the top goes to the left.
        for [start, end] in around(&corners).filter(|[start, end]| end[0] < start[0]) {
            ui.line(self.at(start), self.at(end), width, color);
        }
    }

    /// The part of the cell that stands for one of its neighbors, or for itself.
    pub fn fill_part(self, ui: &mut Ui, place: [i32; 2], color: Color) {
        self.fill(ui, &self.part(place), color);
    }

    fn part(self, place: [i32; 2]) -> Vec<Point> {
        if self.grid.is_hexagon() {
            let sides = self.sides();
            let inner = |corner: Point| corner.map(|at| at * INNER);
            let side = sides.iter().find(|(_, to)| *to == place);
            return match side {
                Some(([start, end], _)) => vec![inner(*start), *start, *end, inner(*end)],
                None => sides.iter().map(|([start, _], _)| inner(*start)).collect(),
            };
        }
        let [right, up] = self.steps();
        let [x, y] = place.map(|place| place as f32 / 3.0);
        let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let corners = corners.map(|[a, b]: [f32; 2]| [x + a / 6.0, y + b / 6.0]);
        corners.map(|[a, b]| [0, 1].map(|axis| a * right[axis] + b * up[axis])).to_vec()
    }

    /// Which of these parts is at a place in the window, or the closest one.
    pub fn part_at(self, at: [f32; 2]) -> [i32; 2] {
        let point = self.point(at);
        if !self.grid.is_hexagon() {
            let [right, up] = self.steps();
            let whole = cross(right, up);
            let parts = [cross(point, up) / whole, cross(right, point) / whole];
            return parts.map(|part| ((part * 3.0 + 1.5).floor() as i32 - 1).clamp(-1, 1));
        }
        // How far out it is toward each side, where 1 is on the side.
        let reach = |[start, end]: [Point; 2]| {
            let along = [end[0] - start[0], end[1] - start[1]];
            cross(point, along) / cross(start, along)
        };
        let sides = self.sides().into_iter().map(|(ends, place)| (reach(ends), place));
        let (reach, place) = sides.max_by(|a, b| a.0.total_cmp(&b.0)).expect("a grid has sides");
        if reach < INNER { [0, 0] } else { place }
    }

    /// Both ends of each side, and which cell is behind it.
    fn sides(self) -> Vec<([Point; 2], [i32; 2])> {
        let sides = self.grid.sides();
        let next = sides.iter().cycle().skip(1);
        let ends = |start: [i8; 2], end: [i8; 2]| [start, end].map(|it| it.map(f32::from));
        sides.iter().zip(next).map(|((a, place), (b, _))| (ends(*a, *b), *place)).collect()
    }

    /// How far it is to the next cell in the two directions of the grid.
    fn steps(self) -> [Point; 2] {
        let first = self.grid.middle(Cell::default());
        [[1, 0], [0, 1]].map(|steps| {
            let next = self.grid.middle(self.grid.beside(Cell::default(), steps));
            [0, 1].map(|axis| (next[axis] - first[axis]) as f32)
        })
    }

    /// Fills a form without dents, line by line.
    fn fill(self, ui: &mut Ui, corners: &[Point], color: Color) {
        let ends = |axis: usize| {
            let at = corners.iter().map(|corner| corner[axis]);
            (at.clone().fold(f32::MAX, f32::min), at.fold(f32::MIN, f32::max))
        };
        let ((left, right), (bottom, top)) = (ends(0), ends(1));
        let is_box = around(corners).all(|[start, end]| start[0] == end[0] || start[1] == end[1]);
        let mut part = |[left, bottom]: Point, [right, top]: Point| {
            let ([left, top], [right, bottom]) = (self.at([left, top]), self.at([right, bottom]));
            ui.fill(Rect::new(left, top, right - left, bottom - top), color);
        };
        if is_box {
            return part([left, bottom], [right, top]);
        }
        // Two for each point, or slopes would look like stairs.
        let lines = (self.area.height * (top - bottom) / 2.0).round().max(1.0);
        let step = (top - bottom) / lines;
        for line in 0..lines as i32 {
            let low = bottom + line as f32 * step;
            let y = low + step / 2.0;
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for [[x0, y0], [x1, y1]] in around(corners) {
                if (y0 - y) * (y1 - y) < 0.0 {
                    let x = x0 + (x1 - x0) * (y - y0) / (y1 - y0);
                    (left, right) = (left.min(x), right.max(x));
                }
            }
            if left < right {
                part([left, low], [right, low + step]);
            }
        }
    }
}

/// How much of a hexagon stands for the tile itself.
const INNER: f32 = 0.5;

fn cross([a, b]: Point, [c, d]: Point) -> f32 {
    a * d - b * c
}

/// Every pair of corners that follow each other.
fn around(corners: &[Point]) -> impl Iterator<Item = [Point; 2]> {
    corners.iter().zip(corners.iter().cycle().skip(1)).map(|(start, end)| [*start, *end])
}

/// Width and height of a frame in pixels.
fn frame_size([width, height]: [u32; 2], sheet: &Sheet) -> [i32; 2] {
    let side = |pixels: u32, count: i32| (pixels / count.max(1).unsigned_abs()).max(1) as i32;
    [side(width, sheet.columns), side(height, sheet.rows)]
}

/// The cells of all tiles, unless they are the frames themselves.
pub fn draw_cells(ui: &mut Ui, area: Rect, sheet: &Sheet, spot: Spot) {
    if sheet.grid == Grid::Square && sheet.ground.is_none() {
        return;
    }
    let color = ui.accent.opacity(0.6);
    for tile in 0..sheet.count() {
        CellArea::of(area, sheet, spot, tile).outline(ui, color);
    }
}

/// How high a cell is compared to its width, as the picture shows it.
pub fn proportion(sheet: &Sheet, size: [u32; 2]) -> f32 {
    let [width, height] = match sheet.ground {
        Some(ground) => [ground.width, ground.height],
        None => frame_size(size, sheet),
    };
    height as f32 / width as f32
}

/// In the order of the menu, with the usual ones first.
const CHOICES: [Grid; 5] =
    [Grid::Square, Grid::Isometric, Grid::IsometricRows, Grid::HexagonRows, Grid::HexagonColumns];

fn label(grid: Grid) -> &'static str {
    match grid {
        Grid::Square => "Squares",
        Grid::HexagonRows => "Hexagons in rows",
        Grid::HexagonColumns => "Hexagons in columns",
        Grid::Isometric => "Isometric",
        Grid::IsometricRows => "Isometric in rows",
    }
}

/// The part of a tile that most pictures for such a grid mean, if that is not all of it.
fn likely_ground(grid: Grid, [width, height]: [i32; 2]) -> Option<Ground> {
    let part = match grid {
        Grid::Square => return None,
        Grid::HexagonRows => 2.0 / 3_f32.sqrt(),
        Grid::HexagonColumns => 3_f32.sqrt() / 2.0,
        Grid::Isometric | Grid::IsometricRows => 0.5,
    };
    let part = (width as f32 * part).round();
    // Hexagons are often drawn a little lower or higher.
    let is_whole = height as f32 <= part * 1.15;
    (!is_whole).then_some(Ground { left: 0, bottom: 0, width, height: part as i32 })
}

/// The rows for the cells, below those for the frames.
pub fn show(ui: &mut Ui, rest: &mut Rect, sheet: &mut Sheet, size: [u32; 2], all: bool) -> Step {
    if sheet.count() == 1 {
        return None;
    }
    let pixels = frame_size(size, sheet);
    let mut step = None;
    let row = labeled(ui, rest, "Cells", "How the cells lie in a map with these tiles");
    let menu = Id::new(("cells", &sheet.picture));
    drop_down(ui, menu, row, label(sheet.grid), None);
    let entries = CHOICES.map(|grid| Entry {
        icon: (grid == sheet.grid).then_some(Icon::Check),
        text: label(grid).to_owned(),
        ..Entry::default()
    });
    let chosen = ui.menu(menu, row, &entries).and_then(|place| CHOICES.get(place));
    if let Some(grid) = chosen.filter(|grid| **grid != sheet.grid) {
        sheet.grid = *grid;
        sheet.ground = likely_ground(*grid, pixels);
        step = Some("Change cells");
    }
    if !all && sheet.grid == Grid::Square && sheet.ground.is_none() {
        return step;
    }
    let about = "For tiles that are larger than their cells, such as a tree on a small piece of \
                 grass. What is not on the ground covers the cells behind it";
    let row = labeled(ui, rest, "Sticks out", about);
    let sticks_out = sheet.ground.is_some();
    if ui.switch(Id::new(("ground", &sheet.picture)), row, sticks_out) {
        let [width, height] = pixels;
        let ground = likely_ground(sheet.grid, pixels);
        let ground = ground.unwrap_or(Ground { left: 0, bottom: 0, width, height });
        sheet.ground = (!sticks_out).then_some(ground);
        step = Some("Change ground");
    }
    show_ground(ui, rest, sheet).or(step)
}

/// The four numbers of the ground.
fn show_ground(ui: &mut Ui, rest: &mut Rect, sheet: &mut Sheet) -> Step {
    const MOST: i32 = Ground::MOST;
    let id = Id::new(("ground numbers", &sheet.picture));
    let ground = sheet.ground.as_mut()?;
    let mut step = None;
    let rows = [
        (
            "Ground at",
            "Where the ground begins, in pixels from the lower left corner of a tile",
            [("left", &mut ground.left), ("bottom", &mut ground.bottom)],
            -MOST,
        ),
        (
            "Ground size",
            "How many pixels of a tile are in its cell",
            [("width", &mut ground.width), ("height", &mut ground.height)],
            1,
        ),
    ];
    for (label, about, fields, least) in rows {
        let mut row = labeled(ui, rest, label, about);
        let width = (row.width - 4.0) / 2.0;
        for (name, value) in fields {
            let field = row.cut_left(width);
            row.cut_left(4.0);
            let new = whole_number(ui, id.with(name), field, Some(name), *value, [least, MOST]);
            if let Some(new) = new {
                *value = new;
                step = Some("Change ground");
            }
        }
    }
    step
}

#[cfg(test)]
mod tests {
    use lindworm_world::Joints;

    use super::*;

    /// A click on a mark has to change this mark.
    #[test]
    fn every_part_of_a_cell_is_found_where_it_is_drawn() {
        for grid in Grid::ALL {
            let cell = CellArea { area: Rect::new(100.0, 50.0, 60.0, 30.0), grid };
            let places: Vec<[i32; 2]> = grid.places().chain([[0, 0]]).collect();
            for place in &places {
                let part = cell.part(*place);
                let count = part.len() as f32;
                let middle = [0, 1].map(|axis| part.iter().map(|at| at[axis]).sum::<f32>() / count);
                assert_eq!(cell.part_at(cell.at(middle)), *place, "{grid:?}");
                // Almost at its corners, too.
                for corner in part {
                    let near = [0, 1].map(|axis| corner[axis] * 0.98 + middle[axis] * 0.02);
                    assert_eq!(cell.part_at(cell.at(near)), *place, "{grid:?} {corner:?}");
                }
            }
            let next = Joints::PLACES.into_iter().filter(|place| places.contains(place));
            assert_eq!(next.count(), if grid.is_hexagon() { 6 } else { 8 });
        }
    }

    #[test]
    fn the_ground_is_where_the_picture_has_it() {
        let ground = Some(Ground { left: 8, bottom: 4, width: 16, height: 10 });
        let sheet = Sheet { columns: 2, rows: 1, ground, ..Sheet::new("trees.png") };
        let spot = Spot { left: 0, top: 0, width: 64, height: 48, page: 0 };
        // Every pixel is two points wide.
        let area = Rect::new(10.0, 20.0, 128.0, 96.0);
        let cell = CellArea::of(area, &sheet, spot, 1).area;
        let sides = [cell.left, cell.top, cell.width, cell.height];
        assert_eq!(sides, [10.0 + 64.0 + 16.0, 20.0 + 96.0 - 28.0, 32.0, 20.0]);
        assert_eq!(proportion(&sheet, [64, 48]), 10.0 / 16.0);
        assert_eq!(proportion(&Sheet { ground: None, ..sheet }, [64, 48]), 1.5);
    }

    #[test]
    fn the_likely_ground_is_that_of_common_pictures() {
        let height = |grid, size| likely_ground(grid, size).map(|ground| ground.height);
        assert_eq!(height(Grid::Isometric, [64, 32]), None);
        assert_eq!(height(Grid::Isometric, [64, 96]), Some(32));
        assert_eq!(height(Grid::HexagonRows, [56, 64]), None);
        assert_eq!(height(Grid::HexagonRows, [120, 140]), None);
        assert_eq!(height(Grid::HexagonRows, [32, 48]), Some(37));
        assert_eq!(height(Grid::HexagonColumns, [64, 56]), None);
        assert_eq!(height(Grid::Square, [16, 32]), None);
    }
}
