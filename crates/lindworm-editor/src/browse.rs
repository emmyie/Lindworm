//! Asks for a folder or files with the window that the system has for it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

/// The editor goes on while the window is open.
pub struct Browse<T> {
    answer: Receiver<Option<T>>,
}

impl Browse<Vec<PathBuf>> {
    /// Asks for one or more pictures. Starts where the user was the last time.
    pub fn for_pictures() -> Browse<Vec<PathBuf>> {
        let (sender, answer) = mpsc::channel();
        let dialog = rfd::FileDialog::new().set_title("Add pictures");
        let dialog = dialog.add_filter("PNG pictures", &["png", "PNG"]);
        thread::spawn(move || sender.send(dialog.pick_files()));
        Browse { answer }
    }
}

impl Browse<PathBuf> {
    pub fn for_folder(title: &str, folder: &Path) -> Browse<PathBuf> {
        let (sender, answer) = mpsc::channel();
        let mut dialog = rfd::FileDialog::new().set_title(title);
        // Some systems show an error for a folder that does not exist.
        if let Some(exists) = folder.ancestors().find(|folder| folder.is_dir()) {
            dialog = dialog.set_directory(exists);
        }
        thread::spawn(move || sender.send(dialog.pick_folder()));
        Browse { answer }
    }
}

impl<T> Browse<T> {
    /// Returns nothing as long as the window is open. The inner value is missing
    /// if the user closed it without an answer.
    pub fn answer(&self) -> Option<Option<T>> {
        match self.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}
