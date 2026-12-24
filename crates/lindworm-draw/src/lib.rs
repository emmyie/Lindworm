//! What to draw, as plain data. Nothing here knows about graphics cards.

mod atlas;
mod canvas;
mod color;
mod pixel_font;
mod shape;

pub use atlas::{Atlas, Spot};
pub use canvas::Canvas;
pub use color::Color;
pub use shape::Shape;
