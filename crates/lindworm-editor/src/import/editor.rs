//! Taking maps over in the editor, each one in a single step that undo takes back.

use std::path::{Path, PathBuf};

use super::{Plan, Project, plan, source_of};
use crate::view::Dialog;
use crate::workspace::Workspace;

impl Workspace {
    /// Takes a map of Tiled or LDtk into the project, or reads it again.
    pub fn import_map(&mut self, file: &Path) {
        let components = self.components().to_vec();
        let damaged = self.damaged_files().scenes.keys().cloned().collect();
        let project = Project {
            folder: &self.folder,
            document: &self.document,
            components: &components,
            damaged,
        };
        match plan(&project, file) {
            Ok(found) => self.carry_out(file, found),
            Err(problem) => self.complain(problem),
        }
    }

    fn carry_out(&mut self, file: &Path, plan: Plan) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Plan { files, changes, scenes, notes } = plan;
        let is_new = !files.is_empty() || !changes.is_empty();
        if is_new {
            let result = self.change_files(&format!("Read {name}"), files, changes);
            if self.check_done(result).is_none() {
                return;
            }
        }
        if let Some(scene) = scenes.iter().find(|scene| *scene == self.document.name()) {
            self.show_scene(&scene.clone());
        } else if let Some(scene) = scenes.first() {
            self.show_scene(scene);
        }
        if !notes.is_empty() {
            let title = if is_new { format!("{name} was read") } else { name };
            self.view.dialogs.open(Dialog::Imported { title, notes });
        } else if is_new {
            self.say_with_undo(format!("{name} was read"));
        } else {
            self.say(format!("{name} has nothing new"));
        }
    }

    /// The map that the open scene came from.
    pub fn map_of_scene(&self) -> Option<PathBuf> {
        source_of(&self.folder, &self.document, self.document.name())
    }

    pub fn read_map_again(&mut self) {
        match self.map_of_scene() {
            Some(file) => self.import_map(&file),
            None => self.complain("This scene did not come from a map.".to_owned()),
        }
    }
}
