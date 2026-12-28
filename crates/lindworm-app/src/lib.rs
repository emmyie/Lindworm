//! Opens a window or fills a browser page, collects input, draws shapes and plays
//! sounds.
//! Nothing here knows about games.

mod bloom;
#[cfg(target_family = "wasm")]
mod browser;
mod controls;
mod cores;
#[cfg(target_os = "linux")]
mod drops;
mod fitting;
mod gamepads;
mod language;
mod pace;
mod quality;
mod renderer;
mod rest;
pub mod sound;
mod stopwatch;
pub mod storage;
mod stretch;
mod tiles;
#[cfg(not(target_family = "wasm"))]
mod waiting;
mod window;

#[cfg(target_family = "wasm")]
pub use browser::{page_bytes, show_panics};
pub use controls::Controls;
pub use gamepads::{Gamepad, PadButton};
pub use language::languages;
pub use quality::{FrameTimes, Quality};
pub use window::{Icon, Layer, Program, Screen, WindowSize, open_window};
pub use winit::event::MouseButton;
pub use winit::keyboard::KeyCode;
pub use winit::window::CursorIcon;
