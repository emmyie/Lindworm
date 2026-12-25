//! The window: either the start screen or an open project.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lindworm_app::{Controls, Layer, Program, Screen, WindowSize};
use lindworm_draw::Atlas;
use lindworm_plugin::{Message, Plugin, Themes};
use lindworm_ui::Ui;

use crate::actions::{Action, Request};
use crate::browse::Browse;
use crate::commands::Commands;
use crate::names;
use crate::plugins::Plugins;
use crate::project::Folder;
use crate::settings::{self, Settings};
use crate::themes::ThemeFiles;
use crate::view::{
    self, Around, GamePage, Outcome, Reach, SettingsWindow, StartRequest, StartScreen,
};
use crate::workspace::Workspace;

enum Place {
    Start(StartScreen),
    Project(Box<Workspace>),
}

pub struct Editor {
    ui: Ui,
    settings: Settings,
    /// The settings as they are in their file.
    saved: Settings,
    themes: ThemeFiles,
    plugins: Plugins,
    commands: Commands,
    settings_window: Option<SettingsWindow>,
    place: Place,
    /// The system's window for choosing a folder, and what the folder is for.
    browse: Option<(Browse<PathBuf>, BrowseFor)>,
    must_quit: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum BrowseFor {
    Project,
    /// The folder that new projects go into.
    NewProjects,
}

impl Editor {
    /// Opens a project. Without one, or if it cannot be opened, this shows the start
    /// screen.
    pub fn new(project: Option<&Path>, plugins: Vec<Box<dyn Plugin>>) -> Editor {
        let settings = Settings::load();
        let (themes, problem) = ThemeFiles::open(&settings.theme);
        let plugins = Plugins::new(plugins, &settings.plugins_off);
        let mut editor = Editor {
            ui: Ui::new(themes.theme().clone()),
            commands: Commands::new(&plugins.actions(), &settings.keys),
            saved: settings.clone(),
            settings,
            themes,
            plugins,
            settings_window: None,
            place: Place::Start(StartScreen::default()),
            browse: None,
            must_quit: false,
        };
        // Not every start has a terminal that could show why there is no project, so
        // the start screen says it. That is worth more than a problem with the theme.
        let refused = project.and_then(|project| editor.open(project).err());
        if let Some(problem) = refused.or(problem) {
            editor.complain(problem);
        }
        editor
    }

    fn open(&mut self, root: &Path) -> Result<(), String> {
        // Opening the project that is open already would find its own lock.
        if matches!(&self.place, Place::Project(open) if open.is_in(root)) {
            self.place = Place::Start(StartScreen::default());
        }
        let mut workspace = Workspace::open(root)?;
        workspace.sounds.loudness = self.settings.loudness;
        workspace.commands = self.commands.clone();
        self.settings.remember(workspace.folder.root());
        self.place = Place::Project(Box::new(workspace));
        self.save_settings();
        Ok(())
    }

    /// Writes the settings if something changed.
    fn save_settings(&mut self) {
        if self.settings == self.saved {
            return;
        }
        // Also if it goes wrong, to say so only once.
        self.saved = self.settings.clone();
        if let Err(problem) = self.settings.save() {
            self.complain(format!("Cannot save the settings: {problem}"));
        }
    }

    fn complain(&mut self, problem: String) {
        match &mut self.place {
            Place::Start(start) => start.problem = Some(problem),
            Place::Project(workspace) => workspace.complain(problem),
        }
    }

    fn start(&mut self, request: StartRequest) {
        let result = match request {
            StartRequest::Open(root) => self.open(&root),
            StartRequest::Create { root, name } => {
                Folder::create(&root, &name).and_then(|folder| self.open(folder.root()))
            }
            StartRequest::Browse => {
                self.browse(BrowseFor::Project);
                Ok(())
            }
            StartRequest::BrowseForNew => {
                self.browse(BrowseFor::NewProjects);
                Ok(())
            }
            StartRequest::GetRust => {
                crate::actions::open_with_system(Path::new("https://rustup.rs"))
            }
            StartRequest::Forget(root) => {
                self.settings.forget(&root);
                Ok(())
            }
            StartRequest::Settings => {
                self.open_settings();
                Ok(())
            }
        };
        if let Err(problem) = result {
            self.complain(problem);
        }
    }

    fn browse(&mut self, what: BrowseFor) {
        if self.browse.is_some() {
            return;
        }
        let (title, folder) = match (&self.place, what) {
            (Place::Start(start), BrowseFor::NewProjects) => {
                ("Folder for new projects", start.folder())
            }
            (Place::Project(workspace), _) => {
                let root = workspace.folder.root();
                ("Open project", root.parent().unwrap_or(root).to_owned())
            }
            (Place::Start(_), BrowseFor::Project) => {
                let last = self.settings.recent.first().and_then(|root| root.parent());
                ("Open project", last.map_or_else(settings::projects_folder, Path::to_owned))
            }
        };
        self.browse = Some((Browse::for_folder(title, &folder), what));
    }

    /// Goes on when the user has chosen a folder.
    fn look_at_browse(&mut self) {
        let Some((browse, what)) = &self.browse else { return };
        let Some(answer) = browse.answer() else { return };
        let what = *what;
        self.browse = None;
        let Some(folder) = answer else { return };
        match (&mut self.place, what) {
            (Place::Start(start), BrowseFor::NewProjects) => start.set_folder(&folder),
            (Place::Start(_), BrowseFor::Project) => self.start(StartRequest::Open(folder)),
            (Place::Project(workspace), _) => {
                if let Some(request) = workspace.leave(Request::Open(folder)) {
                    self.answer(request);
                }
            }
        }
    }

    fn answer(&mut self, request: Request) {
        match request {
            Request::Quit => self.must_quit = true,
            Request::CloseProject => self.place = Place::Start(StartScreen::default()),
            Request::Browse => self.browse(BrowseFor::Project),
            Request::Open(root) => {
                if let Err(problem) = self.open(&root) {
                    self.complain(problem);
                }
            }
            Request::Settings => self.open_settings(),
            Request::Plugin(plugin, action) => {
                let message = self.plugins.perform(plugin, action, &mut self.themes);
                self.show_message(message);
            }
        }
    }

    fn show_message(&mut self, message: Option<Message>) {
        match (message, &mut self.place) {
            (Some(message), Place::Project(workspace)) => workspace.show_message(message),
            (Some(message), Place::Start(_)) if message.is_error => self.complain(message.text),
            _ => {}
        }
    }

    fn open_settings(&mut self) {
        self.ui.finish_typing();
        self.settings_window = Some(SettingsWindow::default());
    }

    /// Shows the window with the settings, if it is open, over everything else.
    fn show_settings(&mut self, controls: &Controls) {
        let Some(window) = &mut self.settings_window else { return };
        let game = match &self.place {
            Place::Project(workspace) => Some(game_page(workspace)),
            Place::Start(_) => None,
        };
        let mut reach = Reach {
            settings: &mut self.settings,
            themes: &mut self.themes,
            plugins: &mut self.plugins,
            commands: &self.commands,
            game,
        };
        let outcome = window.show(&mut self.ui, controls, &mut reach);
        let changed = reach.game.and_then(|page| Some((page.step?, page.game)));
        if let (Some((step, game)), Place::Project(workspace)) = (changed, &mut self.place) {
            workspace.change_game(&step, game, self.ui.is_dragging_anything());
        }
        if outcome != Outcome::StaysOpen {
            self.settings_window = None;
        }
        if let Outcome::Plugin(plugin, action) = outcome {
            self.answer(Request::Plugin(plugin, action));
        }
    }

    /// Uses and saves what was changed in this frame, but not in the middle of a drag.
    fn keep_changes(&mut self) {
        if self.plugins.take_change() || self.settings.keys != self.saved.keys {
            self.commands = Commands::new(&self.plugins.actions(), &self.settings.keys);
            if let Place::Project(workspace) = &mut self.place {
                workspace.commands = self.commands.clone();
            }
        }
        if self.settings.theme != self.themes.name() {
            self.themes.name().clone_into(&mut self.settings.theme);
        }
        if !self.ui.is_dragging_anything() {
            self.save_settings();
            if let Err(problem) = self.themes.save() {
                self.complain(problem);
            }
        }
    }
}

fn game_page(workspace: &Workspace) -> GamePage<'_> {
    GamePage {
        game: workspace.document.all().game.clone(),
        step: None,
        pictures: &workspace.pictures,
        sheets: &workspace.document.all().sheets,
        damaged: workspace.damaged_files().game.as_deref(),
        first_title: names::title(&workspace.folder.package()),
    }
}

impl Program for Editor {
    fn title(&self) -> String {
        match &self.place {
            Place::Start(_) => "Lindworm".to_owned(),
            Place::Project(workspace) => format!("{} - Lindworm", workspace.folder.name()),
        }
    }

    fn window_size(&self) -> WindowSize {
        WindowSize::Normal([1440, 860])
    }

    fn frame(&mut self, controls: &mut Controls, screen: Screen, elapsed: Duration) -> Vec<Layer> {
        if let Err(problem) = self.themes.look() {
            self.complain(problem);
        }
        if self.ui.theme != *self.themes.theme() {
            self.ui.theme = self.themes.theme().clone();
        }
        self.look_at_browse();
        controls.takes_mouse = false;
        if let Place::Project(workspace) = &self.place {
            view::hold_mouse(workspace, &self.ui, controls);
        }
        let window = self.ui.begin(controls, screen, elapsed);
        let is_covered = self.settings_window.is_some();
        match &mut self.place {
            Place::Start(start) => {
                let shortcut = self.commands.shortcut(Action::Settings);
                let is_pressed = shortcut.is_some_and(|shortcut| {
                    shortcut.is_pressed(&self.ui.input, |code| controls.pressed(code))
                });
                if is_pressed && !is_covered {
                    self.open_settings();
                } else if let Some(request) = start.show(&mut self.ui, &self.settings, window) {
                    self.start(request);
                }
            }
            Place::Project(workspace) => {
                workspace.keys.read(controls);
                // Once for all the places of the window that show the game's letters.
                workspace.fonts.loaded.begin_frame();
                workspace.is_mouse_held = self.ui.input.held;
                workspace.update(elapsed, view::pad(workspace, &self.ui));
                workspace.view.dialogs.are_covered = is_covered;
                let mut around = Around {
                    themes: &mut self.themes,
                    plugins: &mut self.plugins,
                    recent: &self.settings.recent,
                };
                let request = view::show(workspace, &mut self.ui, controls, &mut around, window);
                self.settings.loudness = workspace.sounds.loudness;
                let is_wanted = std::mem::take(&mut workspace.view.wants_game_settings);
                if let Some(request) = request {
                    self.answer(request);
                }
                if is_wanted {
                    self.ui.finish_typing();
                    self.settings_window = Some(SettingsWindow::of_project());
                }
            }
        }
        self.show_settings(controls);
        if let Place::Project(workspace) = &mut self.place {
            workspace.sounds.loudness = self.settings.loudness;
        }
        self.keep_changes();
        controls.cursor = self.ui.cursor;
        controls.quit |= self.must_quit;
        self.ui.end()
    }

    fn atlas(&mut self) -> Option<&mut Atlas> {
        Some(self.ui.atlas())
    }

    fn pictures(&mut self) -> Option<&mut Atlas> {
        match &mut self.place {
            Place::Start(_) => None,
            Place::Project(workspace) => Some(workspace.pictures.loaded.atlas()),
        }
    }

    fn signs(&mut self) -> Option<&mut Atlas> {
        match &mut self.place {
            Place::Start(_) => None,
            Place::Project(workspace) => Some(workspace.fonts.loaded.atlas()),
        }
    }

    fn may_close(&mut self) -> bool {
        match &mut self.place {
            Place::Start(_) => true,
            // Closes in the next frame, after the field has handed over its text.
            Place::Project(workspace) if self.ui.is_typing() => {
                workspace.view.wants_to_quit = true;
                false
            }
            Place::Project(workspace) => workspace.leave(Request::Quit).is_some(),
        }
    }
}
