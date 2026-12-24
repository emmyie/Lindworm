use std::path::PathBuf;
use std::{fs, io};

use lindworm_document::write_file;
use lindworm_ui::TextEdit;

use super::highlight::{Token, highlight};
use crate::project::Folder;
use crate::project::files::moved;

/// One open file.
pub struct CodeFile {
    /// Relative to `src`.
    pub name: String,
    path: PathBuf,
    pub edit: TextEdit,
    /// What the file on disk contains, as far as the editor knows.
    saved: String,
    highlighted: String,
    tokens: Vec<Vec<Token>>,
    /// Scroll to the cursor when the file is shown next.
    pub must_show_cursor: bool,
    /// How far long lines are moved to the left, in points.
    pub shift: f32,
}

impl CodeFile {
    pub fn is_saved(&self) -> bool {
        self.edit.text() == self.saved
    }

    /// Whether a line, counted from 1, is still what was saved. If not, problems
    /// that the compiler found there may be solved already.
    pub fn is_same_line(&self, line: u32) -> bool {
        let place = line.saturating_sub(1) as usize;
        self.edit.text().lines().nth(place) == self.saved.lines().nth(place)
    }

    /// The text, and the colored parts of every line of it.
    pub fn highlighted(&mut self) -> (&str, &[Vec<Token>]) {
        if self.highlighted != self.edit.text() || self.tokens.is_empty() {
            self.edit.text().clone_into(&mut self.highlighted);
            self.tokens = highlight(&self.highlighted);
        }
        (self.edit.text(), &self.tokens)
    }

    /// Puts the cursor at a line and a column, both from 1.
    pub fn go_to(&mut self, line: u32, column: u32) {
        let text = self.edit.text();
        let start: usize =
            text.split_inclusive('\n').take(line.saturating_sub(1) as usize).map(str::len).sum();
        let in_line = text[start..].lines().next().unwrap_or_default();
        let column = column.saturating_sub(1) as usize;
        let offset = in_line.char_indices().nth(column).map_or(in_line.len(), |(place, _)| place);
        self.edit.move_to(start + offset, false);
        self.must_show_cursor = true;
    }

    /// Nothing if the file is gone.
    ///
    /// # Errors
    ///
    /// If it cannot be read, for example because it is no text.
    fn on_disk(&self) -> Result<Option<String>, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(Some(text.replace("\r\n", "\n"))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{}: {error}", self.name)),
        }
    }

    /// Whether another program wrote something else since the file was opened or
    /// saved. A deleted file does not count, because saving loses nothing then.
    pub fn is_changed_elsewhere(&self) -> bool {
        match self.on_disk() {
            Ok(Some(on_disk)) => on_disk != self.saved,
            Ok(None) => false,
            Err(_) => true,
        }
    }

    pub fn save(&mut self) -> Result<(), String> {
        if self.is_changed_elsewhere() {
            let name = &self.name;
            return Err(format!(
                "{name} was changed by another program. Save it to choose what to keep."
            ));
        }
        self.write().map_err(|error| format!("{}: {error}", self.name))
    }

    fn write(&mut self) -> io::Result<()> {
        write_file(&self.path, self.edit.text().as_bytes())?;
        self.edit.text().clone_into(&mut self.saved);
        Ok(())
    }

    /// Saves over what another program wrote.
    pub fn overwrite(&mut self) -> Result<(), String> {
        self.write().map_err(|error| format!("{}: {error}", self.name))
    }

    /// Replaces the text with what another program wrote. It can be undone.
    pub fn take_from_disk(&mut self) -> Result<(), String> {
        let Some(on_disk) = self.on_disk()? else { return Ok(()) };
        self.edit.replace(0..self.edit.text().len(), &on_disk);
        self.edit.move_to(0, false);
        self.must_show_cursor = true;
        self.saved = on_disk;
        Ok(())
    }

    /// Takes over what another program wrote, unless there are changes here.
    fn refresh(&mut self) {
        let Ok(Some(on_disk)) = self.on_disk() else { return };
        if on_disk != self.saved && self.is_saved() {
            let cursor = self.edit.cursor();
            self.edit = TextEdit::new(on_disk.as_str());
            self.edit.move_to(cursor.min(on_disk.len()), false);
            self.saved = on_disk;
        }
    }
}

/// The line and the column of a byte position, both from 1, as [`CodeFile::go_to`]
/// takes them.
pub fn line_and_column(text: &str, place: usize) -> (u32, u32) {
    let before = &text[..place];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or_default().chars().count() as u32 + 1;
    (line, column)
}

/// The open files, shown as tabs.
#[derive(Default)]
pub struct OpenCode {
    pub open: Vec<CodeFile>,
    pub current: usize,
}

impl OpenCode {
    pub fn current(&mut self) -> Option<&mut CodeFile> {
        self.open.get_mut(self.current)
    }

    /// Shows a file, and opens it first if needed.
    pub fn show(&mut self, folder: &Folder, name: &str) -> Result<&mut CodeFile, String> {
        let found = self.open.iter().position(|file| file.name == name);
        self.current = match found {
            Some(place) => place,
            None => {
                let text = fs::read_to_string(folder.code_path(name));
                let text = text.map_err(|error| format!("{name}: {error}"))?;
                self.add(folder, name, text.replace("\r\n", "\n"));
                self.open.len() - 1
            }
        };
        Ok(&mut self.open[self.current])
    }

    /// Shows a file with a text that is not saved. It does not matter whether the
    /// file is there and can be read. Saving it asks first if something would be lost.
    pub fn show_unsaved(&mut self, folder: &Folder, name: &str, text: &str) {
        if self.show(folder, name).is_err() {
            self.add(folder, name, String::new());
            self.current = self.open.len() - 1;
        }
        let edit = &mut self.open[self.current].edit;
        edit.replace(0..edit.text().len(), text);
    }

    fn add(&mut self, folder: &Folder, name: &str, text: String) {
        self.open.push(CodeFile {
            name: name.to_owned(),
            path: folder.code_path(name),
            edit: TextEdit::new(text.as_str()),
            saved: text,
            highlighted: String::new(),
            tokens: Vec::new(),
            must_show_cursor: true,
            shift: 0.0,
        });
    }

    pub fn close(&mut self, place: usize) {
        self.open.remove(place);
        if self.current > place || self.current == self.open.len() {
            self.current = self.current.saturating_sub(1);
        }
    }

    /// Closes the files that are gone. What was never saved stays open.
    pub fn close_deleted(&mut self) {
        for place in (0..self.open.len()).rev() {
            let file = &self.open[place];
            if file.is_saved() && !file.path.exists() {
                self.close(place);
            }
        }
    }

    /// Follows a file or folder that has a new place. Both paths are relative to
    /// `src`.
    pub fn follow(&mut self, folder: &Folder, from: &str, to: &str) {
        for file in &mut self.open {
            if let Some(name) = moved(&file.name, from, to) {
                file.name = name;
                file.path = folder.code_path(&file.name);
            }
        }
    }

    pub fn are_saved(&self) -> bool {
        self.open.iter().all(CodeFile::is_saved)
    }

    pub fn save_all(&mut self) -> Result<(), String> {
        self.open.iter_mut().filter(|file| !file.is_saved()).try_for_each(CodeFile::save)
    }

    pub fn refresh(&mut self) {
        self.open.iter_mut().for_each(CodeFile::refresh);
    }
}
