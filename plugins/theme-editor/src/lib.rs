//! Changes the colors of the editor inside of it.
//!
//! This is also the example for plugins of your own. It only uses `lindworm-plugin`.

mod file;

use lindworm_plugin::{
    Action, Button, Color, Entry, Host, Icon, Id, Kind, Menu, Plugin, Rect, Setting, Style, Theme,
    Ui,
};

const EDIT: usize = 0;
const ACTIONS: &[Action] = &[
    Action::new("Edit the theme", Menu::Themes).with_icon(Icon::Palette),
    Action::new("Make a copy of the theme", Menu::Themes).with_icon(Icon::Copy),
];

const WARNS: &str = "Warn about texts that are hard to read";
const SETTINGS: &[Setting] =
    &[Setting::new(WARNS, Kind::Switch(true)).with_about("While you change the colors")];

const ROW: f32 = 28.0;
const SIDE: f32 = 12.0;
const LABEL: f32 = 124.0;
/// Room for the button that takes a value back.
const BESIDE: f32 = 24.0;
/// How many steps can be undone.
const MOST_STEPS: usize = 200;
/// Texts with less difference in brightness to what is behind them are hard to read.
const LEAST_DIFFERENCE: f32 = 0.35;

/// The names of numbers in a theme file, what they are called here, and their largest
/// value.
const NUMBERS: [(&str, &str, f32); 3] =
    [("contrast", "Contrast", 2.0), ("corner", "Round corners", 12.0), ("gap", "Gaps", 12.0)];

/// The colors that all others follow from.
const MAIN: [(&str, &str); 2] = [("base", "Background"), ("accent", "Accent")];

/// The names of colors in a theme file, and what they are called here.
const GROUPS: [(&str, &[(&str, &str)]); 5] = [
    (
        "Surfaces",
        &[
            ("window", "Behind the panels"),
            ("bar", "Bars and tabs"),
            ("panel", "Panels"),
            ("raised", "Buttons"),
            ("raised_hover", "Under the mouse"),
            ("field", "Fields"),
            ("line", "Lines"),
        ],
    ),
    ("Text", &[("text", "Text"), ("muted", "Less important"), ("faint", "Hints")]),
    ("While a game", &[("live", "runs"), ("past", "is frozen")]),
    ("Messages", &[("good", "Good"), ("warning", "Warning"), ("bad", "Error")]),
    (
        "Code",
        &[
            ("code_keyword", "Keywords"),
            ("code_type", "Types"),
            ("code_function", "Functions"),
            ("code_text", "Texts"),
            ("code_number", "Numbers"),
            ("code_comment", "Comments"),
        ],
    ),
];

/// The editor calls this when it starts.
pub fn plugin() -> Box<dyn Plugin> {
    Box::new(ThemeEditor::default())
}

#[derive(Default)]
pub struct ThemeEditor {
    /// The texts of the theme before each change.
    steps: Vec<String>,
    /// The theme that they are about.
    theme: String,
    /// The change of the last frame goes on while the mouse is held, as one step.
    is_dragging: bool,
}

impl Plugin for ThemeEditor {
    fn name(&self) -> &'static str {
        "Theme editor"
    }

    fn about(&self) -> &'static str {
        "Changes the colors of the editor while you look at them."
    }

    fn actions(&self) -> &'static [Action] {
        ACTIONS
    }

    fn settings(&self) -> &'static [Setting] {
        SETTINGS
    }

    fn perform(&mut self, action: usize, host: &mut Host) {
        if action != EDIT
            && let Err(problem) = host.themes.copy()
        {
            return host.complain(problem);
        }
        host.shows_panel = true;
    }

    fn show_panel(&mut self, ui: &mut Ui, area: Rect, host: &mut Host) {
        self.is_dragging &= ui.is_dragging_anything();
        if self.theme != host.themes.name() {
            host.themes.name().clone_into(&mut self.theme);
            self.steps.clear();
        }
        ui.scroll(Id::new("theme editor"), area, |ui, content| {
            let mut rest = content.inset(SIDE, 0.0);
            rest.cut_top(10.0);
            self.show_top(ui, &mut rest, host);
            self.show_values(ui, &mut rest, host);
            rest.top - content.top + 16.0
        });
    }
}

impl ThemeEditor {
    /// Which theme it is, and what can be done with all of it.
    fn show_top(&mut self, ui: &mut Ui, rest: &mut Rect, host: &mut Host) {
        let mut row = rest.cut_top(ROW);
        let more = row.cut_right(26.0).middle(26.0, 26.0);
        let undo = row.cut_right(28.0).middle(26.0, 26.0);
        row.cut_right(4.0);
        if self.steps.is_empty() {
            ui.icon(undo, Icon::Undo, 16.0, ui.theme.faint);
        } else if ui.icon_button(undo, Icon::Undo, "Take back the last change", false) {
            self.undo(host);
        }
        self.show_more(ui, more, host);
        show_choice(ui, row, host);
        rest.cut_top(6.0);

        if host.themes.is_own() {
            let mut row = rest.cut_top(ROW);
            ui.text(row.cut_left(LABEL), "Name", Style::Body, ui.theme.muted);
            let old = host.themes.name().to_owned();
            let id = Id::new(("theme name", &old));
            if let Some(new) = ui.text_field(id, row.inset(0.0, 1.0), &old, "Name") {
                match host.themes.rename(&new) {
                    // What can be undone is still about the same theme.
                    Ok(()) => host.themes.name().clone_into(&mut self.theme),
                    Err(problem) => host.complain(problem),
                }
            }
        } else {
            // As high as the name of a copy, so that nothing moves with the first change.
            let text = "Your first change makes a copy of it.";
            ui.text(rest.cut_top(ROW), text, Style::Small, ui.theme.faint);
        }
    }

    fn show_more(&mut self, ui: &mut Ui, button: Rect, host: &mut Host) {
        let menu = Id::new("more about the theme");
        if ui.icon_button(button, Icon::More, "More", false) {
            ui.open(menu);
        }
        let entry = |icon, text: &str| Entry {
            icon: Some(icon),
            text: text.to_owned(),
            ..Entry::default()
        };
        let entries = [
            entry(Icon::Copy, "Make a copy"),
            Entry { disabled: !host.themes.is_own(), ..entry(Icon::Trash, "Delete") },
        ];
        let done = match ui.menu(menu, button, &entries) {
            Some(0) => host.themes.copy(),
            Some(_) => {
                let name = host.themes.name().to_owned();
                let deleted = host.themes.delete();
                if deleted.is_ok() {
                    host.say(format!("{name} is in your trash"));
                }
                deleted
            }
            None => Ok(()),
        };
        if let Err(problem) = done {
            host.complain(problem);
        }
    }

    fn show_values(&mut self, ui: &mut Ui, rest: &mut Rect, host: &mut Host) {
        // In place of the heading, as a line of its own would move what is just dragged.
        let problem = hard_to_read(host.themes.text()).filter(|_| host.settings.is_on(WARNS));
        match problem {
            Some(problem) => heading(ui, rest, problem, ui.theme.warning),
            None => heading(ui, rest, "All colors follow from these", ui.accent),
        }
        for (name, label) in MAIN {
            self.show_color(ui, rest, host, name, label);
        }
        for (name, label, most) in NUMBERS {
            self.show_number(ui, rest, host, (name, label, most));
        }
        for (group, colors) in GROUPS {
            heading(ui, rest, group, ui.accent);
            for (name, label) in colors {
                self.show_color(ui, rest, host, name, label);
            }
        }
    }

    fn show_color(
        &mut self,
        ui: &mut Ui,
        rest: &mut Rect,
        host: &mut Host,
        name: &str,
        label: &str,
    ) {
        let text = host.themes.text().to_owned();
        let is_main = MAIN.iter().any(|(main, _)| *main == name);
        let row = self.show_label(ui, rest, host, (name, label), !is_main);
        let color = match file::value(&text, name) {
            Some(value) => read_color(value),
            None => Theme::parse(&text).ok().and_then(|theme| theme.color(name)),
        };
        let id = Id::new(("theme color", name));
        match ui.color_field(id, row.inset(0.0, 1.0), color, "Color") {
            Some(Ok(new)) => {
                let new = file::with(&text, name, &format!("{:06x}", new.to_hex()));
                self.change(ui, host, new);
            }
            Some(Err(typed)) => host.complain(format!("{typed} is not a color like ff8800")),
            None => {}
        }
    }

    fn show_number(
        &mut self,
        ui: &mut Ui,
        rest: &mut Rect,
        host: &mut Host,
        (name, label, most): (&str, &str, f32),
    ) {
        let text = host.themes.text().to_owned();
        let theme = match Theme::parse(&text) {
            Ok(theme) => theme,
            Err(problem) => {
                // A file that does not read cannot be changed here. The row is
                // drawn disabled, and the problem is said out loud.
                let mut row = rest.cut_top(ROW);
                ui.text(row.cut_left(LABEL), label, Style::Body, ui.theme.faint);
                host.complain(problem);
                return;
            }
        };
        let mut row = self.show_label(ui, rest, host, (name, label), true);
        let normal = match name {
            "corner" => theme.corner,
            "gap" => theme.gap,
            _ => 1.0,
        };
        let value = file::value(&text, name).and_then(|value| value.parse().ok()).unwrap_or(normal);
        let write = |value: f32| match name {
            "contrast" => format!("{value:.2}"),
            _ => format!("{value:.0}"),
        };
        let number = row.cut_right(34.0);
        ui.text_at(number, &write(value), Style::Small, ui.theme.muted, 1.0);
        if let Some(part) =
            ui.slider(Id::new(("theme number", name)), row, (value / most).clamp(0.0, 1.0))
        {
            self.change(ui, host, file::with(&text, name, &write(part * most)));
        }
    }

    /// The name of a value, and the way back if the file has a line for it. Returns the
    /// room for the value.
    fn show_label(
        &mut self,
        ui: &mut Ui,
        rest: &mut Rect,
        host: &mut Host,
        (name, label): (&str, &str),
        can_go_back: bool,
    ) -> Rect {
        let mut row = rest.cut_top(ROW);
        let is_set = file::value(host.themes.text(), name).is_some();
        let color = if is_set { ui.theme.text } else { ui.theme.muted };
        ui.text(row.cut_left(LABEL), label, Style::Body, color);
        let back = row.cut_right(BESIDE).middle(22.0, 22.0);
        let tip = "Work it out from the colors at the top";
        if is_set && can_go_back && ui.icon_button(back, Icon::Undo, tip, false) {
            let text = file::without(host.themes.text(), name);
            self.change(ui, host, text);
        }
        row
    }

    fn change(&mut self, ui: &Ui, host: &mut Host, text: String) {
        let before = host.themes.text().to_owned();
        if text == before {
            return;
        }
        if let Err(problem) = host.themes.change(text) {
            return host.complain(problem);
        }
        if !self.is_dragging {
            self.steps.push(before);
            if self.steps.len() > MOST_STEPS {
                self.steps.remove(0);
            }
        }
        self.is_dragging = ui.is_dragging_anything();
        // The first change of a theme of the editor went to a copy with another name.
        host.themes.name().clone_into(&mut self.theme);
    }

    fn undo(&mut self, host: &mut Host) {
        let Some(text) = self.steps.pop() else { return };
        if let Err(problem) = host.themes.change(text) {
            host.complain(problem);
        }
    }
}

/// The button with the name of the theme, which opens the list of all of them.
fn show_choice(ui: &mut Ui, area: Rect, host: &mut Host) {
    let menu = Id::new("theme to edit");
    let name = host.themes.name().to_owned();
    if ui.button(area.inset(0.0, 1.0), Button::Raised, Some(Icon::Palette), &name) {
        ui.open(menu);
    }
    let names = host.themes.names().to_vec();
    let entry = |theme: &String| Entry {
        icon: (*theme == name).then_some(Icon::Check),
        text: theme.clone(),
        ..Entry::default()
    };
    let entries: Vec<Entry> = names.iter().map(entry).collect();
    if let Some(chosen) = ui.menu(menu, area, &entries)
        && let Err(problem) = host.themes.choose(&names[chosen])
    {
        host.complain(problem);
    }
}

fn heading(ui: &mut Ui, rest: &mut Rect, text: &str, color: Color) {
    rest.cut_top(12.0);
    ui.text(rest.cut_top(24.0), text, Style::Strong, color);
}

fn read_color(value: &str) -> Option<Color> {
    u32::from_str_radix(value.trim_start_matches('#'), 16).ok().map(Color::hex)
}

/// Says so if somebody would have trouble with reading the editor.
fn hard_to_read(text: &str) -> Option<&'static str> {
    let theme = Theme::parse(text).ok()?;
    let is_close =
        |one: Color, other: Color| (one.brightness() - other.brightness()).abs() < LEAST_DIFFERENCE;
    if is_close(theme.text, theme.panel) {
        Some("The text is hard to read on panels.")
    } else if is_close(theme.text, theme.field) {
        Some("The text is hard to read in fields.")
    } else if is_close(theme.text, theme.raised) {
        Some("The text is hard to read on buttons.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
