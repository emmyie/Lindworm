//! What to draw, as plain data. Nothing here knows about graphics cards.

mod atlas;
mod canvas;
mod color;
pub mod pixel_font;
mod shape;

pub use atlas::{Atlas, Spot, halved};
pub use canvas::{Bend, Canvas};
pub use color::Color;
pub use shape::{SIGN_REACH, Shape};
