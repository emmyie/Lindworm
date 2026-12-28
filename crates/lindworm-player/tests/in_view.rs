//! What is far away is left out before it is drawn. Nobody may ever notice that.

extern crate lindworm_world as lindworm;

use lindworm::{
    Align, Angle, Backdrop, Button, Camera, Cell, Color, Drawing, EntityId, Form, Fx, Game, Grid,
    Ground, Item, Line, Overlay, Pad, Particles, Path, Place, Points, Project, Rng, Scene, Shape,
    Sheet, Sprite, Text, Tick, Tile, Tiles, Trail, Vec2, fx, vec2,
};
use lindworm_draw::Canvas;
use lindworm_link::{Scenery, picture};
use lindworm_player::{Fonts, Media, Pictures, paint};

lindworm::project! {
    components {}
    systems { fly }
}

/// Everything that is called a comet moves, so that its trail gets long.
fn fly(world: &mut World) {
    let ids: Vec<EntityId> = world.trail.iter().map(|(id, _)| id).collect();
    for (id, number) in ids.into_iter().zip(0_i32..) {
        world.place[id].position += vec2!(0.4, 0) * Fx::int(number % 3 - 1);
        if number % 4 == 0 && world.tick == 30 {
            world.objects.remove(id);
        }
    }
}

/// Makes up worlds. Everything is somewhere around a view that is 20 high and 36 wide.
struct Maker {
    world: World,
    random: Rng,
}

impl Maker {
    fn number(&mut self, low: Fx, high: Fx) -> Fx {
        self.random.between(low, high)
    }

    fn place(&mut self) -> Place {
        let mut place =
            Place::at(Vec2::new(self.number(fx!(-110), fx!(110)), self.number(fx!(-70), fx!(70))));
        if self.random.below(2) == 0 {
            place.angle = Angle::degrees(self.random.below(360) as i32);
            let (x, y) = (self.number(fx!(-3), fx!(3)), self.number(fx!(0.2), fx!(3)));
            place.scale = Vec2::new(x, y);
        }
        place
    }

    fn color(&mut self) -> Color {
        Color::hex(self.random.next_u32() >> 8)
    }

    /// Something that others can be inside of.
    fn around(&mut self) -> Option<EntityId> {
        let kind = self.random.below(12);
        if kind > 4 {
            return None;
        }
        let id = self.world.objects.add("around");
        let place = Place { position: vec2!(3, -2), ..self.place() };
        self.world.place.set(id, place);
        let scroll = Vec2::new(self.number(fx!(-1), fx!(2)), self.number(fx!(0), fx!(1)));
        let backdrop = Backdrop { scroll, drift: vec2!(1, 0.5), ..Backdrop::default() };
        match kind {
            0 => self.world.backdrop.set(id, backdrop),
            1 => {
                let repeat = Vec2::new(self.number(fx!(9), fx!(90)), fx!(0));
                self.world.backdrop.set(id, Backdrop { repeat, ..backdrop });
            }
            2 => self.world.overlay.set(id, Overlay::default()),
            3 => self.world.drawing.set(id, Drawing { by_height: true, ..Drawing::default() }),
            _ => {}
        }
        Some(id)
    }

    fn thing(&mut self) {
        let around = self.around();
        let id = self.world.objects.add("thing");
        self.world.objects.get_mut(id).unwrap().parent = around;
        let place = self.place();
        self.world.place.set(id, place);
        let (color, order) = (self.color(), self.random.below(4) as i32);
        let largest = [fx!(6), fx!(60)][self.random.below(2) as usize];
        let size = Vec2::new(self.number(fx!(0.1), largest), self.number(fx!(0.1), largest));
        let end = Vec2::new(self.number(fx!(-60), fx!(60)), self.number(fx!(-30), fx!(30)));
        match self.random.below(8) {
            0 => {
                let forms =
                    [Form::Box, Form::Round, Form::Capsule, Form::Ramp, Form::Hexagon, Form::Free];
                let form = forms[self.random.below(6) as usize];
                let points = Points::new([Vec2::ZERO, size, Vec2::new(-size.y, size.x)]);
                let border = fx!(0.1);
                self.world.shape.set(
                    id,
                    Shape { form, size, points, color, order, border, ..Shape::default() },
                );
            }
            1 => self.world.sprite.set(
                id,
                Sprite { picture: "a.png".into(), size, color, order, ..Sprite::default() },
            ),
            2 | 3 => {
                let words =
                    ["Hi", "One\nTwo\nThree\nFour", "A longer text that goes on", "{a.png}"];
                let text = words[self.random.below(4) as usize].into();
                let mut text = Text { text, color, order, ..Text::default() };
                text.size = self.number(fx!(0.3), fx!(3));
                text.width = [fx!(0), fx!(8)][self.random.below(2) as usize];
                text.align =
                    [Align::Left, Align::Center, Align::Right][self.random.below(3) as usize];
                text.font = ["", "pixel", "smooth"][self.random.below(3) as usize].into();
                text.shadow = [Vec2::ZERO, vec2!(2, -2)][self.random.below(2) as usize];
                text.outline = [fx!(0), fx!(0.2)][self.random.below(2) as usize];
                self.world.text.set(id, text);
            }
            4 => {
                let points = Path::new([Vec2::ZERO, size, end]);
                let width = self.number(fx!(0.1), fx!(2));
                self.world.line.set(id, Line { points, width, color, order, ..Line::default() });
            }
            5 => {
                let width = [fx!(0.3), fx!(40)][self.random.below(2) as usize];
                let trail = Trail { life: fx!(0.6), width, color, order, ..Trail::default() };
                self.world.trail.set(id, trail);
            }
            6 => self.world.particles.set(id, Particles { color, order, ..Particles::default() }),
            _ => self.map(id, order),
        }
    }

    fn map(&mut self, id: EntityId, order: i32) {
        let picture = Grid::ALL[self.random.below(Grid::ALL.len() as u32) as usize];
        let picture = format!("{picture:?}.png");
        let mut tiles = Tiles { picture: picture.as_str().into(), order, ..Tiles::default() };
        tiles.size = Vec2::new(self.number(fx!(0.5), fx!(3)), self.number(fx!(0.5), fx!(3)));
        // A few cells with high tiles reach further than their number tells.
        let (low, wide, count) = [(-30, 60, 100), (0, 2, 4)][self.random.below(2) as usize];
        let high = low + wide;
        for _ in 0..count {
            let mut near = || low + self.random.below((high - low) as u32) as i32;
            let cell = Cell::new(near(), near());
            tiles.cells.set(cell, Some(Tile::new(self.random.below(4) as i32)));
        }
        if self.random.below(2) == 0 {
            tiles.by_row = true;
            self.world.drawing.set(id, Drawing { by_height: true, ..Drawing::default() });
        }
        self.world.tiles.set(id, tiles);
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let pixels = vec![200; (width * height * 4) as usize];
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    file
}

/// Whether a turned box has a part in an upright one. If there is a gap, it is along a side of one
/// of them.
fn is_in(shape: &lindworm_draw::Shape, center: [f32; 2], half: [f32; 2]) -> bool {
    let ([cosine, sine], [x, y]) = (shape.turn, shape.half.map(f32::abs));
    let way = [shape.center[0] - center[0], shape.center[1] - center[1]];
    let along = |[a, b]: [f32; 2]| way[0] * a + way[1] * b;
    [[1.0, 0.0], [0.0, 1.0], [cosine, sine], [-sine, cosine]].into_iter().all(|[a, b]| {
        let own = x * (a * cosine + b * sine).abs() + y * (b * cosine - a * sine).abs();
        let view = half[0] * a.abs() + half[1] * b.abs();
        along([a, b]).abs() < own + view - 0.001
    })
}

/// What can be seen of a scenery on a canvas that is this many times as wide and as high as the
/// view, from the back to the front.
fn seen(scenery: &Scenery, times: f32, (pictures, fonts): (&Pictures, &mut Fonts)) -> Vec<String> {
    let half = [scenery.height / 2.0 * 16.0 / 9.0, scenery.height / 2.0];
    let mut canvas = Canvas::new(half.map(|half| half * times));
    canvas.camera = scenery.center;
    fonts.begin_frame();
    paint(&mut canvas, scenery, Media { pictures, fonts });
    let shapes = canvas.shapes.iter().filter(|shape| is_in(shape, scenery.center, half));
    let written = shapes.map(|shape| {
        // The corners of a form are in a list, where they have another place now.
        let is_form = shape.with_hard_edges() != shape.with_hard_edges().after_corners(1);
        let corners = is_form.then(|| {
            let [first, count] = [shape.spot[0], shape.spot[1]].map(|at| at as usize);
            canvas.corners.get(first..first + count).map(<[_]>::to_vec)
        });
        let spot = if is_form { [0.0; 4] } else { shape.spot };
        format!("{:?} {corners:?}", lindworm_draw::Shape { spot, ..*shape })
    });
    written.collect()
}

#[test]
fn nobody_sees_that_what_is_far_away_is_left_out() {
    let mut pictures = Pictures::default();
    let mut fonts = Fonts::default();
    pictures.add("a.png", &png(24, 16)).unwrap();
    let mut scene = Scene::default();
    for (grid, number) in Grid::ALL.into_iter().zip(0..) {
        let name = format!("{grid:?}.png");
        // Tiles that are up to forty times as high as their cells.
        pictures.add(&name, &png(64, 160)).unwrap();
        let ground = Ground { left: 4, bottom: 2, width: 16, height: 4 };
        let mut sheet = Sheet { columns: 2, rows: 1, grid, ..Sheet::new(&name) };
        sheet.ground = (number % 2 == 0).then_some(ground);
        scene.sheets.push(sheet);
    }
    pictures.arrange();
    let (mut shown, mut left_out) = (0, 0);
    for round in 0..40 {
        let (world, issues) = World::load(1, &scene);
        assert_eq!(issues, []);
        let mut maker = Maker { world, random: Rng::new(round, 0) };
        let camera = maker.world.objects.add("camera");
        maker.world.place.set(camera, Place::at(vec2!(5, -3)));
        let shaking = fx!(0.5);
        maker.world.camera.set(camera, Camera { height: fx!(20), shaking, ..Camera::default() });
        (0..80).for_each(|_| maker.thing());
        let mut world = maker.world;
        for number in 0..40 {
            let tick = Tick { number, inputs: &[Pad::new([Button::Right].into_iter(), [0, 0])] };
            World::SYSTEMS.iter().for_each(|system| (system.run)(&mut world, &tick));
        }
        let all = world.picture();
        let some = world.pictures_in(0).remove(0);
        let count = |items: &[Item]| items.len();
        left_out += count(&all.items) - count(&some.items);
        shown += count(&some.items);
        // On a huge canvas, the program that draws leaves nothing out.
        let expected = seen(&picture(&all), 50.0, (&pictures, &mut fonts));
        for times in [1.0, 50.0] {
            let found = seen(&picture(&some), times, (&pictures, &mut fonts));
            let is_same = found == expected;
            let missing = expected.iter().filter(|shape| !found.contains(shape));
            let more = found.iter().filter(|shape| !expected.contains(shape));
            let odd = missing.chain(more).collect::<Vec<_>>();
            assert!(is_same, "round {round}, {times} times as wide: {odd:#?}");
        }
    }
    assert!(shown > 1000 && left_out > 1000, "{shown} shown, {left_out} left out");
}
