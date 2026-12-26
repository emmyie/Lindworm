use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::blocks::{distance, moved};
use crate::camera::{shaken, view};
use crate::drawing::{Ranking, backdrop_around};
use crate::interface::{Area, Showing, is_dim, overlay_around};
use crate::keys::window_half;
use crate::particles::Spot;
use crate::sprite::sheet_of;
use crate::tween::tint;
use crate::{
    Align, Blocks, Cells, Color, Dot, Form, Mark, Outline, Overlay, Particles, Piece, Place,
    Points, Ribbon, Sprite, Text, Tiles, Vertical, pieces,
};

/// Everything there is to draw, from the bottom to the top. It holds no more
/// than the world does, so any program can draw it.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    /// The middle of the view.
    pub center: Vec2,
    /// How much of the world fits on the screen from top to bottom.
    pub height: Fx,
    pub background: Color,
    /// How strongly what glows shines on what is around it, from 0 to 1.
    pub bloom: Fx,
    /// Whether the player turned [`Settings::smooth_edges`](crate::Settings) off.
    pub hard_edges: bool,
    pub items: Vec<Item>,
    /// On top of everything, but only for the person who makes the game.
    pub marks: Vec<Mark>,
}

/// One shape, sprite, map or text.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub object: EntityId,
    pub center: Vec2,
    pub angle: Angle,
    /// Half the width and height. For a text, `y` is half the height of a capital letter,
    /// and `x` is half of how wide a line can be, or 0. For a map, it is half of a tile,
    /// and the center is the corner where its cells begin.
    pub half: Vec2,
    pub color: Color,
    /// How much of it is added to what is behind it, from 0 to 1.
    pub glow: Fx,
    pub look: Look,
    /// Nothing of it shows outside of this, because it is in a list that scrolls.
    pub area: Option<Area>,
    /// After how many units it is there again, to the sides and up or down. With 0 it is only
    /// there once.
    pub repeat: Vec2,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Look {
    Shape {
        form: Form,
        /// Where a form with straight sides has its corners, in halves of the width and
        /// height. A box has none here, and neither has something round.
        corners: Vec<Vec2>,
        corner: Fx,
        border: Fx,
        border_color: Color,
    },
    Sprite(Frame),
    /// Every tile is a frame of the picture. The number of the frame means nothing. Some tiles
    /// are shown as others for now, because they move.
    Tiles(Frame, Cells, Vec<Swap>),
    Text(Writing),
    /// All particles of an object. The center and the size of the item mean nothing.
    Particles(Swarm),
    /// The angle and the size of the item mean nothing.
    Ribbon(Ribbon),
}

/// Tiles that move show another frame of the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Swap {
    /// The first and the last number of these tiles.
    pub first: i32,
    pub last: i32,
    /// How much higher the number of the frame is that each of them shows.
    pub by: i32,
}

/// What all particles of an object have in common, and where each of them is.
#[derive(Clone, PartialEq, Debug)]
pub struct Swarm {
    /// The first frame of their picture. Its number is counted up over their life.
    pub frame: Option<Frame>,
    /// As in [`Look::Shape`].
    pub form: Form,
    pub corners: Vec<Vec2>,
    /// How much of the way from the edge to the middle fades out, from 0 to 1.
    pub soft: Fx,
    /// The oldest one first.
    pub dots: Vec<Dot>,
}

/// What a text says, and how it looks.
#[derive(Clone, PartialEq, Debug)]
pub struct Writing {
    /// With the marks that [`pieces`] finds.
    pub text: String,
    /// A file in the folder `fonts`, or as in [`FontFile`](crate::FontFile).
    pub font: String,
    /// The place of the item is at this part of the text.
    pub align: Align,
    pub vertical: Vertical,
    pub outline: Fx,
    pub outline_color: Color,
    pub shadow: Vec2,
    pub shadow_color: Color,
    /// How many letters have appeared. Nothing if all are there.
    pub shown: Option<u32>,
    /// The pictures between the letters, in their order.
    pub pictures: Vec<Frame>,
}

/// One frame of a picture.
#[derive(Clone, PartialEq, Debug)]
pub struct Frame {
    /// A file in the folder `pictures`.
    pub picture: String,
    pub columns: i32,
    pub rows: i32,
    /// Counted from 0, from left to right and then from top to bottom.
    pub number: i32,
    /// Shown as in a mirror.
    pub flip: bool,
    pub smooth: bool,
    /// How many pixels at each side are not stretched, and how wide they are in the world. See
    /// [`Sheet::edge`](crate::Sheet::edge).
    pub edge: i32,
    pub edge_size: Fx,
}

impl Item {
    /// Moves all of it.
    fn go(&mut self, way: Vec2) {
        self.center = moved(self.center, way);
        match &mut self.look {
            Look::Particles(swarm) => {
                swarm.dots.iter_mut().for_each(|dot| dot.center = moved(dot.center, way));
            }
            Look::Ribbon(ribbon) => {
                ribbon.bends.iter_mut().for_each(|bend| bend.at = moved(bend.at, way));
            }
            Look::Shape { .. } | Look::Sprite(_) | Look::Tiles(..) | Look::Text(_) => {}
        }
    }

    /// Changes every color of it.
    fn recolor(&mut self, change: impl Fn(&mut Color)) {
        change(&mut self.color);
        match &mut self.look {
            Look::Shape { border_color, .. } => change(border_color),
            Look::Particles(swarm) => swarm.dots.iter_mut().for_each(|dot| change(&mut dot.color)),
            Look::Ribbon(ribbon) => change(&mut ribbon.end_color),
            // The outline and the shadow of a text are drawn as clear as its letters.
            Look::Sprite(_) | Look::Tiles(..) | Look::Text(_) => {}
        }
    }

    fn dim(&mut self) {
        self.recolor(Color::dim);
        if let Look::Text(writing) = &mut self.look {
            writing.outline_color.dim();
            writing.shadow_color.dim();
        }
    }
}

impl Frame {
    fn new(sprite: &Sprite, blocks: &Blocks, is_mirrored: bool) -> Frame {
        let sheet = sheet_of(blocks.sheets, &sprite.picture);
        let smooth = sheet.and_then(|sheet| sheet.smooth);
        Frame {
            picture: sprite.picture.0.clone(),
            columns: sheet.map_or(1, |sheet| sheet.columns),
            rows: sheet.map_or(1, |sheet| sheet.rows),
            number: sprite.frame,
            flip: sprite.flip != is_mirrored,
            smooth: smooth.unwrap_or(blocks.game.smooth_pictures),
            edge: sheet.map_or(0, |sheet| sheet.edge),
            edge_size: sheet.map_or(Fx::ZERO, |sheet| sheet.edge_size),
        }
    }

    fn of_mark(picture: &str, number: i32, blocks: &Blocks) -> Frame {
        let sprite = Sprite { picture: picture.into(), frame: number, ..Sprite::default() };
        Frame::new(&sprite, blocks, false)
    }

    fn of_tiles(tiles: &Tiles, blocks: &Blocks) -> Frame {
        let sprite = Sprite { picture: tiles.picture.clone(), ..Sprite::default() };
        Frame::new(&sprite, blocks, false)
    }
}

impl Swarm {
    /// That of an object which is there, also of what is outside of the view.
    pub fn of(blocks: &Blocks, id: EntityId) -> Option<Swarm> {
        let (spot, around) = Spot::of(id, blocks.objects, blocks.place, blocks.overlay);
        Some(Swarm::new(blocks.particles.get(id)?, (&spot, &around), None, blocks))
    }

    /// `at` is where the object is, and the place of the menu that it belongs to. It has no
    /// dots if none of them can be in `sight`.
    fn new(
        particles: &Particles,
        at: (&Spot, &Place),
        sight: Option<&Area>,
        blocks: &Blocks,
    ) -> Swarm {
        let one = Vec2::new(Fx::ONE, Fx::ONE);
        let frame = (!particles.picture.0.is_empty()).then(|| {
            let sprite = Sprite { picture: particles.picture.clone(), ..Sprite::default() };
            Frame::new(&sprite, blocks, false)
        });
        let corners = particles.form.outline(one, &Points::default(), one).corners;
        let soft = particles.soft.clamp(Fx::ZERO, Fx::ONE);
        let is_seen = sight.is_none_or(|sight| particles.can_reach(at.0, sight));
        let mut dots = if is_seen { particles.dots(at.0, at.1) } else { Vec::new() };
        if blocks.settings.particles < Fx::ONE {
            dots.retain(|dot| is_among(dot.number, blocks.settings.particles));
        }
        Swarm { frame, form: particles.form, corners, soft, dots }
    }
}

/// Whether the particle with this number is still drawn if only a `part` of all is. It is the
/// same one in every tick, and the ones that are left are spread evenly.
fn is_among(number: u32, part: Fx) -> bool {
    // The golden ratio puts every number as far as possible from those before it.
    let place = number.wrapping_mul(0x9E37_79B9) >> 16;
    i64::from(place) < i64::from(part.raw())
}

impl Writing {
    fn new(text: &Text, place: &Place, blocks: &Blocks) -> Writing {
        let picture = |piece: &Piece| match piece {
            Piece::Picture(name, number) => Some(Frame::of_mark(name, *number, blocks)),
            _ => None,
        };
        let scale = line_scale(place);
        Writing {
            text: text.text.clone(),
            font: text.font.0.clone(),
            align: text.align,
            vertical: text.vertical,
            outline: text.outline.saturating_mul(scale),
            outline_color: text.outline_color,
            shadow: Vec2::new(
                text.shadow.x.saturating_mul(scale),
                text.shadow.y.saturating_mul(scale),
            ),
            shadow_color: text.shadow_color,
            shown: (!text.is_over()).then(|| text.letters_shown()),
            pictures: pieces(&text.text).iter().filter_map(picture).collect(),
        }
    }
}

/// How much wider lines get. They follow the smaller side, so that they have the same
/// width everywhere.
pub(crate) fn line_scale(place: &Place) -> Fx {
    length(place.scale.x).min(length(place.scale.y))
}

impl Picture {
    pub fn new(blocks: &Blocks) -> Picture {
        Picture::with_sight(blocks, None)
    }

    /// What a window of this shape can show. See [`Project::picture_in`](crate::Project::picture_in).
    pub fn in_window(blocks: &Blocks, window: u16) -> Picture {
        Picture::with_sight(blocks, Some(sight(blocks, window)))
    }

    /// Particles that cannot be in `sight` are left out.
    fn with_sight(blocks: &Blocks, sight: Option<Area>) -> Picture {
        let (center, camera) = view(blocks);
        let place_of = |id| blocks.objects.place(blocks.place, id);
        let ranking = Ranking::of(blocks);
        let mut items: Vec<(i32, Item)> = Vec::new();
        for (id, shape) in blocks.shape.iter() {
            let place = place_of(id);
            let scale = line_scale(&place);
            let Outline { middle, size, corners } =
                shape.form.outline(shape.size, &shape.points, place.scale);
            let look = Look::Shape {
                form: shape.form,
                corners,
                corner: shape.corner.saturating_mul(scale),
                border: shape.border.saturating_mul(scale),
                border_color: shape.border_color,
            };
            let center = place.point(middle);
            let item = Item { glow: shape.glow, ..item(id, &place, size, shape.color, look) };
            items.push((shape.order, Item { center, ..item }));
        }
        for (id, sprite) in blocks.sprite.iter() {
            let place = place_of(id);
            let mut frame = Frame::new(sprite, blocks, place.scale.x < Fx::ZERO);
            frame.edge_size = frame.edge_size.saturating_mul(line_scale(&place));
            let look = Look::Sprite(frame);
            let item = item(id, &place, sprite.size, sprite.color, look);
            items.push((sprite.order, Item { glow: sprite.glow, ..item }));
        }
        for (id, tiles) in blocks.tiles.iter().filter(|(_, tiles)| !tiles.cells.is_empty()) {
            let sheet = sheet_of(blocks.sheets, &tiles.picture);
            let swaps = sheet.map_or_else(Vec::new, |sheet| sheet.swaps(tiles.age));
            let look = Look::Tiles(Frame::of_tiles(tiles, blocks), tiles.cells.clone(), swaps);
            let (place, size) = tiles.grid(&place_of(id));
            items.push((tiles.order, item(id, &place, size, tiles.color, look)));
        }
        for (id, text) in blocks.text.iter() {
            let place = place_of(id);
            let size = Vec2::new(text.width, text.size);
            let look = Look::Text(Writing::new(text, &place, blocks));
            let item = item(id, &place, size, text.color, look);
            items.push((text.order, Item { glow: text.glow, ..item }));
        }
        let own = blocks.particles.iter().map(|(id, particles)| {
            (id, particles, Spot::of(id, blocks.objects, blocks.place, blocks.overlay))
        });
        let nowhere = || (Spot::nowhere(), Place::default());
        let loose = blocks.loose.iter().map(|(id, particles)| (id, particles, nowhere()));
        for (id, particles, (spot, around)) in own.chain(loose) {
            let swarm = Swarm::new(particles, (&spot, &around), sight.as_ref(), blocks);
            let place = place_of(id);
            let item = item(id, &place, Vec2::ZERO, Color::WHITE, Look::Particles(swarm));
            items.push((particles.order, Item { glow: particles.glow, ..item }));
        }
        for (id, line) in blocks.line.iter() {
            let Some(bends) = line.bends(id, blocks) else { continue };
            let ribbon = Ribbon { bends, end_color: line.color, is_trail: false };
            let item = item(id, &place_of(id), Vec2::ZERO, line.color, Look::Ribbon(ribbon));
            items.push((line.order, Item { glow: line.glow, ..item }));
        }
        let own = blocks.trail.iter().map(|(id, trail)| {
            (id, trail, Spot::of(id, blocks.objects, blocks.place, blocks.overlay).1)
        });
        let loose = blocks.loose.trails.iter();
        let loose = loose.filter_map(|trail| Some((trail.owner()?, trail, Place::default())));
        for (id, trail, around) in own.chain(loose).filter(|(_, trail, _)| !trail.is_gone()) {
            let look = Look::Ribbon(trail.ribbon(&around));
            let item = item(id, &Place::default(), Vec2::ZERO, trail.color, look);
            items.push((trail.order, Item { glow: trail.glow, ..item }));
        }
        for (_, item) in &mut items {
            if let Some(moved) = backdrop_around(blocks, item.object, center) {
                item.go(moved.way);
                item.repeat = moved.repeat;
            }
        }
        if blocks.tween.iter().next().is_some() {
            for (_, item) in &mut items {
                let object = item.object;
                item.recolor(|color| tint(blocks.tween, blocks.objects, object, color));
            }
        }
        let showing = Showing::of(blocks);
        if showing.is_needed() {
            items.retain(|(_, item)| !showing.is_hidden(item.object));
            items.iter_mut().for_each(|(_, item)| item.area = showing.area(item.object));
        }
        if blocks.overlay.iter().next().is_some() {
            for (_, item) in items.iter_mut().filter(|(_, item)| is_dim(blocks, item.object)) {
                item.dim();
            }
        }
        let height = |object| overlay_around(blocks, object).map(Overlay::height_on_screen);
        if blocks.overlay.iter().next().is_some() || blocks.drawing.iter().next().is_some() {
            items.sort_by_cached_key(|(order, item)| {
                ranking.rank(item.object, *order).in_overlay(height(item.object))
            });
        } else {
            // Objects with the same order keep the order of their ids.
            items.sort_by_key(|(order, item)| (*order, item.object));
        }
        let mut items: Vec<Item> = items.into_iter().map(|(_, item)| item).collect();
        let shaken = shaken(blocks, &camera);
        if shaken != Vec2::ZERO {
            // What the camera takes along has a fixed place on the screen.
            for item in items.iter_mut().filter(|item| is_in_camera(blocks, item.object)) {
                let is_left = match item.look {
                    Look::Particles(_) => stays_in_world(blocks, item.object),
                    Look::Ribbon(Ribbon { is_trail: true, .. }) => {
                        overlay_around(blocks, item.object).is_none()
                    }
                    _ => false,
                };
                if !is_left {
                    item.go(shaken);
                }
                item.area = item.area.map(|Area { from, to }| Area {
                    from: moved(from, shaken),
                    to: moved(to, shaken),
                });
            }
        }
        Picture {
            center: moved(center, shaken),
            height: camera.height,
            background: camera.background,
            bloom: camera.bloom.saturating_mul(blocks.settings.bloom.max(Fx::ZERO)),
            hard_edges: !blocks.settings.smooth_edges,
            items,
            marks: blocks.debug.marks().to_vec(),
        }
    }
}

/// The part of the world that a window of this shape can show. It is twice as wide and high as
/// the view, because the window can change before the next picture.
fn sight(blocks: &Blocks, window: u16) -> Area {
    let (center, camera) = view(blocks);
    let half = |part: Fx| part.saturating_mul(camera.height).saturating_add(camera.shaking);
    let window = window_half(window);
    let half = Vec2::new(half(window.x), half(window.y));
    Area { from: distance(half, center), to: moved(center, half) }
}

/// Whether the particles of an object that goes along with the camera stay behind in the
/// world, such as rain.
fn stays_in_world(blocks: &Blocks, object: EntityId) -> bool {
    let is_left = blocks.particles.get(object).is_none_or(|particles| !particles.follows);
    is_left && overlay_around(blocks, object).is_none()
}

fn is_in_camera(blocks: &Blocks, object: EntityId) -> bool {
    let camera = blocks.camera.iter().next().map(|(id, _)| id);
    overlay_around(blocks, object).is_some()
        || Some(object) == camera
        || blocks.objects.parents(object).any(|outer| Some(outer) == camera)
}

/// An item that is `size` large before the scale of its place.
fn item(object: EntityId, place: &Place, size: Vec2, color: Color, look: Look) -> Item {
    let half = |size: Fx, scale: Fx| length(size.saturating_mul(scale)) * Fx::ratio(1, 2);
    let half = Vec2::new(half(size.x, place.scale.x), half(size.y, place.scale.y));
    let (center, angle, glow) = (place.position, place.angle, Fx::ZERO);
    Item { object, center, angle, half, color, glow, look, area: None, repeat: Vec2::ZERO }
}

/// Without the sign. Unlike [`Fx::abs`], it works for every number, also for
/// [`Fx::MIN`].
pub(crate) fn length(value: Fx) -> Fx {
    value.max(-Fx::MAX).abs()
}
