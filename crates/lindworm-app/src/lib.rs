//! Opens a window or fills a browser page, collects input, and draws shapes.
//! Nothing here knows about games.

mod controls;
mod renderer;
mod window;

pub use controls::Controls;
pub use window::{Layer, Program, Screen, open_window};
pub use winit::event::MouseButton;
pub use winit::keyboard::KeyCode;
pub use winit::window::CursorIcon;
