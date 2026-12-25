//! What the user can choose for a plugin.

use lindworm_draw::Color;

/// Something that the user can choose for a plugin. The editor shows it on the page
/// Plugins of its settings, and remembers it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Setting {
    /// What the page says, and what a plugin asks for. The file with the settings also has
    /// this name, so it should stay the same.
    pub name: &'static str,
    /// A few words below the name.
    pub about: &'static str,
    pub kind: Kind,
}

/// What a [`Setting`] can be, and what it is at first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Switch(bool),
    Number {
        first: f32,
        least: f32,
        most: f32,
    },
    /// One of these. It is the first one until the user chooses another.
    Choice(&'static [&'static str]),
    Text(&'static str),
    Color(Color),
}

impl Setting {
    pub const fn new(name: &'static str, kind: Kind) -> Setting {
        Setting { name, about: "", kind }
    }

    pub const fn with_about(self, about: &'static str) -> Setting {
        Setting { about, ..self }
    }

    /// The value at first, as text.
    pub fn first(&self) -> String {
        match self.kind {
            Kind::Switch(is_on) => switch(is_on).to_owned(),
            Kind::Number { first, .. } => first.to_string(),
            Kind::Choice(all) => all.first().copied().unwrap_or_default().to_owned(),
            Kind::Text(text) => text.to_owned(),
            Kind::Color(color) => hex(color),
        }
    }

    /// The text in the one form that is saved, if it can be a value of this setting.
    fn read(&self, text: &str) -> Option<String> {
        match self.kind {
            Kind::Switch(_) => [ON, OFF].contains(&text).then(|| text.to_owned()),
            Kind::Number { least, most, .. } => {
                let number = text.trim().replace(',', ".").parse::<f32>().ok();
                let number = number.filter(|number| number.is_finite())?;
                Some(number.max(least).min(most).to_string())
            }
            Kind::Choice(all) => all.contains(&text).then(|| text.to_owned()),
            // It has one line in the file.
            Kind::Text(_) => Some(text.replace(['\n', '\r'], " ")),
            Kind::Color(_) => color(text).map(hex),
        }
    }
}

const ON: &str = "on";
const OFF: &str = "off";

fn switch(is_on: bool) -> &'static str {
    if is_on { ON } else { OFF }
}

fn hex(color: Color) -> String {
    format!("{:06x}", color.to_hex())
}

fn color(text: &str) -> Option<Color> {
    let digits = text.trim().trim_start_matches('#');
    let is_color = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_color.then(|| u32::from_str_radix(digits, 16).ok().map(Color::hex)).flatten()
}

/// The [`Setting`]s of a plugin, and what the user chose for them.
///
/// Every function here panics if there is no setting with this name.
///
/// ```
/// use lindworm_plugin::{Kind, Setting, Values};
///
/// const SETTINGS: &[Setting] = &[
///     Setting::new("Cheer", Kind::Switch(true)),
///     Setting::new("Cheers", Kind::Number { first: 3.0, least: 1.0, most: 9.0 }),
/// ];
/// let mut values = Values::new(SETTINGS);
/// assert!(values.is_on("Cheer"));
/// values.change("Cheers", "20");
/// assert_eq!(values.number("Cheers"), 9.0);
/// ```
#[derive(Clone, PartialEq, Debug)]
pub struct Values {
    settings: &'static [Setting],
    /// One for each setting.
    texts: Vec<String>,
}

impl Values {
    /// Nothing has been chosen yet.
    pub fn new(settings: &'static [Setting]) -> Values {
        Values { settings, texts: settings.iter().map(Setting::first).collect() }
    }

    pub fn settings(&self) -> &'static [Setting] {
        self.settings
    }

    /// Of a [`Kind::Switch`].
    pub fn is_on(&self, name: &str) -> bool {
        self.text(name) == ON
    }

    /// Of a [`Kind::Number`].
    pub fn number(&self, name: &str) -> f32 {
        self.text(name).parse().unwrap_or_default()
    }

    /// Of a [`Kind::Color`].
    pub fn color(&self, name: &str) -> Color {
        color(self.text(name)).unwrap_or(Color::hex(0))
    }

    /// Of a [`Kind::Text`] or a [`Kind::Choice`]. All others also have a text, which is
    /// what the editor saves.
    pub fn text(&self, name: &str) -> &str {
        &self.texts[self.place(name)]
    }

    /// Changes a value, and returns whether the text fits it. A number that is too large or
    /// too small becomes the closest one that fits.
    pub fn change(&mut self, name: &str, text: &str) -> bool {
        let place = self.place(name);
        let new = self.settings[place].read(text);
        let fits = new.is_some();
        self.texts[place] = new.unwrap_or_else(|| std::mem::take(&mut self.texts[place]));
        fits
    }

    /// Switches a [`Kind::Switch`] on or off.
    pub fn switch(&mut self, name: &str) {
        self.change(name, switch(!self.is_on(name)));
    }

    /// Whether the value is another one than at first.
    pub fn is_changed(&self, name: &str) -> bool {
        let place = self.place(name);
        self.texts[place] != self.settings[place].first()
    }

    fn place(&self, name: &str) -> usize {
        let place = self.settings.iter().position(|setting| setting.name == name);
        place.unwrap_or_else(|| panic!("this plugin has no setting `{name}`"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[Setting] = &[
        Setting::new("switch", Kind::Switch(false)),
        Setting::new("number", Kind::Number { first: 0.5, least: 0.0, most: 2.0 }),
        Setting::new("choice", Kind::Choice(&["left", "right"])),
        Setting::new("text", Kind::Text("hello")),
        Setting::new("color", Kind::Color(Color::hex(0xFF8800))),
    ];

    #[test]
    fn a_value_is_the_first_one_until_it_is_changed() {
        let mut values = Values::new(ALL);
        assert!(!values.is_on("switch"));
        assert_eq!((values.number("number"), values.text("choice")), (0.5, "left"));
        assert_eq!((values.text("text"), values.text("color")), ("hello", "ff8800"));
        assert!(ALL.iter().all(|setting| !values.is_changed(setting.name)));
        values.switch("switch");
        for (name, text) in [("number", "1,5"), ("choice", "right"), ("color", "#000001")] {
            assert!(values.change(name, text), "{name}");
        }
        assert!(values.change("text", ""), "a text may be empty");
        assert!(values.is_on("switch"));
        assert_eq!((values.number("number"), values.text("choice")), (1.5, "right"));
        assert_eq!((values.text("text"), values.color("color")), ("", Color::hex(1)));
        assert!(ALL.iter().all(|setting| values.is_changed(setting.name)));
    }

    /// Somebody may have written it into the file, or an older version of the plugin.
    #[test]
    fn what_does_not_fit_changes_nothing() {
        let mut values = Values::new(ALL);
        for (name, text) in [
            ("switch", "maybe"),
            ("number", "many"),
            ("number", "NaN"),
            ("choice", "up"),
            ("color", "red"),
            ("color", "+f8800"),
        ] {
            assert!(!values.change(name, text), "{name} {text}");
        }
        assert_eq!(values, Values::new(ALL));
        values.change("number", "-3");
        assert_eq!(values.number("number"), 0.0);
    }

    #[test]
    #[should_panic(expected = "no setting `sound`")]
    fn a_setting_that_does_not_exist_is_a_mistake() {
        Values::new(ALL).is_on("sound");
    }
}
