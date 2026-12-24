//! What the editor remembers between sessions, and the themes of the user.

use std::path::{Path, PathBuf};
use std::{env, fs};

use lindworm_ui::{THEMES, Theme};

const MOST_RECENT: usize = 8;

/// Written into a new theme file.
const NEW_THEME: &str = "# A theme for the Lindworm editor. Save the file to see a change.
base = 1f2430
accent = ffb454
contrast = 1.0
corner = 5
gap = 1

# Any color can be set by name, for example:
# live = 4fd18b
# past = f0b454
# code_text = a7d58b
# code_keyword = c99bf0
";

pub struct Settings {
    pub recent: Vec<PathBuf>,
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { recent: Vec::new(), theme: THEMES[0].0.to_owned() }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let text = file().and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
        Settings::read(&text)
    }

    fn read(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            match line.split_once(" = ") {
                // Version 0.1.0 wrote no name if nobody had chosen a theme.
                Some(("theme", "")) => {}
                Some(("theme", name)) => name.clone_into(&mut settings.theme),
                Some(("recent", path)) => settings.recent.push(path.into()),
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) -> Result<(), String> {
        let mut text = format!("theme = {}\n", self.theme);
        for path in &self.recent {
            text.push_str(&format!("recent = {}\n", path.display()));
        }
        let file = file().ok_or("there is no folder for settings")?;
        let folder = file.parent().ok_or("there is no folder for settings")?;
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        fs::write(file, text).map_err(|error| error.to_string())
    }

    pub fn remember(&mut self, project: &Path) {
        self.recent.retain(|path| path != project);
        self.recent.insert(0, project.to_owned());
        self.recent.truncate(MOST_RECENT);
    }

    pub fn forget(&mut self, project: &Path) {
        self.recent.retain(|path| path != project);
    }
}

/// Where this system keeps settings.
fn folder() -> Option<PathBuf> {
    let variable = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    let base = if cfg!(windows) {
        PathBuf::from(variable("APPDATA")?)
    } else {
        match variable("XDG_CONFIG_HOME") {
            Some(folder) => folder.into(),
            None => PathBuf::from(variable("HOME")?).join(".config"),
        }
    };
    Some(base.join("lindworm"))
}

/// Where downloads go. All of it can be deleted at any time.
pub fn downloads() -> Option<PathBuf> {
    let variable = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    let base = if cfg!(windows) {
        PathBuf::from(variable("LOCALAPPDATA")?)
    } else {
        match variable("XDG_CACHE_HOME") {
            Some(folder) => folder.into(),
            None => PathBuf::from(variable("HOME")?).join(".cache"),
        }
    };
    Some(base.join("lindworm"))
}

fn file() -> Option<PathBuf> {
    Some(folder()?.join("settings"))
}

/// Where new projects go unless the user says something else.
pub fn projects_folder() -> PathBuf {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.map(PathBuf::from).unwrap_or_default().join("Lindworm")
}

/// The themes that come with the editor, then those of the user.
pub fn theme_names() -> Vec<String> {
    let mut names: Vec<String> = THEMES.iter().map(|(name, _)| (*name).to_owned()).collect();
    let files = folder().and_then(|folder| fs::read_dir(folder.join("themes")).ok());
    let mut own: Vec<String> = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "theme"))
        .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .collect();
    own.sort();
    names.extend(own);
    names
}

pub fn theme(name: &str) -> Result<Theme, String> {
    if let Some((_, text)) = THEMES.iter().find(|(own, _)| *own == name) {
        return Theme::parse(text);
    }
    let path = theme_file(name).ok_or("there is no folder for settings")?;
    let text = fs::read_to_string(&path).map_err(|error| format!("Theme {name}: {error}"))?;
    Theme::parse(&text).map_err(|error| format!("Theme {name}, {error}"))
}

/// The file of a theme that the user made.
pub fn theme_file(name: &str) -> Option<PathBuf> {
    Some(folder()?.join("themes").join(format!("{name}.theme")))
}

/// Writes an example theme, and returns its name.
pub fn new_theme() -> Result<String, String> {
    let taken = theme_names();
    let name = (1..).map(|number| format!("My theme {number}")).find(|name| !taken.contains(name));
    let name = name.unwrap_or_default();
    let path = theme_file(&name).ok_or("there is no folder for settings")?;
    let write = || {
        fs::create_dir_all(path.parent().unwrap_or(&path))?;
        fs::write(&path, NEW_THEME)
    };
    write().map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_theme_can_be_read() {
        assert!(Theme::parse(NEW_THEME).is_ok());
    }

    #[test]
    fn there_is_always_a_theme() {
        for text in ["", "theme = \nrecent = a\n"] {
            assert!(theme(&Settings::read(text).theme).is_ok(), "{text}");
        }
        assert_eq!(Settings::read("theme = My theme 1\n").theme, "My theme 1");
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
