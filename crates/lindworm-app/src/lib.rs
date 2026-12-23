//! Shows a game in a window or browser: timing, input and simple shapes.
//!
//! This side may use floats and clocks. It reads the game state and never
//! changes it, except by passing inputs to the rules.

mod app;
mod canvas;
mod controls;
mod font;
#[cfg(not(target_family = "wasm"))]
mod offscreen;
mod renderer;

pub use app::{View, run};
pub use canvas::{Canvas, Color};
pub use controls::Controls;
#[cfg(not(target_family = "wasm"))]
pub use offscreen::{Picture, render_picture};
pub use winit::event::MouseButton;
pub use winit::keyboard::KeyCode;

use lindworm_sim::{Fx, Vec2};

pub fn to_f32(value: Fx) -> f32 {
    value.raw() as f32 / 65_536.0
}

pub fn to_point(value: Vec2) -> [f32; 2] {
    [to_f32(value.x), to_f32(value.y)]
}

/// The point `blend` of the way from `from` to `to`.
pub fn mix(from: [f32; 2], to: [f32; 2], blend: f32) -> [f32; 2] {
    [from[0] + (to[0] - from[0]) * blend, from[1] + (to[1] - from[1]) * blend]
}
