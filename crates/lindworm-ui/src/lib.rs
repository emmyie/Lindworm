//! The look and the controls of Lindworm's tools: themes, text, icons, buttons
//! and input fields.
//!
//! Everything is drawn anew every frame. A tool calls [`Ui::begin`], then a
//! function for each thing it shows, and at last [`Ui::end`]. A function both
//! draws and returns what the user did. What has to last longer than a frame,
//! such as the text in a field that is being edited, is kept by the [`Ui`]
//! under an [`Id`].

mod edit;
mod fonts;
mod icons;
mod input;
mod line;
mod rect;
mod rows;
mod shortcut;
mod theme;
mod ui;
mod widgets;

pub use edit::{Key, TextEdit};
pub use fonts::Style;
pub use icons::Icon;
pub use input::Input;
pub use line::Line;
pub use rect::Rect;
pub use shortcut::{Cap, Shortcut};
pub use theme::{THEMES, Theme};
pub use ui::{Id, Ui};
pub use widgets::{Button, Entry, NumberEdit, NumberField, ROW, Tab, TabClick};
