//! Everything about the project that is open. The panels show it, and
//! [`actions`](crate::actions) change it.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::time::{Duration, Instant};

use lindworm_document::{Change, Damaged, Document, Files, SaveError};
use lindworm_link::{ComponentInfo, FieldKind, Inputs, WishInfo};
use lindworm_player::{KeyReader, Media};
use lindworm_plugin::{Event, Message};
use lindworm_run::ENGINE_VERSION;
use lindworm_world::{Cells, Form, Part, Scene, SceneObject, TICKS_PER_SECOND};

use crate::actions::{self, Request};
use crate::advice::{Advice, Dismissed, advice_for};
use crate::behind::{self, Behind};
use crate::browse::Browse;
use crate::code::mentions::CodeMentions;
use crate::code::{OpenCode, find, line_and_column};
use crate::commands::Commands;
use crate::filing::FileSteps;
use crate::findings::{Found, forget};
use crate::fonts::FontFiles;
use crate::game_settings::use_defaults_of;
use crate::lock::Lock;
use crate::marks::{Mark, Marks};
use crate::names;
use crate::outline::At;
use crate::pictures::PictureFiles;
use crate::progress::Progress;
use crate::project::{
    Builder, Exporter, FileEntry, Folder, OnDisk, OwnCode, RUNS, SCENE_FILE, Stamp,
};
use crate::run::{Phase, Run};
use crate::runs::{Player, Runs, Summary, code_stamp};
use crate::safety::{SafetyCopy, Unsaved};
use crate::scenes::Origins;
use crate::sounds::SoundFiles;
use crate::stage::{self, Followed, Sight, Stage, can_follow};
use crate::stats::Stats;
use crate::upgrade::{self, Age, Upgrade};
use crate::view::{Dialog, ViewState};

/// How often to look for files that other programs changed.
const REFRESH_EVERY: Duration = Duration::from_secs(1);
/// In ticks. A shorter run is only saved if it crashed.
const SHORTEST_RUN: u32 = 30;
/// In front of a copied component, which otherwise looks like a scene.
const COPIED_COMPONENT: &str = "lindworm-component\n";

impl Screen {
    /// Whether the inspector is on the right, and not the scene or the game.
    pub fn has_inspector(self) -> bool {
        matches!(self, Screen::Scene | Screen::Play)
    }
}

/// The ways to arrange the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Scene,
    Code,
    /// The actions of the player, and the keys for them.
    Input,
    /// The tables of data.
    Data,
    Play,
}

/// What another program wrote to while it has unsaved changes here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Conflict {
    /// The names of the files of scenes, sheets and actions that both sides changed.
    Scene(Vec<String>),
    /// The name of the file relative to `src`.
    Code(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keep {
    Mine,
    Theirs,
}

/// Who gets what the user types.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    /// The objects in the scene, which the arrow keys move.
    Panels,
    /// The list of objects, where the arrow keys select others.
    Tree,
    /// The file that is marked in the list.
    Files,
    /// The component that is marked in the inspector.
    Component,
    Code,
    Game,
}

/// What clicking in the scene does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    /// Draws one of the forms that a single drag makes.
    Form(Form),
    /// Draws a free form.
    Free,
    Text,
    /// Paints the tiles of the selected map.
    Paint,
}

/// What the user means by "delete", "copy" and the like.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Subject {
    /// What was marked is gone.
    Nothing,
    Objects,
    /// The path of a file or folder.
    File(String),
    Component(String),
}

/// A short message at the bottom of the window.
pub struct Notice {
    pub text: String,
    pub is_error: bool,
    /// The step that a button next to the text can take back.
    pub step: Option<String>,
    pub since: Instant,
}

/// How many of the last ticks of a run are looked at for advice.
const ADVICE_TICKS: u32 = 120;

/// The revision of the document, and how far the run was measured.
type Advised = (u64, Option<u32>);

pub struct Workspace {
    pub folder: Folder,
    pub document: Document,
    file: Files,
    pub stage: Stage,
    /// The state of the document that the stage shows, and the scene.
    staged: (u64, String),
    /// The objects that were only moved since the stage was built, and the revision after.
    moved: Option<(u64, Vec<Followed>)>,
    /// The selection that the stage was last turned to.
    shown_selection: Vec<u32>,
    /// The names of the scenes that have a tab.
    pub open_scenes: Vec<String>,
    /// The scene that the last run started in, if it was a single one.
    pub played_level: Option<String>,
    /// A game that starts as soon as its program is built, and the level of it.
    pub waiting_game: Option<Option<String>>,
    /// The selected objects of the scene.
    pub selection: Vec<u32>,
    pub marks: Marks,
    pub progress: Progress,
    /// The locked objects with everything inside of them.
    locked: HashSet<u32>,
    pub builder: Builder,
    /// The stamp of the code that the game was built from, for the runs that it
    /// plays. The files may say something else by the time that one is saved.
    built_code: u64,
    pub exporter: Exporter,
    pub run: Run,
    /// What the player holds down, for the game and for the page of the actions.
    pub keys: KeyReader,
    /// The saved runs, from the newest to the oldest.
    pub runs: Vec<Summary>,
    pub code: OpenCode,
    /// Everything in the project's folder.
    pub files: Vec<FileEntry>,
    /// The scene files that do not read, and why. The document may still have what was
    /// in them before, if another program damaged them just now.
    pub unreadable_scenes: Vec<(String, String)>,
    /// How each scene file was when it was read last, and why it did not read, so that only
    /// changed ones are read again.
    pub checked_scenes: BTreeMap<String, (Stamp, Option<String>)>,
    /// Goes up when the list of files, a problem with a scene file or a name in the code changes.
    pub files_version: u64,
    /// The findings as they were made last.
    pub found: RefCell<Option<Found>>,
    /// The advice that the maker put aside.
    pub dismissed: Dismissed,
    /// The advice as it was made last, with what it was made of.
    advised: RefCell<Option<(Advised, Vec<Advice>)>>,
    pub pictures: PictureFiles,
    pub sounds: SoundFiles,
    pub stats: Stats,
    pub fonts: FontFiles,
    /// The code files relative to `src`.
    pub code_files: Vec<String>,
    pub own_code: Vec<OwnCode>,
    /// The files, animations, scenes and actions that the code names.
    pub code_mentions: CodeMentions,
    /// Whether the user is looking for files to add.
    pub browse: Option<Browse<Vec<PathBuf>>>,
    pub file_steps: FileSteps,
    pub safety: SafetyCopy,
    refreshed: Instant,
    /// What is on the disk, while it is gathered.
    pub looking: Option<Behind<OnDisk>>,
    /// While the mouse is held, something may be dragged or painted.
    pub is_mouse_held: bool,
    /// The document holds what a paint stroke changed, but the game has not seen it
    /// yet, because the stroke was going on. It goes out once when the stroke ends.
    paint_unsent: bool,
    /// The components of the blocks, for when there is no game yet.
    blocks: Vec<ComponentInfo>,
    pub screen: Screen,
    pub focus: Focus,
    pub tool: Tool,
    pub snap: bool,
    pub notice: Option<Notice>,
    /// Everything that can be done, with the keys that the user has for it.
    pub commands: Commands,
    /// The notice says that the scene could not be saved. For the rest of the
    /// frame, the message that a change worked does not take its place.
    holds_complaint: bool,
    pub view: ViewState,
    /// What the plugins still have to be told.
    pub events: Vec<Event>,
    was_playing: bool,
    was_building: bool,
    /// The time since the last tick of the particles in the scene.
    unflowed: Duration,
    gestures: u64,
    /// No other editor can open the project while this one is held. It comes last,
    /// so that it is let go after everything else.
    _lock: Lock,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.run.stop();
        self.keep_run();
    }
}

impl Workspace {
    pub fn open(root: &Path) -> Result<Workspace, String> {
        Workspace::open_with(root, Builder::new)
    }

    pub fn open_with(
        root: &Path,
        builder: impl FnOnce(Folder) -> Builder,
    ) -> Result<Workspace, String> {
        // Before anything is written, cleared or brought back.
        let lock = Lock::take(root)?;
        let folder = Folder::open(root)?;
        let (file, document) = folder.open_files()?;
        let marks = Marks::open(folder.working_folder().join("marks"));
        let progress = Progress::open(folder.working_folder().join("settings"));
        let mut workspace = Workspace {
            stage: Stage::new(document.all()),
            staged: (document.revision(), document.name().to_owned()),
            moved: None,
            shown_selection: Vec::new(),
            open_scenes: vec![document.name().to_owned()],
            played_level: None,
            waiting_game: None,
            builder: builder(folder.clone()),
            built_code: code_stamp(&folder),
            exporter: Exporter::new(folder.clone()),
            run: Run::new(folder.root()),
            keys: KeyReader::new(&document.all().actions),
            runs: Runs::of(&folder).summaries(&[]),
            // Filled right below, as after every change on the disk.
            files: Vec::new(),
            unreadable_scenes: Vec::new(),
            checked_scenes: BTreeMap::new(),
            files_version: 0,
            found: RefCell::default(),
            dismissed: Dismissed::open(folder.working_folder().join("advice")),
            advised: RefCell::default(),
            pictures: PictureFiles::default(),
            sounds: SoundFiles::default(),
            stats: Stats::default(),
            fonts: FontFiles::default(),
            code_files: Vec::new(),
            own_code: Vec::new(),
            code_mentions: CodeMentions::default(),
            browse: None,
            file_steps: FileSteps::default(),
            safety: SafetyCopy::new(folder.working_folder().join("unsaved")),
            blocks: lindworm_link::describe::<stage::World>(),
            document,
            file,
            folder,
            selection: Vec::new(),
            code: OpenCode::default(),
            refreshed: Instant::now(),
            looking: None,
            is_mouse_held: false,
            paint_unsent: false,
            screen: Screen::Scene,
            focus: Focus::Panels,
            tool: Tool::Select,
            snap: true,
            notice: None,
            commands: Commands::default(),
            holds_complaint: false,
            view: ViewState::default(),
            events: Vec::new(),
            was_playing: false,
            was_building: false,
            unflowed: Duration::ZERO,
            gestures: 0,
            marks,
            progress,
            locked: HashSet::new(),
            _lock: lock,
        };
        workspace.look_at_marks();
        workspace.look_at_defaults();
        workspace.look_at_files();
        let saved = |path: &str| match path {
            SCENE_FILE => Some(workspace.document.all().write()),
            path => workspace.folder.read(path).ok(),
        };
        match workspace.safety.left_behind(saved) {
            Ok(Some(rescue)) => workspace.view.dialogs.open(Dialog::Rescue(rescue)),
            // All of the copy is in the files. It goes, because once they change,
            // it would look like work that was not saved.
            Ok(None) => workspace.safety.clear(),
            Err(problem) => {
                let aside = workspace.safety.set_aside();
                workspace.complain(format!(
                    "Unsaved work from last time cannot be read, and is kept in {}. {problem}",
                    aside.display()
                ));
            }
        }
        workspace.look_at_age();
        Ok(workspace)
    }

    /// Asks about an upgrade if the project is from another version.
    fn look_at_age(&mut self) {
        match upgrade::age_of(&self.folder) {
            Age::Same => {}
            Age::Newer(version) => self.view.dialogs.open(Dialog::TooNew(version)),
            // Only the version is written, which needs no question.
            Age::Older(upgrade) if upgrade.steps.is_empty() => {
                let written = upgrade.apply(&self.folder);
                self.check_done(written);
            }
            // Work that is brought back is as old as the project, and would get in
            // the way. There is another chance the next time.
            Age::Older(_) if self.view.dialogs.has_rescue() => {}
            Age::Older(upgrade) => self.view.dialogs.open(Dialog::Upgrade(upgrade)),
        }
    }

    pub fn upgrade(&mut self, upgrade: &Upgrade) {
        let applied = upgrade.apply(&self.folder);
        if self.check_done(applied).is_some() {
            self.look_at_files();
            self.say(
                "The project is upgraded. Undo upgrade in its menu brings the old files back.",
            );
        }
    }

    pub fn undo_upgrade(&mut self) {
        let undone = upgrade::undo(&self.folder);
        let Some(changed) = self.check_done(undone) else { return };
        self.look_at_files();
        if changed.is_empty() {
            self.say("The files are as they were before the upgrade.");
        } else {
            self.complain(format!(
                "These files changed since the upgrade, and stay: {}. Their old versions are in {}.",
                changed.join(", "),
                upgrade::KEPT
            ));
        }
    }

    /// Whether this is the project that is in `root`, however that is written.
    pub fn is_in(&self, root: &Path) -> bool {
        let real = |path: &Path| path.canonicalize().ok();
        real(root).is_some_and(|root| real(self.folder.root()) == Some(root))
    }

    /// Lets another workspace open the project, so that a test can do what the next
    /// session would.
    #[cfg(test)]
    pub fn let_go(&mut self) {
        self._lock = Lock::default();
    }

    /// Builds the stage anew without what is hidden, and finds out what is locked.
    fn look_at_marks(&mut self) {
        let scene = self.document.scene();
        let hidden = self.marks.with_contents(Mark::Hidden, scene);
        let wanted = self.stage.wanted_with(&self.selection);
        let middle = self.view.middle_of_scene(false);
        let sight = Sight { hidden, window: self.view.window, wanted, middle };
        let mut alone = self.document.alone();
        alone.chosen.settings.language.clone_from(&self.view.language);
        let stage = Stage::seen(&alone, sight);
        let mut before = std::mem::replace(&mut self.stage, stage);
        self.stage.keep_particles(&mut before);
        // Loading the main scene too is only needed to judge the cameras of a level.
        self.stage.has_outer_camera = self.single_scene().is_some()
            && self.stage.has_camera()
            && Stage::new(self.document.all()).has_camera();
        self.locked = self.marks.with_contents(Mark::Locked, scene);
        self.measure_texts();
    }

    /// Shows the scene as seen from closer by, if the view is far away from where it was.
    pub fn follow_view(&mut self) {
        if self.stage.is_far_from(self.view.middle_of_scene(false)) {
            self.look_at_marks();
        }
    }

    /// The sizes of texts depend on the fonts and pictures too.
    pub fn measure_texts(&mut self) {
        let media = Media { pictures: &self.pictures.loaded, fonts: &self.fonts.loaded };
        self.stage.measure(&self.keys, media);
    }

    /// Whether the mouse leaves it alone in the scene.
    pub fn is_locked(&self, id: u32) -> bool {
        self.locked.contains(&id)
    }

    /// Hides or locks objects, or shows or unlocks them if all of them are
    /// already.
    pub fn toggle_mark(&mut self, mark: Mark, ids: &[u32]) {
        let is_on = ids.iter().all(|id| self.marks.is_marked(mark, *id));
        self.marks.set(mark, ids, !is_on);
        self.look_at_marks();
    }

    /// Whether the program comes from the code as it is now.
    #[cfg(test)]
    pub fn is_built(&self) -> bool {
        self.built_code == code_stamp(&self.folder)
    }

    /// Call it every frame. `input` says what the player does in the next tick.
    pub fn update(&mut self, elapsed: Duration, input: impl Fn(&KeyReader) -> Inputs) {
        self.holds_complaint = false;
        self.update_stage();
        // A stroke that has ended leaves the game with the scene from before it. What
        // was painted goes out once now, on every way a stroke can end, so that the
        // game and the document cannot diverge. While a large step is painted in a
        // thread behind its window, the wait goes on, even though that step consumed
        // the stroke mid-drag.
        if self.paint_unsent && !self.view.is_painting() && !self.builder.is_behind() {
            self.paint_unsent = false;
            self.show_changes_in_game();
        }
        self.let_particles_flow(elapsed);
        let was_behind = self.builder.is_behind();
        if let Some(program) = self.builder.update() {
            self.built_code = code_stamp(&self.folder);
            self.run.change_program(program);
            self.sounds.forget_missing();
        }
        if was_behind && !self.builder.is_behind() {
            self.show_changes_in_game();
        }
        if !self.builder.is_catching_up()
            && let Some(level) = self.waiting_game.take()
        {
            actions::play(self, level);
        }
        if let Some((platform, result)) = self.exporter.update()
            && !self.view.dialogs.shows_export()
        {
            match result {
                Ok(()) => self.say(format!("Exported for {}", platform.name())),
                Err(_) => self.complain(format!(
                    "The export for {} failed. Project > Export tells why.",
                    platform.name()
                )),
            }
        }
        self.look_at_browse();
        self.bring_scene();
        // While paint work goes on, repeating is held back: the scene would be the
        // one from before it, and what was painted goes out once when it ends. The
        // hold goes on while what was painted waits for the builder, so that no
        // older scene is repeated first.
        self.run.hold_repeats(self.view.is_painting() || self.paint_unsent);
        let keys = &mut self.keys;
        self.run.update(elapsed, self.view.game_window, || {
            let input = input(keys);
            keys.next_tick();
            input
        });
        if self.run.phase() != Phase::Running || !self.run.is_ready() {
            // It would otherwise be the first thing that the next game notices.
            self.keys.forget_taps();
        }
        if let Some(settings) = self.run.take_settings() {
            self.keys.follow(&settings);
        }
        self.look_at_defaults();
        self.sounds.hear(self.run.take_sounds(), self.run.is_moving());
        if let Some(wish) = self.run.take_wish() {
            self.keys.grant(&wish);
            if wish == WishInfo::Quit {
                actions::stop(self);
            }
        }
        self.tell_about_window();
        self.note_events();
        self.keep_run();
        if self.focus == Focus::Game && self.run.phase() != Phase::Running {
            self.focus = Focus::Panels;
        }
        // Nothing is watched yet if the object was selected before the run started,
        // or before it was repeated.
        if self.run.watched().is_none() && !self.selection.is_empty() {
            self.watch_selection();
        }
        self.look_now_and_then();
        if self.safety.is_due() {
            self.update_safety_copy();
        }
    }

    /// Looks at the disk now and then. Listing a large project takes a while, so that is done
    /// on a thread of its own.
    fn look_now_and_then(&mut self) {
        if let Some(found) = self.looking.as_ref().and_then(Behind::result) {
            self.looking = None;
            self.refreshed = Instant::now();
            if let Some(on_disk) = found {
                self.take_files(on_disk);
                self.look_at_others();
            }
        } else if self.looking.is_none() && self.refreshed.elapsed() > REFRESH_EVERY {
            let folder = self.folder.clone();
            self.looking = Some(behind::start(move |_| Some(folder.look())));
        }
    }

    /// The scene stands still while it is edited, but its particles show what they look like.
    fn let_particles_flow(&mut self, elapsed: Duration) {
        const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
        // After a pause, such as a window that was hidden, they only go on.
        self.unflowed = (self.unflowed + elapsed).min(TICK * 6);
        let ticks = self.unflowed.as_nanos() / TICK.as_nanos();
        self.unflowed -= TICK * ticks as u32;
        if ticks > 0 && self.run.phase() == Phase::Stopped {
            self.stage.flow(ticks as u32, &self.selection);
        }
    }

    /// Notes for the plugins what is another way now than in the last frame.
    fn note_events(&mut self) {
        let is_playing = self.run.is_played();
        if is_playing != std::mem::replace(&mut self.was_playing, is_playing) {
            self.events.push(if is_playing { Event::Started } else { Event::Stopped });
        }
        let is_building = self.builder.building_for().is_some();
        if std::mem::replace(&mut self.was_building, is_building) && !is_building {
            let error = self.builder.problems.iter().find(|problem| problem.is_error);
            self.events.push(match error {
                Some(problem) => Event::BuildFailed(problem.text.clone()),
                None => Event::Built,
            });
        }
    }

    fn unsaved(&self) -> Unsaved {
        let scene = (!self.are_scenes_saved()).then(|| self.document.all().write());
        let files = self.code.open.iter().filter(|file| !file.is_saved());
        let code = files.map(|file| (file.name.clone(), file.edit.text().to_owned()));
        Unsaved { scene, code: code.collect() }
    }

    /// Does nothing until the user has decided about what was left behind.
    pub fn update_safety_copy(&mut self) {
        if !self.view.dialogs.has_rescue() {
            let unsaved = self.unsaved();
            if let Err(error) = self.safety.write(unsaved) {
                self.complain(format!(
                    "The safety copy of your unsaved work cannot be written: {error}"
                ));
            }
        }
    }

    /// Puts back what was not saved. It can be undone, and still has to be saved.
    pub fn bring_back(&mut self, unsaved: &Unsaved) -> Result<(), String> {
        if let Some(text) = &unsaved.scene {
            let scene = Scene::parse(text).map_err(|error| format!("The scene: {error}"))?;
            self.document.replace("Bring back the scenes", scene);
        }
        for (name, text) in &unsaved.code {
            self.code.show_unsaved(&self.folder, name, text);
        }
        if unsaved.scene.is_none() {
            self.screen = Screen::Code;
        }
        self.look_at_files();
        Ok(())
    }

    /// Follows what other programs, such as an AI, did to the scene and the runs.
    fn look_at_others(&mut self) {
        // A drag is one step to undo, and another step in its middle would cut it apart.
        if !self.is_mouse_held {
            self.take_from_others();
        }
        let runs = Runs::of(&self.folder).summaries(&self.runs);
        let newest = runs.first().filter(|run| run.player == Player::Ai && run.is_readable);
        if let Some(run) = newest.filter(|run| !self.runs.contains(run)) {
            let what = if run.note.is_empty() { &run.listed.name } else { &run.note };
            self.say(format!("The AI played: {what}"));
        }
        self.runs = runs;
    }

    /// What is told about a file, with its path in the project and not on the disk.
    fn in_project(&self, problem: String) -> String {
        let root = format!("{}{MAIN_SEPARATOR}", self.folder.root().display());
        problem.replacen(&root, "", 1)
    }

    fn take_from_others(&mut self) {
        let before = self.document.revision();
        let result = self.file.take_from_disk(&mut self.document);
        if self.document.revision() != before {
            self.say_with_undo("Another program changed the scenes");
            self.look_at_files();
        }
        if let Err(problem) = result {
            self.complain(self.in_project(problem));
        }
    }

    /// Saves what the user played, for later and for an AI.
    pub fn keep_run(&mut self) {
        let Some(mut kept) = self.run.take_kept() else { return };
        self.progress.take_over(&kept.chosen);
        if kept.run.ticks() < SHORTEST_RUN && kept.run.crash.is_none() {
            return;
        }
        kept.run.code = self.built_code;
        kept.run.engine = ENGINE_VERSION.to_owned();
        let runs = Runs::of(&self.folder);
        let result = match kept.name.clone() {
            Some(name) => runs.write(&name, &kept.run).map(|()| name),
            None => runs.add(&kept.run),
        };
        match result {
            Ok(name) => self.run.was_saved(&kept, name),
            Err(error) => self.complain(format!("Cannot save the run: {error}")),
        }
        self.runs = runs.summaries(&self.runs);
    }

    /// Copies a saved run into a file that a test can repeat.
    pub fn keep_for_test(&mut self, run: &str, name: &str) {
        let runs = Runs::of(&self.folder);
        let kept = runs.load(run).and_then(|run| runs.keep(&run, name));
        if let Some(file) = self.check_done(kept) {
            self.look_at_files();
            self.say(format!("A test can repeat {RUNS}/{file} now. The manual shows how."));
        }
    }

    /// Shows a saved run from its start.
    pub fn open_run(&mut self, name: &str) {
        match Runs::of(&self.folder).load(name) {
            Ok(mut run) => {
                self.waiting_game = None;
                self.sounds.forget_missing();
                self.run.open(&run);
                // One after the other, so that the run knows how it was played. Actions that
                // its `changes` added are only known to the run itself.
                if run.changes.is_empty() {
                    run = run.with_actions(self.actions());
                    self.run.change_scene(run.scene.clone(), &self.document.all().actions);
                }
                self.played_level = Scene::parse(&run.scene).ok().and_then(|scene| scene.level);
                self.screen = Screen::Play;
                self.focus = Focus::Panels;
                self.view.show_timeline();
                match (run.other_engine(), run.has_other_code(&self.folder)) {
                    (None, false) => {}
                    (None, true) => {
                        self.say("The code changed since this run, so it can go differently");
                    }
                    (Some(engine), false) => self.say(format!(
                        "This run is from Lindworm {engine}, so it can go differently"
                    )),
                    (Some(engine), true) => self.say(format!(
                        "The code changed, and this run is from Lindworm {engine}, so it can go \
                         differently"
                    )),
                }
            }
            Err(problem) => self.complain(problem),
        }
    }

    /// Shows a map that was just painted, without building the whole stage anew, which takes
    /// long for a large map. `before` is the revision of the document before it was painted.
    /// Where this is not possible, [`Workspace::update_stage`] builds the stage as ever.
    pub fn show_painted(&mut self, before: u64, map: u32, cells: &Cells) {
        // What was painted has not been sent to the game. It goes out once, when the
        // paint work ends, so that no step of it and no older scene goes out first.
        self.paint_unsent = true;
        let is_shown = self.staged.0 == before && self.staged.1 == self.document.name();
        if !is_shown || !self.stage.repaint(map, cells) {
            return;
        }
        self.staged.0 = self.document.revision();
        self.measure_texts();
        self.show_changes_in_game();
    }

    /// What would make the game run faster. See [`crate::advice`].
    pub fn advice(&self) -> Vec<Advice> {
        let measured = self.run.speed().total_of_last(ADVICE_TICKS);
        let tick_ms = measured.map(|(average, ..)| average);
        // A second of a run changes little.
        let of = (self.document.revision(), measured.map(|(_, tick, _)| tick / TICKS_PER_SECOND));
        if let Some((known, advice)) = &*self.advised.borrow()
            && *known == of
        {
            return advice.clone();
        }
        let advice = advice_for(self.document.all(), tick_ms, &self.dismissed);
        *self.advised.borrow_mut() = Some((of, advice.clone()));
        advice
    }

    /// Changes the setting that an advice is about.
    pub fn follow_advice(&mut self, advice: &Advice) {
        let Some((setting, value)) = advice.change else { return };
        let mut game = self.document.all().game.clone();
        if game.set(setting, value).is_ok() {
            self.change_game(advice.title, game, false);
        }
    }

    pub fn dismiss_advice(&mut self, advice: &Advice) {
        self.dismissed.add(advice.id);
        *self.advised.borrow_mut() = None;
    }

    /// Follows changes of the document.
    pub fn update_stage(&mut self) {
        let (revision, name) = (self.document.revision(), self.document.name());
        let has_changed = self.staged.0 != revision;
        if !has_changed && self.staged.1 == name {
            self.show_selection();
            return;
        }
        let name = name.to_owned();
        let moved = self.moved.take().filter(|(at, _)| *at == revision && self.staged.1 == name);
        if self.staged.1 != name {
            // The objects of another scene can have the same ids, and would get its particles.
            self.stage = Stage::new(&Scene::default());
            self.selection.clear();
            self.marks.go_to(&name);
            self.view.show_another_scene(&self.staged.1, &name);
        }
        self.open_scenes.retain(|open| self.document.get(open).is_some());
        if !self.open_scenes.contains(&name) {
            self.open_scenes.push(name.clone());
        }
        self.staged = (revision, name);
        if moved.is_some_and(|(_, changed)| self.stage.follow(&self.document, &changed)) {
            self.measure_texts();
        } else {
            self.look_at_marks();
        }
        self.look_at_defaults();
        let document = &self.document;
        self.selection.retain(|id| document.object(*id).is_some());
        if has_changed {
            self.show_changes_in_game();
        }
    }

    /// Turns to the page of an interface, or scrolls to the part of a list, where something
    /// is that was just selected.
    fn show_selection(&mut self) {
        if self.shown_selection == self.selection {
            return;
        }
        self.shown_selection.clone_from(&self.selection);
        if self.stage.is_out_of_sight(&self.selection) {
            self.look_at_marks();
        }
    }

    /// Shows everything in the language that was chosen, also in a run.
    pub fn look_again(&mut self) {
        self.look_at_marks();
        self.show_changes_in_game();
    }

    /// Shows interfaces in a window of another shape.
    pub fn change_window(&mut self) {
        self.view.window = self.view.window.next();
        self.look_at_marks();
        self.view.zoom_to = Some(Vec::new());
    }

    /// Gives the game the scenes and actions as they are now. It keeps the old ones
    /// until there is a program that fits the new ones.
    fn show_changes_in_game(&mut self) {
        if self.run.phase() == Phase::Stopped {
            self.know_actions();
        } else if !self.builder.is_behind() {
            self.know_actions();
            if self.view.is_painting() {
                // The game keeps the scene from before the paint work. Writing all
                // scenes takes long in a large project, so what was painted goes out
                // once, when the work ends, and not with every step of it.
                self.paint_unsent = true;
            } else {
                // Writing all scenes takes long in a large project, so that it is only
                // done when the game can take them.
                self.run.expect_scene();
            }
        } else if self.view.is_painting() {
            // The builder is behind, so nothing can go out now. Remember that what was
            // painted has not been sent, so that waiting for the builder does not let
            // an older scene out first.
            self.paint_unsent = true;
        }
    }

    fn bring_scene(&mut self) {
        // While paint work goes on, the game keeps the scene from before it, even if
        // something from before it is still waiting to be sent.
        if self.view.is_painting() {
            return;
        }
        if self.run.wants_scene() {
            let scene = self.scene_to_play(self.run.chosen_before());
            self.run.change_scene(scene, &self.document.all().actions);
        }
    }

    /// Shows what a step changed that was taken back or done again.
    pub fn follow_document(&mut self) {
        self.update_stage();
        self.files = self.with_unsaved_scenes(self.folder.files());
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.notify(text.into(), false, None);
    }

    pub fn complain(&mut self, text: impl Into<String>) {
        self.notify(text.into(), true, None);
    }

    /// What a plugin has to say.
    pub fn show_message(&mut self, message: Message) {
        self.notify(message.text, message.is_error, None);
    }

    /// The editor does not change its own window for a game.
    fn tell_about_window(&mut self) {
        if self.run.has_changed_window() {
            self.say("In an exported game, this changes the window. The editor stays as it is.");
        }
    }

    /// Tells what the last step did, with a button that takes it back.
    pub fn say_with_undo(&mut self, text: impl Into<String>) {
        let step = self.document.next_undo().map(|step| step.name.to_owned());
        self.notify(text.into(), false, step);
    }

    /// Keeps an error on the screen until the next frame.
    pub fn hold_complaint(&mut self) {
        self.holds_complaint = self.notice.as_ref().is_some_and(|notice| notice.is_error);
    }

    fn notify(&mut self, text: String, is_error: bool, step: Option<String>) {
        if self.holds_complaint && !is_error {
            return;
        }
        self.notice = Some(Notice { text, is_error, step, since: Instant::now() });
    }

    /// Complains if something went wrong. Returns what it gave otherwise.
    pub fn check_done<T>(&mut self, result: Result<T, String>) -> Option<T> {
        result.map_err(|problem| self.complain(problem)).ok()
    }

    pub fn subject(&self) -> Subject {
        match self.focus {
            Focus::Files => {
                let is_there = |path: &String| self.files.iter().any(|entry| entry.path == *path);
                self.view
                    .files
                    .marked
                    .clone()
                    .filter(is_there)
                    .map_or(Subject::Nothing, Subject::File)
            }
            Focus::Component => {
                let is_there = |component: &String| {
                    self.first_whole().is_some_and(|object| object.part(component).is_some())
                };
                let marked = self.view.inspector.marked.clone().filter(is_there);
                marked.map_or(Subject::Nothing, Subject::Component)
            }
            _ => Subject::Objects,
        }
    }

    // Files

    pub fn is_saved(&self) -> bool {
        self.file.is_saved(&self.document) && self.code.are_saved()
    }

    /// What is wrong with the files of some scenes and pictures.
    pub fn damaged_files(&self) -> &Damaged {
        self.file.damaged()
    }

    /// The state of the document that the stage shows, and the name of the scene.
    pub fn staged_from(&self) -> (u64, String) {
        self.staged.clone()
    }

    /// Whether all scenes and sheets are saved.
    pub fn are_scenes_saved(&self) -> bool {
        self.file.is_saved(&self.document)
    }

    pub fn is_scene_saved(&self, name: &str) -> bool {
        self.file.is_scene_saved(&self.document, name)
    }

    pub fn is_game_saved(&self) -> bool {
        self.file.is_game_saved(&self.document)
    }

    pub fn is_table_saved(&self, name: &str) -> bool {
        self.file.is_table_saved(&self.document, name)
    }

    pub fn is_language_saved(&self, code: &str) -> bool {
        self.file.is_language_saved(&self.document, code)
    }

    pub fn are_actions_saved(&self) -> bool {
        self.file.are_actions_saved(&self.document)
    }

    /// Returns whether everything is saved now.
    pub fn save(&mut self) -> bool {
        // One file that cannot be saved is no reason to leave out the others.
        let mut conflict = None;
        let mut problems = Vec::new();
        for file in self.code.open.iter_mut().filter(|file| !file.is_saved()) {
            if file.is_changed_elsewhere() {
                conflict = conflict.or_else(|| Some(Conflict::Code(file.name.clone())));
            } else {
                problems.extend(file.save().err());
            }
        }
        let before = self.document.revision();
        if !self.are_scenes_saved() {
            match self.file.save(&mut self.document) {
                Ok(()) => {}
                Err(SaveError::Changed(files)) => {
                    conflict = conflict.or(Some(Conflict::Scene(files)));
                }
                Err(error) => problems.push(format!("Cannot save the scene: {error}")),
            }
        }
        let has_taken = self.document.revision() != before;
        if has_taken {
            self.look_at_files();
        }
        if !problems.is_empty() {
            self.complain(problems.join(". "));
        } else if conflict.is_none() && has_taken {
            self.say_with_undo("Saved, with what another program changed");
        } else if conflict.is_none() {
            self.say("Saved");
        }
        if let Some(conflict) = conflict {
            self.view.dialogs.open(Dialog::Conflict(conflict));
        }
        let is_saved = self.is_saved();
        if is_saved {
            self.events.push(Event::Saved);
        }
        is_saved
    }

    /// Ends a conflict, and saves the rest.
    pub fn resolve(&mut self, conflict: Conflict, keep: Keep) {
        let result = match (conflict, keep) {
            (Conflict::Scene(files), Keep::Mine) => {
                match self.file.save_over(&mut self.document, &files) {
                    // `save` below asks about those that were changed since then.
                    Ok(()) | Err(SaveError::Changed(_)) => Ok(()),
                    Err(error) => Err(format!("Cannot save the scene: {error}")),
                }
            }
            (Conflict::Scene(_), Keep::Theirs) => {
                let result = self.file.take_theirs(&mut self.document);
                result.map_err(|problem| self.in_project(problem))
            }
            (Conflict::Code(name), keep) => {
                let Some(file) = self.code.open.iter_mut().find(|file| file.name == name) else {
                    return;
                };
                match keep {
                    Keep::Mine => file.overwrite(),
                    Keep::Theirs => file.take_from_disk(),
                }
            }
        };
        match result {
            Ok(()) => _ = self.save(),
            Err(problem) => self.complain(problem),
        }
    }

    /// Returns the request if nothing would be lost, or else asks the user first.
    pub fn leave(&mut self, request: Request) -> Option<Request> {
        if self.is_saved() {
            // Otherwise text that is not wanted any more would come back later.
            self.update_safety_copy();
            return Some(request);
        }
        self.view.dialogs.open(Dialog::Leaving(request));
        None
    }

    pub fn show_code(&mut self, name: &str, place: Option<(u32, u32)>) {
        match self.code.show(&self.folder, name) {
            Ok(file) => {
                if let Some((line, column)) = place {
                    file.go_to(line, column);
                }
                self.screen = Screen::Code;
                self.focus = Focus::Code;
            }
            Err(problem) => self.complain(problem),
        }
    }

    /// Closes a file, or asks first if it has changes that are not saved.
    pub fn close_code(&mut self, place: usize) {
        match self.code.open.get(place) {
            Some(file) if file.is_saved() => self.code.close(place),
            Some(file) => self.view.dialogs.open(Dialog::Closing(file.name.clone())),
            None => {}
        }
    }

    /// Where the name at the cursor comes from: a file, a line and a column.
    pub fn definition_at_cursor(&self) -> Option<(String, u32, u32)> {
        let here = self.code.open.get(self.code.current)?;
        let name = self.name_at_cursor()?;
        let place = |file: &str, text: &str, name: &str| {
            let start = find::definition(text, name)?.start;
            let (line, column) = line_and_column(text, start);
            Some((file.to_owned(), line, column))
        };
        // A module or a table means the component.
        let own = self.own_code.iter().find(|own| own.module == name && own.exists);
        if let Some(own) = own {
            let text = self.code_text(&own.file)?;
            let type_name = names::type_name(name);
            return place(&own.file, &text, &type_name).or(Some((own.file.clone(), 1, 1)));
        }
        let elsewhere = self.code_files.iter().filter(|file| **file != here.name);
        place(&here.name, here.edit.text(), name).or_else(|| {
            elsewhere
                .into_iter()
                .find_map(|file| place(file, &self.code_text(file)?, name))
        })
    }

    /// The name in the code that the cursor is in or next to.
    pub fn name_at_cursor(&self) -> Option<&str> {
        let edit = &self.code.open.get(self.code.current)?.edit;
        let word = &edit.text()[edit.word_at(edit.cursor())];
        word.starts_with(|first: char| first.is_alphabetic() || first == '_').then_some(word)
    }

    /// The text of a code file, with the changes that are not saved yet.
    pub fn code_text(&self, file: &str) -> Option<String> {
        match self.code.open.iter().find(|open| open.name == file) {
            Some(open) => Some(open.edit.text().to_owned()),
            None => self.folder.read(&format!("src/{file}")).ok(),
        }
    }

    /// The file with the code of a component, if the user made it.
    pub fn code_of(&self, component: &str) -> Option<String> {
        let is_it =
            |own: &&OwnCode| own.exists && own.components.iter().any(|own| own == component);
        self.own_code.iter().find(is_it).map(|own| own.file.clone())
    }

    // Components

    /// What objects can have. The components of the game are known as soon as it
    /// was built once.
    pub fn components(&self) -> &[ComponentInfo] {
        let known = self.run.components();
        if known.is_empty() { &self.blocks } else { known }
    }

    /// Fields can start with what the settings of the game say.
    fn look_at_defaults(&mut self) {
        let game = &self.document.all().game;
        use_defaults_of(game, &mut self.blocks);
        use_defaults_of(game, self.run.components_mut());
    }

    pub fn component(&self, name: &str) -> Option<&ComponentInfo> {
        self.components().iter().find(|component| component.name == name)
    }

    /// Whether it comes with the engine.
    pub fn is_block(&self, component: &str) -> bool {
        self.blocks.iter().any(|block| block.name == component)
    }

    /// What gives a component to the selected objects.
    pub fn adding(&self, component: &str) -> Vec<Change> {
        let add = |object: &u32| {
            let found = self.document.scene().get(*object).map(|found| self.document.whole(found));
            let found = found.as_deref();
            let has = |name| found.is_some_and(|object| object.part(name).is_some());
            let mut fields = Vec::new();
            // A new collider fits the shape that is already there.
            if component == "collider"
                && let Some(shape) = found.and_then(|object| object.part("shape"))
            {
                fields = stage::collider_like(shape);
            }
            // A place belongs at the top.
            let end = found.map_or(0, |object| object.parts.len());
            let place = if component == "place" { 0 } else { end };
            let part = Part { component: component.to_owned(), fields };
            // A copy may have it from its scene, without a part of its own.
            let mut changes = Vec::new();
            if !has(component) {
                changes.push(Change::AddPart { object: *object, place, part });
            }
            // A hinge and a rail only hold things that move.
            if (component == "hinge" || component == "rail") && !has("body") {
                let part = Part { component: "body".to_owned(), fields: Vec::new() };
                changes.push(Change::AddPart { object: *object, place, part });
            }
            changes
        };
        self.selection.iter().flat_map(add).collect()
    }

    pub fn add_component(&mut self, component: &str) {
        let changes = self.adding(component);
        self.document.apply(&format!("Add {}", names::title(component)), changes);
    }

    pub fn remove_component(&mut self, component: &str) {
        let scene = self.document.scene();
        let mut changes = Vec::new();
        // A copy keeps what its scene has.
        let mut kept_from = None;
        for object in self.selection.iter().filter_map(|id| scene.get(*id)) {
            if self.document.from_scene(object, component) {
                kept_from = object.from.clone();
            } else {
                let component = component.to_owned();
                changes.push(Change::RemovePart { object: object.id, component });
            }
        }
        let shown = names::title(component);
        if self.document.apply(&format!("Remove {shown}"), changes) {
            self.say_with_undo(format!("{shown} removed from {}", self.selection_name()));
        } else if let Some(from) = kept_from {
            self.say(format!("{shown} comes from the scene {from}, so the copy keeps it"));
        }
    }

    /// A component of the first selected object, as text for the clipboard.
    pub fn copy_component(&self, component: &str) -> Option<String> {
        let part = self.first_whole()?.part(component)?.clone();
        let object = SceneObject {
            id: 1,
            name: component.to_owned(),
            from: None,
            parent: None,
            parts: vec![part],
        };
        Some(format!(
            "{COPIED_COMPONENT}{}",
            Scene { objects: vec![object], ..Scene::default() }.write()
        ))
    }

    /// Reads what [`Workspace::copy_component`] wrote.
    pub fn copied_component(text: &str) -> Option<Part> {
        let scene = Scene::parse(text.strip_prefix(COPIED_COMPONENT)?).ok()?;
        scene.objects.into_iter().next()?.parts.into_iter().next()
    }

    /// Gives the selected objects a copied component. Those that already have it
    /// get its values.
    pub fn paste_component(&mut self, part: &Part) {
        let mut changes = Vec::new();
        for object in &self.selection {
            let Some(found) = self.document.scene().get(*object) else { continue };
            let old = found.parts.iter().position(|old| old.component == part.component);
            let place = old.unwrap_or(found.parts.len());
            let component = part.component.clone();
            changes.push(Change::RemovePart { object: *object, component });
            changes.push(Change::AddPart { object: *object, place, part: part.clone() });
        }
        self.document.apply(&format!("Paste {}", names::title(&part.component)), changes);
    }

    /// Moves a component of the selected objects before another one, or to the
    /// end. Copies stay in the order of their scenes.
    pub fn put_component(&mut self, component: &str, before: Option<&str>) {
        let mut changes = Vec::new();
        for object in &self.selection {
            let found = self.document.scene().get(*object).filter(|found| found.from.is_none());
            let Some(found) = found else { continue };
            let Some(part) = found.part(component) else { continue };
            let mut others = found.parts.iter().filter(|part| part.component != component);
            let place = others.position(|part| Some(part.component.as_str()) == before);
            let place = place.unwrap_or(found.parts.len() - 1);
            if found.parts[place].component == component {
                continue;
            }
            let part = part.clone();
            let component = component.to_owned();
            changes.push(Change::RemovePart { object: *object, component });
            changes.push(Change::AddPart { object: *object, place, part });
        }
        self.document.apply(&format!("Move {}", names::title(component)), changes);
    }

    /// Changes a field of some objects.
    pub fn set_fields(
        &mut self,
        component: &str,
        field: &str,
        values: Vec<(u32, String)>,
        gesture: Option<u64>,
    ) {
        let set = |(object, value)| stage::set(object, component, field, value);
        let changes: Vec<Change> = values.into_iter().map(set).collect();
        let name = format!("Change {}", names::title(field).to_lowercase());
        self.apply(&name, changes, gesture);
    }

    /// Ties the far end of ropes to the middle of another object, or to the background, where
    /// that end is now.
    pub fn tie_ropes(&mut self, values: Vec<(u32, String)>) {
        let mut changes = Vec::new();
        for (object, to) in values {
            let position = self.stage.position(object);
            let loose = self
                .stage
                .rope_ends(object)
                .map(|[_, far]| [far[0] - position[0], far[1] - position[1]]);
            let there = if to.is_empty() { loose } else { Some([0.0; 2]) };
            changes.extend(
                there.map(|there| stage::set(object, "rope", "there", stage::vector(there))),
            );
            changes.push(stage::set(object, "rope", "to", to));
        }
        self.apply("Tie the rope", changes, None);
    }

    pub fn apply(&mut self, name: &str, changes: Vec<Change>, gesture: Option<u64>) {
        // Moving and resizing are shown without reading everything again.
        let is_staged = self.staged.0 == self.document.revision();
        let moved = followable(&changes).filter(|_| is_staged);
        match gesture {
            Some(gesture) => self.document.apply_during(gesture, name, changes),
            None => self.document.apply(name, changes),
        };
        self.moved = moved.map(|ids| (self.document.revision(), ids));
    }

    /// Gives these fields of all selected objects their defaults.
    pub fn use_defaults(&mut self, component: &str, fields: &[String]) {
        let mut changes = Vec::new();
        let scene = self.document.scene();
        for object in self.selection.iter().filter_map(|id| scene.get(*id)) {
            // The position of a copy never comes from its scene.
            let is_kept = |field: &&String| {
                object.from.is_some() && component == "place" && *field == "position"
            };
            let given_up = fields.iter().filter(|field| !is_kept(field));
            changes.extend(given_up.map(|field| forget(object.id, component, field)));
        }
        self.document.apply("Use the defaults", changes);
    }

    // Objects

    /// A number for something that goes on for a while, such as a drag.
    pub fn new_gesture(&mut self) -> u64 {
        self.gestures += 1;
        self.gestures
    }

    /// An object of the open scene. The stage knows its place, which saves going through a
    /// large scene for each of many objects. The scene may have changed since.
    pub fn object(&self, id: u32) -> Option<&SceneObject> {
        self.document.object(id)
    }

    pub fn selected(&self) -> impl Iterator<Item = &SceneObject> {
        self.selection.iter().filter_map(|id| self.object(*id))
    }

    /// The object that all others are compared with.
    pub fn first_selected(&self) -> Option<&SceneObject> {
        self.object(*self.selection.first()?)
    }

    /// Like [`Workspace::first_selected`], with what a copy takes from its scene.
    pub fn first_whole(&self) -> Option<Cow<'_, SceneObject>> {
        Some(self.document.whole(self.first_selected()?))
    }

    /// The selected objects with everything that they have.
    pub fn selected_whole(&self) -> impl Iterator<Item = Cow<'_, SceneObject>> {
        self.selected().map(|object| self.document.whole(object))
    }

    /// "Lantern", or "3 objects".
    pub fn selection_name(&self) -> String {
        match self.selection.as_slice() {
            [id] => self.object(*id).map_or(String::new(), |object| object.name.clone()),
            many => format!("{} objects", many.len()),
        }
    }

    /// Selects an object of the scene, and shows its values if a game runs.
    pub fn select(&mut self, id: Option<u32>) {
        self.selection = id.into_iter().collect();
        self.watch_selection();
    }

    pub fn toggle_selected(&mut self, id: u32) {
        match self.selection.iter().position(|other| *other == id) {
            Some(place) => _ = self.selection.remove(place),
            None => self.selection.push(id),
        }
        self.watch_selection();
    }

    pub fn watch_selection(&mut self) {
        let first = self.selection.first().copied();
        let running = self.run.moment().zip(first).and_then(|(moment, first)| {
            let origins = Origins::new(&self.document, moment);
            moment.objects.iter().find(|object| origins.origin(object) == Some(first))
        });
        let running = running.map(|object| object.id);
        self.run.watch(running);
    }

    /// Selects an object of the running game, which may not be in the scene.
    pub fn select_running(&mut self, id: Option<u64>) {
        let origin = self.run.moment().and_then(|moment| {
            let found = moment.objects.iter().find(|object| Some(object.id) == id)?;
            self.origin(moment, found)
        });
        self.selection = origin.into_iter().collect();
        self.run.watch(id);
    }

    /// Adds an object with these components, and selects it. Every new object has
    /// a place. `position` is relative to the parent.
    pub fn add_object(
        &mut self,
        name: &str,
        parent: Option<u32>,
        position: At,
        parts: Vec<Part>,
    ) -> u32 {
        self.add_object_with(name, parent, position, parts, Vec::new())
    }

    /// Like [`Workspace::add_object`], together with other changes.
    pub fn add_object_with(
        &mut self,
        name: &str,
        parent: Option<u32>,
        position: At,
        parts: Vec<Part>,
        more: Vec<Change>,
    ) -> u32 {
        let place = Part {
            component: "place".to_owned(),
            fields: vec![("position".to_owned(), stage::vector(position))],
        };
        let object = SceneObject {
            id: self.document.new_id(),
            name: self.document.free_name(name),
            from: None,
            parent,
            parts: std::iter::once(place).chain(parts).collect(),
        };
        let id = object.id;
        let end = self.document.scene().objects.len();
        let changes = std::iter::once(Change::Insert(vec![(end, object)])).chain(more);
        self.document.apply(&format!("Add {name}"), changes);
        self.selection = vec![id];
        id
    }

    pub fn delete_selected(&mut self) {
        let name = format!("Delete {}", self.selection_name());
        let ids = self.document.with_contents(&self.selection);
        self.document.apply(&name, [Change::Remove(ids)]);
        self.selection.clear();
    }

    /// Adds copied objects, and selects them. Returns whether the text was one.
    /// `at` is where their middle goes, if not where they were copied.
    pub fn paste(&mut self, text: &str, at: Option<At>) -> bool {
        if let Some(reason) = self.document.cycle_in(text) {
            self.complain(reason);
            return true;
        }
        let gesture = self.new_gesture();
        if !self.add_copies(text, "Paste", Some(gesture)) {
            return false;
        }
        let Some(at) = at else { return true };
        self.update_stage();
        let moved = self.document.outermost(&self.selection);
        let centers: Vec<At> = moved.iter().map(|id| self.stage.bounds(*id).center).collect();
        let middle = [0, 1].map(|axis| {
            let values = || centers.iter().map(|center| center[axis]);
            (values().fold(f64::MAX, f64::min) + values().fold(f64::MIN, f64::max)) / 2.0
        });
        let place = |id: &u32| {
            let position = self.stage.position(*id);
            let goal = [0, 1].map(|axis| position[axis] + at[axis] - middle[axis]);
            (*id, goal)
        };
        let goals: Vec<(u32, At)> = moved.iter().map(place).collect();
        let changes = self.stage.move_all(&self.document, &goals, None);
        self.document.apply_during(gesture, "Paste", changes);
        true
    }

    pub fn duplicate_selected(&mut self, gesture: Option<u64>) {
        let text = self.document.copy(&self.selection);
        let name = format!("Duplicate {}", self.selection_name());
        self.add_copies(&text, &name, gesture);
    }

    fn add_copies(&mut self, text: &str, name: &str, gesture: Option<u64>) -> bool {
        // Next to the selected object, not inside of it.
        let parent = self.selection.first().and_then(|id| self.document.parent(*id));
        let Some((change, new)) = self.document.paste(text, parent) else { return false };
        self.apply(name, vec![change], gesture);
        self.selection = new;
        true
    }
}

/// Reads what was typed into a field. Returns nothing if it does not fit.
pub fn check(kind: &FieldKind, text: &str) -> Option<String> {
    use lindworm_world::{
        Angle, Cells, Color, Fx, Layers, Path, Points, Vec2, list_item, split_list,
    };
    match kind {
        FieldKind::Number => stage::check::<Fx>(text),
        FieldKind::Whole => stage::check::<i64>(text),
        FieldKind::Vector => stage::check::<Vec2>(text),
        FieldKind::Angle => stage::check::<Angle>(text),
        FieldKind::Color => stage::check::<Color>(text),
        FieldKind::Switch => stage::check::<bool>(text),
        FieldKind::Tiles => stage::check::<Cells>(text),
        FieldKind::Points => stage::check::<Points>(text),
        FieldKind::Path => stage::check::<Path>(text),
        FieldKind::Layers => stage::check::<Layers>(text),
        FieldKind::List(inner) => {
            let items = split_list(text)?;
            let items: Option<Vec<String>> = items.iter().map(|item| check(inner, item)).collect();
            Some(items?.iter().map(|item| list_item(item)).collect::<Vec<_>>().join(", "))
        }
        _ => Some(text.to_owned()),
    }
}

/// The fields that these changes set, if all of them are ones that the stage can follow.
fn followable(changes: &[Change]) -> Option<Vec<Followed>> {
    let followed = |change: &Change| match change {
        Change::SetField { object, component, field, value }
            if value.is_some() && can_follow(component, field) =>
        {
            let (component, field) = (component.clone(), field.clone());
            Some(Followed { object: *object, component, field })
        }
        _ => None,
    };
    changes.iter().map(followed).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::trial::Bench;

    /// The components of an object, in their order.
    fn components(workspace: &Workspace, id: u32) -> Vec<String> {
        let object = workspace.document.scene().get(id).unwrap();
        object.parts.iter().map(|part| part.component.clone()).collect()
    }

    #[test]
    fn components_can_be_put_in_order_and_copied() {
        let mut bench = Bench::empty("order", "Order");
        let workspace = &mut bench.workspace;
        let first = workspace.add_object("First", None, [0.0; 2], Vec::new());
        for component in ["shape", "collider", "body"] {
            workspace.add_component(component);
        }
        workspace.put_component("body", Some("shape"));
        assert_eq!(components(workspace, first), ["place", "body", "shape", "collider"]);
        workspace.put_component("body", None);
        assert_eq!(components(workspace, first), ["place", "shape", "collider", "body"]);
        let before = workspace.document.revision();
        workspace.put_component("shape", Some("collider"));
        assert_eq!(workspace.document.revision(), before, "it is there already");

        workspace.set_fields("shape", "corner", vec![(first, "0.25".to_owned())], None);
        let copied = Workspace::copied_component(&workspace.copy_component("shape").unwrap());
        let copied = copied.unwrap();
        assert!(Workspace::copied_component(&workspace.document.copy(&[first])).is_none());

        // The first one has it already, with another value.
        workspace.set_fields("shape", "corner", vec![(first, "0.5".to_owned())], None);
        let second = workspace.add_object("Second", None, [0.0; 2], Vec::new());
        workspace.selection = vec![first, second];
        workspace.paste_component(&copied);
        for id in [first, second] {
            let object = workspace.document.scene().get(id).unwrap();
            assert_eq!(object.part("shape").unwrap().field("corner"), Some("0.25"));
        }
        assert_eq!(components(workspace, first), ["place", "shape", "collider", "body"]);

        workspace.selection = vec![second];
        workspace.remove_component("place");
        workspace.add_component("place");
        assert_eq!(components(workspace, second), ["place", "shape"], "a place goes first");
        workspace.undo();
        workspace.undo();
        assert_eq!(components(workspace, second), ["place", "shape"]);
    }

    /// What a copy takes from its scene stays, and its position is never given up.
    #[test]
    fn a_copy_keeps_the_components_of_its_scene() {
        let mut bench = Bench::empty("copy", "Copy");
        let workspace = &mut bench.workspace;
        workspace.new_scene("lamp", "scenes").unwrap();
        workspace.add_object("Unused", None, [0.0; 2], Vec::new());
        workspace.delete_selected();
        let top = workspace.document.scene().objects[0].id;
        workspace.selection = vec![top];
        workspace.add_component("shape");
        workspace.show_scene("main");
        workspace.place_copy("lamp", None, [2.0, 1.0]);
        let copy = workspace.selection[0];

        let before = workspace.document.revision();
        workspace.add_component("shape");
        workspace.remove_component("shape");
        assert_eq!(workspace.document.revision(), before);
        assert!(workspace.notice.as_ref().unwrap().text.contains("comes from the scene lamp"));
        assert_eq!(components(workspace, copy), ["place"]);

        workspace.set_fields("shape", "size", vec![(copy, "2 2".to_owned())], None);
        workspace.set_fields("place", "angle", vec![(copy, "90".to_owned())], None);
        assert_eq!(components(workspace, copy), ["place", "shape"]);
        workspace.use_defaults("shape", &["size".to_owned()]);
        workspace.use_defaults("place", &["position".to_owned(), "angle".to_owned()]);
        assert_eq!(components(workspace, copy), ["place"]);
        let place = workspace.document.scene().get(copy).unwrap().part("place").unwrap();
        assert_eq!(place.fields, [("position".to_owned(), "2 1".to_owned())]);

        // What it has in addition can go again.
        workspace.add_component("body");
        workspace.remove_component("body");
        assert_eq!(components(workspace, copy), ["place"]);
    }

    #[test]
    fn taking_the_other_version_tells_why_it_cannot() {
        let mut bench = Bench::empty("other", "Other");
        let workspace = &mut bench.workspace;
        fs::write(bench.root.join(SCENE_FILE), "<<<<<<< HEAD\n").unwrap();
        workspace.look_at_others();
        workspace.add_object("Box", None, [0.0; 2], Vec::new());
        assert!(!workspace.save());
        let asked = workspace.view.dialogs.take();
        let Some(Dialog::Conflict(conflict)) = asked else { panic!("nothing was asked") };
        assert_eq!(conflict, Conflict::Scene(vec!["main.scene".to_owned()]));
        workspace.notice = None;
        workspace.resolve(conflict, Keep::Theirs);
        assert!(workspace.view.dialogs.take().is_none(), "not the same question again");
        let notice = workspace.notice.as_ref().unwrap();
        assert!(notice.is_error && notice.text.contains("main.scene, line 1"), "{}", notice.text);
    }

    /// A scene file with one object of this name.
    fn scene_with(name: &str) -> String {
        format!("lindworm-scene 1\n\nobject 00000001 {name}\n")
    }

    fn first_name(workspace: &Workspace, scene: &str) -> String {
        workspace.document.get(scene).unwrap().objects[0].name.clone()
    }

    #[test]
    fn saving_only_asks_about_what_both_sides_changed() {
        let mut bench = Bench::empty("beside", "Beside");
        let scene = |name: &str| bench.root.join(format!("scenes/{name}.scene"));
        let (main, cave, hut) = (scene("main"), scene("cave"), scene("hut"));
        fs::write(&cave, scene_with("Cave")).unwrap();
        let workspace = &mut bench.workspace;
        workspace.look_at_others();
        workspace.add_object("Box", None, [0.0; 2], Vec::new());

        // Not in the middle of a drag, which would be cut into two steps.
        workspace.is_mouse_held = true;
        fs::write(&hut, scene_with("Hut")).unwrap();
        workspace.look_at_others();
        assert!(workspace.document.get("hut").is_none());
        workspace.is_mouse_held = false;
        fs::remove_file(&hut).unwrap();

        fs::write(&cave, scene_with("Sun")).unwrap();
        assert!(workspace.save(), "nothing was changed on both sides");
        assert_eq!(fs::read_to_string(&cave).unwrap(), scene_with("Sun"));
        assert_eq!(first_name(workspace, "cave"), "Sun");
        assert!(fs::read_to_string(&main).unwrap().contains(" Box\n"));

        // New and removed scenes come and go at once, although something is unsaved.
        workspace.add_object("Ball", None, [0.0; 2], Vec::new());
        fs::write(&hut, scene_with("Hut")).unwrap();
        workspace.look_at_others();
        assert!(workspace.files.iter().any(|entry| entry.path == "scenes/hut.scene"));
        fs::remove_file(&hut).unwrap();
        workspace.look_at_others();
        assert!(workspace.document.get("hut").is_none() && !workspace.is_saved());
        assert!(workspace.view.dialogs.take().is_none());

        // Both change the main scene, and only one of them the cave.
        fs::write(&main, scene_with("Moon")).unwrap();
        fs::write(&cave, scene_with("Cave")).unwrap();
        assert!(!workspace.save());
        let Some(Dialog::Conflict(conflict)) = workspace.view.dialogs.take() else { panic!() };
        assert_eq!(conflict, Conflict::Scene(vec!["main.scene".to_owned()]));
        workspace.resolve(conflict, Keep::Mine);
        assert!(workspace.is_saved() && workspace.view.dialogs.take().is_none());
        assert_eq!(fs::read_to_string(&cave).unwrap(), scene_with("Cave"));
        assert!(fs::read_to_string(&main).unwrap().contains(" Ball\n"));

        // Taking the other version keeps what only the editor changed.
        workspace.add_object("Kite", None, [0.0; 2], Vec::new());
        assert!(workspace.document.open("cave"));
        workspace.add_object("Bat", None, [0.0; 2], Vec::new());
        fs::write(&main, scene_with("Moon")).unwrap();
        assert!(!workspace.save());
        let Some(Dialog::Conflict(conflict)) = workspace.view.dialogs.take() else { panic!() };
        workspace.resolve(conflict, Keep::Theirs);
        assert!(workspace.is_saved());
        assert_eq!(fs::read_to_string(&main).unwrap(), scene_with("Moon"));
        assert!(fs::read_to_string(&cave).unwrap().contains(" Bat\n"));
    }

    #[test]
    fn a_scene_that_is_damaged_while_open_is_a_problem() {
        let mut bench = Bench::empty("damaged-open", "Damaged");
        let workspace = &mut bench.workspace;
        let path = bench.root.join(SCENE_FILE);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, "<<<<<<< HEAD\n").unwrap();
        workspace.look_at_files();
        workspace.look_at_others();
        let problems = |workspace: &Workspace| {
            workspace.findings().into_iter().map(|finding| finding.text).collect::<Vec<_>>()
        };
        assert_eq!(problems(workspace), ["scenes/main.scene is damaged"]);
        let notice = &workspace.notice.as_ref().unwrap().text;
        assert!(notice.starts_with("scenes"), "{notice}");
        workspace.add_object("Box", None, [0.0; 2], Vec::new());
        assert!(!workspace.save(), "it asks first");
        assert_eq!(fs::read_to_string(&path).unwrap(), "<<<<<<< HEAD\n");

        fs::write(&path, text).unwrap();
        workspace.look_at_files();
        assert_eq!(problems(workspace), Vec::<String>::new());
    }

    #[test]
    fn every_problem_of_saving_is_told_and_stays() {
        let mut bench = Bench::empty("unsaved", "Unsaved");
        let workspace = &mut bench.workspace;
        workspace.new_component("Weight", "src").unwrap();
        assert!(workspace.save());
        workspace.code.current().unwrap().edit.insert("//\n");
        workspace.add_object("Box", None, [0.0; 2], Vec::new());
        let in_the_way = ["src/.weight.rs.new", "scenes/.main.scene.new"];
        for path in in_the_way {
            fs::create_dir(bench.root.join(path)).unwrap();
        }
        assert!(!workspace.save());
        let text = workspace.notice.as_ref().unwrap().text.clone();
        assert!(text.contains("weight.rs: ") && text.contains("Cannot save the scene"), "{text}");
        fs::remove_dir(bench.root.join(in_the_way[0])).unwrap();
        assert!(!workspace.save());

        // A change to files cannot keep the scene saved, and says so to the end.
        fs::remove_dir(bench.root.join(in_the_way[1])).unwrap();
        assert!(workspace.save());
        fs::create_dir(bench.root.join(in_the_way[1])).unwrap();
        workspace.new_component("Sway", "src").unwrap();
        workspace.say("Sway added");
        let notice = workspace.notice.as_ref().unwrap();
        assert!(notice.is_error && notice.text.starts_with("Cannot save the scene"));
        workspace.update(Duration::ZERO, |_| Inputs::default());
        workspace.say("Sway added");
        assert_eq!(workspace.notice.as_ref().unwrap().text, "Sway added");
    }

    #[test]
    fn a_hinge_that_hangs_on_itself_is_found_and_repaired() {
        let mut bench = Bench::empty("loose", "Loose");
        let workspace = &mut bench.workspace;
        let door = workspace.add_object("Door", None, [0.0; 2], Vec::new());
        let wall = workspace.add_object("Wall", None, [0.0; 2], Vec::new());
        workspace.selection = vec![door];
        workspace.add_component("hinge");
        workspace.set_fields("hinge", "to", vec![(door, format!("{wall:08x}"))], None);
        assert!(workspace.findings().is_empty());

        workspace.set_fields("hinge", "to", vec![(door, format!("{door:08x}"))], None);
        let findings = workspace.findings();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].text, "The hinge of Door hangs on itself");
        workspace.repair(&findings[0].repair.as_ref().unwrap().1);
        assert!(workspace.findings().is_empty());
        workspace.undo();
        assert_eq!(workspace.findings().len(), 1);
    }
}
