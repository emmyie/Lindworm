use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::blocks::moved;
use crate::camera::{shaken, view};
use crate::interface::{Area, Showing, is_dim, overlay_around};
use crate::sprite::sheet_of;
use crate::{
    Align, Blocks, Cells, Color, Form, Mark, Outline, Overlay, Piece, Place, Sprite, Text, Tiles,
    Vertical, pieces,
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
    pub look: Look,
    /// Nothing of it shows outside of this, because it is in a list that scrolls.
    pub area: Option<Area>,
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
    /// Every tile is a frame of the picture. The number of the frame means nothing.
    Tiles(Frame, Cells),
    Text(Writing),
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
    fn dim(&mut self) {
        self.color.dim();
        match &mut self.look {
            Look::Shape { border_color, .. } => border_color.dim(),
            Look::Text(writing) => {
                writing.outline_color.dim();
                writing.shadow_color.dim();
            }
            Look::Sprite(_) | Look::Tiles(..) => {}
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
fn line_scale(place: &Place) -> Fx {
    length(place.scale.x).min(length(place.scale.y))
}

impl Picture {
    pub fn new(blocks: &Blocks) -> Picture {
        let (center, camera) = view(blocks);
        let place_of = |id| blocks.objects.place(blocks.place, id);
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
            let item = item(id, &place, size, shape.color, look);
            items.push((shape.order, Item { center, ..item }));
        }
        for (id, sprite) in blocks.sprite.iter() {
            let place = place_of(id);
            let mut frame = Frame::new(sprite, blocks, place.scale.x < Fx::ZERO);
            frame.edge_size = frame.edge_size.saturating_mul(line_scale(&place));
            let look = Look::Sprite(frame);
            items.push((sprite.order, item(id, &place, sprite.size, sprite.color, look)));
        }
        for (id, tiles) in blocks.tiles.iter().filter(|(_, tiles)| !tiles.cells.is_empty()) {
            let look = Look::Tiles(Frame::of_tiles(tiles, blocks), tiles.cells.clone());
            let (place, size) = tiles.grid(&place_of(id));
            items.push((tiles.order, item(id, &place, size, tiles.color, look)));
        }
        for (id, text) in blocks.text.iter() {
            let place = place_of(id);
            let size = Vec2::new(text.width, text.size);
            let look = Look::Text(Writing::new(text, &place, blocks));
            items.push((text.order, item(id, &place, size, text.color, look)));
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
            // Overlays lie over the world, and one with all of it over the other.
            let height = |object| overlay_around(blocks, object).map(Overlay::height_on_screen);
            items.sort_by_cached_key(|(order, item)| (height(item.object), *order, item.object));
        } else {
            // Objects with the same order keep the order of their ids.
            items.sort_by_key(|(order, item)| (*order, item.object));
        }
        let mut items: Vec<Item> = items.into_iter().map(|(_, item)| item).collect();
        let shaken = shaken(blocks, &camera);
        if shaken != Vec2::ZERO {
            // What the camera takes along has a fixed place on the screen.
            for item in items.iter_mut().filter(|item| is_in_camera(blocks, item.object)) {
                item.center = moved(item.center, shaken);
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
            hard_edges: !blocks.settings.smooth_edges,
            items,
            marks: blocks.debug.marks().to_vec(),
        }
    }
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
    Item { object, center: place.position, angle: place.angle, half, color, look, area: None }
}

/// Without the sign. Unlike [`Fx::abs`], it works for every number, also for
/// [`Fx::MIN`].
pub(crate) fn length(value: Fx) -> Fx {
    value.max(-Fx::MAX).abs()
}
