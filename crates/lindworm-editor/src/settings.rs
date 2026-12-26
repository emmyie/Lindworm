//! What the editor remembers between sessions.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{env, fs};

use lindworm_ui::THEMES;

use crate::commands::ChosenKeys;
use crate::sounds::Loudness;
use crate::stats::Level;

const MOST_RECENT: usize = 8;

/// In front of the name of an action, in a line that says which key it has.
const KEY: &str = "key.";

/// In front of the names of a plugin and one of its settings.
const PLUGIN: &str = "plugin.";

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub recent: Vec<PathBuf>,
    pub theme: String,
    pub loudness: Loudness,
    /// How much of the statistics is over a game.
    pub stats: Level,
    pub keys: ChosenKeys,
    /// The names of the plugins that are switched off, also of those that are not here.
    pub plugins_off: Vec<String>,
    /// What was chosen for plugins, also for those that are not here: the names of the plugin
    /// and the setting with a dot between them, and the value.
    plugin_values: Vec<(String, String)>,
    /// Why the file could not be read. It is then not written over.
    unreadable: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            recent: Vec::new(),
            theme: THEMES[0].0.to_owned(),
            loudness: Loudness::default(),
            stats: Level::Off,
            keys: ChosenKeys::default(),
            plugins_off: Vec::new(),
            plugin_values: Vec::new(),
            unreadable: None,
        }
    }
}

impl Settings {
    /// They are never saved. Tests must not touch the files of whoever runs them.
    #[cfg(test)]
    pub fn nowhere() -> Settings {
        Settings { unreadable: Some("This is a test.".to_owned()), ..Settings::default() }
    }

    pub fn load() -> Settings {
        file().map_or_else(Settings::default, |file| Settings::load_from(&file))
    }

    fn load_from(file: &Path) -> Settings {
        match fs::read_to_string(file) {
            Ok(text) => Settings::read(&text),
            Err(error) => {
                let is_new = error.kind() == ErrorKind::NotFound;
                let unreadable = (!is_new).then(|| format!("{}: {error}", file.display()));
                Settings { unreadable, ..Settings::default() }
            }
        }
    }

    fn read(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            match line.split_once(" = ") {
                // Version 0.1.0 wrote no name if nobody had chosen a theme.
                Some(("theme", "")) => {}
                Some(("theme", name)) => name.clone_into(&mut settings.theme),
                Some(("sound", state)) => settings.loudness.is_muted = state == "off",
                Some(("volume", volume)) => {
                    let volume = volume.parse().ok().filter(|volume: &f32| volume.is_finite());
                    let volume = volume.unwrap_or(Loudness::default().volume);
                    settings.loudness.volume = volume.clamp(0.0, 1.0);
                }
                Some(("statistics", level)) => {
                    settings.stats = Level::named(level).unwrap_or_default();
                }
                Some(("recent", path)) => settings.recent.push(path.into()),
                Some(("plugin_off", name)) => settings.plugins_off.push(name.to_owned()),
                Some((name, key)) => {
                    if let Some(action) = name.strip_prefix(KEY) {
                        settings.keys.add_line(action, key);
                    } else if let Some(name) = name.strip_prefix(PLUGIN) {
                        settings.plugin_values.push((name.to_owned(), key.to_owned()));
                    }
                }
                None => {}
            }
        }
        settings
    }

    pub fn save(&self) -> Result<(), String> {
        // Saving would replace what is in it with the little that is known here.
        if let Some(problem) = &self.unreadable {
            return Err(problem.clone());
        }
        let file = file().ok_or("there is no folder for settings")?;
        let folder = file.parent().ok_or("there is no folder for settings")?;
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        fs::write(file, self.write()).map_err(|error| error.to_string())
    }

    fn write(&self) -> String {
        let mut text = format!("theme = {}\n", self.theme);
        text.push_str(&format!("volume = {:.2}\n", self.loudness.volume));
        if self.loudness.is_muted {
            text.push_str("sound = off\n");
        }
        if self.stats != Level::Off {
            text.push_str(&format!("statistics = {}\n", self.stats.name()));
        }
        for name in &self.plugins_off {
            text.push_str(&format!("plugin_off = {name}\n"));
        }
        for (name, value) in &self.plugin_values {
            text.push_str(&format!("{PLUGIN}{name} = {value}\n"));
        }
        for (action, key) in self.keys.lines() {
            text.push_str(&format!("{KEY}{action} = {key}\n"));
        }
        for path in &self.recent {
            text.push_str(&format!("recent = {}\n", path.display()));
        }
        text
    }

    pub fn remember(&mut self, project: &Path) {
        self.recent.retain(|path| path != project);
        self.recent.insert(0, project.to_owned());
        self.recent.truncate(MOST_RECENT);
    }

    pub fn forget(&mut self, project: &Path) {
        self.recent.retain(|path| path != project);
    }

    pub fn plugin_value(&self, plugin: &str, setting: &str) -> Option<&str> {
        let wanted = format!("{plugin}.{setting}");
        let mut values = self.plugin_values.iter();
        values.find(|(name, _)| *name == wanted).map(|(_, value)| value.as_str())
    }

    /// Without a value, it is as if nobody had chosen one.
    pub fn set_plugin_value(&mut self, plugin: &str, setting: &str, value: Option<&str>) {
        let wanted = format!("{plugin}.{setting}");
        let place = self.plugin_values.iter().position(|(name, _)| *name == wanted);
        match (place, value) {
            (Some(place), Some(value)) => value.clone_into(&mut self.plugin_values[place].1),
            (Some(place), None) => _ = self.plugin_values.remove(place),
            (None, Some(value)) => self.plugin_values.push((wanted, value.to_owned())),
            (None, None) => {}
        }
    }

    pub fn switch_plugin(&mut self, name: &str, is_on: bool) {
        self.plugins_off.retain(|other| other != name);
        if !is_on {
            self.plugins_off.push(name.to_owned());
        }
    }
}

/// The editor's folder in one of the places that the system has for programs:
/// the one that Windows names, or else the one that `variable` names, which is
/// `in_home` in the home folder unless it is set.
fn own_folder(windows: &str, variable: &str, in_home: &str) -> Option<PathBuf> {
    let read = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    let base = if cfg!(windows) {
        PathBuf::from(read(windows)?)
    } else {
        match read(variable) {
            Some(folder) => folder.into(),
            None => PathBuf::from(read("HOME")?).join(in_home),
        }
    };
    Some(base.join("lindworm"))
}

/// Where this system keeps settings.
pub fn folder() -> Option<PathBuf> {
    own_folder("APPDATA", "XDG_CONFIG_HOME", ".config")
}

/// Where downloads go. All of it can be deleted at any time.
pub fn downloads() -> Option<PathBuf> {
    own_folder("LOCALAPPDATA", "XDG_CACHE_HOME", ".cache")
}

fn file() -> Option<PathBuf> {
    Some(folder()?.join("settings"))
}

/// Where new projects go unless the user says something else.
pub fn projects_folder() -> PathBuf {
    env::home_dir().unwrap_or_default().join("Lindworm")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_theme() {
        for text in ["", "theme = \nrecent = a\n"] {
            assert_eq!(Settings::read(text).theme, THEMES[0].0, "{text}");
        }
        assert_eq!(Settings::read("theme = My theme 1\n").theme, "My theme 1");
    }

    #[test]
    fn the_volume_is_remembered() {
        let loudness = Loudness { volume: 0.25, is_muted: true };
        let settings = Settings { loudness, ..Settings::default() };
        assert_eq!(Settings::read(&settings.write()).loudness, loudness);
        for text in ["", "volume = loud\n", "volume = NaN\n"] {
            assert_eq!(Settings::read(text).loudness, Loudness::default(), "{text}");
        }
        assert_eq!(Settings::read("volume = 7\n").loudness.volume, 1.0);

        let settings = Settings { stats: Level::Full, ..Settings::default() };
        assert_eq!(Settings::read(&settings.write()).stats, Level::Full);
        assert_eq!(Settings::read("statistics = much\n").stats, Level::Off);
    }

    /// Also for a plugin that is not in this build of the editor.
    #[test]
    fn keys_and_plugins_are_remembered() {
        let text = "key.Greeter: Say hello = Ctrl =\nkey.Save = none\nplugin_off = Greeter\n\
                    plugin.Greeter.How often = 3\nplugin.Greeter.Greeting = \n";
        let settings = Settings::read(text);
        let keys: Vec<_> = settings.keys.lines().collect();
        assert_eq!(keys, [("Greeter: Say hello", "Ctrl ="), ("Save", "none")]);
        assert_eq!(settings.plugins_off, ["Greeter"]);
        assert_eq!(settings.plugin_value("Greeter", "How often"), Some("3"));
        assert_eq!(settings.plugin_value("Greeter", "Greeting"), Some(""));
        assert_eq!(settings.plugin_value("Greeter", "often"), None);
        assert_eq!(Settings::read(&settings.write()), settings);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let folder = env::temp_dir().join(format!("lindworm-settings-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings");
        let missing = Settings::load_from(&file);
        // This is no text, and gives an error on every system.
        fs::write(&file, [0xFF]).unwrap();
        let damaged = Settings::load_from(&file);
        fs::remove_dir_all(&folder).unwrap();

        assert!(missing.unreadable.is_none());
        // Checked first, because saving would write the real settings.
        assert!(damaged.unreadable.is_some());
        assert!(damaged.save().is_err());
    }

    #[test]
    fn recent_projects_are_listed_once() {
        let mut settings = Settings::default();
        for name in ["a", "b", "a"] {
            settings.remember(Path::new(name));
        }
        assert_eq!(settings.recent, [Path::new("a"), Path::new("b")]);
    }
}
