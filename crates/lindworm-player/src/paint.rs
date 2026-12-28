use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

use lindworm_app::Layer;
use lindworm_draw::{Bend, Canvas, Color, Places, Shape, Tiles};
use lindworm_link::{
    BendInfo, Dot, Drawn, DrawnLook, FrameInfo, MapInfo, Mark, MarkForm, Scenery, Swarm,
};
use lindworm_world::{Cell, Pad, Quarters, Tile, longest};

use crate::charts::Shade;
use crate::fields::Window;
use crate::{Media, Pictures, TileLook};

/// Width by height of most screens.
pub const NORMAL_RATIO: f32 = 16.0 / 9.0;

/// Draws all views into their parts of an area of the screen, which is given by its left and
/// upper edge, its width and its height. The last layer always covers the whole area.
/// Fills `layers` with what these views show, from back to front. They held the last picture
/// and are filled again, so that a frame allocates only what grows; they are empty the first
/// time.
pub fn fill_layers(layers: &mut Vec<Layer>, views: &[Scenery], area: [f32; 4], media: Media) {
    for (place, view) in views.iter().enumerate() {
        let viewport = part_of(area, view.part);
        let fit = Fit::new(view, [viewport[2], viewport[3]]);
        if let Some(layer) = layers.get_mut(place) {
            layer.viewport = viewport;
            fit.paint_into(&mut layer.canvas, view, media);
        } else {
            layers.push(Layer { viewport, canvas: fit.canvas(view, media) });
        }
    }
    layers.truncate(views.len());
}

/// The edges are between two pixels, so that nothing shows through between two views.
fn part_of([x, y, width, height]: [f32; 4], [left, bottom, right, top]: [f32; 4]) -> [f32; 4] {
    if [left, bottom, right, top] == [0.0, 0.0, 1.0, 1.0] {
        return [x, y, width, height];
    }
    let [left, right] = [left, right].map(|part| (x + part * width).round());
    let [top, bottom] = [top, bottom].map(|part| (y + (1.0 - part) * height).round());
    [left, top, (right - left).max(1.0), (bottom - top).max(1.0)]
}

/// How a scenery fits into an area of the screen.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// How much of the world one pixel covers.
    pub point: f32,
    center: [f32; 2],
    half: [f32; 2],
    /// Half of the height that the camera asks for.
    camera_half: f32,
}

impl Fit {
    /// `size` is the width and height of the area in pixels.
    pub fn new(scenery: &Scenery, size: [f32; 2]) -> Fit {
        let half = size.map(|side| side / 2.0);
        let camera_half = (scenery.height / 2.0).max(0.01);
        // A narrow area shows more above and below instead of cutting off the sides.
        let pixels = (half[1] / camera_half).min(half[0] / camera_half / NORMAL_RATIO);
        let point = 1.0 / pixels.max(0.01);
        Fit { point, center: scenery.center, half: half.map(|side| side * point), camera_half }
    }

    /// The scenery as it is drawn into the area.
    pub fn canvas(&self, scenery: &Scenery, media: Media) -> Canvas {
        let mut canvas = Canvas::new(self.half);
        self.paint_into(&mut canvas, scenery, media);
        canvas
    }

    /// Paints the scenery into a canvas that may hold an earlier picture, keeping the room its
    /// lists have, so that a frame allocates only what grows.
    pub fn paint_into(&self, canvas: &mut Canvas, scenery: &Scenery, media: Media) {
        canvas.view_half = self.half;
        canvas.camera = self.center;
        canvas.pixel = self.point;
        canvas.shows_tiny = false;
        canvas.background = Color(scenery.background);
        if scenery.is_clear {
            canvas.background = canvas.background.opacity(0.0);
        }
        canvas.bloom = scenery.bloom;
        canvas.shapes.clear();
        canvas.tiles.clear();
        canvas.runs.clear();
        canvas.corners.clear();
        paint_kept(canvas, scenery, media);
        paint_marks(canvas, &scenery.marks, self.point);
    }

    /// The place in the world at a distance from the middle of the area, in
    /// pixels. Positive `y` is up.
    pub fn world(&self, from_middle: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|axis| self.center[axis] + from_middle[axis] * self.point)
    }

    /// The shape of the area for a [`Pad`], as in [`Pad::with_window`].
    pub fn window(&self) -> u16 {
        /// Windows are rarely exactly 16 by 9.
        const CLOSE: f32 = 0.01;
        let shape = self.half[0] / self.half[1].max(0.01);
        if (shape - NORMAL_RATIO).abs() < CLOSE {
            return 0;
        }
        (shape * f32::from(Pad::WINDOW_UNIT)).max(1.0) as u16
    }

    /// The same distance in the units of a [`Pad`].
    pub fn mouse(&self, from_middle: [f32; 2]) -> [i16; 2] {
        let unit = f32::from(Pad::MOUSE_UNIT) * self.point / self.camera_half;
        from_middle.map(|distance| (distance * unit) as i16)
    }
}

/// Turns what a game wants to show into shapes.
pub fn paint(canvas: &mut Canvas, scenery: &Scenery, media: Media) {
    paint_kept(canvas, scenery, media);
    canvas.expand_tiles();
}

/// The same, but the tiles of maps stay in [`Canvas::tiles`], for the graphics card to place.
/// That costs much less for a large map.
pub fn paint_kept(canvas: &mut Canvas, scenery: &Scenery, Media { pictures, fonts }: Media) {
    let (first, first_tiles) = (canvas.shapes.len(), canvas.tiles.len());
    let maps = scenery.items.iter().filter_map(|item| match &item.look {
        DrawnLook::Tiles(map) if map.by_row => Some((item, map)),
        _ => None,
    });
    let maps: Vec<(&Drawn, &MapInfo)> = maps.collect();
    // The maps with rows among the items that had one, and where their tiles are.
    let mut laid: Vec<(u64, Option<Laid>)> = Vec::new();
    // The places an item is repeated to, kept from one item to the next.
    let mut ways: Vec<[f32; 2]> = Vec::new();
    for item in &scenery.items {
        if let DrawnLook::TileRow(height) = item.look {
            // The map says where its cells are seen from.
            let own = maps.iter().find(|(own, ..)| own.object == item.object);
            if let Some((own, map)) = own {
                let place = laid.iter().position(|(object, _)| *object == own.object);
                let place = place.unwrap_or_else(|| {
                    let detail = pictures.charts().detail(canvas, own);
                    // The chart of all rows goes behind the one that is the furthest back.
                    chart(canvas, own, map, pictures, detail.charts);
                    let tiles = (detail.tiles > 0.0)
                        .then(|| lay(canvas, &faded(own, detail.tiles), map, pictures))
                        .flatten();
                    if let Some(tiles) = &tiles {
                        finish(canvas.tiles[tiles.place].looks.iter_mut(), own);
                    }
                    laid.push((own.object, tiles));
                    laid.len() - 1
                });
                if let Some(tiles) = &laid[place].1 {
                    let row = tiles.window.row_at(height).filter(|row| tiles.rows.contains(row));
                    if let Some(row) = row {
                        canvas.tile_rows(tiles.place, row..row + 1);
                    }
                }
            }
            continue;
        }
        let pixel = pictures.charts().pixel(canvas);
        let Some(item) = large_enough(item, pixel, canvas.shows_tiny) else { continue };
        let item = item.as_ref();
        ways.clear();
        copies(&mut ways, canvas, item, pictures);
        for &way in &ways {
            match way {
                [0.0, 0.0] => paint_item(canvas, item, Media { pictures, fonts }),
                _ => paint_item(canvas, &moved(item, way), Media { pictures, fonts }),
            }
        }
    }
    if scenery.hard_edges {
        let looks = canvas.tiles[first_tiles..].iter_mut().flat_map(|tiles| &mut tiles.looks);
        for shape in canvas.shapes[first..].iter_mut().chain(looks) {
            *shape = shape.with_hard_edges();
        }
    }
}

/// The item as it is drawn. A thing that is smaller than a pixel would flicker as it moves, so
/// it is left out, unless it is marked to stay visible, and then it is as large as a pixel.
/// `pixel` is the width of one in the world.
fn large_enough(item: &Drawn, pixel: f32, shows_tiny: bool) -> Option<Cow<'_, Drawn>> {
    let largest = match &item.look {
        DrawnLook::Shape { .. } | DrawnLook::Sprite(_) => item.half[0].max(item.half[1]) * 2.0,
        // Only the height of its letters.
        DrawnLook::Text(_) => item.half[1] * 2.0,
        _ => return Some(Cow::Borrowed(item)),
    };
    // A little less, so that what is just as large as a pixel does not come and go.
    if largest >= pixel * 0.9 {
        return Some(Cow::Borrowed(item));
    }
    if !(item.stays || shows_tiny) {
        return None;
    }
    let half = item.half.map(|side| side.max(pixel / 2.0));
    Some(Cow::Owned(Drawn { half, ..item.clone() }))
}

/// Draws the chart of a map this strongly, for when its cells are too small to see one by one.
fn chart(canvas: &mut Canvas, item: &Drawn, map: &MapInfo, pictures: &Pictures, strength: f32) {
    if strength <= 0.0 || item.half[0] <= 0.0 || item.half[1] <= 0.0 {
        return;
    }
    let seen = seen_part(canvas, item, 0.0);
    let seen = seen.map(|[x, y]| [x + map.start[0], y + map.start[1]]);
    let mut shades = BTreeMap::new();
    let mut shade = |tile: Tile| {
        *shades.entry(tile.number).or_insert_with(|| {
            let own = map.map_colors.iter().find(|(number, _)| *number == tile.number);
            let color = match own {
                Some((_, color)) => Color(*color).premultiplied(),
                None => pictures.mean(&map.frame, tile.number),
            };
            Shade { color, is_important: map.important.contains(&tile.number) }
        })
    };
    pictures.charts().paint(canvas, item, map, seen, strength, &mut shade);
}

/// The same item, this much more transparent.
fn faded(item: &Drawn, opacity: f32) -> Cow<'_, Drawn> {
    if opacity >= 1.0 {
        return Cow::Borrowed(item);
    }
    let color = Color(item.color).opacity(opacity).0;
    Cow::Owned(Drawn { color, ..item.clone() })
}

/// How far each copy of an item is from its place that can be seen on the canvas. If it does not
/// repeat, that is the item itself or nothing. Only where copies lie on top of each other in heaps,
/// some are left out: while somebody drags the number up from 0, there would be millions of clouds.
/// The places are written into `ways`, which is kept from one item to the next so that no list is
/// allocated for each. The first is [0.0, 0.0], the item itself.
fn copies(ways: &mut Vec<[f32; 2]>, canvas: &Canvas, item: &Drawn, pictures: &Pictures) {
    // How many can lie on top of each other to one side, and how close they can be, as a part
    // of half the window. That is one pixel, or four. To both sides, there are many more.
    let is_both = item.repeat.iter().all(|repeat| *repeat > 0.0);
    let (heap, closest) = if is_both { (32.0, 1.0 / 125.0) } else { (1024.0, 1.0 / 500.0) };
    let reach = reach(item, pictures);
    // Nearly everything is there once, and needs no list of its own for that.
    if item.repeat.iter().all(|repeat| *repeat <= 0.0) {
        let is_far = (0..2).any(|axis| {
            (canvas.camera[axis] - item.center[axis]).abs() > canvas.view_half[axis] + reach[axis]
        });
        if !is_far {
            ways.push([0.0, 0.0]);
        }
        return;
    }
    let size = match &item.look {
        // Its reach is much too large.
        DrawnLook::Text(_) => [item.half[1] * 2.0; 2],
        _ => reach.map(|reach| reach * 2.0),
    };
    // For each side, the first and the last place and the distance between them, so that the
    // place is `first * repeat` to `last * repeat`. A side that is left out has its first
    // after its last, and a side that is there once has the place 0.
    let [across, up] = [0, 1].map(|axis| {
        let way = canvas.camera[axis] - item.center[axis];
        if item.repeat[axis] <= 0.0 {
            let is_far = way.abs() > canvas.view_half[axis] + reach[axis];
            return if is_far { (1, 0, 0.0) } else { (0, 0, 0.0) };
        }
        let least = (size[axis] / heap).max(canvas.view_half[axis] * closest);
        let repeat = item.repeat[axis] * (least / item.repeat[axis]).ceil().max(1.0);
        let far = canvas.view_half[axis] + reach[axis] + repeat / 2.0;
        let (first, last) = ((way - far) / repeat, (way + far) / repeat);
        (first.ceil() as i32, last.floor() as i32, repeat)
    });
    for y in up.0..=up.1 {
        for x in across.0..=across.1 {
            ways.push([x as f32 * across.2, y as f32 * up.2]);
        }
    }
}

/// How far from its center something of an item can be to the sides and up or down, about.
fn reach(item: &Drawn, pictures: &Pictures) -> [f32; 2] {
    let ([x, y], (sin, cos)) = (item.half, item.angle.sin_cos());
    let size = x.hypot(y);
    let far = |at: [f32; 2]| (at[0] - item.center[0]).hypot(at[1] - item.center[1]);
    let far = match &item.look {
        DrawnLook::Shape { .. } | DrawnLook::Sprite(_) => {
            return [(x * cos).abs() + (y * sin).abs(), (x * sin).abs() + (y * cos).abs()];
        }
        DrawnLook::TileRow(_) => 0.0,
        DrawnLook::Tiles(map) => {
            let corners = map.cells.room().into_iter();
            let corners = corners.flat_map(|[low, high]| [low, high.beside(1, 1)]);
            let start = map.start.map(|quarters| quarters / 4);
            let far = |Cell { x, y }: Cell| {
                (i64::from(x) - start[0]).abs().max((i64::from(y) - start[1]).abs())
            };
            let far = size * 2.0 * corners.map(far).max().unwrap_or(0) as f32;
            // Some tiles are higher than their cells.
            far + pictures.tile_reach(&map.frame, map.ground, item.half)
        }
        // Nobody knows how many letters fit on a line before they are painted.
        DrawnLook::Text(words) => {
            let shadow = words.shadow[0].hypot(words.shadow[1]);
            longest(&words.text) as f32 * y * 2.0 + words.outline + shadow
        }
        DrawnLook::Particles(swarm) => {
            let dots =
                swarm.dots.iter().map(|dot| far(dot.center) + dot.half[0].hypot(dot.half[1]));
            dots.fold(0.0, f32::max)
        }
        DrawnLook::Ribbon { bends, .. } => {
            bends.iter().map(|bend| far(bend.at) + bend.half).fold(0.0, f32::max)
        }
    };
    [far; 2]
}

/// The same item somewhere else.
fn moved(item: &Drawn, way: [f32; 2]) -> Drawn {
    let mut item = item.clone();
    let go = |at: &mut [f32; 2]| (0..2).for_each(|axis| at[axis] += way[axis]);
    go(&mut item.center);
    match &mut item.look {
        DrawnLook::Particles(swarm) => swarm.dots.iter_mut().for_each(|dot| go(&mut dot.center)),
        DrawnLook::Ribbon { bends, .. } => bends.iter_mut().for_each(|bend| go(&mut bend.at)),
        _ => {}
    }
    item
}

fn paint_item(canvas: &mut Canvas, item: &Drawn, Media { pictures, fonts }: Media) {
    let (start, start_tiles) = (canvas.shapes.len(), canvas.tiles.len());
    match &item.look {
        DrawnLook::Shape { round, corners, corner, border, border_color } => {
            let corner = if *round { item.half[0].min(item.half[1]) } else { *corner };
            let shape = Shape::rect(item.center, item.half, Color(item.color))
                .rounded(corner)
                .bordered(*border, Color(*border_color))
                .turned(item.angle);
            if corners.is_empty() {
                canvas.shapes.push(shape);
            } else {
                canvas.form(shape, corners);
            }
        }
        DrawnLook::Sprite(frame) => match pictures.stretched(item, frame) {
            Some(parts) => canvas.shapes.extend(parts),
            None => canvas.shapes.push(pictures.shape(item, frame)),
        },
        DrawnLook::Tiles(map) if !map.by_row => {
            let detail = pictures.charts().detail(canvas, item);
            chart(canvas, item, map, pictures, detail.charts);
            // Without them, the chart shows all of it.
            if detail.tiles > 0.0
                && let Some(tiles) = lay(canvas, &faded(item, detail.tiles), map, pictures)
            {
                canvas.tile_rows(tiles.place, tiles.rows);
            }
        }
        // Its rows are among the other items.
        DrawnLook::Tiles(_) | DrawnLook::TileRow(_) => {}
        DrawnLook::Text(words) => fonts.paint(canvas, item, words, pictures),
        DrawnLook::Particles(swarm) => particles(canvas, item, swarm, pictures),
        DrawnLook::Ribbon { bends, end_color, .. } => {
            let bend = |&BendInfo { at, half, part, .. }: &BendInfo| Bend { at, half, part };
            for piece in bends.chunk_by(|_, next| !next.starts) {
                let bends: Vec<Bend> = piece.iter().map(bend).collect();
                canvas.ribbon(&bends, Color(item.color), Color(*end_color));
            }
        }
    }
    let looks = canvas.tiles[start_tiles..].iter_mut().flat_map(|tiles| &mut tiles.looks);
    finish(canvas.shapes[start..].iter_mut().chain(looks), item);
}

/// What holds for all shapes of an item: how much it glows, and where it can be seen.
fn finish<'a>(shapes: impl Iterator<Item = &'a mut Shape>, item: &Drawn) {
    let glow =
        (item.glow > 0.0 && !matches!(item.look, DrawnLook::Text(_))).then(|| item.glow.min(1.0));
    for shape in shapes {
        shape.glow = glow.unwrap_or(shape.glow);
        shape.clip = item.area.unwrap_or(shape.clip);
    }
}

/// Every particle that can be seen.
fn particles(canvas: &mut Canvas, item: &Drawn, swarm: &Swarm, pictures: &Pictures) {
    let [width, height] = canvas.view_half;
    let pixel = pictures.charts().pixel(canvas);
    for dot in &swarm.dots {
        let Dot { center, angle, mut half, color, part, .. } = *dot;
        if half[0].max(half[1]) * 2.0 < pixel * 0.9 {
            if !(item.stays || canvas.shows_tiny) {
                continue;
            }
            half = half.map(|side| side.max(pixel / 2.0));
        }
        let reach = half[0].max(half[1]) * 1.5;
        let [x, y] = [0, 1].map(|axis| (center[axis] - canvas.camera[axis]).abs() - reach);
        if color[3] == 0 || reach <= 0.0 || x > width || y > height {
            continue;
        }
        if let Some(frame) = &swarm.frame {
            let count = (frame.columns * frame.rows).max(1);
            let number = ((part * count as f32) as i32).min(count - 1);
            let frame = FrameInfo { number, ..frame.clone() };
            let look = Drawn { center, angle, half, color, ..item.clone() };
            canvas.shapes.push(pictures.shape(&look, &frame));
            continue;
        }
        // The blur reaches as far out as in, so the form gets smaller by that.
        let blur = half[0].min(half[1]) * swarm.soft / 2.0;
        let half = half.map(|side| side - blur);
        let shape = Shape { blur, ..Shape::rect(center, half, Color(color)).turned(angle) };
        if !swarm.corners.is_empty() {
            canvas.form(shape, &swarm.corners);
        } else {
            let corner = if swarm.round { half[0].min(half[1]) } else { 0.0 };
            canvas.shapes.push(shape.rounded(corner));
        }
    }
}

/// A box around all tiles of a map.
fn room_of(map: &MapInfo) -> [Quarters; 2] {
    map.cells.room().map_or([[0; 2]; 2], |room| map.grid.room(room))
}

/// The tiles of a map on a canvas.
struct Laid {
    /// Where they are in [`Canvas::tiles`].
    place: usize,
    window: Window,
    /// Those that can be seen.
    rows: Range<u32>,
}

/// Adds the tiles of a map to the canvas, without drawing any of their rows yet. Nothing if
/// none of them can be seen.
fn lay(canvas: &mut Canvas, item: &Drawn, map: &MapInfo, pictures: &Pictures) -> Option<Laid> {
    if item.half[0] <= 0.0 || item.half[1] <= 0.0 {
        return None;
    }
    let MapInfo { frame, swaps, grid, ground, start, .. } = map;
    let more = match ground {
        None => 0.0,
        Some(_) => pictures.tile_reach(frame, *ground, item.half),
    };
    let seen = seen_part(canvas, item, more).map(|[x, y]| [x + start[0], y + start[1]]);
    // Only where the map has tiles, and as much around it as their middles can be away.
    let room = room_of(map);
    let low = [0, 1].map(|axis| seen[0][axis].max(room[0][axis]) - 2);
    let high = [0, 1].map(|axis| seen[1][axis].min(room[1][axis]) + 2);
    if low[0] > high[0] || low[1] > high[1] {
        return None;
    }
    let window = Window::around(*grid, low, high)?;
    let (rows, columns) =
        (window.rows_between(low[1], high[1]), window.columns_between(low[0], high[0]));
    if rows.is_empty() || columns.iter().all(Range::is_empty) {
        return None;
    }
    let (sine, cosine) = item.angle.sin_cos();
    let places = Places {
        origin: item.center,
        // A cell is four quarters wide and high, and half its size is what is given.
        step: [item.half[0] / 2.0, item.half[1] / 2.0],
        turn: [cosine, sine],
        first: [window.left[0] - start[0], window.top - start[1]],
        across: window.width,
        down: window.apart,
        shift: window.left[1] - window.left[0],
    };
    let radius = more.max(item.half[0].hypot(item.half[1]));
    let far = canvas.view_half.map(|half| half + radius);
    let [x, y] = canvas.camera;
    let within = [x - far[0], y - far[1], x + far[0], y + far[1]];
    let mut fields = pictures.fields();
    let (field, tiles) = fields.field(item.object, *grid, &map.cells, window);
    let color = Color(item.color);
    let Drawn { half, angle, .. } = *item;
    let looks = tiles.iter().map(|bits| {
        let Some(mut tile) = Tile::from_bits(*bits) else {
            return Shape::rect([0.0; 2], [0.0; 2], Color::CLEAR);
        };
        let swap = swaps.iter().find(|swap| (swap.first..=swap.last).contains(&tile.number));
        tile.number = tile.number.saturating_add(swap.map_or(0, |swap| swap.by));
        let look = TileLook { center: [0.0; 2], half, angle, color, grid: *grid, ground: *ground };
        pictures.tile(look, frame, tile)
    });
    let looks = looks.collect();
    let field = field.clone();
    canvas.tiles.push(Tiles { field, looks, places, columns, within });
    Some(Laid { place: canvas.tiles.len() - 1, window, rows })
}

/// The part of a map that is on the canvas or at most this far away from it, as seen from its
/// [`MapInfo::start`].
fn seen_part(canvas: &Canvas, item: &Drawn, more: f32) -> [Quarters; 2] {
    /// Further than any map goes.
    const FAR: f32 = 1e9;
    let (sine, cosine) = item.angle.sin_cos();
    // As the map sees it, where all cells are upright.
    let way = [0, 1].map(|axis| canvas.camera[axis] - item.center[axis]);
    let middle = [way[0] * cosine + way[1] * sine, way[1] * cosine - way[0] * sine];
    let [width, height] = canvas.view_half;
    let (sine, cosine) = (sine.abs(), cosine.abs());
    let half = [width * cosine + height * sine, width * sine + height * cosine];
    let end = |side: f32, axis: usize| {
        let at = middle[axis] + side * (half[axis] + more);
        (at / (item.half[axis] / 2.0)).clamp(-FAR, FAR)
    };
    [
        [end(-1.0, 0), end(-1.0, 1)].map(|at| at.floor() as i64),
        [end(1.0, 0), end(1.0, 1)].map(|at| at.ceil() as i64),
    ]
}

/// Lines as thin as those of the editor, however much of the world can be seen.
/// `point` is the size of a pixel.
fn paint_marks(canvas: &mut Canvas, marks: &[Mark], point: f32) {
    const LETTERS: f32 = 14.0;
    let width = 1.5 * point;
    for mark in marks {
        let color = Color(mark.color);
        let clear = color.opacity(0.0);
        match &mark.form {
            MarkForm::Line { from, to } => {
                let [x, y] = [0, 1].map(|axis| to[axis] - from[axis]);
                let center = [0, 1].map(|axis| (from[axis] + to[axis]) / 2.0);
                let half = [(x.hypot(y) + width) / 2.0, width / 2.0];
                canvas.shapes.push(Shape::rect(center, half, color).turned(y.atan2(x)));
            }
            MarkForm::Rect { center, half } => {
                canvas.shapes.push(Shape::rect(*center, *half, clear).bordered(width, color));
            }
            MarkForm::Circle { center, radius } => {
                let shape = Shape::rect(*center, [*radius; 2], clear).rounded(*radius);
                canvas.shapes.push(shape.bordered(width, color));
            }
            MarkForm::Text { center, text } => {
                canvas.text(*center, LETTERS * point, color, text);
            }
        }
    }
}

/// Something that comes further than this in a single tick did not move there, but was
/// put there. In heights of the view.
const JUMP: f32 = 0.5;

/// Everything in a window `part` of the way from one tick to the next, so that movement is
/// smooth on every screen.
pub fn between(before: &[Scenery], now: &[Scenery], part: f32) -> Vec<Scenery> {
    let views = shared(before, now).map(|(before, now)| view_between(before, now, part));
    let views: Vec<Scenery> = views.collect();
    if views.is_empty() { now.to_vec() } else { views }
}

fn view_between(before: &Scenery, now: &Scenery, part: f32) -> Scenery {
    let mut mixed = now.clone();
    mix(before, now, &pairs_of(before, now), part, &mut mixed);
    mixed
}

/// The views that there were before as they are now. Nothing if somebody came or went, because
/// the window is shared in another way from then on.
fn shared<'a>(
    before: &'a [Scenery],
    now: &'a [Scenery],
) -> impl Iterator<Item = (&'a Scenery, &'a Scenery)> {
    let is_same = |(before, now): (&Scenery, &Scenery)| {
        (before.part, before.player) == (now.part, now.player)
    };
    let is_shared = before.len() == now.len() && before.iter().zip(now).all(is_same);
    is_shared.then(|| before.iter().zip(now)).into_iter().flatten()
}

/// The same as [`between`] for one frame after the other. Which item goes with which is only
/// looked for once for two ticks, and each frame only writes anew what moves.
#[derive(Default)]
pub struct Blend {
    /// Which two ticks this is for.
    of: Option<[u64; 2]>,
    /// For each view that there was before.
    pairs: Vec<Pairs>,
    mixed: Vec<Scenery>,
}

impl Blend {
    /// `of` says which two ticks these are. With other ticks, it has to be another pair.
    pub fn at(
        &mut self,
        of: [u64; 2],
        [before, now]: [&[Scenery]; 2],
        part: f32,
    ) -> &mut [Scenery] {
        if self.of != Some(of) {
            self.of = Some(of);
            self.mixed.clear();
            self.mixed.extend_from_slice(now);
            self.pairs = shared(before, now).map(|(before, now)| pairs_of(before, now)).collect();
        }
        let views = shared(before, now).zip(&mut self.mixed).zip(&self.pairs);
        for (((before, now), mixed), pairs) in views {
            mix(before, now, pairs, part, mixed);
        }
        &mut self.mixed
    }
}

/// Which items of one tick before go with those of the next one.
struct Pairs {
    /// For each item now: where it was before, and what has to be added to its place then, if
    /// it is one to move from there.
    items: Vec<Option<(usize, [f32; 2])>>,
    /// Both are seen from other places if the view went far.
    shift: [f32; 2],
    has_cut: bool,
}

fn pairs_of(before: &Scenery, now: &Scenery) -> Pairs {
    let jumped =
        |from: [f32; 2], to: [f32; 2]| (to[0] - from[0]).hypot(to[1] - from[1]) > JUMP * now.height;
    let shift = [0, 1].map(|axis| (before.origin[axis].wrapping_sub(now.origin[axis])) as f32);
    let mut earlier = Earlier::new(&before.items);
    let items = now.items.iter().map(|item| {
        let found = earlier.find_place(item).map(|place| (place, &before.items[place]));
        let found = found.filter(|(_, from)| start_of(from) == start_of(item));
        let found = found.map(|(place, from)| (place, from, round_of(from, item, shift)));
        let near = found.filter(|(_, from, round)| !jumped(add(from.center, *round), item.center));
        near.map(|(place, _, round)| (place, round))
    });
    let items = items.collect();
    Pairs { items, shift, has_cut: jumped(add(before.center, shift), now.center) }
}

/// Writes what moves into `mixed`, which began as a copy of `now`.
fn mix(before: &Scenery, now: &Scenery, pairs: &Pairs, part: f32, mixed: &mut Scenery) {
    let mix = |from: f32, to: f32| from + (to - from) * part;
    let point = |from: [f32; 2], to: [f32; 2]| [mix(from[0], to[0]), mix(from[1], to[1])];
    let items = mixed.items.iter_mut().zip(&now.items).zip(&pairs.items);
    for ((item, to), pair) in items {
        let Some((place, round)) = *pair else { continue };
        let from = &before.items[place];
        item.center = point(add(from.center, round), to.center);
        // The short way around.
        let turn = (to.angle - from.angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        item.angle = from.angle + turn * part;
        item.half = point(from.half, to.half);
        match (&from.look, &to.look, &mut item.look) {
            (DrawnLook::Particles(from), DrawnLook::Particles(to), DrawnLook::Particles(mixed)) => {
                blend_dots(&from.dots, &to.dots, &mut mixed.dots, (round, part))
            }
            (
                DrawnLook::Ribbon { bends: from, .. },
                DrawnLook::Ribbon { bends: to, .. },
                DrawnLook::Ribbon { bends: mixed, .. },
            ) => blend_bends(from, to, mixed, (round, part)),
            _ => {}
        }
        if let (Some([left, bottom, right, top]), Some(to), Some(area)) =
            (from.area, to.area, &mut item.area)
        {
            let [x, y] = pairs.shift;
            let from = [left + x, bottom + y, right + x, top + y];
            *area = std::array::from_fn(|side| mix(from[side], to[side]));
        }
    }
    let center = add(before.center, pairs.shift);
    mixed.center = if pairs.has_cut { now.center } else { point(center, now.center) };
    mixed.height = mix(before.height, now.height);
}

fn add(at: [f32; 2], way: [f32; 2]) -> [f32; 2] {
    [at[0] + way[0], at[1] + way[1]]
}

/// Something that repeats can be a whole round further in one tick than in the one before, and
/// looks the same. This is how far to move the earlier one, so that both are in the same round.
/// `shift` is how far it has to go anyway.
fn round_of(from: &Drawn, to: &Drawn, shift: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|axis| match to.repeat[axis] {
        repeat if repeat > 0.0 => {
            let way = to.center[axis] - from.center[axis] - shift[axis];
            shift[axis] + (way / repeat).round() * repeat
        }
        _ => shift[axis],
    })
}

/// A map that is now seen from another of its places did not move there.
fn start_of(item: &Drawn) -> Quarters {
    match &item.look {
        DrawnLook::Tiles(map) => map.start,
        _ => [0; 2],
    }
}

/// Both lists have the oldest bends first. What is new grows out of the last one before, but
/// another piece begins where it is.
fn blend_bends(
    before: &[BendInfo],
    now: &[BendInfo],
    mixed: &mut [BendInfo],
    (round, part): ([f32; 2], f32),
) {
    let Some(mut last) = before.last().copied() else { return };
    let mix = |from: f32, to: f32| from + (to - from) * part;
    let mut before = before.iter().peekable();
    for (mixed, bend) in mixed.iter_mut().zip(now) {
        while before.next_if(|old| old.number < bend.number).is_some() {}
        let from = before.peek().filter(|old| old.number == bend.number).copied();
        if from.is_none() && bend.starts {
            last = BendInfo { at: [0, 1].map(|axis| bend.at[axis] - round[axis]), ..*bend };
        }
        let from = from.unwrap_or(&last);
        for axis in 0..2 {
            mixed.at[axis] = mix(from.at[axis] + round[axis], bend.at[axis]);
        }
        (mixed.half, mixed.part) = (mix(from.half, bend.half), mix(from.part, bend.part));
    }
}

/// Both lists have the oldest particles first, and nothing comes in between.
fn blend_dots(before: &[Dot], now: &[Dot], mixed: &mut [Dot], (round, part): ([f32; 2], f32)) {
    let mut before = before.iter().peekable();
    let mix = |from: f32, to: f32| from + (to - from) * part;
    for (mixed, dot) in mixed.iter_mut().zip(now) {
        while before.next_if(|old| old.number < dot.number).is_some() {}
        let Some(from) = before.peek().filter(|old| old.number == dot.number) else { continue };
        for axis in 0..2 {
            mixed.center[axis] = mix(from.center[axis] + round[axis], dot.center[axis]);
            mixed.half[axis] = mix(from.half[axis], dot.half[axis]);
        }
    }
}

/// Walking through the list of the tick before may pass over this many times its
/// length, before an index is made of it. Making one costs about as much.
const WALKS: usize = 8;

/// The items of the tick before, in which those of this tick are looked up.
struct Earlier<'a> {
    items: &'a [Drawn],
    /// Both lists are in the same order apart from what came, went and was sorted
    /// anew, so the search goes on where the last one ended.
    next: usize,
    /// How many items the walks have passed over.
    passed: usize,
    /// The key and place of every item, sorted.
    index: Option<Vec<(Key, usize)>>,
}

impl<'a> Earlier<'a> {
    fn new(items: &'a [Drawn]) -> Self {
        Earlier { items, next: 0, passed: 0, index: None }
    }

    /// The first item with the same key after the one that was found last, or else the
    /// first one at all.
    #[cfg(test)]
    fn find(&mut self, item: &Drawn) -> Option<&'a Drawn> {
        let items = self.items;
        self.find_place(item).map(|at| &items[at])
    }

    fn find_place(&mut self, item: &Drawn) -> Option<usize> {
        let key = key(item);
        if let Some(at) = self.place_from(self.next, key) {
            self.next = at + 1;
            return Some(at);
        }
        self.place_from(0, key)
    }

    /// The place of the first item with this key from `start` on.
    fn place_from(&mut self, start: usize, wanted: Key) -> Option<usize> {
        let is_it = |item: &Drawn| key(item) == wanted;
        // Mostly it is the very next one.
        if self.items.get(start).is_some_and(is_it) {
            return Some(start);
        }
        if self.index.is_none() && self.passed <= WALKS * self.items.len() {
            let found = self.items[start..].iter().position(is_it);
            self.passed += found.unwrap_or(self.items.len() - start);
            return found.map(|skipped| start + skipped);
        }
        let index = self.index.get_or_insert_with(|| sorted_places(self.items));
        let first = index.partition_point(|&entry| entry < (wanted, start));
        index.get(first).filter(|entry| entry.0 == wanted).map(|entry| entry.1)
    }
}

/// An object, and which of its looks it is. A trail that has faded must not be taken for the
/// sprite of the same object, which is somewhere else.
type Key = (u64, u8);

fn key(item: &Drawn) -> Key {
    let look = match item.look {
        DrawnLook::Shape { .. } => 0,
        DrawnLook::Sprite(_) => 1,
        DrawnLook::Tiles(_) => 2,
        DrawnLook::Text(_) => 3,
        DrawnLook::Particles(_) => 4,
        DrawnLook::Ribbon { is_trail: true, .. } => 5,
        DrawnLook::Ribbon { is_trail: false, .. } => 6,
        DrawnLook::TileRow(_) => 7,
    };
    (item.object, look)
}

fn sorted_places(items: &[Drawn]) -> Vec<(Key, usize)> {
    let mut places: Vec<(Key, usize)> = items.iter().map(key).zip(0..).collect();
    places.sort_unstable();
    places
}

#[cfg(test)]
mod tests {
    use lindworm_world::Grid;

    use super::*;
    use crate::Fonts;
    use lindworm_world::Cells;

    fn scenery(object: u64, x: f32, angle: f32) -> Scenery {
        let look = DrawnLook::Text(Default::default());
        let item = Drawn {
            glow: 0.0,
            object,
            center: [x, 0.0],
            angle,
            half: [1.0; 2],
            color: [0; 4],
            look,
            area: None,
            repeat: [0.0; 2],
            stays: false,
        };
        Scenery { center: [x, 0.0], height: 10.0, items: vec![item], ..Scenery::default() }
    }

    #[test]
    fn movement_between_ticks_is_smooth() {
        let half = view_between(&scenery(1, 0.0, 0.1), &scenery(1, 4.0, 6.2), 0.5);
        assert_eq!((half.center[0], half.items[0].center[0]), (2.0, 2.0));
        assert!(half.items[0].angle.abs() < 0.1, "it turns the short way");
        let new = view_between(&scenery(1, 0.0, 0.0), &scenery(2, 4.0, 1.0), 0.5);
        assert_eq!(new.items[0].center[0], 4.0, "a new object does not fly in");
    }

    /// The view goes on over the place where all others are counted from another origin.
    #[test]
    fn movement_goes_on_when_the_origin_changes() {
        let mut before = scenery(1, 1000.0, 0.0);
        before.items[0].area = Some([990.0, -5.0, 1010.0, 5.0]);
        let mut now = scenery(1, -1044.0, 0.0);
        now.items[0].area = Some([-1054.0, -5.0, -1034.0, 5.0]);
        now.origin = [2048, 0];
        let half = view_between(&before, &now, 0.5);
        assert_eq!(half.in_world(half.center), [1002.0, 0.0]);
        assert_eq!(half.in_world(half.items[0].center), [1002.0, 0.0]);
        assert_eq!(half.items[0].area, Some([-1056.0, -5.0, -1036.0, 5.0]));

        // What repeats is moved by whole rounds on top of that.
        for item in [&mut before.items[0], &mut now.items[0]] {
            item.repeat = [10.0, 0.0];
        }
        before.items[0].center[0] = 1031.0;
        let half = view_between(&before, &now, 0.5);
        assert_eq!(half.in_world(half.items[0].center), [1002.5, 0.0]);
    }

    #[test]
    fn copies_are_only_left_out_where_they_lie_in_heaps() {
        let canvas = Canvas::new([16.0, 9.0]);
        let look = DrawnLook::Shape {
            round: false,
            corners: [].into(),
            corner: 0.0,
            border: 0.0,
            border_color: [0; 4],
        };
        let turned = |half: [f32; 2], repeat: [f32; 2], angle: f32| {
            let mut item = scenery(1, 0.0, 0.0).items.remove(0);
            (item.half, item.repeat, item.look) = (half, repeat, look.clone());
            item.angle = angle;
            let mut ways = Vec::new();
            copies(&mut ways, &canvas, &item, &Pictures::default());
            ways.len()
        };
        let count = |half, repeat| turned(half, repeat, 0.0);
        // Stars, and lines like those of an old screen.
        assert_eq!(count([0.1, 0.1], [1.0, 1.0]), 33 * 19);
        assert!((181..=183).contains(&count([40.0, 0.05], [0.0, 0.1])));
        // Stripes from corner to corner, the boxes of which lie on top of each other, and clouds
        // that drift: with fewer of them, they would jump at the end of each round.
        assert_eq!(turned([40.0, 0.05], [2.0, 0.0], std::f32::consts::FRAC_PI_4), 45);
        assert_eq!(count([8.0, 8.0], [1.0, 1.0]), 49 * 35);
        // Somebody drags the number up from 0.
        for repeat in [1.0 / 65536.0, 0.001, 0.01, 0.1] {
            assert!(count([8.0, 8.0], [repeat; 2]) < 10_000, "clouds every {repeat}");
            assert!(count([0.0, 0.0], [repeat; 2]) < 100_000, "dots every {repeat}");
            assert!(count([8.0, 8.0], [0.0, repeat]) < 3_000, "clouds in a tower, every {repeat}");
        }
    }

    #[test]
    fn a_view_does_not_slide_into_that_of_somebody_who_joins() {
        let of = |player: i32, x: f32| Scenery { player, ..scenery(1, x, 0.0) };
        let halfway = |before: &[Scenery], now: &[Scenery]| -> Vec<f32> {
            between(before, now, 0.5).iter().map(|view| view.center[0]).collect()
        };
        let both = [of(1, 0.0), of(2, 8.0)];
        assert_eq!(halfway(&both, &[of(1, 4.0), of(2, 4.0)]), [2.0, 6.0]);
        // Player 1 leaves, and what was the second view is the first one.
        assert_eq!(halfway(&both, &[of(2, 8.0), of(0, 6.0)]), [8.0, 6.0]);
        assert_eq!(halfway(&both[..1], &[of(1, 4.0), of(2, 8.0)]), [4.0, 8.0]);
    }

    #[test]
    fn only_what_the_game_shows_gets_hard_edges() {
        let mut night = scenery(1, 0.0, 0.0);
        let (corners, border_color) = ([].into(), [0; 4]);
        night.items[0].look =
            DrawnLook::Shape { round: true, corners, corner: 0.0, border: 0.0, border_color };
        night.hard_edges = true;
        let (pictures, fonts) = (Pictures::default(), Fonts::default());
        let mark = Shape::rect([0.0; 2], [1.0; 2], Color::hex(0));
        let mut canvas = Canvas::new([5.0; 2]);
        canvas.shapes.push(mark);
        paint(&mut canvas, &night, Media { pictures: &pictures, fonts: &fonts });
        assert_eq!(canvas.shapes[0], mark, "a mark of the editor stays as it is");
        assert_eq!(canvas.shapes[1], canvas.shapes[1].with_hard_edges());
        night.hard_edges = false;
        paint(&mut canvas, &night, Media { pictures: &pictures, fonts: &fonts });
        assert_ne!(canvas.shapes[2], canvas.shapes[1]);
    }

    /// A map with a tile in many cells, around the middle of the view.
    fn map(grid: Grid, ground: Option<[i32; 4]>, angle: f32) -> Drawn {
        let mut cells = Cells::default();
        for (x, y) in (-40..40).flat_map(|y| (-40..40).map(move |x| (x, y))) {
            let tile = Tile::new((x + 40) * 80 % 60 + (y + 40) % 2);
            cells.set(Cell::new(x, y), (x * y % 5 != 0).then_some(tile));
        }
        let frame =
            FrameInfo { picture: "a.png".into(), columns: 8, rows: 8, ..Default::default() };
        let swaps = Vec::new();
        let look = MapInfo { frame, cells, swaps, grid, ground, ..MapInfo::default() };
        let look = DrawnLook::Tiles(look);
        Drawn { look, half: [0.5, 0.3], angle, ..scenery(1, 0.7, 0.0).items.remove(0) }
    }

    fn painted(items: &[Drawn], view: [f32; 2], pictures: &Pictures) -> Vec<Shape> {
        let mut canvas = Canvas::new(view);
        canvas.camera = [1.5, -2.0];
        let fonts = Fonts::default();
        paint(&mut canvas, &all_of(items.to_vec()), Media { pictures, fonts: &fonts });
        canvas.shapes
    }

    #[test]
    fn what_is_smaller_than_a_pixel_is_left_out_unless_it_stays_visible() {
        let mut item = item_of(1);
        item.look = DrawnLook::Shape {
            round: false,
            corners: [].into(),
            corner: 0.0,
            border: 0.0,
            border_color: [0; 4],
        };
        item.half = [0.01, 0.02];
        // 0.1 units are one pixel.
        let painted = |item: &Drawn, shows_tiny: bool| {
            let mut canvas = Canvas::new([6.0, 3.0]);
            (canvas.pixel, canvas.shows_tiny) = (0.1, shows_tiny);
            let fonts = Fonts::default();
            let media = Media { pictures: &Pictures::default(), fonts: &fonts };
            paint(&mut canvas, &all_of(vec![item.clone()]), media);
            canvas.shapes
        };
        assert_eq!(painted(&item, false), []);
        let pixel = Shape::rect([0.0; 2], [0.05; 2], Color([0; 4]));
        assert_eq!(painted(&Drawn { stays: true, ..item.clone() }, false), [pixel]);
        assert_eq!(painted(&item, true), [pixel]);
        // What is just a pixel is drawn as it is.
        let one = Drawn { half: [0.05, 0.02], ..item };
        assert_eq!(painted(&one, false), [Shape::rect([0.0; 2], [0.05, 0.02], Color([0; 4]))]);
    }

    #[test]
    fn a_map_looks_the_same_around_any_of_its_cells() {
        let pictures = Pictures::default();
        for grid in Grid::ALL {
            let near = map(grid, None, 0.6);
            let mut far = near.clone();
            let DrawnLook::Tiles(info) = &mut far.look else { unreachable!() };
            let way = [400_000_000, -16_000];
            let mut cells = Cells::default();
            info.cells.iter().for_each(|(cell, tile)| {
                cells.set(cell.beside(way[0], way[1]), Some(tile));
            });
            info.cells = cells;
            // The middles of two cells differ by the same way in every grid.
            let middle = |x: i32, y: i32| grid.middle(Cell::new(x, y));
            let ([x, y], [left, low]) = (middle(way[0], way[1]), middle(0, 0));
            info.start = [x - left, y - low];
            let [near, far] = [near, far].map(|map| painted(&[map], [6.0, 3.0], &pictures));
            assert!(near.len() > 50 && near == far, "{grid:?}: {} {}", near.len(), far.len());
        }
    }

    /// A small view has to show the same as a large one that shows the whole map, apart from what
    /// is outside of it.
    #[test]
    fn a_map_shows_all_tiles_that_are_in_the_view() {
        let pictures = Pictures::default();
        for grid in Grid::ALL {
            for angle in [0.0, 0.6, 2.2] {
                for ground in [None, Some([0, 0, 1, 1])] {
                    let map = map(grid, ground, angle);
                    let all = painted(std::slice::from_ref(&map), [500.0; 2], &pictures);
                    assert_eq!(all.len(), 80 * 80 - 80 * 16 * 2 + 16 * 16, "{grid:?}");
                    let view = [6.0, 3.0];
                    let some = painted(&[map], view, &pictures);
                    // Cells whose middle is in the view, or almost.
                    let is_near = |shape: &&Shape| {
                        (shape.center[0] - 1.5).abs() < view[0] + 0.25
                            && (shape.center[1] + 2.0).abs() < view[1] + 0.25
                    };
                    let wanted: Vec<&Shape> = all.iter().filter(is_near).collect();
                    assert!(wanted.len() > 50 && some.len() < wanted.len() * 2, "{grid:?}");
                    assert!(wanted.iter().all(|shape| some.contains(shape)), "{grid:?} {angle}");
                }
            }
        }
    }

    #[test]
    fn what_sticks_out_is_drawn_from_the_back_to_the_front() {
        for grid in Grid::ALL {
            let map = map(grid, Some([0, 0, 1, 1]), 0.0);
            let whole = painted(std::slice::from_ref(&map), [6.0, 3.0], &Pictures::default());
            let heights: Vec<f32> = whole.iter().map(|shape| shape.center[1]).collect();
            assert!(heights.is_sorted_by(|above, below| above >= below), "{grid:?}");

            // The same as all of its rows, wherever they are among other things.
            let Drawn { look: DrawnLook::Tiles(info), .. } = map.clone() else { panic!() };
            let own = DrawnLook::Tiles(MapInfo { by_row: true, ..info });
            let rows = (-200..200).rev().filter(|height| grid.row(*height).is_some());
            let rows = rows.map(|height| Drawn { look: DrawnLook::TileRow(height), ..map.clone() });
            let mut items: Vec<Drawn> = rows.collect();
            items.push(Drawn { look: own, ..map.clone() });
            assert_eq!(painted(&items, [6.0, 3.0], &Pictures::default()), whole, "{grid:?}");
        }
    }

    fn dot(number: u32, x: f32) -> Dot {
        let (center, half) = ([x, 0.0], [1.0; 2]);
        Dot { number, center, angle: 0.0, half, color: [255; 4], part: 0.0 }
    }

    fn swarm(soft: f32, dots: Vec<Dot>) -> Scenery {
        let mut scenery = scenery(1, 0.0, 0.0);
        let swarm = Swarm { frame: None, round: true, corners: Vec::new().into(), soft, dots };
        scenery.items[0].look = DrawnLook::Particles(swarm);
        scenery
    }

    #[test]
    fn each_particle_moves_on_from_its_own_place() {
        // The first one is gone, and the last one is new.
        let before = swarm(0.0, vec![dot(4, 0.0), dot(5, 10.0), dot(7, 20.0)]);
        let now = swarm(0.0, vec![dot(5, 12.0), dot(7, 22.0), dot(8, 40.0)]);
        let half = view_between(&before, &now, 0.5);
        let DrawnLook::Particles(swarm) = &half.items[0].look else { panic!() };
        let places: Vec<f32> = swarm.dots.iter().map(|dot| dot.center[0]).collect();
        assert_eq!(places, [11.0, 21.0, 40.0]);
    }

    fn ribbon(object: u64, numbers: std::ops::Range<u32>, x: f32) -> Drawn {
        let at = |number| [x + number as f32, 0.0];
        let bend =
            |number| BendInfo { number, at: at(number), half: 1.0, part: 0.0, starts: false };
        let bends = numbers.map(bend).collect();
        let look = DrawnLook::Ribbon { bends, end_color: [0; 4], is_trail: true };
        Drawn { look, ..scenery(object, x, 0.0).items.remove(0) }
    }

    fn all_of(items: Vec<Drawn>) -> Scenery {
        Scenery { items, ..scenery(0, 0.0, 0.0) }
    }

    /// The end stays where it is, and the front grows out of the last place.
    #[test]
    fn a_trail_grows_between_two_ticks() {
        let half = view_between(
            &all_of(vec![ribbon(1, 0..4, 0.0)]),
            &all_of(vec![ribbon(1, 1..5, 0.0)]),
            0.5,
        );
        let DrawnLook::Ribbon { bends, .. } = &half.items[0].look else { panic!() };
        let places: Vec<f32> = bends.iter().map(|bend| bend.at[0]).collect();
        assert_eq!(places, [1.0, 2.0, 3.0, 3.5]);
    }

    /// It was off for a while, so there are two pieces with nothing in between.
    #[test]
    fn a_trail_that_is_on_again_does_not_grow_out_of_the_old_piece() {
        let mut again = ribbon(1, 0..12, 0.0);
        let DrawnLook::Ribbon { bends, .. } = &mut again.look else { panic!() };
        bends.retain(|bend| bend.number < 4 || bend.number > 9);
        bends[4].starts = true;
        let before = all_of(vec![ribbon(1, 0..4, 0.0)]);
        let half = view_between(&before, &all_of(vec![again]), 0.5);
        let DrawnLook::Ribbon { bends, .. } = &half.items[0].look else { panic!() };
        let places: Vec<f32> = bends.iter().map(|bend| bend.at[0]).collect();
        assert_eq!(places, [0.0, 1.0, 2.0, 3.0, 10.0, 10.5]);

        let mut canvas = Canvas::new([16.0, 9.0]);
        let media = (Pictures::default(), Fonts::default());
        let media = Media { pictures: &media.0, fonts: &media.1 };
        paint_item(&mut canvas, &half.items[0], media);
        assert_eq!(canvas.shapes.len(), 2);
    }

    /// An object with a trail and a text has two things to draw. The trail is gone, and must not
    /// lend its place to the text.
    #[test]
    fn what_is_left_of_an_object_is_not_taken_for_its_trail() {
        let text = |x: f32| scenery(1, x, 0.0).items.remove(0);
        let before = all_of(vec![ribbon(1, 0..4, -4.0), text(0.0)]);
        let half = view_between(&before, &all_of(vec![text(1.0)]), 0.5);
        assert_eq!(half.items[0].center[0], 0.5);
    }

    #[test]
    fn a_soft_particle_is_as_large_as_a_hard_one_and_glows_as_well() {
        let (pictures, fonts) = (Pictures::default(), Fonts::default());
        for soft in [0.0, 0.5, 1.0] {
            // The second one is too far away to be seen.
            let mut scenery = swarm(soft, vec![dot(1, 2.0), dot(2, 50.0)]);
            scenery.items[0].glow = 0.7;
            let mut canvas = Canvas::new([5.0; 2]);
            paint(&mut canvas, &scenery, Media { pictures: &pictures, fonts: &fonts });
            let [shape] = canvas.shapes[..] else { panic!("{}", canvas.shapes.len()) };
            assert_eq!((shape.half[0] + shape.blur, shape.blur), (1.0, soft / 2.0));
            assert_eq!(shape.glow, 0.7);
        }
    }

    /// Frames between the same two ticks are written over each other, so nothing may be left of
    /// the frame before.
    #[test]
    fn blending_one_frame_after_the_other_is_the_same_as_from_scratch() {
        let tick = |x: f32| {
            let mut dots = swarm(0.0, vec![dot(1, x), dot(2, x + 2.0)]).items.remove(0);
            dots.object = 2;
            let mut boxed = scenery(3, x, 0.1 * x).items.remove(0);
            boxed.area = Some([x, 0.0, x + 1.0, 1.0]);
            vec![all_of(vec![ribbon(1, 0..4, x), dots, boxed])]
        };
        let [one, two, three] = [0.0, 1.0, 3.0].map(tick);
        let mut blend = Blend::default();
        // Sceneries cannot be compared, but all of one can be written out.
        let written = |views: &[Scenery]| format!("{views:?}");
        for part in [0.25, 0.75, 0.0, 1.0, 0.5] {
            let found = written(blend.at([1, 2], [&one, &two], part));
            assert_eq!(found, written(&between(&one, &two, part)), "{part}");
        }
        let found = written(blend.at([2, 3], [&two, &three], 0.5));
        assert_eq!(found, written(&between(&two, &three, 0.5)));
        // Somebody came, so the views are shared in another way.
        let two_views = [three.clone(), three.clone()].concat();
        let found = written(blend.at([3, 4], [&three, &two_views], 0.5));
        assert_eq!(found, written(&two_views));
    }

    #[test]
    fn a_jump_across_the_screen_is_not_smooth() {
        // The view is 10 units high.
        let place = |x: f32| {
            let half = view_between(&scenery(1, 0.0, 0.0), &scenery(1, x, 1.0), 0.5);
            (half.center[0], half.items[0].center[0], half.items[0].angle > 0.9)
        };
        assert_eq!(place(4.9), (2.45, 2.45, false));
        assert_eq!(place(-5.1), (-5.1, -5.1, true));
    }

    #[test]
    fn what_is_left_keeps_moving_from_its_own_place() {
        let all = |items: &[(u64, f32)]| {
            let mut all = scenery(0, 0.0, 0.0);
            all.items = items.iter().flat_map(|&(id, x)| scenery(id, x, 0.0).items).collect();
            all
        };
        // Object 2 has two things to draw, such as a shape and a text.
        let before = all(&[(1, 0.0), (2, 10.0), (2, 20.0), (3, 30.0)]);
        let now = all(&[(2, 12.0), (2, 22.0), (3, 32.0), (4, 40.0)]);
        let half = view_between(&before, &now, 0.5);
        let places: Vec<f32> = half.items.iter().map(|item| item.center[0]).collect();
        assert_eq!(places, [11.0, 21.0, 31.0, 40.0]);
    }

    /// The search as it is without any shortcut, to compare with.
    fn plain(items: &[Drawn], next: &mut usize, object: u64) -> Option<usize> {
        let is_it = |item: &Drawn| item.object == object;
        match items[*next..].iter().position(is_it) {
            Some(skipped) => {
                let at = *next + skipped;
                *next = at + 1;
                Some(at)
            }
            None => items.iter().position(is_it),
        }
    }

    fn item_of(object: u64) -> Drawn {
        scenery(object, 0.0, 0.0).items.remove(0)
    }

    #[test]
    fn the_index_finds_what_a_walk_through_the_list_finds() {
        let mut state = 23_u64;
        let mut random = |limit: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % limit
        };
        let mut indexed = 0;
        for round in 0..2000 {
            // Few different objects make many items of the same one.
            let objects = 1 + random(1 + round % 90);
            let items: Vec<Drawn> = (0..random(80)).map(|_| item_of(random(objects))).collect();
            let mut earlier = Earlier::new(&items);
            let mut next = 0;
            let mut object = 0;
            for _ in 0..random(120) {
                // Often the one that follows, as in a game, and also some that are new.
                object = match random(3) {
                    0 => random(objects + 3),
                    _ => items.get(earlier.next).map_or(object, |item| item.object),
                };
                let found = earlier.find(&item_of(object)).map(std::ptr::from_ref);
                let expected = plain(&items, &mut next, object).map(|at| &raw const items[at]);
                assert_eq!((found, earlier.next), (expected, next), "round {round}");
            }
            indexed += usize::from(earlier.index.is_some());
        }
        assert!((200..1800).contains(&indexed), "both ways were taken: {indexed}");
    }

    #[test]
    fn the_mouse_points_to_the_same_place_as_the_picture() {
        let scenery = scenery(1, 3.0, 0.0);
        let fit = Fit::new(&scenery, [1600.0, 900.0]);
        assert_eq!(fit.world([0.0, 450.0]), [3.0, 5.0], "the upper end of the view");
        assert_eq!(fit.mouse([0.0, 450.0]), [0, Pad::MOUSE_UNIT]);
        let narrow = Fit::new(&scenery, [800.0, 900.0]);
        assert_eq!(narrow.world([400.0, 0.0])[0], fit.world([800.0, 0.0])[0]);
    }

    #[test]
    fn a_canvas_painted_again_is_the_same_as_a_new_one() {
        let (pictures, fonts) = (Pictures::default(), Fonts::default());
        let media = Media { pictures: &pictures, fonts: &fonts };
        let shape = |object: u64, x: f32, angle: f32| {
            let mut seen = scenery(object, x, angle);
            seen.items[0].look = DrawnLook::Shape {
                round: false,
                corners: [].into(),
                corner: 0.0,
                border: 0.0,
                border_color: [0; 4],
            };
            seen
        };
        let (seen, other) = (shape(1, 3.0, 0.5), shape(2, -7.0, 1.0));
        let fit = Fit::new(&seen, [800.0, 600.0]);
        let fresh = fit.canvas(&seen, media);
        assert!(!fresh.shapes.is_empty(), "nothing was painted");
        // A canvas that held another picture is painted over with this one.
        let mut reused = fit.canvas(&other, media);
        fit.paint_into(&mut reused, &seen, media);
        assert!(reused == fresh, "a used canvas paints another picture");
        // And once more, so that what grew is kept and nothing of the old is left.
        fit.paint_into(&mut reused, &other, media);
        fit.paint_into(&mut reused, &seen, media);
        assert!(reused == fresh, "a used canvas keeps nothing of the old picture");
    }

    #[test]
    fn a_window_is_shared_without_gaps() {
        let view = |player: i32, part: [f32; 4], x: f32| Scenery {
            part,
            player,
            background: [1, 2, 3, 255],
            ..scenery(1, x, 0.0)
        };
        let left = |x| view(1, [0.0, 0.0, 0.5, 1.0], x);
        let right = |x| view(2, [0.5, 0.0, 1.0, 1.0], x);
        let all = Scenery { is_clear: true, ..view(0, [0.0, 0.0, 1.0, 1.0], 0.0) };
        let (pictures, fonts) = (Pictures::default(), Fonts::default());
        let media = Media { pictures: &pictures, fonts: &fonts };
        let mut drawn = Vec::new();
        fill_layers(&mut drawn, &[left(0.0), right(1.0), all], [10.0, 20.0, 801.0, 600.0], media);
        let places: Vec<[f32; 4]> = drawn.iter().map(|layer| layer.viewport).collect();
        let [half, other] = [[10.0, 20.0, 401.0, 600.0], [411.0, 20.0, 400.0, 600.0]];
        assert_eq!(places, [half, other, [10.0, 20.0, 801.0, 600.0]]);
        let covers: Vec<bool> =
            drawn.iter().map(|layer| layer.canvas.background.0[3] > 0).collect();
        assert_eq!(covers, [true, true, false], "what is behind the last one shows");

        let x_of = |views: &[Scenery]| views.iter().map(|view| view.center[0]).collect::<Vec<_>>();
        let two = between(&[left(0.0), right(1.0)], &[left(2.0), right(2.0)], 0.5);
        assert_eq!(x_of(&two), [1.0, 1.5]);
        let fewer = between(&[left(0.0), right(1.0)], &[left(2.0)], 0.5);
        assert_eq!(x_of(&fewer), [2.0], "it is shared in another way now");
        assert_eq!(x_of(&between(&[left(0.0)], &[right(2.0)], 0.5)), [2.0]);
    }
}
