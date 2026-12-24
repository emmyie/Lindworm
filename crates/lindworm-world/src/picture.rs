use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::{Blocks, Camera, Color, Form};

/// Everything there is to draw, from the bottom to the top. It holds no more
/// than the world does, so any program can draw it.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    /// The middle of the view.
    pub center: Vec2,
    /// How much of the world fits on the screen from top to bottom.
    pub height: Fx,
    pub background: Color,
    pub items: Vec<Item>,
}

/// One shape or text.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub object: EntityId,
    pub center: Vec2,
    pub angle: Angle,
    /// Half the width and height. For a text, `y` is half the height of a line.
    pub half: Vec2,
    pub color: Color,
    pub look: Look,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Look {
    Shape { form: Form, corner: Fx, border: Fx, border_color: Color },
    Text(String),
}

impl Picture {
    pub fn new(blocks: &Blocks) -> Picture {
        let (center, camera) = view(blocks);
        let mut items: Vec<(i32, Item)> = Vec::new();
        let half = Fx::ratio(1, 2);
        for (id, shape) in blocks.shape.iter() {
            let place = blocks.objects.place(blocks.place, id);
            // Lines follow the smaller side, so that they keep the same width.
            let scale = place.scale.x.abs().min(place.scale.y.abs());
            let item = Item {
                object: id,
                center: place.position,
                angle: place.angle,
                half: Vec2::new(
                    (shape.size.x * place.scale.x).abs() * half,
                    (shape.size.y * place.scale.y).abs() * half,
                ),
                color: shape.color,
                look: Look::Shape {
                    form: shape.form,
                    corner: shape.corner * scale,
                    border: shape.border * scale,
                    border_color: shape.border_color,
                },
            };
            items.push((shape.order, item));
        }
        for (id, text) in blocks.text.iter() {
            let place = blocks.objects.place(blocks.place, id);
            let height = (text.size * place.scale.y).abs() * half;
            let item = Item {
                object: id,
                center: place.position,
                angle: place.angle,
                half: Vec2::new(Fx::ZERO, height),
                color: text.color,
                look: Look::Text(text.text.clone()),
            };
            items.push((text.order, item));
        }
        // Objects with the same order keep the order of their ids.
        items.sort_by_key(|(order, item)| (*order, item.object));
        let items = items.into_iter().map(|(_, item)| item).collect();
        Picture { center, height: camera.height, background: camera.background, items }
    }
}

/// The middle of the view, and the camera. A world without a camera is seen by
/// a new one in the middle.
pub(crate) fn view(blocks: &Blocks) -> (Vec2, Camera) {
    match blocks.camera.iter().next() {
        Some((id, camera)) => (blocks.objects.place(blocks.place, id).position, camera.clone()),
        None => (Vec2::ZERO, Camera::default()),
    }
}
