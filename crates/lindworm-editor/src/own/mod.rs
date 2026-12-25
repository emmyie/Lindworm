//! The plugins that the user wrote. They are built into an editor of its own, which then
//! runs in place of this one.

mod package;
mod start;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs};

pub use package::OwnPlugin;
use package::{Built, build, create, list, mark};
pub use start::{Ended, NOTE, Note, run_again, run_built};

use crate::job::{self, Message, Remote};
use crate::settings;

/// How often to look for changes of the plugins while the page about them is open.
const LOOK_EVERY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
pub struct Places {
    /// The plugins, each a package in a folder of its own.
    pub plugins: PathBuf,
    /// Where the editor with them is built. It can be deleted at any time.
    pub build: PathBuf,
}

impl Places {
    /// Not every system has a place for them.
    pub fn find() -> Option<Places> {
        let build = settings::downloads()?.join("plugins");
        Some(Places { plugins: settings::folder()?.join("plugins"), build })
    }
}

/// The editor that is running.
pub struct Running {
    /// The program without the plugins of the user, which builds and starts the other one.
    pub editor: PathBuf,
    /// The [`mark`] of the plugins that are in it. Nothing if it is the editor as it comes.
    pub mark: Option<String>,
    pub note: Option<Note>,
}

/// What there is to do for the plugins of the user.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// There are none.
    Empty,
    /// This editor has them as they are now.
    InUse,
    /// They are new or have changed.
    MustBuild,
    IsBuilding,
    /// The next start of the editor uses them as they are now.
    MustRestart,
}

struct Building {
    remote: Remote,
    step: String,
    since: Instant,
}

pub struct OwnPlugins {
    places: Option<Places>,
    running: Running,
    pub list: Vec<OwnPlugin>,
    state: State,
    looked: Option<Instant>,
    building: Option<Building>,
    /// Why the last build failed, or why this editor runs without them.
    pub problem: Option<String>,
}

impl OwnPlugins {
    pub fn new(places: Option<Places>, running: Running, problem: Option<String>) -> OwnPlugins {
        OwnPlugins {
            places,
            running,
            list: Vec::new(),
            state: State::Empty,
            looked: None,
            building: None,
            problem,
        }
    }

    /// For tests, which must not touch the files of whoever runs them.
    #[cfg(test)]
    pub fn nowhere() -> OwnPlugins {
        let running = Running { editor: PathBuf::new(), mark: None, note: None };
        OwnPlugins::new(None, running, None)
    }

    /// Where they are, if this system has a place for them.
    pub fn folder(&self) -> Option<&Path> {
        self.places.as_ref().map(|places| places.plugins.as_path())
    }

    /// Looks for changes from time to time. Call it before the page is shown.
    pub fn look(&mut self) {
        if self.looked.is_none_or(|looked| looked.elapsed() > LOOK_EVERY) {
            self.look_now();
        }
    }

    fn look_now(&mut self) {
        let Some(places) = &self.places else { return };
        self.looked = Some(Instant::now());
        self.list = list(&places.plugins);
        let now = mark(&self.list);
        let is_built = || {
            let built = Built::find(places).filter(|built| built.fits(&self.running.editor));
            built.is_some_and(|built| built.mark == now)
        };
        self.state = if self.building.is_some() {
            State::IsBuilding
        } else if self.list.is_empty() {
            // The editor as it comes starts again when the last one is gone.
            if self.running.mark.is_some() { State::MustRestart } else { State::Empty }
        } else if self.running.mark.as_ref() == Some(&now) {
            State::InUse
        } else if is_built() {
            State::MustRestart
        } else {
            State::MustBuild
        };
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// What the build does now, and for how long already.
    pub fn progress(&self) -> Option<(&str, Duration)> {
        self.building.as_ref().map(|building| (building.step.as_str(), building.since.elapsed()))
    }

    /// Makes a new plugin, and returns its folder.
    ///
    /// # Errors
    ///
    /// If the name cannot be used, or if the files cannot be written.
    pub fn create(&mut self, name: &str) -> Result<PathBuf, String> {
        let places = self.places.as_ref().ok_or("There is no folder for plugins.")?;
        let folder = create(&places.plugins, name)?;
        self.look_now();
        Ok(folder)
    }

    /// Makes the folder for plugins, for somebody who wants to put one there.
    ///
    /// # Errors
    ///
    /// If it cannot be made.
    pub fn make_folder(&self) -> Result<PathBuf, String> {
        let folder = self.folder().ok_or("There is no folder for plugins.")?;
        let made = fs::create_dir_all(folder);
        made.map_err(|error| format!("{}: {error}", folder.display()))?;
        Ok(folder.to_owned())
    }

    pub fn build(&mut self) {
        let Some(places) = self.places.clone() else { return };
        self.problem = None;
        let editor = self.running.editor.clone();
        let remote = job::start(move |job| build(&places, &editor, job));
        let step = "Starting".to_owned();
        self.building = Some(Building { remote, step, since: Instant::now() });
        self.look_now();
    }

    pub fn stop_building(&mut self) {
        self.building = None;
        self.look_now();
    }

    /// Call it in every frame. Tells when a build ended, and whether it worked.
    pub fn update(&mut self) -> Option<bool> {
        let building = self.building.as_mut()?;
        while let Some(message) = building.remote.next() {
            match message {
                Message::Step(step) => building.step = step,
                Message::Done(result) => {
                    self.building = None;
                    self.problem = result.err();
                    self.look_now();
                    return Some(self.problem.is_none());
                }
            }
        }
        None
    }

    /// Tells the program that waits for this one that the window works.
    pub fn has_started(&self) {
        if let Some(note) = &self.running.note {
            note.has_started();
        }
    }

    /// Lets the editor start again as soon as this one has ended.
    ///
    /// # Errors
    ///
    /// If that cannot be written down for the program that does it.
    pub fn ask_for_restart(&self, project: Option<&Path>) -> Result<(), String> {
        let note = self.running.note.as_ref().ok_or("Start the editor again yourself.")?;
        note.ask_for_restart(project)
    }
}

/// The editor without the plugins of the user, seen from the one that has them.
pub fn plain_editor(places: Option<&Places>) -> PathBuf {
    let built = places.and_then(Built::find);
    built.map_or_else(|| env::current_exe().unwrap_or_default(), |built| built.editor())
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;

    /// Folders for plugins and their editor, which are deleted at the end.
    pub struct Bench {
        root: PathBuf,
        pub places: Places,
        pub editor: PathBuf,
        builds: u32,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    impl Bench {
        /// `name` has to differ from that of every other test.
        pub fn new(name: &str) -> Bench {
            let root = env::temp_dir().join(format!("lindworm-own-{name}-{}", process::id()));
            let _ = fs::remove_dir_all(&root);
            let places = Places { plugins: root.join("plugins"), build: root.join("build") };
            fs::create_dir_all(&places.build).unwrap();
            let editor = root.join("editor");
            fs::write(&editor, "").unwrap();
            Bench { root, places, editor, builds: 0 }
        }

        pub fn add_plugin(&self, name: &str) {
            create(&self.places.plugins, name).unwrap();
        }

        /// As if the plugins had been built as they are now. The program is this script.
        pub fn pretend_to_build(&mut self, script: &str) {
            self.builds += 1;
            package::pretend(&self.places, &self.editor, self.builds, script);
        }

        fn own(&self, mark: Option<String>) -> OwnPlugins {
            let running = Running { editor: self.editor.clone(), mark, note: None };
            let mut own = OwnPlugins::new(Some(self.places.clone()), running, None);
            own.look_now();
            own
        }
    }

    #[test]
    fn a_plugin_is_built_and_then_used_after_a_restart() {
        let mut bench = Bench::new("states");
        assert_eq!(bench.own(None).state(), State::Empty);
        bench.add_plugin("One");
        assert_eq!(bench.own(None).state(), State::MustBuild);
        bench.pretend_to_build("");
        let mut plain = bench.own(None);
        assert_eq!(plain.state(), State::MustRestart);
        let first = Some(mark(&plain.list));
        assert_eq!(bench.own(first.clone()).state(), State::InUse);

        // A change needs another build, and going back does not.
        let code = bench.places.plugins.join("one/src/lib.rs");
        let old = fs::read(&code).unwrap();
        fs::write(&code, "// new").unwrap();
        assert_eq!(bench.own(first.clone()).state(), State::MustBuild);
        plain.look_now();
        assert_eq!(plain.state(), State::MustBuild);
        fs::write(&code, old).unwrap();
        plain.look_now();
        assert_eq!(plain.state(), State::MustRestart);

        fs::remove_dir_all(&bench.places.plugins).unwrap();
        assert_eq!(bench.own(first).state(), State::MustRestart, "to get rid of it");
        assert_eq!(bench.own(None).state(), State::Empty);
    }

    #[test]
    fn another_editor_needs_another_build() {
        let mut bench = Bench::new("update");
        bench.add_plugin("One");
        bench.pretend_to_build("");
        assert_eq!(plain_editor(Some(&bench.places)), bench.editor);
        fs::write(&bench.editor, "a newer one").unwrap();
        assert_eq!(bench.own(None).state(), State::MustBuild);
    }
}
