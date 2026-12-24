//! Everything about the project that is open. The panels show it, and
//! [`actions`](crate::actions) change it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lindworm_document::{Change, Damaged, Document, SaveError, SceneFile};
use lindworm_link::{ComponentInfo, FieldKind};
use lindworm_world::{Part, Scene, SceneObject};

use crate::actions::Request;
use crate::browse::Browse;
use crate::code::mentions::CodeMentions;
use crate::code::{CodeFiles, find};
use crate::filing::FileSteps;
use crate::marks::{Mark, Marks};
use crate::names;
use crate::pictures::PictureFiles;
use crate::project::{Builder, Exporter, FileEntry, Folder, OwnCode, SCENE_FILE};
use crate::run::{Phase, Run};
use crate::runs::{Player, Runs, Summary, code_stamp};
use crate::safety::{SafetyCopy, Unsaved};
use crate::stage::{self, Stage};
use crate::view::{Dialog, ViewState};

/// How often to look for files that other programs changed.
const REFRESH_EVERY: Duration = Duration::from_secs(1);
/// In ticks. A shorter run is only saved if it crashed.
const SHORTEST_RUN: u32 = 30;
/// In front of a copied component, which otherwise looks like a scene.
const COPIED_COMPONENT: &str = "lindworm-component\n";

/// The three ways to arrange the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Scene,
    Code,
    Play,
}

/// What another program wrote to while it has unsaved changes here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Conflict {
    Scene,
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
    Box,
    Round,
    Text,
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

pub struct Workspace {
    pub folder: Folder,
    pub document: Document,
    file: SceneFile,
    pub stage: Stage,
    stage_revision: u64,
    /// The selected objects of the scene.
    pub selection: Vec<u32>,
    pub marks: Marks,
    /// The locked objects with everything inside of them.
    locked: HashSet<u32>,
    pub builder: Builder,
    pub exporter: Exporter,
    pub run: Run,
    /// The saved runs, from the newest to the oldest.
    pub runs: Vec<Summary>,
    pub code: CodeFiles,
    /// Everything in the project's folder.
    pub files: Vec<FileEntry>,
    pub pictures: PictureFiles,
    /// The code files relative to `src`.
    pub code_files: Vec<String>,
    pub own_code: Vec<OwnCode>,
    /// The pictures and animations that the code names.
    pub code_mentions: CodeMentions,
    /// Whether the user is looking for pictures to add.
    pub browse: Option<Browse<Vec<PathBuf>>>,
    pub file_steps: FileSteps,
    pub safety: SafetyCopy,
    refreshed: Instant,
    /// The components of the blocks, for when there is no game yet.
    blocks: Vec<ComponentInfo>,
    pub screen: Screen,
    pub focus: Focus,
    pub tool: Tool,
    pub snap: bool,
    pub notice: Option<Notice>,
    pub view: ViewState,
    gestures: u64,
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
        let folder = Folder::open(root)?;
        let (file, document) = SceneFile::open(&folder.scene(), &folder.animations())?;
        let marks = Marks::open(folder.working_folder().join("marks"));
        let files = folder.files();
        let mut pictures = PictureFiles::default();
        pictures.refresh(&folder, &files);
        let mut workspace = Workspace {
            stage: Stage::new(document.scene()),
            stage_revision: document.revision(),
            builder: builder(folder.clone()),
            exporter: Exporter::new(folder.clone()),
            run: Run::new(folder.root()),
            runs: Runs::of(&folder).summaries(&[]),
            files,
            pictures,
            code_files: folder.code_files(),
            own_code: folder.own_code(),
            code_mentions: CodeMentions::default(),
            browse: None,
            file_steps: FileSteps::default(),
            safety: SafetyCopy::new(folder.working_folder().join("unsaved")),
            blocks: lindworm_link::describe::<stage::World>(),
            document,
            file,
            folder,
            selection: Vec::new(),
            code: CodeFiles::default(),
            refreshed: Instant::now(),
            screen: Screen::Scene,
            focus: Focus::Panels,
            tool: Tool::Select,
            snap: true,
            notice: None,
            view: ViewState::default(),
            gestures: 0,
            marks,
            locked: HashSet::new(),
        };
        workspace.look_at_marks();
        workspace.look_at_code();
        let saved = |path: &str| match path {
            SCENE_FILE => Some(workspace.document.scene().write()),
            path => workspace.folder.read(path).ok(),
        };
        match workspace.safety.left_behind(saved) {
            Some(rescue) => workspace.view.dialogs.open(Dialog::Rescue(rescue)),
            // It is in the files already. Once they change, it would look new.
            None => workspace.safety.clear(),
        }
        Ok(workspace)
    }

    fn look_at_marks(&mut self) {
        let scene = self.document.scene();
        self.stage = Stage::without(scene, self.marks.with_contents(Mark::Hidden, scene));
        self.locked = self.marks.with_contents(Mark::Locked, scene);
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

    /// Call it every frame. `input` is what the player does now.
    pub fn update(&mut self, elapsed: Duration, input: u64) {
        self.update_stage();
        if let Some(program) = self.builder.update() {
            self.run.change_program(program);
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
        self.run.update(elapsed, input);
        self.keep_run();
        if self.focus == Focus::Game && self.run.phase() != Phase::Running {
            self.focus = Focus::Panels;
        }
        // What was selected before the run started, or before it was repeated.
        if self.run.watched().is_none() && !self.selection.is_empty() {
            self.watch_selection();
        }
        if self.refreshed.elapsed() > REFRESH_EVERY {
            self.refreshed = Instant::now();
            self.look_at_files();
            self.look_at_others();
        }
        if self.safety.is_due() {
            self.update_safety_copy();
        }
    }

    fn unsaved(&self) -> Unsaved {
        let scene = (!self.is_scene_saved()).then(|| self.document.scene().write());
        let files = self.code.open.iter().filter(|file| !file.is_saved());
        let code = files.map(|file| (file.name.clone(), file.edit.text().to_owned()));
        Unsaved { scene, code: code.collect() }
    }

    /// Does nothing until the user has decided about what was left behind.
    pub fn update_safety_copy(&mut self) {
        if !self.view.dialogs.has_rescue() {
            let unsaved = self.unsaved();
            self.safety.write(unsaved);
        }
    }

    /// Puts back what was not saved. It can be undone, and still has to be saved.
    pub fn bring_back(&mut self, unsaved: &Unsaved) -> Result<(), String> {
        if let Some(text) = &unsaved.scene {
            let scene = Scene::parse(text).map_err(|error| format!("The scene: {error}"))?;
            self.document.replace("Bring back the scene", scene);
        }
        for (name, text) in &unsaved.code {
            match self.code.show(&self.folder, name) {
                Ok(file) => file.edit.replace(0..file.edit.text().len(), text),
                // The file itself is gone.
                Err(_) => self
                    .folder
                    .write(&format!("src/{name}"), text)
                    .map_err(|error| format!("{name}: {error}"))?,
            }
        }
        if unsaved.scene.is_none() {
            self.screen = Screen::Code;
        }
        self.look_at_files();
        Ok(())
    }

    /// Follows what other programs, such as an AI, did to the scene and the runs.
    fn look_at_others(&mut self) {
        if self.is_scene_saved() {
            match self.file.take_from_disk(&mut self.document) {
                Ok(true) => self.say_with_undo("Another program changed the scene"),
                Ok(false) => {}
                Err(problem) => self.complain(problem),
            }
        }
        let runs = Runs::of(&self.folder).summaries(&self.runs);
        let newest = runs.first().filter(|run| run.player == Player::Ai);
        if let Some(run) = newest.filter(|run| !self.runs.contains(run)) {
            let what = if run.note.is_empty() { &run.listed.name } else { &run.note };
            self.say(format!("The AI played: {what}"));
        }
        self.runs = runs;
    }

    /// Saves what the user played, for later and for an AI.
    fn keep_run(&mut self) {
        let Some(mut kept) = self.run.take_kept() else { return };
        if kept.run.ticks() < SHORTEST_RUN && kept.run.crash.is_none() {
            return;
        }
        kept.run.code = code_stamp(&self.folder);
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

    /// Shows a saved run from its start.
    pub fn open_run(&mut self, name: &str) {
        match Runs::of(&self.folder).load(name) {
            Ok(run) => {
                self.run.open(&run);
                self.screen = Screen::Play;
                self.focus = Focus::Panels;
                self.view.show_timeline();
                if run.code != code_stamp(&self.folder) {
                    self.say("The code changed since this run, so it can go differently");
                }
            }
            Err(problem) => self.complain(problem),
        }
    }

    /// Follows changes of the document.
    pub fn update_stage(&mut self) {
        if self.stage_revision == self.document.revision() {
            return;
        }
        self.stage_revision = self.document.revision();
        self.look_at_marks();
        let scene = self.document.scene();
        self.selection.retain(|id| scene.get(*id).is_some());
        if self.run.phase() != Phase::Stopped {
            self.run.change_scene(scene.write());
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.notify(text.into(), false, None);
    }

    pub fn complain(&mut self, text: impl Into<String>) {
        self.notify(text.into(), true, None);
    }

    /// Tells what the last step did, with a button that takes it back.
    pub fn say_with_undo(&mut self, text: impl Into<String>) {
        let step = self.document.next_undo().map(|step| step.name.to_owned());
        self.notify(text.into(), false, step);
    }

    fn notify(&mut self, text: String, is_error: bool, step: Option<String>) {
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
                self.view.marked_file().filter(is_there).map_or(Subject::Nothing, Subject::File)
            }
            Focus::Component => {
                let is_there = |component: &String| {
                    self.first_selected().is_some_and(|object| object.part(component).is_some())
                };
                let marked = self.view.marked_component().filter(is_there);
                marked.map_or(Subject::Nothing, Subject::Component)
            }
            _ => Subject::Objects,
        }
    }

    // Files

    pub fn is_saved(&self) -> bool {
        self.file.is_saved(&self.document) && self.code.are_saved()
    }

    /// What is wrong with the files of these pictures.
    pub fn damaged_sheets(&self) -> &Damaged {
        self.file.damaged()
    }

    pub fn is_scene_saved(&self) -> bool {
        self.file.is_saved(&self.document)
    }

    /// Returns whether everything is saved now.
    pub fn save(&mut self) -> bool {
        // One file that cannot be saved is no reason to leave out the others.
        let mut conflict = None;
        let mut problem = None;
        for file in self.code.open.iter_mut().filter(|file| !file.is_saved()) {
            if file.is_changed_elsewhere() {
                conflict = conflict.or_else(|| Some(Conflict::Code(file.name.clone())));
            } else {
                problem = problem.or(file.save().err());
            }
        }
        if !self.is_scene_saved() {
            match self.file.save(&self.document) {
                Ok(()) => {}
                Err(SaveError::Changed) => conflict = conflict.or(Some(Conflict::Scene)),
                Err(error) => problem = Some(format!("Cannot save the scene: {error}")),
            }
        }
        if let Some(problem) = problem {
            self.complain(problem);
        } else if conflict.is_none() {
            self.say("Saved");
        }
        if let Some(conflict) = conflict {
            self.view.dialogs.open(Dialog::Conflict(conflict));
        }
        self.is_saved()
    }

    /// Ends a conflict, and saves the rest.
    pub fn resolve(&mut self, conflict: Conflict, keep: Keep) {
        let result = match (conflict, keep) {
            (Conflict::Scene, Keep::Mine) => {
                let result = self.file.overwrite(&self.document);
                result.map_err(|error| format!("Cannot save the scene: {error}"))
            }
            (Conflict::Scene, Keep::Theirs) => {
                self.file.take_from_disk(&mut self.document).map(|_| ())
            }
            (Conflict::Code(name), keep) => {
                let Some(file) = self.code.open.iter_mut().find(|file| file.name == name) else {
                    return;
                };
                match keep {
                    Keep::Mine => file.overwrite(),
                    Keep::Theirs => {
                        file.take_from_disk();
                        Ok(())
                    }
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
            let line = text[..start].matches('\n').count() as u32 + 1;
            let column = text[..start].rsplit('\n').next()?.chars().count() as u32 + 1;
            Some((file.to_owned(), line, column))
        };
        // A module or a table means the component.
        let own = self.own_code.iter().find(|own| own.module == name && own.exists);
        if let Some(own) = own {
            let text = self.code_text(&own.file);
            let type_name = names::type_name(name);
            return place(&own.file, &text, &type_name).or(Some((own.file.clone(), 1, 1)));
        }
        let elsewhere = self.code_files.iter().filter(|file| **file != here.name);
        place(&here.name, here.edit.text(), name).or_else(|| {
            elsewhere.into_iter().find_map(|file| place(file, &self.code_text(file), name))
        })
    }

    /// The name in the code that the cursor is in or next to.
    pub fn name_at_cursor(&self) -> Option<&str> {
        let edit = &self.code.open.get(self.code.current)?.edit;
        let word = &edit.text()[edit.word_at(edit.cursor())];
        word.starts_with(|first: char| first.is_alphabetic() || first == '_').then_some(word)
    }

    /// The text of a code file, with the changes that are not saved yet.
    pub fn code_text(&self, file: &str) -> String {
        match self.code.open.iter().find(|open| open.name == file) {
            Some(open) => open.edit.text().to_owned(),
            None => self.folder.read(&format!("src/{file}")).unwrap_or_default(),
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
            let found = self.document.scene().get(*object);
            let has = |name| found.is_some_and(|object| object.part(name).is_some());
            let mut fields = Vec::new();
            // A new collider fits the shape that is already there.
            if component == "collider"
                && let Some(shape) = found.and_then(|object| object.part("shape"))
            {
                fields.extend_from_slice(&shape.fields);
                fields.retain(|(name, _)| name == "form" || name == "size");
            }
            // A place belongs at the top.
            let end = found.map_or(0, |object| object.parts.len());
            let place = if component == "place" { 0 } else { end };
            let part = Part { component: component.to_owned(), fields };
            let mut changes = vec![Change::AddPart { object: *object, place, part }];
            // A hinge only holds things that move.
            if component == "hinge" && !has("body") {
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
        let remove =
            |object: &u32| Change::RemovePart { object: *object, component: component.to_owned() };
        let changes: Vec<Change> = self.selection.iter().map(remove).collect();
        let shown = names::title(component);
        if self.document.apply(&format!("Remove {shown}"), changes) {
            self.say_with_undo(format!("{shown} removed from {}", self.selection_name()));
        }
    }

    /// A component of the first selected object, as text for the clipboard.
    pub fn copy_component(&self, component: &str) -> Option<String> {
        let part = self.first_selected()?.part(component)?.clone();
        let object =
            SceneObject { id: 1, name: component.to_owned(), parent: None, parts: vec![part] };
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
    /// end.
    pub fn put_component(&mut self, component: &str, before: Option<&str>) {
        let mut changes = Vec::new();
        for object in &self.selection {
            let Some(found) = self.document.scene().get(*object) else { continue };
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

    fn apply(&mut self, name: &str, changes: Vec<Change>, gesture: Option<u64>) {
        match gesture {
            Some(gesture) => self.document.apply_during(gesture, name, changes),
            None => self.document.apply(name, changes),
        };
    }

    /// Gives these fields of all selected objects their defaults.
    pub fn use_defaults(&mut self, component: &str, fields: &[String]) {
        let mut changes = Vec::new();
        for object in &self.selection {
            changes.extend(fields.iter().map(|field| Change::SetField {
                object: *object,
                component: component.to_owned(),
                field: field.clone(),
                value: None,
            }));
        }
        self.document.apply("Use the defaults", changes);
    }

    // Objects

    /// A number for something that goes on for a while, such as a drag.
    pub fn new_gesture(&mut self) -> u64 {
        self.gestures += 1;
        self.gestures
    }

    /// The object that all others are compared with.
    pub fn first_selected(&self) -> Option<&SceneObject> {
        self.document.scene().get(*self.selection.first()?)
    }

    /// "Lantern", or "3 objects".
    pub fn selection_name(&self) -> String {
        match self.selection.as_slice() {
            [id] => {
                self.document.scene().get(*id).map_or(String::new(), |object| object.name.clone())
            }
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
        let objects = self.run.moment().map(|moment| moment.objects.as_slice()).unwrap_or_default();
        let running = objects.iter().find(|object| first.is_some() && object.scene_id == first);
        let running = running.map(|object| object.id);
        self.run.watch(running);
    }

    /// Selects an object of the running game, which may not be in the scene.
    pub fn select_running(&mut self, id: Option<u64>) {
        let objects = self.run.moment().map(|moment| moment.objects.as_slice()).unwrap_or_default();
        let found = objects.iter().find(|object| Some(object.id) == id);
        let scene_id = found.and_then(|object| object.scene_id);
        let is_known = |id: &u32| self.document.scene().get(*id).is_some();
        self.selection = scene_id.filter(is_known).into_iter().collect();
        self.run.watch(id);
    }

    /// Adds an object with these components, and selects it. Every new object has
    /// a place. `position` is relative to the parent.
    pub fn add_object(
        &mut self,
        name: &str,
        parent: Option<u32>,
        position: [f32; 2],
        parts: Vec<Part>,
    ) -> u32 {
        self.add_object_with(name, parent, position, parts, Vec::new())
    }

    /// Like [`Workspace::add_object`], together with other changes.
    pub fn add_object_with(
        &mut self,
        name: &str,
        parent: Option<u32>,
        position: [f32; 2],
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
    pub fn paste(&mut self, text: &str, at: Option<[f32; 2]>) -> bool {
        let gesture = self.new_gesture();
        if !self.add_copies(text, "Paste", Some(gesture)) {
            return false;
        }
        let Some(at) = at else { return true };
        self.update_stage();
        let moved = self.document.outermost(&self.selection);
        let centers: Vec<[f32; 2]> = moved.iter().map(|id| self.stage.bounds(*id).center).collect();
        let middle = [0, 1].map(|axis| {
            let values = || centers.iter().map(|center| center[axis]);
            (values().fold(f32::MAX, f32::min) + values().fold(f32::MIN, f32::max)) / 2.0
        });
        let place = |(id, center): (&u32, &[f32; 2])| {
            let goal = [0, 1].map(|axis| center[axis] + at[axis] - middle[axis]);
            self.stage.move_to(&self.document, *id, goal)
        };
        let changes: Vec<Change> = moved.iter().zip(&centers).map(place).collect();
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

    /// Reads what was typed into a field. Returns nothing if it does not fit.
    pub fn check(&self, kind: &FieldKind, text: &str) -> Option<String> {
        use lindworm_world::{Angle, Color, Fx, Vec2};
        match kind {
            FieldKind::Number => stage::check::<Fx>(text),
            FieldKind::Whole => stage::check::<i64>(text),
            FieldKind::Vector => stage::check::<Vec2>(text),
            FieldKind::Angle => stage::check::<Angle>(text),
            FieldKind::Color => stage::check::<Color>(text),
            FieldKind::Switch => stage::check::<bool>(text),
            _ => Some(text.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The components of an object, in their order.
    fn components(workspace: &Workspace, id: u32) -> Vec<String> {
        let object = workspace.document.scene().get(id).unwrap();
        object.parts.iter().map(|part| part.component.clone()).collect()
    }

    #[test]
    fn components_can_be_put_in_order_and_copied() {
        let root = std::env::temp_dir().join(format!("lindworm-order-{}", std::process::id()));
        Folder::create(&root, "Order").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        let first = workspace.add_object("First", None, [0.0; 2], Vec::new());
        for component in ["shape", "collider", "body"] {
            workspace.add_component(component);
        }
        workspace.put_component("body", Some("shape"));
        assert_eq!(components(&workspace, first), ["place", "body", "shape", "collider"]);
        workspace.put_component("body", None);
        assert_eq!(components(&workspace, first), ["place", "shape", "collider", "body"]);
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
        assert_eq!(components(&workspace, first), ["place", "shape", "collider", "body"]);

        workspace.selection = vec![second];
        workspace.remove_component("place");
        workspace.add_component("place");
        assert_eq!(components(&workspace, second), ["place", "shape"], "a place goes first");
        workspace.undo();
        workspace.undo();
        assert_eq!(components(&workspace, second), ["place", "shape"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_hinge_that_hangs_on_itself_is_found_and_repaired() {
        let root = std::env::temp_dir().join(format!("lindworm-loose-{}", std::process::id()));
        Folder::create(&root, "Loose").unwrap();
        let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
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
        std::fs::remove_dir_all(root).unwrap();
    }
}
