//! What plugins of the editor are made with. It is the one crate that they need.
//!
//! A plugin is a type with the trait [`Plugin`]. It is compiled into the editor, and can
//! add [`Action`]s to the menus, show a panel at the right side of the window, notice
//! [`Event`]s, and have [`Setting`]s. The theme editor in `plugins/theme-editor` is one, and
//! a good start for your own.
//!
//! ```
//! use lindworm_plugin::{Action, Event, Host, Menu, Plugin, Rect, Style, Ui};
//!
//! /// The editor calls the function with this name in every plugin of yours.
//! pub fn plugin() -> Box<dyn Plugin> {
//!     Box::new(Greeter::default())
//! }
//!
//! #[derive(Default)]
//! struct Greeter {
//!     greetings: u32,
//! }
//!
//! impl Plugin for Greeter {
//!     fn name(&self) -> &'static str {
//!         "Greeter"
//!     }
//!
//!     fn about(&self) -> &'static str {
//!         "Says hello."
//!     }
//!
//!     fn actions(&self) -> &'static [Action] {
//!         const { &[Action::new("Say hello", Menu::Help)] }
//!     }
//!
//!     fn perform(&mut self, _action: usize, host: &mut Host) {
//!         self.greetings += 1;
//!         host.say("Hello!");
//!         host.shows_panel = true;
//!     }
//!
//!     fn on(&mut self, event: &Event, host: &mut Host) {
//!         if *event == Event::Opened {
//!             host.say("Hello again!");
//!         }
//!     }
//!
//!     fn show_panel(&mut self, ui: &mut Ui, mut area: Rect, _host: &mut Host) {
//!         let text = format!("Said hello {} times.", self.greetings);
//!         ui.paragraph(&mut area, &text, Style::Body, ui.theme.text);
//!     }
//! }
//! ```

mod values;

use std::path::Path;

pub use lindworm_draw::Color;
pub use lindworm_ui::*;
pub use values::{Kind, Setting, Values};

/// The examples in the manual are tested too.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/manual/plugins.md")]
struct Manual;

/// A part of the editor that somebody else can write.
///
/// If one of its functions panics, the editor switches the plugin off and goes on. It asks
/// for the name, the actions and all else that does not change only once, when it starts.
pub trait Plugin {
    /// A short name that no other plugin has. The editor also remembers the keys of its
    /// actions and its settings with it, so it should stay the same.
    fn name(&self) -> &'static str;

    /// One sentence for the list of plugins.
    fn about(&self) -> &'static str;

    /// What it adds to the menus, the search and the list of keys.
    fn actions(&self) -> &'static [Action] {
        &[]
    }

    /// What the user can choose for it. The values are in [`Host::settings`].
    fn settings(&self) -> &'static [Setting] {
        &[]
    }

    /// Does one of its [`actions`](Plugin::actions), given by its place in that list.
    fn perform(&mut self, action: usize, host: &mut Host) {
        let _ = (action, host);
    }

    /// Notices that something happened. Only plugins that are on are told.
    fn on(&mut self, event: &Event, host: &mut Host) {
        let _ = (event, host);
    }

    /// Draws its panel. The editor calls this in every frame while
    /// [`Host::shows_panel`] is set, and only then.
    fn show_panel(&mut self, ui: &mut Ui, area: Rect, host: &mut Host) {
        let _ = (ui, area, host);
    }
}

/// Something that happened in the editor. There may be more of them in later versions.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Event {
    /// A project was opened. Its folder is [`Host::project`].
    Opened,
    /// The project is about to be closed, maybe together with the editor.
    Closing,
    /// All scenes and all code are saved now.
    Saved,
    /// The code of the game was built.
    Built,
    /// The code has a mistake. This is what the compiler says about the first one.
    BuildFailed(String),
    /// The game runs in the editor now.
    Started,
    /// It does not run any more.
    Stopped,
}

/// Where the editor lists an [`Action`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    Project,
    Edit,
    Object,
    Code,
    View,
    Game,
    Help,
    /// The button with the palette.
    Themes,
    /// Only in the search.
    None,
}

/// Something that a plugin can do when the user asks for it.
#[derive(Clone, Copy, Debug)]
pub struct Action {
    /// What the menu says, such as `Edit the theme`.
    pub name: &'static str,
    pub icon: Option<Icon>,
    pub menu: Menu,
    /// The key that it has until the user chooses another one. If something else has the
    /// same key, that keeps it.
    pub shortcut: Option<Shortcut>,
}

impl Action {
    pub const fn new(name: &'static str, menu: Menu) -> Action {
        Action { name, icon: None, menu, shortcut: None }
    }

    pub const fn with_icon(self, icon: Icon) -> Action {
        Action { icon: Some(icon), ..self }
    }

    pub const fn with_shortcut(self, shortcut: Shortcut) -> Action {
        Action { shortcut: Some(shortcut), ..self }
    }
}

/// The editor, as far as a plugin can reach it.
pub struct Host<'a> {
    pub themes: &'a mut dyn Themes,
    /// What the user chose for this plugin. If the plugin changes something here, the
    /// editor remembers that too.
    pub settings: Values,
    /// The folder of the project that is open. The editor notices when files in it change.
    pub project: Option<&'a Path>,
    /// Whether the panel of this plugin is open. Set it to open or to close it. Only
    /// one plugin has its panel open at a time.
    pub shows_panel: bool,
    message: Option<Message>,
}

/// Something that the editor shows to the user for a moment.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    pub text: String,
    pub is_error: bool,
}

impl<'a> Host<'a> {
    /// The editor makes one for each call. In a test, a plugin can be given its own.
    pub fn new(themes: &'a mut dyn Themes, settings: Values) -> Host<'a> {
        Host { themes, settings, project: None, shows_panel: false, message: None }
    }

    /// Tells the user that something was done.
    pub fn say(&mut self, text: impl Into<String>) {
        self.message = Some(Message { text: text.into(), is_error: false });
    }

    /// Tells the user that something went wrong.
    pub fn complain(&mut self, text: impl Into<String>) {
        self.message = Some(Message { text: text.into(), is_error: true });
    }

    /// What the plugin said last.
    pub fn take_message(&mut self) -> Option<Message> {
        self.message.take()
    }
}

/// The themes of the editor.
///
/// Those that come with it cannot be changed. The others are files of the user, and a
/// change of one is seen in the whole window at once.
pub trait Themes {
    /// Those that come with the editor first.
    fn names(&self) -> &[String];

    /// The name of the one that is used.
    fn name(&self) -> &str;

    /// Whether the one that is used is a file of the user.
    fn is_own(&self) -> bool;

    /// The one that is used, as in its file. See [`Theme::parse`] for the format.
    fn text(&self) -> &str;

    /// Uses another one.
    ///
    /// # Errors
    ///
    /// If there is none with this name, or if it cannot be read.
    fn choose(&mut self, name: &str) -> Result<(), String>;

    /// Replaces the text of the one that is used. If it came with the editor, the change
    /// goes to a new theme of the user. While something is dragged, the file is only
    /// written at the end.
    ///
    /// # Errors
    ///
    /// If the text is not a theme, or if the file of the one that is used has a mistake,
    /// which this would write over. The old one then stays.
    fn change(&mut self, text: String) -> Result<(), String>;

    /// Makes a new theme of the user that looks like the one that is used, and uses it.
    ///
    /// # Errors
    ///
    /// If its file cannot be written.
    fn copy(&mut self) -> Result<(), String>;

    /// Gives the one that is used another name.
    ///
    /// # Errors
    ///
    /// If it came with the editor, or if the name is taken or cannot be the name of a
    /// file.
    fn rename(&mut self, name: &str) -> Result<(), String>;

    /// Puts the file of the one that is used into the trash, and uses the first theme.
    ///
    /// # Errors
    ///
    /// If it came with the editor, or if the system refuses.
    fn delete(&mut self) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    const MANUAL: &str = include_str!("../../../docs/manual/plugins.md");

    /// The whole examples are built as tests of the documentation. The pieces of the
    /// tutorial cannot be, so each has to be in the plugin that they lead to.
    #[test]
    fn the_steps_in_the_manual_lead_to_the_whole_plugin() {
        let (_, whole) = MANUAL.split_once("<details>").unwrap();
        let (whole, _) = whole.split_once("</details>").unwrap();
        let pieces: Vec<&str> = MANUAL.split("```rust,ignore\n").skip(1).collect();
        assert!(!pieces.is_empty());
        for piece in pieces {
            let (piece, _) = piece.split_once("```").unwrap();
            assert!(whole.contains(piece), "not in the whole plugin:\n{piece}");
        }
    }
}
