//! Asks for a folder with the window that the system has for it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

pub struct Browse {
    answer: Receiver<Option<PathBuf>>,
}

impl Browse {
    /// The editor goes on while the window is open.
    pub fn start(title: &str, folder: &Path) -> Browse {
        let (sender, answer) = mpsc::channel();
        let mut dialog = rfd::FileDialog::new().set_title(title);
        // Some systems show an error for a folder that does not exist.
        if let Some(exists) = folder.ancestors().find(|folder| folder.is_dir()) {
            dialog = dialog.set_directory(exists);
        }
        thread::spawn(move || sender.send(dialog.pick_folder()));
        Browse { answer }
    }

    /// Returns nothing as long as the window is open. The inner value is missing
    /// if the user closed it without an answer.
    pub fn answer(&self) -> Option<Option<PathBuf>> {
        match self.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}
