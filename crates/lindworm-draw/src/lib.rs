//! What to draw, as plain data. Nothing here knows about graphics cards, so a
//! game can send its picture to another program.

mod atlas;
mod canvas;
mod color;
mod pixel_font;
mod shape;

pub use atlas::{Atlas, Spot};
pub use canvas::Canvas;
pub use color::Color;
pub use shape::Shape;

use lindworm_sim::{Angle, Fx, Vec2};

pub fn to_f32(value: Fx) -> f32 {
    value.raw() as f32 / 65_536.0
}

/// The closest value that rules can use. Only for editing: rules never see a
/// float.
pub fn from_f32(value: f32) -> Fx {
    Fx::from_raw((value * 65_536.0).round() as i32)
}

pub fn to_point(value: Vec2) -> [f32; 2] {
    [to_f32(value.x), to_f32(value.y)]
}

pub fn from_point(value: [f32; 2]) -> Vec2 {
    Vec2::new(from_f32(value[0]), from_f32(value[1]))
}

/// Radians, counterclockwise.
pub fn to_radians(angle: Angle) -> f32 {
    f32::from(angle.raw()) / 65_536.0 * std::f32::consts::TAU
}
