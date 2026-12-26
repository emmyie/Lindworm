//! Finds and marks things in what a game shows.

use lindworm_draw::{Canvas, Color, Shape};
use lindworm_link::{BendInfo, Drawn, DrawnLook, MapInfo, Scenery};
use lindworm_world::{Cell, Cells, Fx, Vec2};

use crate::outline::At;
use crate::stage::{Bounds, Figure};

/// Draws over what a scenery shows. It takes places in the world, and widths in points of the
/// screen.
pub struct Sketch<'a> {
    pub canvas: &'a mut Canvas,
    scenery: &'a Scenery,
    /// How large a point of the screen is in the world.
    point: f32,
}

impl Sketch<'_> {
    pub fn new<'a>(canvas: &'a mut Canvas, scenery: &'a Scenery, point: f32) -> Sketch<'a> {
        Sketch { canvas, scenery, point }
    }

    /// Where a place in the world is on the canvas.
    pub fn at(&self, at: At) -> [f32; 2] {
        self.scenery.seen_from_origin(at)
    }

    /// What the canvas shows of the world.
    pub fn view(&self) -> Bounds {
        let center = self.scenery.in_world(self.canvas.camera);
        Bounds { center, angle: 0.0, half: self.canvas.view_half.map(f64::from) }
    }

    pub fn line(&mut self, from: At, to: At, width: f32, color: Color) {
        let line = Shape::line(self.at(from), self.at(to), width * self.point, color);
        self.canvas.shapes.push(line);
    }

    pub fn dot(&mut self, at: At, radius: f32, color: Color) {
        self.canvas.shapes.push(Shape::circle(self.at(at), radius * self.point, color));
    }

    pub fn ring(&mut self, at: At, radius: f32, fill: Color, color: Color) {
        let circle = Shape::circle(self.at(at), radius * self.point, fill);
        self.canvas.shapes.push(circle.bordered(1.5 * self.point, color));
    }

    /// A line around a box.
    pub fn outline(&mut self, bounds: Bounds, is_round: bool, width: f32, color: Color) {
        self.outline_figure(&Figure { bounds, is_round, corners: Vec::new() }, width, color);
    }

    /// The same for any form.
    pub fn outline_figure(&mut self, figure: &Figure, width: f32, color: Color) {
        let width = width * self.point;
        let half = figure.bounds.half.map(|half| half as f32 + width / 2.0);
        self.form(figure, half, |shape| shape.bordered(width, color));
    }

    pub fn fill(&mut self, figure: &Figure, color: Color) {
        let half = figure.bounds.half.map(|half| half as f32);
        self.form(figure, half, |shape| Shape { fill: color, ..shape });
    }

    fn form(&mut self, figure: &Figure, half: [f32; 2], dress: impl Fn(Shape) -> Shape) {
        let Figure { bounds, is_round, corners } = figure;
        let corner = if *is_round { half[0].min(half[1]) } else { 0.0 };
        let shape = Shape::rect(self.at(bounds.center), half, Color::CLEAR);
        let shape = dress(shape.rounded(corner)).turned(bounds.angle as f32);
        if corners.is_empty() {
            self.canvas.shapes.push(shape);
        } else {
            let corners: Vec<_> = corners.iter().map(|at| at.map(|part| part as f32)).collect();
            self.canvas.form(shape, &corners);
        }
    }
}

/// The box of something in a scenery, in the world.
pub fn bounds(scenery: &Scenery, item: &Drawn) -> Bounds {
    let (mut center, mut half) = (item.center, item.half);
    if let DrawnLook::Tiles(map) = &item.look {
        return around_tiles(scenery, item, map);
    }
    if let DrawnLook::Ribbon { bends, .. } = &item.look {
        return around_bends(scenery, bends);
    }
    if let DrawnLook::Text(words) = &item.look
        && let Some(area) = words.area
    {
        [center, half] = area;
    }
    Bounds { half: half.map(f64::from), ..place_of(scenery, item, center) }
}

/// Where something is, without a size.
fn place_of(scenery: &Scenery, item: &Drawn, center: [f32; 2]) -> Bounds {
    Bounds { center: scenery.in_world(center), angle: item.angle.into(), half: [0.0; 2] }
}

/// A box around a ribbon.
fn around_bends(scenery: &Scenery, bends: &[BendInfo]) -> Bounds {
    let side = |axis: usize, way: f32| {
        bends.iter().map(move |bend| bend.at[axis] * way + bend.half).fold(f32::MIN, f32::max) * way
    };
    let ends = [0, 1].map(|axis| (side(axis, -1.0), side(axis, 1.0)));
    let center = scenery.in_world(ends.map(|(low, high)| (low + high) / 2.0));
    Bounds { center, angle: 0.0, half: ends.map(|(low, high)| f64::from(high - low) / 2.0) }
}

/// Whether a point is on a ribbon, or this close to it.
fn is_on_ribbon(bends: &[BendInfo], at: [f32; 2], margin: f32) -> bool {
    bends.windows(2).any(|ends| {
        let [start, end] = [&ends[0], &ends[1]];
        if end.starts {
            return false;
        }
        let side = [end.at[0] - start.at[0], end.at[1] - start.at[1]];
        let way = [at[0] - start.at[0], at[1] - start.at[1]];
        let length = (side[0] * side[0] + side[1] * side[1]).max(f32::MIN_POSITIVE);
        let along = ((way[0] * side[0] + way[1] * side[1]) / length).clamp(0.0, 1.0);
        let half = start.half + (end.half - start.half) * along;
        (way[0] - side[0] * along).hypot(way[1] - side[1] * along) <= half + margin
    })
}

/// A box around all tiles of a map.
fn around_tiles(scenery: &Scenery, item: &Drawn, map: &MapInfo) -> Bounds {
    let side = Cells::CHUNK_SIDE;
    // In quarters of a cell.
    let (mut low, mut high) = ([i64::MAX; 2], [i64::MIN; 2]);
    for (first, tiles) in map.chunks.iter() {
        for (_, at) in tiles.iter().zip(0..).filter(|(bits, _)| **bits != 0) {
            let middle = map.grid.middle(Cell::new(first[0] + at % side, first[1] + at / side));
            low = [0, 1].map(|axis| low[axis].min(middle[axis] - 2));
            high = [0, 1].map(|axis| high[axis].max(middle[axis] + 2));
        }
    }
    let corner = place_of(scenery, item, item.center);
    if low[0] > high[0] {
        return corner;
    }
    // `half` is half of a cell.
    let quarter = item.half.map(|half| f64::from(half) / 2.0);
    let from_start = |axis: usize| low[axis] + high[axis] - 2 * map.start[axis];
    let middle = [0, 1].map(|axis| from_start(axis) as f64 / 2.0 * quarter[axis]);
    let half = [0, 1].map(|axis| ((high[axis] - low[axis]) as f64 / 2.0 * quarter[axis]).abs());
    Bounds { center: corner.outer(middle), half, ..corner }
}

/// Whether something in a scenery is at this point. The empty cells of a map are not, and
/// neither is what is only in the box around a form.
pub fn is_at(scenery: &Scenery, item: &Drawn, at: At, margin: f64) -> bool {
    if let DrawnLook::Ribbon { bends, .. } = &item.look {
        return is_on_ribbon(bends, scenery.seen_from_origin(at), margin as f32);
    }
    if matches!(item.look, DrawnLook::TileRow(_)) {
        // The whole map is another item.
        return false;
    }
    let DrawnLook::Tiles(map) = &item.look else {
        let figure = figure(scenery, item);
        // What is thinner than the margin is taken by its box.
        let is_large = figure.bounds.half.iter().all(|half| *half > margin * 2.0);
        return figure.bounds.contains(at, margin) && (!is_large || figure.contains(at));
    };
    let inner = place_of(scenery, item, item.center).inner(at);
    let [x, y] = [0, 1].map(|axis| {
        let from_start = inner[axis] / (f64::from(item.half[axis]) * 2.0);
        let cells = (from_start + map.start[axis] as f64 / 4.0) * 65_536.0;
        // Also what is no number at all becomes one.
        Fx::saturating_from_raw(cells as i64)
    });
    let cell = map.grid.cell_at(Vec2::new(x, y));
    map.chunks.bits([cell.x, cell.y]) != 0
}

/// The outline of something in a scenery.
pub fn figure(scenery: &Scenery, item: &Drawn) -> Figure {
    let (is_round, corners) = match &item.look {
        DrawnLook::Shape { round, corners, .. } => {
            (*round, corners.iter().map(|at| at.map(f64::from)).collect())
        }
        _ => (false, Vec::new()),
    };
    Figure { bounds: bounds(scenery, item), is_round, corners }
}

/// How strong the sides of a platform are that things go through.
pub const OPEN: f32 = 0.3;

/// The topmost thing at a point in the world. What repeats without end, such as fog, is
/// everywhere, and leaves the mouse to all else.
pub fn item_at(scenery: &Scenery, at: At, margin: f64) -> Option<&Drawn> {
    let mut found = scenery.items.iter().rev().filter(|item| is_at(scenery, item, at, margin));
    let first = found.next()?;
    if !is_everywhere(first) {
        return Some(first);
    }
    found.find(|item| !is_everywhere(item)).or(Some(first))
}

/// Whether it repeats to a side without end.
pub fn is_everywhere(item: &Drawn) -> bool {
    item.repeat != [0.0; 2]
}
