//! Asks for a folder or files with the window that the system has for it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use crate::assets::Asset;

/// The editor goes on while the window is open.
pub struct Browse<T> {
    answer: Receiver<Option<T>>,
}

impl Browse<Vec<PathBuf>> {
    /// Asks for one or more files to add, of one kind or of any. Starts where the user
    /// was the last time.
    pub fn for_files(asset: Option<Asset>) -> Browse<Vec<PathBuf>> {
        let (sender, answer) = mpsc::channel();
        let (title, name) = match asset {
            Some(Asset::Picture) => ("Add pictures", "PNG pictures"),
            Some(Asset::Sound) => ("Add sounds", "WAV and OGG sounds"),
            Some(Asset::Font) => ("Add fonts", "TTF and OTF fonts"),
            None => ("Add pictures, sounds, fonts or maps", "Pictures, sounds, fonts and maps"),
        };
        let kinds = asset.map_or(Asset::ALL.to_vec(), |asset| vec![asset]);
        let maps: &[&str] = if asset.is_none() { &["tmx", "tmj", "json", "ldtk"] } else { &[] };
        let endings = kinds.iter().flat_map(|kind| kind.endings()).chain(maps);
        let endings: Vec<String> =
            endings.flat_map(|ending| [(*ending).to_owned(), ending.to_uppercase()]).collect();
        let dialog = rfd::FileDialog::new().set_title(title).add_filter(name, &endings);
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
