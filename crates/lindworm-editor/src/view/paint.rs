//! Finds and marks things in what a game shows.

use lindworm_draw::{Canvas, Color, Shape};
use lindworm_link::{BendInfo, Drawn, DrawnLook, MapInfo, Scenery};
use lindworm_world::{Cell, Cells, Fx, Vec2};

use crate::stage::{Bounds, Figure};

/// The box of something in a scenery.
pub fn bounds(item: &Drawn) -> Bounds {
    let (mut center, mut half) = (item.center, item.half);
    if let DrawnLook::Tiles(map) = &item.look {
        return around_tiles(item, map);
    }
    if let DrawnLook::Ribbon { bends, .. } = &item.look {
        return around_bends(bends);
    }
    if let DrawnLook::Text(words) = &item.look
        && let Some(area) = words.area
    {
        [center, half] = area;
    }
    Bounds { center, angle: item.angle, half }
}

/// A box around a ribbon.
fn around_bends(bends: &[BendInfo]) -> Bounds {
    let side = |axis: usize, way: f32| {
        bends.iter().map(move |bend| bend.at[axis] * way + bend.half).fold(f32::MIN, f32::max) * way
    };
    let ends = [0, 1].map(|axis| (side(axis, -1.0), side(axis, 1.0)));
    let center = ends.map(|(low, high)| (low + high) / 2.0);
    Bounds { center, angle: 0.0, half: ends.map(|(low, high)| (high - low) / 2.0) }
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
fn around_tiles(item: &Drawn, map: &MapInfo) -> Bounds {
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
    let corner = Bounds { center: item.center, angle: item.angle, half: item.half };
    if low[0] > high[0] {
        return Bounds { half: [0.0; 2], ..corner };
    }
    // `half` is half of a cell.
    let middle = [0, 1].map(|axis| (low[axis] + high[axis]) as f32 / 4.0 * item.half[axis]);
    let half = [0, 1].map(|axis| ((high[axis] - low[axis]) as f32 / 4.0 * item.half[axis]).abs());
    Bounds { center: corner.outer(middle), half, ..corner }
}

/// Whether something in a scenery is at this point. The empty cells of a map are not, and
/// neither is what is only in the box around a form.
pub fn is_at(item: &Drawn, at: [f32; 2], margin: f32) -> bool {
    if let DrawnLook::Ribbon { bends, .. } = &item.look {
        return is_on_ribbon(bends, at, margin);
    }
    if matches!(item.look, DrawnLook::TileRow(_)) {
        // The whole map is another item.
        return false;
    }
    let DrawnLook::Tiles(map) = &item.look else {
        let figure = figure(item);
        // What is thinner than the margin is taken by its box.
        let is_large = figure.bounds.half.iter().all(|half| *half > margin * 2.0);
        return figure.bounds.contains(at, margin) && (!is_large || figure.contains(at));
    };
    let corner = Bounds { center: item.center, angle: item.angle, half: item.half };
    let inner = corner.inner(at);
    let [x, y] = [0, 1].map(|axis| {
        let cells = f64::from(inner[axis] / (item.half[axis] * 2.0)) * f64::from(Fx::ONE.raw());
        // Also what is no number at all becomes one.
        Fx::from_raw(cells as i32)
    });
    let cell = map.grid.cell_at(Vec2::new(x, y));
    map.chunks.bits([cell.x, cell.y]) != 0
}

/// A line around a box. `width` is in the units of the canvas.
pub fn outline(canvas: &mut Canvas, bounds: Bounds, is_round: bool, width: f32, color: Color) {
    let half = bounds.half.map(|half| half + width / 2.0);
    let corner = if is_round { half[0].min(half[1]) } else { 0.0 };
    let shape = Shape::rect(bounds.center, half, Color::CLEAR)
        .rounded(corner)
        .bordered(width, color)
        .turned(bounds.angle);
    canvas.shapes.push(shape);
}

/// The outline of something in a scenery.
pub fn figure(item: &Drawn) -> Figure {
    let (is_round, corners) = match &item.look {
        DrawnLook::Shape { round, corners, .. } => (*round, corners.clone()),
        _ => (false, Vec::new()),
    };
    Figure { bounds: bounds(item), is_round, corners }
}

/// How strong the sides of a platform are that things go through.
pub const OPEN: f32 = 0.3;

/// Like [`outline`], for any form.
pub fn outline_figure(canvas: &mut Canvas, figure: &Figure, width: f32, color: Color) {
    let Figure { bounds, is_round, corners } = figure;
    if corners.is_empty() {
        return outline(canvas, *bounds, *is_round, width, color);
    }
    let half = bounds.half.map(|half| half + width / 2.0);
    let shape =
        Shape::rect(bounds.center, half, Color::CLEAR).bordered(width, color).turned(bounds.angle);
    canvas.form(shape, corners);
}

/// The topmost thing at a point in the world. What repeats without end, such as fog, is
/// everywhere, and leaves the mouse to all else.
pub fn item_at(scenery: &Scenery, at: [f32; 2], margin: f32) -> Option<&Drawn> {
    let mut found = scenery.items.iter().rev().filter(|item| is_at(item, at, margin));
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
