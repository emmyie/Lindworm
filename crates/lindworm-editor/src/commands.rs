//! Everything that can be done, also by plugins, with the keys that the user has for it.

use lindworm_ui::Shortcut;

use crate::actions::{ACTIONS, Action, ActionInfo};

/// Written for an action whose key was taken away.
const NO_KEY: &str = "none";

/// The keys that the user chose, as the names of actions and the texts of their
/// shortcuts. What this version does not know stays in it, such as the keys for a plugin
/// that is switched off.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct ChosenKeys(Vec<(String, String)>);

impl ChosenKeys {
    pub fn lines(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, text)| (name.as_str(), text.as_str()))
    }

    pub fn add_line(&mut self, name: &str, text: &str) {
        self.0.retain(|(other, _)| other != name);
        self.0.push((name.to_owned(), text.to_owned()));
    }

    /// Nothing if the user did not choose anything for it.
    fn of(&self, info: &ActionInfo) -> Option<Option<Shortcut>> {
        let name = info.saved_name();
        let (_, text) = self.0.iter().find(|(other, _)| *other == name)?;
        if text == NO_KEY { Some(None) } else { Shortcut::parse(text).map(Some) }
    }

    /// Gives an action a key, or takes it away. If the user chose the same key for
    /// something else before, that gets its first one back. `all` are all actions.
    pub fn choose(&mut self, info: &ActionInfo, shortcut: Option<Shortcut>, all: &[ActionInfo]) {
        let text = shortcut.map_or(NO_KEY.to_owned(), Shortcut::text);
        let name = info.saved_name();
        self.0.retain(|(other, chosen)| *other != name && (shortcut.is_none() || *chosen != text));
        // If two have the same first key, only a choice decides between them.
        let is_shared = shortcut.is_some()
            && all.iter().any(|it| it.action != info.action && it.first_shortcut == shortcut);
        if shortcut != info.first_shortcut || is_shared {
            self.0.push((name, text));
        }
    }

    pub fn use_first(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Debug)]
pub struct Commands {
    list: Vec<ActionInfo>,
    /// One for each in the list.
    shortcuts: Vec<Option<Shortcut>>,
}

impl Default for Commands {
    fn default() -> Commands {
        Commands::new(&[], &ChosenKeys::default())
    }
}

impl Commands {
    /// What the user chose comes first. An action whose own key is taken then has none.
    pub fn new(of_plugins: &[ActionInfo], chosen: &ChosenKeys) -> Commands {
        let list = [ACTIONS, of_plugins].concat();
        let mut shortcuts: Vec<Option<Shortcut>> = vec![None; list.len()];
        let mut give = |place: usize, shortcut: Option<Shortcut>| {
            if !shortcuts.contains(&shortcut) {
                shortcuts[place] = shortcut;
            }
        };
        for (place, info) in list.iter().enumerate() {
            give(place, chosen.of(info).flatten());
        }
        for (place, info) in list.iter().enumerate() {
            if chosen.of(info).is_none() {
                give(place, info.first_shortcut);
            }
        }
        Commands { list, shortcuts }
    }

    pub fn all(&self) -> &[ActionInfo] {
        &self.list
    }

    pub fn shortcut(&self, action: Action) -> Option<Shortcut> {
        let place = self.list.iter().position(|info| info.action == action)?;
        self.shortcuts[place]
    }

    /// What to press for an action. Empty if it has no key.
    pub fn text(&self, action: Action) -> String {
        self.shortcut(action).map_or(String::new(), Shortcut::text)
    }

    /// The same for a sentence, which names the action if there is no key.
    pub fn key(&self, action: Action) -> String {
        match self.shortcut(action) {
            Some(shortcut) => shortcut.text(),
            None => format!("\u{201c}{}\u{201d}", ActionInfo::of(action).name),
        }
    }

    /// The first action whose shortcut `fits`.
    pub fn find(&self, fits: impl Fn(Action, Shortcut) -> bool) -> Option<Action> {
        let mut all = self.list.iter().zip(&self.shortcuts);
        let found = all.find(|(info, shortcut)| shortcut.is_some_and(|it| fits(info.action, it)));
        found.map(|(info, _)| info.action)
    }

    /// What this key does now.
    pub fn user_of(&self, shortcut: Shortcut) -> Option<&ActionInfo> {
        let place = self.shortcuts.iter().position(|other| *other == Some(shortcut))?;
        Some(&self.list[place])
    }
}

#[cfg(test)]
mod tests {
    use lindworm_plugin::Menu;

    use super::*;

    fn shortcut(text: &str) -> Shortcut {
        Shortcut::parse(text).unwrap()
    }

    fn choose(chosen: &mut ChosenKeys, action: Action, text: &str) {
        let wanted = (text != NO_KEY).then(|| shortcut(text));
        chosen.choose(ActionInfo::of(action), wanted, ACTIONS);
    }

    #[test]
    fn a_chosen_key_is_taken_from_whatever_had_it() {
        let mut chosen = ChosenKeys::default();
        choose(&mut chosen, Action::Grid, "Ctrl S");
        let commands = Commands::new(&[], &chosen);
        assert_eq!(commands.text(Action::Grid), "Ctrl S");
        assert_eq!(commands.text(Action::Save), "");
        assert_eq!(commands.key(Action::Save), "\u{201c}Save\u{201d}");
        assert_eq!(commands.user_of(shortcut("Ctrl S")).unwrap().action, Action::Grid);
        assert!(commands.user_of(shortcut("G")).is_none());

        // The key goes back, and with it everything is as it was.
        choose(&mut chosen, Action::Save, "Ctrl S");
        assert_eq!(chosen, ChosenKeys::default());
    }

    #[test]
    fn no_key_is_used_twice_whatever_the_file_says() {
        let mut chosen = ChosenKeys::default();
        for name in ["Grid", "Export", "Quit"] {
            chosen.add_line(name, "Ctrl S");
        }
        chosen.add_line("Undo", "nonsense");
        let commands = Commands::new(&[], &chosen);
        for (place, one) in commands.shortcuts.iter().enumerate() {
            let is_twin = |other: &Option<Shortcut>| other.is_some() && other == one;
            assert!(!commands.shortcuts[place + 1..].iter().any(is_twin), "{one:?}");
        }
        assert_eq!(commands.text(Action::Undo), "Ctrl Z", "what cannot be read is left out");
    }

    #[test]
    fn an_action_can_be_without_a_key() {
        let mut chosen = ChosenKeys::default();
        choose(&mut chosen, Action::Quit, NO_KEY);
        choose(&mut chosen, Action::Grid, NO_KEY);
        let commands = Commands::new(&[], &chosen);
        assert_eq!(commands.text(Action::Quit), "");
        assert_eq!(commands.text(Action::Grid), "");
        assert_eq!(chosen.lines().count(), 2, "one without a key takes nothing from another");
    }

    fn of_plugin(name: &'static str, text: &str) -> ActionInfo {
        ActionInfo {
            action: Action::Plugin(0, 0),
            name,
            icon: None,
            menu: Menu::Help,
            first_shortcut: Some(shortcut(text)),
            plugin: "Greeter",
        }
    }

    #[test]
    fn a_plugin_gets_its_key_only_if_it_is_free() {
        let chosen = ChosenKeys::default();
        let commands = Commands::new(&[of_plugin("Save", "Ctrl S")], &chosen);
        assert_eq!(commands.text(Action::Plugin(0, 0)), "");
        assert_eq!(commands.text(Action::Save), "Ctrl S");
        let commands = Commands::new(&[of_plugin("Save", "Ctrl K")], &chosen);
        assert_eq!(commands.text(Action::Plugin(0, 0)), "Ctrl K");

        // An action of the editor with the same name is another one.
        let mut chosen = ChosenKeys::default();
        chosen.choose(&of_plugin("Save", "Ctrl K"), Some(shortcut("Ctrl J")), ACTIONS);
        let commands = Commands::new(&[of_plugin("Save", "Ctrl K")], &chosen);
        assert_eq!(commands.text(Action::Plugin(0, 0)), "Ctrl J");
        assert_eq!(commands.text(Action::Save), "Ctrl S");
    }

    #[test]
    fn a_choice_decides_between_two_with_the_same_first_key() {
        let of_plugins = [of_plugin("Save", "Ctrl S")];
        let all = [ACTIONS, &of_plugins].concat();
        let mut chosen = ChosenKeys::default();
        let mut choose = |info: &ActionInfo| {
            chosen.choose(info, Some(shortcut("Ctrl S")), &all);
            let commands = Commands::new(&of_plugins, &chosen);
            (commands.text(Action::Plugin(0, 0)), commands.text(Action::Save))
        };
        assert_eq!(choose(&of_plugins[0]), ("Ctrl S".to_owned(), String::new()));
        assert_eq!(choose(ActionInfo::of(Action::Save)), (String::new(), "Ctrl S".to_owned()));
    }
}
