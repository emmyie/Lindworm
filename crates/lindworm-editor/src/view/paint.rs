//! Finds and marks things in what a game shows.

use lindworm_draw::{Canvas, Color, Shape};
use lindworm_link::{Drawn, DrawnLook, Scenery};
use lindworm_player::text_middle;

use crate::stage::Bounds;

/// The box of something in a scenery.
pub fn bounds(item: &Drawn) -> Bounds {
    let (mut center, mut half) = (item.center, item.half);
    if let DrawnLook::Text(words, anchor) = &item.look {
        half[0] = Canvas::text_width(half[1] * 2.0, words) / 2.0;
        center = text_middle(item, words, *anchor);
    }
    Bounds { center, angle: item.angle, half }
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

/// The topmost thing at a point in the world.
pub fn item_at(scenery: &Scenery, at: [f32; 2], margin: f32) -> Option<&Drawn> {
    scenery.items.iter().rev().find(|item| bounds(item).contains(at, margin))
}
