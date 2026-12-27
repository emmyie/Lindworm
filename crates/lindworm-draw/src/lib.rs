//! What to draw, as plain data. Nothing here knows about graphics cards.

mod atlas;
mod canvas;
mod color;
pub mod pixel_font;
mod shape;
mod textures;

pub use atlas::{Atlas, Spot, halved};
pub use canvas::{Bend, Canvas};
pub use color::Color;
pub use shape::{Reads, SIGN_REACH, Shape};
pub use textures::{OWN_TEXTURE, OwnPicture, PictureTextures};
