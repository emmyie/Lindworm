//! The plugins that are compiled into the editor.

use std::panic::{self, AssertUnwindSafe};

use lindworm_plugin::{Host, Message, Plugin, Themes};
use lindworm_ui::{Rect, Ui};

use crate::actions::{Action, ActionInfo};

struct Entry {
    plugin: Box<dyn Plugin>,
    is_on: bool,
    /// It panicked, and stays off until the editor starts again.
    has_failed: bool,
}

#[derive(Default)]
pub struct Plugins {
    list: Vec<Entry>,
    /// The one whose panel is open.
    open: Option<usize>,
    /// One was switched on or off.
    is_changed: bool,
}

/// What the list of plugins shows.
pub struct About {
    pub name: &'static str,
    pub about: &'static str,
    pub is_on: bool,
    pub has_failed: bool,
}

impl Plugins {
    pub fn new(plugins: Vec<Box<dyn Plugin>>, switched_off: &[String]) -> Plugins {
        let entry = |plugin: Box<dyn Plugin>| Entry {
            is_on: !switched_off.iter().any(|name| name == plugin.name()),
            has_failed: false,
            plugin,
        };
        Plugins { list: plugins.into_iter().map(entry).collect(), ..Plugins::default() }
    }

    pub fn list(&self) -> impl Iterator<Item = About> {
        self.list.iter().map(|entry| About {
            name: entry.plugin.name(),
            about: entry.plugin.about(),
            is_on: entry.is_on,
            has_failed: entry.has_failed,
        })
    }

    pub fn switch(&mut self, place: usize) {
        let Some(entry) = self.list.get_mut(place).filter(|entry| !entry.has_failed) else {
            return;
        };
        entry.is_on = !entry.is_on;
        self.is_changed = true;
        if !entry.is_on {
            self.open.take_if(|open| *open == place);
        }
    }

    /// Whether one was switched on or off since the last call, so that there are other
    /// actions now.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.is_changed)
    }

    /// What those that are on can do.
    pub fn actions(&self) -> Vec<ActionInfo> {
        let entries = self.list.iter().enumerate().filter(|(_, entry)| entry.is_on);
        let actions = entries.flat_map(|(place, entry)| {
            let actions = entry.plugin.actions().iter().enumerate();
            actions.map(move |(action, info)| ActionInfo {
                action: Action::Plugin(place, action),
                name: info.name,
                icon: info.icon,
                menu: info.menu,
                first_shortcut: info.shortcut,
                plugin: entry.plugin.name(),
            })
        });
        actions.collect()
    }

    /// The name of the one whose panel is open.
    pub fn open(&self) -> Option<&'static str> {
        Some(self.list.get(self.open?)?.plugin.name())
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn perform(
        &mut self,
        place: usize,
        action: usize,
        themes: &mut dyn Themes,
    ) -> Option<Message> {
        self.call(place, themes, |plugin, host| plugin.perform(action, host))
    }

    /// Draws the panel that is open.
    pub fn show_panel(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        themes: &mut dyn Themes,
    ) -> Option<Message> {
        let place = self.open?;
        self.call(place, themes, |plugin, host| {
            ui.clipped(area, |ui| plugin.show_panel(ui, area, host));
        })
    }

    /// Calls a plugin, and returns what it has to say. If it panics, it is switched off.
    fn call(
        &mut self,
        place: usize,
        themes: &mut dyn Themes,
        run: impl FnOnce(&mut dyn Plugin, &mut Host),
    ) -> Option<Message> {
        let entry = self.list.get_mut(place).filter(|entry| entry.is_on)?;
        let mut host = Host::new(themes, self.open == Some(place));
        let plugin = entry.plugin.as_mut();
        let result = panic::catch_unwind(AssertUnwindSafe(|| run(plugin, &mut host)));
        if result.is_err() {
            (entry.is_on, entry.has_failed) = (false, true);
            self.is_changed = true;
            self.open.take_if(|open| *open == place);
            let name = entry.plugin.name();
            let text = format!("{name} stopped because of a mistake in it, and is off now.");
            return Some(Message { text, is_error: true });
        }
        if host.shows_panel {
            self.open = Some(place);
        } else {
            self.open.take_if(|open| *open == place);
        }
        host.take_message()
    }
}

#[cfg(test)]
mod tests {
    use lindworm_plugin::Menu;

    use super::*;
    use crate::themes::ThemeFiles;

    const ACTIONS: &[lindworm_plugin::Action] = &[
        lindworm_plugin::Action::new("Open", Menu::Help),
        lindworm_plugin::Action::new("Close", Menu::Help),
        lindworm_plugin::Action::new("Fail", Menu::Help),
    ];

    struct Tester(&'static str);

    impl Plugin for Tester {
        fn name(&self) -> &'static str {
            self.0
        }

        fn about(&self) -> &'static str {
            "For tests."
        }

        fn actions(&self) -> &'static [lindworm_plugin::Action] {
            ACTIONS
        }

        fn perform(&mut self, action: usize, host: &mut Host) {
            assert!(action < 2, "it fails");
            host.shows_panel = action == 0;
            host.say("Done");
        }
    }

    fn two() -> Plugins {
        Plugins::new(vec![Box::new(Tester("One")), Box::new(Tester("Two"))], &["Two".to_owned()])
    }

    #[test]
    fn one_panel_is_open_at_a_time() {
        let (mut plugins, mut themes) = (two(), ThemeFiles::built_in());
        plugins.switch(1);
        assert_eq!(plugins.perform(0, 0, &mut themes).unwrap().text, "Done");
        assert_eq!(plugins.open(), Some("One"));
        plugins.perform(1, 0, &mut themes);
        assert_eq!(plugins.open(), Some("Two"));
        // Closing one that is not open leaves the other.
        plugins.perform(0, 1, &mut themes);
        assert_eq!(plugins.open(), Some("Two"));
        plugins.switch(1);
        assert_eq!(plugins.open(), None);
    }

    #[test]
    fn a_plugin_that_is_off_has_no_actions() {
        let (mut plugins, mut themes) = (two(), ThemeFiles::built_in());
        assert_eq!(plugins.actions().len(), ACTIONS.len());
        assert!(plugins.perform(1, 0, &mut themes).is_none());
        plugins.switch(1);
        let actions = plugins.actions();
        assert_eq!(actions.len(), 2 * ACTIONS.len());
        assert_eq!(actions[3].action, Action::Plugin(1, 0));
        assert_eq!(actions[3].saved_name(), "Two: Open");
    }

    #[test]
    fn a_panic_switches_the_plugin_off_and_nothing_else() {
        let (mut plugins, mut themes) = (two(), ThemeFiles::built_in());
        plugins.switch(1);
        plugins.perform(0, 0, &mut themes);
        let message = plugins.perform(0, 2, &mut themes).unwrap();
        assert!(message.is_error && message.text.starts_with("One"), "{}", message.text);
        assert_eq!(plugins.open(), None);
        plugins.switch(0);
        let is_on: Vec<bool> = plugins.list().map(|about| about.is_on).collect();
        assert_eq!(is_on, [false, true]);
    }
}
