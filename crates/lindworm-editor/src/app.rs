//! The window: either the start screen or an open project.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use lindworm_app::{Controls, Layer, Program, Screen, WindowSize};
use lindworm_draw::Atlas;
use lindworm_ui::{THEMES, Theme, Ui};

use crate::actions::Request;
use crate::browse::Browse;
use crate::project::Folder;
use crate::settings::{self, Settings};
use crate::view::{self, Around, StartRequest, StartScreen};
use crate::workspace::Workspace;

const LOOK_AT_THEME_EVERY: Duration = Duration::from_millis(500);

enum Place {
    Start(StartScreen),
    Project(Box<Workspace>),
}

pub struct Editor {
    ui: Ui,
    settings: Settings,
    /// The names of the themes to choose from.
    themes: Vec<String>,
    theme_stamp: Option<SystemTime>,
    theme_looked: Instant,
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
    pub fn new(project: Option<&Path>) -> Editor {
        let settings = Settings::load();
        // A mistake in a theme is no reason to stop, or to forget which one it was.
        let (theme, problem) = match settings::theme(&settings.theme) {
            Ok(theme) => (theme, None),
            Err(problem) => (Theme::default(), Some(problem)),
        };
        let mut editor = Editor {
            ui: Ui::new(theme),
            theme_stamp: theme_stamp(&settings.theme),
            themes: settings::theme_names(),
            settings,
            theme_looked: Instant::now(),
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
        self.settings.remember(workspace.folder.root());
        self.place = Place::Project(Box::new(workspace));
        self.save_settings();
        Ok(())
    }

    fn save_settings(&mut self) {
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
                self.save_settings();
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
            Request::UseTheme(place) => {
                if let Some(name) = self.themes.get(place).cloned() {
                    self.use_theme(&name);
                }
            }
            Request::NewTheme => match settings::new_theme() {
                Ok(name) => {
                    self.themes = settings::theme_names();
                    self.use_theme(&name);
                    if let Some(file) = settings::theme_file(&name)
                        && let Place::Project(workspace) = &mut self.place
                    {
                        workspace.say(format!("Your theme is {}", file.display()));
                        crate::actions::open_elsewhere(workspace, &file);
                    }
                }
                Err(problem) => self.complain(problem),
            },
        }
    }

    fn use_theme(&mut self, name: &str) {
        match settings::theme(name) {
            Ok(theme) => {
                self.ui.theme = theme;
                name.clone_into(&mut self.settings.theme);
                self.theme_stamp = theme_stamp(name);
                self.save_settings();
            }
            Err(problem) => self.complain(problem),
        }
    }

    /// Shows changes to the user's own theme as soon as its file is saved.
    fn refresh_theme(&mut self) {
        if self.theme_looked.elapsed() < LOOK_AT_THEME_EVERY {
            return;
        }
        self.theme_looked = Instant::now();
        let stamp = theme_stamp(&self.settings.theme);
        if stamp != self.theme_stamp {
            self.theme_stamp = stamp;
            match settings::theme(&self.settings.theme) {
                Ok(theme) => self.ui.theme = theme,
                Err(problem) => self.complain(problem),
            }
        }
    }
}

/// When the file of the user's own theme was changed.
fn theme_stamp(name: &str) -> Option<SystemTime> {
    if THEMES.iter().any(|(own, _)| *own == name) {
        return None;
    }
    let file: PathBuf = settings::theme_file(name)?;
    file.metadata().and_then(|data| data.modified()).ok()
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
        self.refresh_theme();
        self.look_at_browse();
        controls.takes_mouse = false;
        if let Place::Project(workspace) = &self.place {
            view::hold_mouse(workspace, &self.ui, controls);
        }
        let window = self.ui.begin(controls, screen, elapsed);
        match &mut self.place {
            Place::Start(start) => {
                if let Some(request) = start.show(&mut self.ui, &self.settings, window) {
                    self.start(request);
                }
            }
            Place::Project(workspace) => {
                workspace.keys.read(controls);
                // Once for all the places of the window that show the game's letters.
                workspace.fonts.loaded.begin_frame();
                workspace.is_mouse_held = self.ui.input.held;
                workspace.update(elapsed, view::pad(workspace, &self.ui));
                let around = Around {
                    themes: &self.themes,
                    theme: &self.settings.theme,
                    recent: &self.settings.recent,
                };
                let request = view::show(workspace, &mut self.ui, controls, &around, window);
                let loudness = workspace.sounds.loudness;
                // Not in every frame while the volume is dragged.
                if self.settings.loudness != loudness && !self.ui.is_dragging_anything() {
                    self.settings.loudness = loudness;
                    self.save_settings();
                }
                if let Some(request) = request {
                    self.answer(request);
                }
            }
        }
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
