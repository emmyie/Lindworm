//! What plugins of the editor are made with. It is the one crate that they need.
//!
//! A plugin is a type with the trait [`Plugin`]. It is compiled into the editor, and can
//! add [`Action`]s to the menus and show a panel at the right side of the window. The
//! theme editor in `plugins/theme-editor` is one, and a good start for your own.
//!
//! ```
//! use lindworm_plugin::{Action, Host, Menu, Plugin, Rect, Style, Ui};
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
//!     fn show_panel(&mut self, ui: &mut Ui, mut area: Rect, _host: &mut Host) {
//!         let text = format!("Said hello {} times.", self.greetings);
//!         ui.paragraph(&mut area, &text, Style::Body, ui.theme.text);
//!     }
//! }
//! ```

pub use lindworm_draw::Color;
pub use lindworm_ui::*;

/// A part of the editor that somebody else can write.
///
/// If one of its functions panics, the editor switches the plugin off and goes on.
pub trait Plugin {
    /// A short name that no other plugin has. The editor also remembers the keys of its
    /// actions with it, so it should stay the same.
    fn name(&self) -> &'static str;

    /// One sentence for the list of plugins.
    fn about(&self) -> &'static str;

    /// What it adds to the menus, the search and the list of keys.
    fn actions(&self) -> &'static [Action] {
        &[]
    }

    /// Does one of its [`actions`](Plugin::actions), given by its place in that list.
    fn perform(&mut self, action: usize, host: &mut Host) {
        let _ = (action, host);
    }

    /// Draws its panel. The editor calls this in every frame while
    /// [`Host::shows_panel`] is set, and only then.
    fn show_panel(&mut self, ui: &mut Ui, area: Rect, host: &mut Host) {
        let _ = (ui, area, host);
    }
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
    pub fn new(themes: &'a mut dyn Themes, shows_panel: bool) -> Host<'a> {
        Host { themes, shows_panel, message: None }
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
    /// If the text is not a theme. The old one then stays.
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
