//! The window: either the start screen or an open project.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lindworm_app::{Controls, Layer, Program, Screen, WindowSize};
use lindworm_draw::{Atlas, PictureTextures};
use lindworm_plugin::{Event, Message, Themes};
use lindworm_ui::{Shortcut, Ui};

use crate::actions::{Action, Request};
use crate::browse::Browse;
use crate::commands::Commands;
use crate::names;
use crate::own::OwnPlugins;
use crate::plugins::{Named, Plugins};
use crate::project::Folder;
use crate::run::Phase;
use crate::settings::{self, Settings};
use crate::stats::Level;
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
    own_plugins: OwnPlugins,
    commands: Commands,
    settings_window: Option<SettingsWindow>,
    place: Place,
    /// The system's window for choosing a folder, and what the folder is for.
    browse: Option<(Browse<PathBuf>, BrowseFor)>,
    must_quit: bool,
    /// The window should close, once the fields of the settings have handed over their text.
    wants_to_close: bool,
    /// How many frames there were, up to [`STARTED`].
    frames: u32,
}

/// After so many frames, the editor and its plugins have started well.
const STARTED: u32 = 30;

#[derive(Clone, Copy, PartialEq)]
enum BrowseFor {
    Project,
    /// The folder that new projects go into.
    NewProjects,
}

impl Editor {
    /// Opens a project. Without one, or if it cannot be opened, this shows the start
    /// screen.
    pub fn new(project: Option<&Path>, plugins: &[Named], own_plugins: OwnPlugins) -> Editor {
        let settings = Settings::load();
        let (themes, problem) = ThemeFiles::open(&settings.theme);
        let problems = own_plugins.problem.clone().into_iter().chain(problem).collect();
        let (mut editor, problems) = Editor::with(settings, themes, plugins, own_plugins, problems);
        // Not every start has a terminal that could show why there is no project, so
        // the start screen says it. That is worth more than a problem with the theme.
        let refused = project.and_then(|project| editor.open(project).err());
        let problems: Vec<String> = refused.into_iter().chain(problems).collect();
        if !problems.is_empty() {
            editor.complain(problems.join(" "));
        }
        editor
    }

    /// The start screen, and all problems.
    fn with(
        settings: Settings,
        themes: ThemeFiles,
        plugins: &[Named],
        own_plugins: OwnPlugins,
        mut problems: Vec<String>,
    ) -> (Editor, Vec<String>) {
        let (plugins, problems_of_plugins) = Plugins::new(plugins, &settings);
        problems.extend(problems_of_plugins);
        let editor = Editor {
            ui: Ui::new(themes.theme().clone()),
            commands: Commands::new(&plugins.actions(), &settings.keys),
            saved: settings.clone(),
            settings,
            themes,
            plugins,
            own_plugins,
            settings_window: None,
            place: Place::Start(StartScreen::default()),
            browse: None,
            must_quit: false,
            wants_to_close: false,
            frames: 0,
        };
        (editor, problems)
    }

    fn open(&mut self, root: &Path) -> Result<(), String> {
        // Opening the project that is open already would find its own lock.
        if matches!(&self.place, Place::Project(open) if open.is_in(root)) {
            self.tell_about_closing();
            self.place = Place::Start(StartScreen::default());
        }
        let mut workspace = Workspace::open(root)?;
        workspace.sounds.loudness = self.settings.loudness;
        workspace.stats.level = self.settings.stats;
        workspace.commands = self.commands.clone();
        self.settings.remember(workspace.folder.root());
        self.tell_about_closing();
        self.plugins.project = Some(workspace.folder.root().to_owned());
        self.place = Place::Project(Box::new(workspace));
        self.tell_plugins(&Event::Opened);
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
            Request::Quit => {
                self.tell_about_closing();
                self.must_quit = true;
            }
            Request::CloseProject => {
                self.tell_about_closing();
                self.place = Place::Start(StartScreen::default());
            }
            Request::Restart => self.restart(),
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

    /// Ends the editor, so that the program that waits for it starts the next one.
    fn restart(&mut self) {
        let project = match &self.place {
            Place::Project(workspace) => Some(workspace.folder.root()),
            Place::Start(_) => None,
        };
        match self.own_plugins.ask_for_restart(project) {
            Ok(()) => self.answer(Request::Quit),
            Err(problem) => self.complain(problem),
        }
    }

    fn tell_plugins(&mut self, event: &Event) {
        for message in self.plugins.tell(event, &mut self.themes) {
            self.show_message(Some(message));
        }
    }

    /// Tells the plugins once that the project that is open is about to be closed.
    fn tell_about_closing(&mut self) {
        // Such as that it was saved just before.
        self.tell_about_project();
        if self.plugins.project.is_some() {
            self.tell_plugins(&Event::Closing);
            self.plugins.project = None;
        }
    }

    /// Tells the plugins what happened in the project.
    fn tell_about_project(&mut self) {
        if let Place::Project(workspace) = &mut self.place {
            for event in std::mem::take(&mut workspace.events) {
                self.tell_plugins(&event);
            }
        }
    }

    /// Does the same, and looks after their build.
    fn look_at_plugins(&mut self) {
        self.tell_about_project();
        // The page about them shows it by itself.
        if let Some(is_built) = self.own_plugins.update()
            && self.settings_window.is_none()
        {
            let text = match is_built {
                true => "Your plugins are built. Start the editor again to use them.",
                false => "Your plugins have a mistake. The settings tell which one.",
            };
            self.show_message(Some(Message { text: text.to_owned(), is_error: !is_built }));
        }
        if self.frames < STARTED {
            self.frames += 1;
            if self.frames == STARTED {
                self.own_plugins.has_started();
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
            own_plugins: &mut self.own_plugins,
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
        match outcome {
            Outcome::Plugin(plugin, action) => self.answer(Request::Plugin(plugin, action)),
            Outcome::Restart => self.leave(Request::Restart),
            Outcome::StaysOpen | Outcome::Closed => {}
        }
        if std::mem::take(&mut self.wants_to_close) {
            // It would cover the question about unsaved work.
            self.settings_window = None;
            self.leave(Request::Quit);
        }
    }

    /// Does what ends the work on this project, but asks about unsaved work first.
    fn leave(&mut self, request: Request) {
        let request = match &mut self.place {
            Place::Project(workspace) => workspace.leave(request),
            Place::Start(_) => Some(request),
        };
        if let Some(request) = request {
            self.answer(request);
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
        self.plugins.keep_values(&mut self.settings);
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

/// Whether a shortcut was pressed on the start screen, and not only typed into a field.
fn is_pressed(ui: &Ui, controls: &Controls, shortcut: Shortcut) -> bool {
    !(ui.is_typing() && shortcut.is_for_text())
        && shortcut.is_pressed(&ui.input, |code| controls.pressed(code))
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

    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
        layers: &mut Vec<Layer>,
    ) {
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
                let is_pressed =
                    shortcut.is_some_and(|shortcut| is_pressed(&self.ui, controls, shortcut));
                if is_pressed && !is_covered {
                    self.open_settings();
                } else if let Some(request) = start.show(&mut self.ui, &self.settings, window) {
                    self.start(request);
                }
            }
            Place::Project(workspace) => {
                workspace.keys.read(controls);
                // Once for all the places of the window that show the game's letters.
                workspace.fonts.loaded.allow(controls.largest_picture);
                workspace.fonts.loaded.begin_frame();
                workspace.pictures.loaded.begin_frame(self.ui.scale());
                workspace.is_mouse_held = self.ui.input.held || self.ui.input.right_held;
                workspace.stats.note(controls.times, &mut workspace.run);
                let input = view::input(workspace, &self.ui);
                workspace.update(elapsed, input);
                workspace.view.dialogs.are_covered = is_covered;
                let mut around = Around {
                    themes: &mut self.themes,
                    plugins: &mut self.plugins,
                    recent: &self.settings.recent,
                };
                let request = view::show(workspace, &mut self.ui, controls, &mut around, window);
                self.settings.loudness = workspace.sounds.loudness;
                self.settings.stats = workspace.stats.level;
                controls.wants_times = workspace.stats.level != Level::Off;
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
        self.look_at_plugins();
        if let Place::Project(workspace) = &mut self.place {
            workspace.sounds.loudness = self.settings.loudness;
        }
        self.keep_changes();
        controls.cursor = self.ui.cursor;
        controls.quit |= self.must_quit;
        *layers = self.ui.end();
    }

    fn atlas(&mut self) -> Option<&mut Atlas> {
        Some(self.ui.atlas())
    }

    fn pictures(&mut self) -> Option<&mut PictureTextures> {
        match &mut self.place {
            Place::Start(_) => None,
            Place::Project(workspace) => Some(workspace.pictures.loaded.textures()),
        }
    }

    fn signs(&mut self) -> Option<&mut Atlas> {
        match &mut self.place {
            Place::Start(_) => None,
            Place::Project(workspace) => Some(workspace.fonts.loaded.atlas()),
        }
    }

    fn charts(&mut self) -> Option<&mut Atlas> {
        match &mut self.place {
            Place::Start(_) => None,
            Place::Project(workspace) => workspace.pictures.loaded.charts_atlas(),
        }
    }

    fn may_rest(&self) -> bool {
        // The rules of a running game need every frame.
        match &self.place {
            Place::Start(_) => true,
            Place::Project(workspace) => workspace.run.phase() != Phase::Running,
        }
    }

    fn may_close(&mut self) -> bool {
        if self.settings_window.is_some() {
            self.ui.finish_typing();
            self.wants_to_close = true;
            return false;
        }
        match &mut self.place {
            Place::Start(_) => true,
            // Closes in the next frame, after the field has handed over its text.
            Place::Project(workspace) if self.ui.is_typing() => {
                workspace.view.wants_to_quit = true;
                false
            }
            Place::Project(workspace) => {
                let may_close = workspace.leave(Request::Quit).is_some();
                if may_close {
                    self.tell_about_closing();
                    // There is no other frame that would do it.
                    self.keep_changes();
                }
                may_close
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use lindworm_plugin::{Host, Kind, Plugin, Setting};
    use lindworm_ui::{Id, Input};

    use super::*;
    use crate::project::Builder;

    thread_local! {
        /// What the plugin was told. Every test has a thread of its own.
        static HEARD: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    }

    struct Listener;

    impl Plugin for Listener {
        fn name(&self) -> &'static str {
            "Listener"
        }

        fn about(&self) -> &'static str {
            "For tests."
        }

        fn settings(&self) -> &'static [Setting] {
            const { &[Setting::new("Last", Kind::Text(""))] }
        }

        fn on(&mut self, event: &Event, host: &mut Host) {
            assert!(host.project.is_some());
            HEARD.with_borrow_mut(|heard| heard.push(event.clone()));
            host.settings.change("Last", &format!("{event:?}"));
        }
    }

    struct Bench {
        editor: Editor,
        root: PathBuf,
    }

    impl Bench {
        /// An open project, which is saved and is not built.
        fn new(name: &str) -> Bench {
            let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
            Folder::create(&root, "Moths").unwrap();
            let listener: Named = ("listener", || Box::new(Listener));
            let (mut editor, problems) = Editor::with(
                Settings::nowhere(),
                ThemeFiles::built_in(),
                &[listener],
                OwnPlugins::nowhere(),
                Vec::new(),
            );
            assert!(problems.is_empty());
            let workspace = Workspace::open_with(&root, Builder::idle).unwrap();
            editor.plugins.project = Some(root.clone());
            editor.place = Place::Project(Box::new(workspace));
            Bench { editor, root }
        }

        fn workspace(&mut self) -> &mut Workspace {
            let Place::Project(workspace) = &mut self.editor.place else { panic!("it is closed") };
            workspace
        }

        fn frame(&mut self) {
            let screen = Screen { size: [1280.0, 720.0], scale: 1.0 };
            let mut layers = Vec::new();
            self.editor.frame(
                &mut Controls::default(),
                screen,
                Duration::from_millis(16),
                &mut layers,
            );
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn what_is_typed_in_the_settings_counts_when_the_window_is_closed() {
        let mut bench = Bench::new("close-settings");
        bench.editor.settings_window = Some(SettingsWindow::of_project());
        bench.frame();
        bench.editor.ui.type_in(Id::new(("game setting", "title")), "Night moths");
        assert!(!bench.editor.may_close(), "the field has to hand over its text first");
        assert!(!bench.editor.may_close(), "a second click is no other answer");
        bench.frame();
        assert_eq!(bench.workspace().document.all().game.title, "Night moths");
        // Now it is not saved, and the question about that can be seen.
        assert!(!bench.editor.must_quit);
        assert!(bench.editor.settings_window.is_none());
        bench.frame();
        assert!(!bench.workspace().view.dialogs.are_closed());
        assert!(!bench.workspace().view.dialogs.are_covered);
    }

    #[test]
    fn a_saved_project_closes_with_the_settings_open() {
        let mut bench = Bench::new("close-saved");
        bench.editor.settings_window = Some(SettingsWindow::of_project());
        assert!(!bench.editor.may_close());
        bench.frame();
        assert!(bench.editor.must_quit);
    }

    #[test]
    fn plugins_hear_everything_before_a_project_is_closed() {
        for request in [Request::CloseProject, Request::Quit] {
            let mut bench = Bench::new("close-events");
            bench.workspace().events.push(Event::Saved);
            bench.editor.answer(request);
            let heard = HEARD.take();
            assert_eq!(heard, [Event::Saved, Event::Closing]);
        }
    }

    #[test]
    fn what_a_plugin_keeps_at_the_end_is_saved() {
        let mut bench = Bench::new("close-values");
        assert!(bench.editor.may_close());
        assert_eq!(bench.editor.saved.plugin_value("Listener", "Last"), Some("Closing"));
    }

    #[test]
    fn a_letter_for_the_settings_can_still_be_typed() {
        let mut ui = Ui::new(lindworm_ui::Theme::default());
        ui.input = Input { letters: vec!['k'], text: "k".to_owned(), ..Input::default() };
        let is_pressed = |ui: &Ui| is_pressed(ui, &Controls::default(), Shortcut::letter('k'));
        assert!(is_pressed(&ui));
        ui.type_in(Id::new("project name"), "");
        assert!(!is_pressed(&ui));
    }
}
