//! What the player chose and reached in the last run, for the next one to start with. An
//! exported game always remembers it, and the editor only if the user wants that.

use std::fs;
use std::path::PathBuf;

/// The first line of the file.
const ON: &str = "on";
const OFF: &str = "off";

pub struct Progress {
    file: PathBuf,
    is_on: bool,
    /// See [`Chosen::lines`](lindworm_world::Chosen::lines).
    chosen: Vec<String>,
}

impl Progress {
    /// It is off if the file is missing.
    pub fn open(file: PathBuf) -> Progress {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let mut lines = text.lines();
        let is_on = lines.next() == Some(ON);
        Progress { file, is_on, chosen: lines.map(str::to_owned).collect() }
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    pub fn toggle(&mut self) {
        self.is_on = !self.is_on;
        self.save();
    }

    pub fn is_empty(&self) -> bool {
        self.chosen.is_empty()
    }

    pub fn forget(&mut self) {
        self.chosen.clear();
        self.save();
    }

    /// Takes the [`Chosen::lines`](lindworm_world::Chosen::lines) from the end of a run.
    pub fn take_over(&mut self, lines: &[String]) {
        if self.is_on && self.chosen != lines {
            lines.clone_into(&mut self.chosen);
            self.save();
        }
    }

    /// The same kind of lines, or none if it is off.
    pub fn for_next_run(&self) -> &[String] {
        if self.is_on { &self.chosen } else { &[] }
    }

    fn save(&self) {
        let mut text = if self.is_on { ON } else { OFF }.to_owned();
        for line in &self.chosen {
            text.push('\n');
            text.push_str(line);
        }
        text.push('\n');
        // It still holds until the editor is closed, so this is no reason to disturb.
        let _ = lindworm_document::write_file(&self.file, text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_only_kept_when_it_is_wanted() {
        let file = std::env::temp_dir().join(format!("lindworm-progress-{}", std::process::id()));
        let _ = fs::remove_file(&file);
        let gold = ["own_setting 30 gold pieces".to_owned(), "volume 0.5 music".to_owned()];
        let mut progress = Progress::open(file.clone());
        progress.take_over(&gold);
        assert!(!progress.is_on() && progress.is_empty() && !file.exists());

        progress.toggle();
        progress.take_over(&gold);
        let mut progress = Progress::open(file.clone());
        assert_eq!(progress.for_next_run(), gold);

        progress.toggle();
        assert!(progress.for_next_run().is_empty());
        progress.take_over(&[]);
        progress.toggle();
        assert_eq!(progress.for_next_run(), gold, "a run without it changes nothing");

        progress.forget();
        let progress = Progress::open(file.clone());
        assert!(progress.is_on() && progress.is_empty());
        fs::remove_file(file).unwrap();
    }
}
