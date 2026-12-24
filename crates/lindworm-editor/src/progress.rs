//! What the player chose and reached in the last run, for the next one to start with. An
//! exported game always remembers it, and the editor only if the user wants that.

use std::fs;
use std::path::PathBuf;

use lindworm_world::Chosen;

/// The first line of the file.
const ON: &str = "on";
const OFF: &str = "off";

pub struct Progress {
    file: PathBuf,
    is_on: bool,
    chosen: Chosen,
}

impl Progress {
    /// It is off if the file is missing. A line that cannot be read is as if it had never
    /// been chosen.
    pub fn open(file: PathBuf) -> Progress {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let mut lines = text.lines();
        let is_on = lines.next() == Some(ON);
        Progress { file, is_on, chosen: read(lines) }
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    pub fn toggle(&mut self) {
        self.is_on = !self.is_on;
        self.save();
    }

    pub fn is_empty(&self) -> bool {
        self.chosen == Chosen::default()
    }

    pub fn forget(&mut self) {
        self.chosen = Chosen::default();
        self.save();
    }

    /// Takes the [`Chosen::lines`] from the end of a run.
    pub fn take_over(&mut self, lines: &[String]) {
        if !self.is_on {
            return;
        }
        let chosen = read(lines.iter().map(String::as_str));
        if chosen != self.chosen {
            self.chosen = chosen;
            self.save();
        }
    }

    pub fn for_next_run(&self) -> Chosen {
        if self.is_on { self.chosen.clone() } else { Chosen::default() }
    }

    fn save(&self) {
        let mut text = if self.is_on { ON } else { OFF }.to_owned();
        for line in self.chosen.lines() {
            text.push('\n');
            text.push_str(&line);
        }
        text.push('\n');
        // It still holds until the editor is closed, so this is no reason to disturb.
        let _ = lindworm_document::write_file(&self.file, text.as_bytes());
    }
}

fn read<'a>(lines: impl Iterator<Item = &'a str>) -> Chosen {
    let mut chosen = Chosen::default();
    for line in lines {
        chosen.read(line);
    }
    chosen
}

#[cfg(test)]
mod tests {
    use lindworm_world::Fx;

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
        let next = progress.for_next_run();
        assert_eq!(next.settings.get("gold pieces"), Some(Fx::int(30)));
        assert_eq!(next.volumes, [("music".to_owned(), Fx::ratio(1, 2))]);

        progress.toggle();
        assert_eq!(progress.for_next_run(), Chosen::default());
        progress.take_over(&[]);
        progress.toggle();
        assert_eq!(progress.for_next_run(), next, "a run without it changes nothing");

        progress.forget();
        let progress = Progress::open(file.clone());
        assert!(progress.is_on() && progress.is_empty());
        fs::remove_file(file).unwrap();
    }
}
