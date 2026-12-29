//! The page of the settings about plugins: what can be chosen for each, and those that the
//! user wrote.

use std::path::PathBuf;

use lindworm_plugin::{Kind, Setting, Values};
use lindworm_ui::{Button, Entry, Icon, Id, Key, NumberEdit, NumberField, Rect, Style, Ui};

use super::settings::{line, reset_button};
use crate::actions::open_with_system;
use crate::own::{OwnPlugins, State};

const ROW: f32 = 30.0;

/// Shows one setting of a plugin, and changes its value.
pub fn show_setting(
    ui: &mut Ui,
    rest: &mut Rect,
    plugin: &str,
    setting: &Setting,
    values: &mut Values,
) {
    let name = setting.name;
    let (area, arrow) = line(ui, rest, name, setting.about);
    if values.is_changed(name) && reset_button(ui, arrow, "Use the first value again") {
        values.change(name, &setting.first());
        return;
    }
    let id = Id::new(("plugin setting", plugin, name));
    let field = area.inset(0.0, 2.0);
    let now = values.text(name).to_owned();
    let new = match setting.kind {
        Kind::Switch(_) => {
            let mut area = area;
            if ui.switch(id, area.cut_right(36.0), values.is_on(name)) {
                values.switch(name);
            }
            None
        }
        Kind::Number { least, most, .. } => {
            let number = values.number(name);
            let span = most - least;
            let part = Some(if span == 0.0 { 0.0 } else { (number - least) / span });
            match ui.number_field(id, field, NumberField { text: &now, part, ..Default::default() })
            {
                Some(NumberEdit::Typed(typed)) => Some(typed),
                Some(NumberEdit::Part(part)) => {
                    Some(rounded(least + part * span, span))
                }
                Some(NumberEdit::Steps(steps)) => {
                    let step = span / 100.0;
                    Some(rounded(number + steps as f32 * step, span))
                }
                None => None,
            }
        }
        Kind::Choice(all) => choose(ui, id, field, all, &now),
        Kind::Text(_) => ui.text_field(id, field, &now, ""),
        Kind::Color(_) => {
            let color = Some(values.color(name));
            ui.color_field(id, field, color, "").map(|new| match new {
                Ok(new) => format!("{:06x}", new.to_hex()),
                Err(typed) => typed,
            })
        }
    };
    if let Some(new) = new {
        values.change(name, &new);
    }
}

fn choose(ui: &mut Ui, id: Id, area: Rect, all: &[&str], now: &str) -> Option<String> {
    if ui.button(area, Button::Raised, None, now) {
        ui.open(id);
    }
    let entry = |choice: &&str| Entry {
        icon: (*choice == now).then_some(Icon::Check),
        text: (*choice).to_owned(),
        ..Entry::default()
    };
    let entries: Vec<Entry> = all.iter().map(entry).collect();
    ui.menu(id, area, &entries).map(|chosen| all[chosen].to_owned())
}

/// As exact as a mouse can be on a scale of this length.
fn rounded(number: f32, length: f32) -> String {
    let digits = (2.0 - length.max(0.001).log10().floor()).clamp(0.0, 6.0) as usize;
    let text = format!("{number:.digits$}");
    // Without zeros at the end.
    text.parse::<f32>().map_or(text, |number| number.to_string())
}

/// The part of the page about the plugins that the user wrote.
#[derive(Default)]
pub struct OwnPage {
    /// The name of a new one, while the user types it.
    new: Option<String>,
    problem: Option<String>,
}

impl OwnPage {
    /// Returns whether the editor shall start again.
    pub fn show(&mut self, ui: &mut Ui, rest: &mut Rect, own: &mut OwnPlugins) -> bool {
        own.look();
        rest.cut_top(14.0);
        ui.text(rest.cut_top(26.0), "Your plugins", Style::Strong, ui.accent);
        let text = "Plugins of your own are written in Rust, and work in all of your projects. \
                    They can do anything that you can do on this computer, so only use those \
                    that you trust.";
        ui.paragraph(rest, text, Style::Small, ui.theme.faint);
        rest.cut_top(8.0);
        for plugin in &own.list {
            let mut row = rest.cut_top(ROW);
            let show = row.cut_right(ui.button_width(None, "Show files")).inset(0.0, 2.0);
            ui.icon(row.cut_left(20.0), Icon::Box, 16.0, ui.theme.muted);
            row.cut_left(10.0);
            ui.text(row, &plugin.package, Style::Body, ui.theme.text);
            if ui.button(show, Button::Plain, None, "Show files") {
                self.problem = open_with_system(&plugin.folder).err();
            }
        }
        let must_restart = self.show_state(ui, rest, own);
        self.show_new(ui, rest, own);
        for problem in [&self.problem, &own.problem].into_iter().flatten() {
            rest.cut_top(8.0);
            ui.paragraph(rest, problem, Style::Small, ui.theme.bad);
        }
        must_restart
    }

    /// Says whether this editor has them, with a button for the next step.
    fn show_state(&mut self, ui: &mut Ui, rest: &mut Rect, own: &mut OwnPlugins) -> bool {
        let (text, button, look) = match own.state() {
            State::Empty => return false,
            State::InUse => ("This editor has them.".to_owned(), "Build again", Button::Plain),
            State::MustBuild => {
                let text = "Build them to use them. The first time takes some minutes.";
                (text.to_owned(), "Build", Button::Main)
            }
            State::IsBuilding => {
                let (step, time) = own.progress().unwrap_or_default();
                (format!("{step}, for {} s", time.as_secs()), "Stop", Button::Raised)
            }
            State::MustRestart => {
                ("Start the editor again to use them.".to_owned(), "Restart", Button::Main)
            }
        };
        rest.cut_top(4.0);
        let mut row = rest.cut_top(ROW);
        let area = row.cut_right(ui.button_width(None, button)).inset(0.0, 1.0);
        ui.text(row, &text, Style::Body, ui.theme.muted);
        if !ui.button(area, look, None, button) {
            return false;
        }
        match own.state() {
            State::MustRestart => return true,
            State::IsBuilding => own.stop_building(),
            _ => own.build(),
        }
        false
    }

    fn show_new(&mut self, ui: &mut Ui, rest: &mut Rect, own: &mut OwnPlugins) {
        rest.cut_top(6.0);
        let mut row = rest.cut_top(ROW);
        let Some(name) = &mut self.new else {
            let mut button = |ui: &mut Ui, icon, text: &str| {
                let area = row.cut_left(ui.button_width(Some(icon), text)).inset(0.0, 1.0);
                row.cut_left(6.0);
                ui.button(area, Button::Raised, Some(icon), text)
            };
            if button(ui, Icon::Plus, "New plugin") {
                self.new = Some(String::new());
                self.problem = None;
                ui.type_in(Id::new("new plugin"), "");
            }
            if button(ui, Icon::Folder, "Show folder") {
                self.problem = own.make_folder().and_then(|folder| open_with_system(&folder)).err();
            }
            return;
        };
        let make = row.cut_right(ui.button_width(None, "Make it")).inset(0.0, 1.0);
        row.cut_right(6.0);
        let cancel = row.cut_right(ui.button_width(None, "Cancel")).inset(0.0, 1.0);
        row.cut_right(6.0);
        ui.live_field(Id::new("new plugin"), row.inset(0.0, 1.0), name, "Name of the plugin");
        let is_done = ui.was_typing() && ui.input.key(Key::Enter);
        if ui.button(cancel, Button::Raised, None, "Cancel") {
            self.new = None;
            self.problem = None;
        } else if ui.button(make, Button::Main, None, "Make it") || is_done {
            let made: Result<PathBuf, String> = own.create(name);
            match made.and_then(|folder| open_with_system(&folder)) {
                Ok(()) => (self.new, self.problem) = (None, None),
                Err(problem) => self.problem = Some(problem),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_number_has_no_more_digits_than_needed() {
        assert_eq!(rounded(0.299_999_9, 1.0), "0.3");
        assert_eq!(rounded(4.3219, 8.0), "4.32");
        assert_eq!(rounded(512.345, 1000.0), "512");
        assert_eq!(rounded(1.0, 0.0), "1");
    }
}
