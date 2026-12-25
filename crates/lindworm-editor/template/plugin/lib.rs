//! A plugin for the Lindworm editor. After a change, build it on the page Plugins of the
//! settings.

use lindworm_plugin::{Action, Event, Host, Icon, Kind, Menu, Plugin, Rect, Setting, Style, Ui};

/// The editor calls this once, when it starts.
pub fn plugin() -> Box<dyn Plugin> {
    Box::new(NewPlugin::default())
}

#[derive(Default)]
struct NewPlugin {
    saves: u32,
}

impl Plugin for NewPlugin {
    fn name(&self) -> &'static str {
        "{title}"
    }

    fn about(&self) -> &'static str {
        "Counts how often you save."
    }

    /// What it adds to the menus and to the search.
    fn actions(&self) -> &'static [Action] {
        const { &[Action::new("Show how often I saved", Menu::View).with_icon(Icon::Save)] }
    }

    /// What can be chosen for it on the page Plugins.
    fn settings(&self) -> &'static [Setting] {
        const { &[Setting::new("Praise me for every save", Kind::Switch(false))] }
    }

    /// Does one of the actions, given by its place in the list above.
    fn perform(&mut self, _action: usize, host: &mut Host) {
        host.shows_panel = !host.shows_panel;
    }

    /// Notices what happens in the editor.
    fn on(&mut self, event: &Event, host: &mut Host) {
        if *event == Event::Saved {
            self.saves += 1;
            if host.settings.is_on("Praise me for every save") {
                host.say("Saved. Well done!");
            }
        }
    }

    /// Draws the panel at the right side, in every frame while it is open.
    fn show_panel(&mut self, ui: &mut Ui, area: Rect, _host: &mut Host) {
        let mut rest = area.inset(12.0, 12.0);
        let text = format!("You saved {} times since the editor started.", self.saves);
        ui.paragraph(&mut rest, &text, Style::Body, ui.theme.text);
    }
}
