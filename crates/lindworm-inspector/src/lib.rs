//! A development tool that plays a game or a recording, and can stop, step,
//! rewind, show every value, and take over from any past tick.
//!
//! Each game has its own small program that calls [`run`], such as
//! `games/arena-inspector`. Games themselves never depend on this crate.

mod describe;
mod inspector;
mod ui;

use std::fmt::Debug;

use lindworm_app::{Color, View, open_window};
use lindworm_run::Replay;

use inspector::Inspector;

/// What the inspector needs to know about a game, besides how to play it.
pub trait Inspect: 'static {
    type View: View<Game: Debug> + Default;

    /// Everything that can be clicked. Later things are on top.
    fn things(game: &GameOf<Self>) -> Vec<Thing<'_>>;

    /// What happened between two states that are one tick apart. The timeline
    /// shows a mark for each.
    fn events(before: &GameOf<Self>, after: &GameOf<Self>) -> Vec<Event>;
}

/// The game that an inspector is for.
pub type GameOf<I> = <<I as Inspect>::View as View>::Game;

/// Something in the world that can be clicked.
pub struct Thing<'a> {
    /// Must stay the same from tick to tick.
    pub name: String,
    pub position: [f32; 2],
    pub radius: f32,
    /// The values to show for it.
    pub state: &'a dyn Debug,
}

/// Something worth finding again on the timeline.
pub struct Event {
    pub text: String,
    pub color: Color,
}

/// Opens the inspector with a recording, or with a new game if there is none.
///
/// # Errors
///
/// If the recording cannot be used, or if the window cannot be opened.
pub fn run<I: Inspect>(recording: Option<&str>) -> Result<(), String> {
    let inspector = match recording {
        None => Inspector::<I>::new_game(),
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|error| format!("cannot read {path}: {error}"))?;
            let replay = Replay::parse(&text).map_err(|error| format!("{path}: {error}"))?;
            Inspector::<I>::open(&replay, path)?
        }
    };
    open_window(inspector)
}
