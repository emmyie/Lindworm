use lindworm_plugin::{THEMES, Themes, Values};

use super::*;

/// Themes without files.
struct Fake {
    names: Vec<String>,
    name: String,
    text: String,
}

impl Fake {
    fn new() -> Fake {
        let (name, text) = THEMES[0];
        Fake { names: vec![name.to_owned()], name: name.to_owned(), text: text.to_owned() }
    }
}

impl Themes for Fake {
    fn names(&self) -> &[String] {
        &self.names
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_own(&self) -> bool {
        self.name != THEMES[0].0
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn choose(&mut self, name: &str) -> Result<(), String> {
        name.clone_into(&mut self.name);
        Ok(())
    }

    fn change(&mut self, text: String) -> Result<(), String> {
        Theme::parse(&text)?;
        if !self.is_own() {
            self.copy()?;
        }
        self.text = text;
        Ok(())
    }

    fn copy(&mut self) -> Result<(), String> {
        self.name = format!("My {}", self.name);
        self.names.push(self.name.clone());
        Ok(())
    }

    fn rename(&mut self, name: &str) -> Result<(), String> {
        self.choose(name)
    }

    fn delete(&mut self) -> Result<(), String> {
        self.choose(THEMES[0].0)
    }
}

#[test]
fn every_color_of_a_theme_can_be_changed() {
    let shown = GROUPS.iter().flat_map(|(_, colors)| *colors).chain(&MAIN);
    let shown: Vec<&str> = shown.map(|(name, _)| *name).collect();
    for color in Theme::COLORS {
        assert!(shown.contains(color), "{color} is missing");
    }
    for name in shown.iter().filter(|name| **name != "base") {
        assert!(Theme::COLORS.contains(name), "there is no color {name}");
    }
}

#[test]
fn undo_takes_back_one_change_after_the_other() {
    let mut themes = Fake::new();
    let first = themes.text.clone();
    let mut host = Host::new(&mut themes, Values::new(SETTINGS));
    let (mut editor, ui) = (ThemeEditor::default(), Ui::new(Theme::default()));
    for value in ["111111", "222222"] {
        let text = file::with(host.themes.text(), "bad", value);
        editor.change(&ui, &mut host, text);
    }
    assert_eq!(host.themes.name(), "My Graphite");
    assert_eq!(editor.steps.len(), 2);

    editor.undo(&mut host);
    assert_eq!(file::value(host.themes.text(), "bad"), Some("111111"));
    editor.undo(&mut host);
    assert_eq!(host.themes.text(), first);
    editor.undo(&mut host);
    assert!(host.take_message().is_none());
}

#[test]
fn a_change_that_is_no_theme_is_refused_and_not_a_step() {
    let mut themes = Fake::new();
    let mut host = Host::new(&mut themes, Values::new(SETTINGS));
    let mut editor = ThemeEditor::default();
    let text = file::with(host.themes.text(), "bad", "red");
    editor.change(&Ui::new(Theme::default()), &mut host, text);
    assert!(host.take_message().is_some_and(|message| message.is_error));
    assert!(editor.steps.is_empty());
}

#[test]
fn it_says_when_a_theme_is_hard_to_read() {
    for (name, text) in THEMES {
        assert_eq!(hard_to_read(text), None, "{name}");
    }
    let grey = file::with(THEMES[0].1, "text", "303030");
    assert!(hard_to_read(&grey).is_some());
}
