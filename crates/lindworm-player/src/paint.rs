use lindworm_draw::{Canvas, Color, Shape};
use lindworm_link::{Dot, Drawn, DrawnLook, FrameInfo, Mark, MarkForm, Scenery, Swarm, TileChunks};
use lindworm_world::{Cells, Pad, Tile};

use crate::{Media, Pictures, TileLook};

/// Width by height of most screens.
pub const NORMAL_RATIO: f32 = 16.0 / 9.0;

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
        canvas.camera = self.center;
        canvas.background = Color(scenery.background);
        canvas.bloom = scenery.bloom;
        paint(&mut canvas, scenery, media);
        paint_marks(&mut canvas, &scenery.marks, self.point);
        canvas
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
pub fn paint(canvas: &mut Canvas, scenery: &Scenery, Media { pictures, fonts }: Media) {
    let first = canvas.shapes.len();
    for item in &scenery.items {
        let start = canvas.shapes.len();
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
            DrawnLook::Tiles(frame, chunks) => tiles(canvas, item, (frame, chunks), pictures),
            DrawnLook::Text(words) => fonts.paint(canvas, item, words, pictures),
            DrawnLook::Particles(swarm) => particles(canvas, item, swarm, pictures),
        }
        if item.glow > 0.0 && !matches!(item.look, DrawnLook::Text(_)) {
            canvas.shapes[start..].iter_mut().for_each(|shape| shape.glow = item.glow.min(1.0));
        }
        if let Some(area) = item.area {
            canvas.shapes[start..].iter_mut().for_each(|shape| shape.clip = area);
        }
    }
    if scenery.hard_edges {
        for shape in &mut canvas.shapes[first..] {
            *shape = shape.with_hard_edges();
        }
    }
}

/// Every particle that can be seen.
fn particles(canvas: &mut Canvas, item: &Drawn, swarm: &Swarm, pictures: &Pictures) {
    let [width, height] = canvas.view_half;
    for dot in &swarm.dots {
        let Dot { center, angle, half, color, part, .. } = *dot;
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

/// Every tile of a map that can be seen.
fn tiles(
    canvas: &mut Canvas,
    item: &Drawn,
    (frame, chunks): (&FrameInfo, &TileChunks),
    pictures: &Pictures,
) {
    let side = Cells::CHUNK_SIDE;
    let (sine, cosine) = item.angle.sin_cos();
    // From tiles, counted from the corner of the map, to the world.
    let place = |[x, y]: [f32; 2]| {
        let [x, y] = [x * 2.0 * item.half[0], y * 2.0 * item.half[1]];
        [item.center[0] + x * cosine - y * sine, item.center[1] + x * sine + y * cosine]
    };
    let radius = |tiles: f32| (item.half[0].hypot(item.half[1])) * tiles;
    let is_seen = |center: [f32; 2], radius: f32| {
        (0..2).all(|axis| {
            (center[axis] - canvas.camera[axis]).abs() <= canvas.view_half[axis] + radius
        })
    };
    let Drawn { center, half, angle, color, .. } = *item;
    let look = TileLook { center, half, angle, color: Color(color) };
    let mut shapes = Vec::new();
    for ([left, bottom], tiles) in chunks.iter() {
        let middle = [left, bottom].map(|corner| (corner + side / 2) as f32);
        if !is_seen(place(middle), radius(side as f32)) {
            continue;
        }
        for (bits, at) in tiles.iter().zip(0..) {
            let Some(tile) = Tile::from_bits(*bits) else { continue };
            let center =
                place([left + at % side, bottom + at / side].map(|cell| cell as f32 + 0.5));
            if is_seen(center, radius(1.0)) {
                shapes.push(pictures.tile(TileLook { center, ..look }, frame, tile));
            }
        }
    }
    canvas.shapes.extend(shapes);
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

/// A scenery `part` of the way from one tick to the next, so that movement is
/// smooth on every screen.
pub fn between(before: &Scenery, now: &Scenery, part: f32) -> Scenery {
    let mix = |from: f32, to: f32| from + (to - from) * part;
    let point = |from: [f32; 2], to: [f32; 2]| [mix(from[0], to[0]), mix(from[1], to[1])];
    let jumped =
        |from: [f32; 2], to: [f32; 2]| (to[0] - from[0]).hypot(to[1] - from[1]) > JUMP * now.height;
    let mut earlier = Earlier::new(&before.items);
    let mut items = now.items.clone();
    for item in &mut items {
        let found = earlier.find(item.object);
        if let Some(from) = found.filter(|from| !jumped(from.center, item.center)) {
            item.center = point(from.center, item.center);
            // The short way around.
            let turn = (item.angle - from.angle + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            item.angle = from.angle + turn * part;
            item.half = point(from.half, item.half);
            if let (DrawnLook::Particles(from), DrawnLook::Particles(to)) =
                (&from.look, &mut item.look)
            {
                blend_dots(&from.dots, &mut to.dots, part);
            }
            if let (Some(from), Some(area)) = (from.area, &mut item.area) {
                area.iter_mut().zip(from).for_each(|(to, from)| *to = mix(from, *to));
            }
        }
    }
    let has_cut = jumped(before.center, now.center);
    Scenery {
        center: if has_cut { now.center } else { point(before.center, now.center) },
        height: mix(before.height, now.height),
        background: now.background,
        bloom: now.bloom,
        hard_edges: now.hard_edges,
        items,
        marks: now.marks.clone(),
    }
}

/// Both lists have the oldest particles first, and nothing comes in between.
fn blend_dots(before: &[Dot], now: &mut [Dot], part: f32) {
    let mut before = before.iter().peekable();
    let mix = |from: f32, to: f32| from + (to - from) * part;
    for dot in now {
        while before.next_if(|old| old.number < dot.number).is_some() {}
        let Some(from) = before.peek().filter(|old| old.number == dot.number) else { continue };
        for axis in 0..2 {
            dot.center[axis] = mix(from.center[axis], dot.center[axis]);
            dot.half[axis] = mix(from.half[axis], dot.half[axis]);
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
    /// The object and place of every item, sorted.
    index: Option<Vec<(u64, usize)>>,
}

impl<'a> Earlier<'a> {
    fn new(items: &'a [Drawn]) -> Self {
        Earlier { items, next: 0, passed: 0, index: None }
    }

    /// The first item of this object after the one that was found last, or else the
    /// first one at all.
    fn find(&mut self, object: u64) -> Option<&'a Drawn> {
        let items = self.items;
        if let Some(at) = self.place_from(self.next, object) {
            self.next = at + 1;
            return Some(&items[at]);
        }
        self.place_from(0, object).map(|at| &items[at])
    }

    /// The place of the first item of this object from `start` on.
    fn place_from(&mut self, start: usize, object: u64) -> Option<usize> {
        let is_it = |item: &Drawn| item.object == object;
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
        let first = index.partition_point(|&entry| entry < (object, start));
        index.get(first).filter(|entry| entry.0 == object).map(|entry| entry.1)
    }
}

fn sorted_places(items: &[Drawn]) -> Vec<(u64, usize)> {
    let mut places: Vec<(u64, usize)> = items.iter().map(|item| item.object).zip(0..).collect();
    places.sort_unstable();
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fonts;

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
        };
        Scenery { center: [x, 0.0], height: 10.0, items: vec![item], ..Scenery::default() }
    }

    #[test]
    fn movement_between_ticks_is_smooth() {
        let half = between(&scenery(1, 0.0, 0.1), &scenery(1, 4.0, 6.2), 0.5);
        assert_eq!((half.center[0], half.items[0].center[0]), (2.0, 2.0));
        assert!(half.items[0].angle.abs() < 0.1, "it turns the short way");
        let new = between(&scenery(1, 0.0, 0.0), &scenery(2, 4.0, 1.0), 0.5);
        assert_eq!(new.items[0].center[0], 4.0, "a new object does not fly in");
    }

    #[test]
    fn only_what_the_game_shows_gets_hard_edges() {
        let mut night = scenery(1, 0.0, 0.0);
        let (corners, border_color) = (Vec::new(), [0; 4]);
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

    fn dot(number: u32, x: f32) -> Dot {
        let (center, half) = ([x, 0.0], [1.0; 2]);
        Dot { number, center, angle: 0.0, half, color: [255; 4], part: 0.0 }
    }

    fn swarm(soft: f32, dots: Vec<Dot>) -> Scenery {
        let mut scenery = scenery(1, 0.0, 0.0);
        let swarm = Swarm { frame: None, round: true, corners: Vec::new(), soft, dots };
        scenery.items[0].look = DrawnLook::Particles(swarm);
        scenery
    }

    #[test]
    fn each_particle_moves_on_from_its_own_place() {
        // The first one is gone, and the last one is new.
        let before = swarm(0.0, vec![dot(4, 0.0), dot(5, 10.0), dot(7, 20.0)]);
        let now = swarm(0.0, vec![dot(5, 12.0), dot(7, 22.0), dot(8, 40.0)]);
        let half = between(&before, &now, 0.5);
        let DrawnLook::Particles(swarm) = &half.items[0].look else { panic!() };
        let places: Vec<f32> = swarm.dots.iter().map(|dot| dot.center[0]).collect();
        assert_eq!(places, [11.0, 21.0, 40.0]);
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

    #[test]
    fn a_jump_across_the_screen_is_not_smooth() {
        // The view is 10 units high.
        let place = |x: f32| {
            let half = between(&scenery(1, 0.0, 0.0), &scenery(1, x, 1.0), 0.5);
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
        let half = between(&before, &now, 0.5);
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

    #[test]
    fn the_index_finds_what_a_walk_through_the_list_finds() {
        let mut state = 23_u64;
        let mut random = |limit: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % limit
        };
        let item = |object: u64| scenery(object, 0.0, 0.0).items.remove(0);
        let mut indexed = 0;
        for round in 0..2000 {
            // Few different objects make many items of the same one.
            let objects = 1 + random(1 + round % 90);
            let items: Vec<Drawn> = (0..random(80)).map(|_| item(random(objects))).collect();
            let mut earlier = Earlier::new(&items);
            let mut next = 0;
            let mut object = 0;
            for _ in 0..random(120) {
                // Often the one that follows, as in a game, and also some that are new.
                object = match random(3) {
                    0 => random(objects + 3),
                    _ => items.get(earlier.next).map_or(object, |item| item.object),
                };
                let found = earlier.find(object).map(std::ptr::from_ref);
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
}
