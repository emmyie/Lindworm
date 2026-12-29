//! The themes that come with the editor, and those of the user, which are files.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use lindworm_plugin::Themes;
use lindworm_ui::{THEMES, Theme};

use crate::project::files::move_to_trash;
use crate::settings;

const LOOK_AT_FILE_EVERY: Duration = Duration::from_millis(500);
const ENDING: &str = "theme";

pub struct ThemeFiles {
    /// Where those of the user are. Not every system has a place for it.
    folder: Option<PathBuf>,
    names: Vec<String>,
    name: String,
    text: String,
    theme: Theme,
    /// Its file cannot be used, so the text is not what is in it. Saving would destroy that.
    is_damaged: bool,
    /// The text has changes that are not in the file yet.
    is_changed: bool,
    /// When the file was written, to notice that another program did it.
    stamp: Option<SystemTime>,
    looked: Instant,
}

impl ThemeFiles {
    /// If the theme cannot be used, this also says why, and uses the first one.
    pub fn open(name: &str) -> (ThemeFiles, Option<String>) {
        ThemeFiles::open_in(settings::folder().map(|folder| folder.join("themes")), name)
    }

    /// Only those that come with the editor. Tests must not touch the files of whoever runs
    /// them.
    #[cfg(test)]
    pub fn built_in() -> ThemeFiles {
        ThemeFiles::open_in(None, THEMES[0].0).0
    }

    fn open_in(folder: Option<PathBuf>, name: &str) -> (ThemeFiles, Option<String>) {
        let mut themes = ThemeFiles {
            names: names_in(folder.as_deref()),
            folder,
            name: THEMES[0].0.to_owned(),
            text: THEMES[0].1.to_owned(),
            theme: Theme::default(),
            is_damaged: false,
            is_changed: false,
            stamp: None,
            looked: Instant::now(),
        };
        let problem = themes.choose(name).err();
        if problem.is_some() {
            // A mistake in the file is no reason to forget which one it was. As soon as it
            // is corrected, it is used.
            name.clone_into(&mut themes.name);
            themes.stamp = themes.stamp_of(name);
            themes.is_damaged = true;
        }
        (themes, problem)
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(format!("{name}.{ENDING}")))
    }

    fn stamp_of(&self, name: &str) -> Option<SystemTime> {
        if is_built_in(name) {
            return None;
        }
        self.file(name)?.metadata().and_then(|data| data.modified()).ok()
    }

    fn read(&self, name: &str) -> Result<(String, Theme), String> {
        let built_in = THEMES.iter().find(|(own, _)| *own == name);
        let text = match built_in {
            Some((_, text)) => (*text).to_owned(),
            None => {
                let file = self.file(name).ok_or("there is no folder for settings")?;
                fs::read_to_string(file).map_err(|error| format!("Theme {name}: {error}"))?
            }
        };
        let theme = Theme::parse(&text).map_err(|error| format!("Theme {name}, {error}"))?;
        Ok((text, theme))
    }

    fn write(&self, name: &str) -> Result<(), String> {
        let file = self.file(name).ok_or("there is no folder for settings")?;
        let folder = file.parent().unwrap_or(&file);
        let written = fs::create_dir_all(folder).and_then(|()| fs::write(&file, &self.text));
        written.map_err(|error| format!("{}: {error}", file.display()))
    }

    /// Writes what was changed.
    pub fn save(&mut self) -> Result<(), String> {
        if !std::mem::take(&mut self.is_changed) {
            return Ok(());
        }
        self.write(&self.name)?;
        self.stamp = self.stamp_of(&self.name);
        Ok(())
    }

    /// Reads the file again if another program changed it. Call it in every frame.
    pub fn look(&mut self) -> Result<(), String> {
        if self.is_changed || self.looked.elapsed() < LOOK_AT_FILE_EVERY {
            return Ok(());
        }
        self.looked = Instant::now();
        let stamp = self.stamp_of(&self.name);
        if stamp == self.stamp {
            return Ok(());
        }
        self.stamp = stamp;
        let read = self.read(&self.name);
        self.is_damaged = read.is_err();
        (self.text, self.theme) = read?;
        Ok(())
    }

    fn free_name(&self, wanted: &str) -> String {
        let numbered = (2..).map(|number| format!("{wanted} {number}"));
        let mut names = std::iter::once(wanted.to_owned()).chain(numbered);
        names.find(|name| !self.is_taken(name)).expect("the search only ends with a name")
    }

    /// Some systems do not tell large and small letters in the names of files apart.
    fn is_taken(&self, name: &str) -> bool {
        self.names.iter().any(|other| other.to_lowercase() == name.to_lowercase())
    }
}

fn is_built_in(name: &str) -> bool {
    THEMES.iter().any(|(own, _)| *own == name)
}

/// Those that come with the editor, then those of the user.
fn names_in(folder: Option<&Path>) -> Vec<String> {
    let mut names: Vec<String> = THEMES.iter().map(|(name, _)| (*name).to_owned()).collect();
    let files = folder.and_then(|folder| fs::read_dir(folder).ok());
    let mut own: Vec<String> = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == ENDING))
        .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .filter(|name| !is_built_in(name))
        .collect();
    own.sort();
    names.extend(own);
    names
}

/// Whether every system takes it as the name of a file.
fn check_name(name: &str) -> Result<(), String> {
    let is_plain = |letter: char| letter.is_alphanumeric() || " -_".contains(letter);
    if name.is_empty() || name.len() > 100 || !name.chars().all(is_plain) {
        return Err("The name of a theme has only letters, digits, spaces, - and _.".to_owned());
    }
    Ok(())
}

impl Themes for ThemeFiles {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_own(&self) -> bool {
        !is_built_in(&self.name)
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn choose(&mut self, name: &str) -> Result<(), String> {
        self.save()?;
        (self.text, self.theme) = self.read(name)?;
        self.is_damaged = false;
        name.clone_into(&mut self.name);
        self.stamp = self.stamp_of(name);
        Ok(())
    }

    fn change(&mut self, text: String) -> Result<(), String> {
        let theme = Theme::parse(&text)?;
        if self.is_damaged {
            let name = &self.name;
            return Err(format!("The file of {name} has a mistake. Correct it there first."));
        }
        if !self.is_own() {
            self.copy()?;
        }
        (self.text, self.theme) = (text, theme);
        self.is_changed = true;
        Ok(())
    }

    fn copy(&mut self) -> Result<(), String> {
        self.save()?;
        let wanted = if self.is_own() { self.name.clone() } else { format!("My {}", self.name) };
        let name = self.free_name(&wanted);
        self.write(&name)?;
        self.names = names_in(self.folder.as_deref());
        self.stamp = self.stamp_of(&name);
        self.name = name;
        self.is_damaged = false;
        Ok(())
    }

    fn rename(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name == self.name {
            return Ok(());
        }
        if !self.is_own() {
            return Err(format!("{} comes with the editor.", self.name));
        }
        check_name(name)?;
        let is_other_case = name.to_lowercase() == self.name.to_lowercase();
        if self.is_taken(name) && !is_other_case {
            return Err(format!("There already is a theme called {name}."));
        }
        self.save()?;
        let files = self.file(&self.name).zip(self.file(name));
        let (old, new) = files.ok_or("there is no folder for settings")?;
        fs::rename(&old, new).map_err(|error| format!("{}: {error}", old.display()))?;
        name.clone_into(&mut self.name);
        self.names = names_in(self.folder.as_deref());
        self.stamp = self.stamp_of(name);
        Ok(())
    }

    fn delete(&mut self) -> Result<(), String> {
        if !self.is_own() {
            return Err(format!("{} comes with the editor.", self.name));
        }
        self.save()?;
        let file = self.file(&self.name).ok_or("there is no folder for settings")?;
        move_to_trash(&file)?;
        self.names = names_in(self.folder.as_deref());
        self.choose(THEMES[0].0)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    /// Themes in a folder of their own, which is deleted at the end.
    struct Bench {
        folder: PathBuf,
        themes: ThemeFiles,
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            let folder = env::temp_dir().join(format!("lindworm-{name}-{}", process::id()));
            let (themes, problem) = ThemeFiles::open_in(Some(folder.clone()), "Ember");
            assert_eq!(problem, None);
            Bench { folder, themes }
        }

        fn file(&self, name: &str) -> String {
            fs::read_to_string(self.folder.join(format!("{name}.theme"))).unwrap()
        }

        fn change(&mut self, line: &str) {
            let text = format!("{}{line}\n", self.themes.text());
            self.themes.change(text).unwrap();
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_change_of_a_theme_of_the_editor_goes_to_a_copy() {
        let mut bench = Bench::new("theme-copy");
        bench.change("bad = ff0000");
        assert_eq!(bench.themes.name(), "My Ember");
        assert!(bench.themes.is_own());
        assert_eq!(bench.themes.theme().bad.to_hex(), 0xff_00_00);
        assert!(!bench.file("My Ember").contains("bad"), "it may still be dragged");
        bench.themes.save().unwrap();
        assert!(bench.file("My Ember").contains("bad = ff0000"));

        bench.change("good = 00ff00");
        assert_eq!(bench.themes.name(), "My Ember", "one copy is enough");
        bench.themes.choose("Ember").unwrap();
        assert!(bench.file("My Ember").contains("good"), "nothing gets lost");
        assert_ne!(bench.themes.theme().bad.to_hex(), 0xff_00_00);
        bench.change("bad = 0000ff");
        assert_eq!(bench.themes.name(), "My Ember 2");
    }

    #[test]
    fn what_is_no_theme_changes_nothing() {
        let mut bench = Bench::new("theme-mistake");
        let before = bench.themes.text().to_owned();
        assert!(bench.themes.change("base = red".to_owned()).is_err());
        assert_eq!((bench.themes.name(), bench.themes.text()), ("Ember", before.as_str()));
        assert!(bench.themes.choose("Nothing").is_err());
        assert_eq!(bench.themes.name(), "Ember");
    }

    #[test]
    fn a_file_with_a_mistake_is_not_written_over() {
        let mut bench = Bench::new("theme-damaged");
        bench.change("bad = ff0000");
        bench.themes.save().unwrap();
        let file = bench.folder.join("My Ember.theme");
        let damaged = bench.file("My Ember") + "good = red\n";
        fs::write(&file, &damaged).unwrap();

        let (mut themes, problem) = ThemeFiles::open_in(Some(bench.folder.clone()), "My Ember");
        assert!(problem.is_some());
        let text = themes.text().to_owned() + "live = 00ff00\n";
        assert!(themes.change(text.clone()).is_err());
        themes.save().unwrap();
        assert_eq!(bench.file("My Ember"), damaged);

        // The same if the mistake is made while the theme is used.
        bench.themes.stamp = None;
        bench.themes.looked = Instant::now().checked_sub(LOOK_AT_FILE_EVERY).unwrap();
        assert!(bench.themes.look().is_err());
        assert!(bench.themes.change(text.clone()).is_err());
        assert_eq!(bench.file("My Ember"), damaged);
        // A copy is another file, and can be changed.
        bench.themes.copy().unwrap();
        bench.themes.change(text).unwrap();
        assert_eq!(bench.themes.name(), "My Ember 2");
    }

    #[test]
    fn a_theme_can_be_renamed_and_deleted() {
        let mut bench = Bench::new("theme-rename");
        assert!(bench.themes.rename("Fire").is_err(), "it comes with the editor");
        bench.themes.copy().unwrap();
        for name in ["", "a/b", "..", "graphite", "x:y"] {
            assert!(bench.themes.rename(name).is_err(), "{name}");
        }
        bench.themes.rename("my ember").unwrap();
        bench.themes.rename(" Fire ").unwrap();
        assert_eq!(bench.themes.name(), "Fire");
        assert!(bench.themes.names().contains(&"Fire".to_owned()));
        assert!(!bench.themes.names().iter().any(|name| name.contains("mber") && name != "Ember"));

        bench.themes.delete().unwrap();
        assert_eq!(bench.themes.name(), THEMES[0].0);
        assert!(!bench.themes.names().contains(&"Fire".to_owned()));
        assert!(bench.themes.delete().is_err());
    }

    #[test]
    fn a_broken_file_is_used_again_once_it_is_repaired() {
        let bench = Bench::new("theme-broken");
        fs::create_dir_all(&bench.folder).unwrap();
        let file = bench.folder.join("Mine.theme");
        fs::write(&file, "base = red\n").unwrap();
        let (mut themes, problem) = ThemeFiles::open_in(Some(bench.folder.clone()), "Mine");
        assert!(problem.is_some());
        assert_eq!((themes.name(), themes.theme()), ("Mine", &Theme::default()));

        fs::write(&file, "base = 101010\naccent = ff0000\n").unwrap();
        // The clock of some disks is too coarse for two changes in a row.
        themes.stamp = None;
        themes.looked -= LOOK_AT_FILE_EVERY;
        themes.look().unwrap();
        assert_eq!(themes.theme().accent.to_hex(), 0xff_00_00);
    }
}
