//! The plugins that are compiled into the editor.

use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;

use lindworm_plugin::{Event, Host, Message, Plugin, Themes, Values};
use lindworm_ui::{Rect, Ui};

use crate::actions::{Action, ActionInfo};
use crate::settings::Settings;

/// The name of the package of a plugin, and its function `plugin`.
pub type Named = (&'static str, fn() -> Box<dyn Plugin>);

struct Entry {
    plugin: Box<dyn Plugin>,
    name: &'static str,
    about: &'static str,
    actions: &'static [lindworm_plugin::Action],
    values: Values,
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
    /// What the user chose for one of them is another value now.
    has_new_values: bool,
    /// The folder of the project that is open.
    pub project: Option<PathBuf>,
}

/// What the list of plugins shows.
pub struct About {
    pub name: &'static str,
    pub about: &'static str,
    pub is_on: bool,
    pub has_failed: bool,
}

impl Plugins {
    /// Also says what is wrong with those that cannot be used.
    pub fn new(plugins: &[Named], settings: &Settings) -> (Plugins, Vec<String>) {
        let (mut list, mut problems) = (Vec::<Entry>::new(), Vec::new());
        for (package, make) in plugins {
            match panic::catch_unwind(AssertUnwindSafe(|| entry(make(), settings))) {
                Ok(new) if list.iter().any(|other| other.name == new.name) => {
                    let name = new.name;
                    problems.push(format!("{package} is not used. There is a {name} already."));
                }
                Ok(new) => list.push(new),
                Err(_) => problems.push(format!("{package} does not start. It has a mistake.")),
            }
        }
        (Plugins { list, ..Plugins::default() }, problems)
    }

    pub fn list(&self) -> impl Iterator<Item = About> {
        self.list.iter().map(|entry| About {
            name: entry.name,
            about: entry.about,
            is_on: entry.is_on,
            has_failed: entry.has_failed,
        })
    }

    /// What the user can choose for one of them. There is nothing while it is off.
    pub fn values(&self, place: usize) -> Option<&Values> {
        self.list.get(place).filter(|entry| entry.is_on).map(|entry| &entry.values)
    }

    pub fn set_values(&mut self, place: usize, values: Values) {
        if let Some(entry) = self.list.get_mut(place) {
            self.has_new_values |= entry.values != values;
            entry.values = values;
        }
    }

    /// Writes down what was chosen since the last call.
    pub fn keep_values(&mut self, settings: &mut Settings) {
        if !std::mem::take(&mut self.has_new_values) {
            return;
        }
        for Entry { name: plugin, values, .. } in &self.list {
            for setting in values.settings() {
                let name = setting.name;
                let text = values.is_changed(name).then(|| values.text(name));
                settings.set_plugin_value(plugin, name, text);
            }
        }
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
            let actions = entry.actions.iter().enumerate();
            actions.map(move |(action, info)| ActionInfo {
                action: Action::Plugin(place, action),
                name: info.name,
                icon: info.icon,
                menu: info.menu,
                first_shortcut: info.shortcut,
                plugin: entry.name,
            })
        });
        actions.collect()
    }

    /// The name of the one whose panel is open.
    pub fn open(&self) -> Option<&'static str> {
        Some(self.list.get(self.open?)?.name)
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

    /// Tells all of them what happened, and returns what they have to say about it.
    pub fn tell(&mut self, event: &Event, themes: &mut dyn Themes) -> Vec<Message> {
        let places = 0..self.list.len();
        let call = |place| self.call(place, themes, |plugin, host| plugin.on(event, host));
        places.filter_map(call).collect()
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
        let mut host = Host::new(themes, entry.values.clone());
        host.shows_panel = self.open == Some(place);
        host.project = self.project.as_deref();
        let plugin = entry.plugin.as_mut();
        let result = panic::catch_unwind(AssertUnwindSafe(|| run(plugin, &mut host)));
        if result.is_err() {
            (entry.is_on, entry.has_failed) = (false, true);
            self.is_changed = true;
            self.open.take_if(|open| *open == place);
            let name = entry.name;
            let text = format!("{name} stopped because of a mistake in it, and is off now.");
            return Some(Message { text, is_error: true });
        }
        if host.shows_panel {
            self.open = Some(place);
        } else {
            self.open.take_if(|open| *open == place);
        }
        let message = host.take_message();
        let values = host.settings;
        self.set_values(place, values);
        message
    }
}

fn entry(plugin: Box<dyn Plugin>, settings: &Settings) -> Entry {
    let name = plugin.name();
    let mut values = Values::new(plugin.settings());
    for setting in values.settings() {
        if let Some(text) = settings.plugin_value(name, setting.name) {
            // One that does not fit any more is as if nobody had chosen it.
            values.change(setting.name, text);
        }
    }
    Entry {
        name,
        about: plugin.about(),
        actions: plugin.actions(),
        values,
        is_on: !settings.plugins_off.iter().any(|off| off == name),
        has_failed: false,
        plugin,
    }
}

#[cfg(test)]
mod tests {
    use lindworm_plugin::{Kind, Menu, Setting};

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

        fn settings(&self) -> &'static [Setting] {
            SETTINGS
        }

        fn perform(&mut self, action: usize, host: &mut Host) {
            assert!(action < 2, "it fails");
            host.shows_panel = action == 0;
            host.say("Done");
        }

        fn on(&mut self, event: &Event, host: &mut Host) {
            assert_ne!(*event, Event::Closing, "it fails");
            if host.settings.is_on("Talks") {
                host.say(format!("{event:?} in {:?}", host.project));
                host.settings.change("Last", "something");
            }
        }
    }

    const SETTINGS: &[Setting] =
        &[Setting::new("Talks", Kind::Switch(true)), Setting::new("Last", Kind::Text(""))];
    const ONE: Named = ("one", || Box::new(Tester("One")));
    const TWO: Named = ("two", || Box::new(Tester("Two")));

    fn two() -> Plugins {
        let mut settings = Settings::default();
        settings.switch_plugin("Two", false);
        let (plugins, problems) = Plugins::new(&[ONE, TWO], &settings);
        assert_eq!(problems, Vec::<String>::new());
        plugins
    }

    #[test]
    fn a_plugin_that_cannot_start_is_left_out() {
        const BROKEN: Named = ("broken", || panic!("it fails"));
        const TWIN: Named = ("twin", || Box::new(Tester("One")));
        let (plugins, problems) = Plugins::new(&[BROKEN, ONE, TWIN, TWO], &Settings::default());
        let names: Vec<&str> = plugins.list().map(|about| about.name).collect();
        assert_eq!(names, ["One", "Two"]);
        assert_eq!(problems.len(), 2);
        assert!(problems[0].starts_with("broken") && problems[1].starts_with("twin"));
    }

    #[test]
    fn those_that_are_on_are_told_what_happened() {
        let (mut plugins, mut themes) = (two(), ThemeFiles::built_in());
        plugins.project = Some("/garden".into());
        let texts = |messages: Vec<Message>| -> Vec<String> {
            messages.into_iter().map(|message| message.text).collect()
        };
        let said = texts(plugins.tell(&Event::Saved, &mut themes));
        assert_eq!(said, ["Saved in Some(\"/garden\")"]);
        // One that fails does not keep the event from the others.
        plugins.switch(1);
        let said = plugins.tell(&Event::Closing, &mut themes);
        assert!(said.len() == 2 && said.iter().all(|message| message.is_error));
        assert!(plugins.tell(&Event::Saved, &mut themes).is_empty());
    }

    #[test]
    fn what_was_chosen_for_a_plugin_is_remembered() {
        let (mut plugins, mut themes) = (two(), ThemeFiles::built_in());
        let mut settings = Settings::default();
        let mut values = plugins.values(0).unwrap().clone();
        assert!(plugins.values(1).is_none(), "it is off");
        plugins.tell(&Event::Saved, &mut themes);
        plugins.keep_values(&mut settings);
        assert_eq!(settings.plugin_value("One", "Last"), Some("something"));
        assert_eq!(settings.plugin_value("One", "Talks"), None, "it is as at first");

        values.switch("Talks");
        plugins.set_values(0, values);
        plugins.keep_values(&mut settings);
        assert_eq!(settings.plugin_value("One", "Talks"), Some("off"));
        assert_eq!(settings.plugin_value("One", "Last"), None);
        let (mut again, _) = Plugins::new(&[ONE], &settings);
        assert!(again.tell(&Event::Saved, &mut themes).is_empty());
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
