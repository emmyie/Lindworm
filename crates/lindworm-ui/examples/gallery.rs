//! A window with the controls of the editor, to judge how they look in a theme
//! without opening a project. Try it after a change to a control or a theme.
//!
//! `cargo run -p lindworm-ui --example gallery [theme]`
//!
//! The themes are Graphite, which is the one used if none is named, Viper, Ember
//! and Paper.

use std::time::Duration;

use lindworm_app::{Controls, Layer, Program, Screen, open_window};
use lindworm_draw::{Atlas, Color};
use lindworm_ui::{Button, Entry, Icon, Id, NumberField, ROW, Style, THEMES, Tab, Theme, Ui};

struct Gallery {
    ui: Ui,
    name: String,
    search: String,
    is_on: bool,
    volume: f32,
    color: Color,
    tab: usize,
    side: f32,
}

fn main() -> Result<(), String> {
    let wanted = std::env::args().nth(1).unwrap_or_else(|| "Graphite".to_owned());
    let (_, text) = THEMES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&wanted))
        .ok_or_else(|| format!("there is no theme called {wanted}"))?;
    open_window(Gallery {
        ui: Ui::new(Theme::parse(text)?),
        name: "Lantern".to_owned(),
        search: String::new(),
        is_on: true,
        volume: 0.4,
        color: Color::hex(0xffdf9a),
        tab: 0,
        side: 260.0,
    })
}

impl Program for Gallery {
    fn title(&self) -> String {
        "Lindworm controls".to_owned()
    }

    fn atlas(&mut self) -> Option<&mut Atlas> {
        Some(self.ui.atlas())
    }

    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
        layers: &mut Vec<Layer>,
    ) {
        let ui = &mut self.ui;
        let mut area = ui.begin(controls, screen, elapsed);
        ui.fill(area, ui.theme.window);

        let mut bar = area.cut_top(42.0);
        ui.fill(bar, ui.theme.bar);
        bar.cut_left(12.0);
        let logo = bar.cut_left(24.0);
        ui.icon(logo, Icon::Worm, 22.0, ui.accent);
        bar.cut_left(8.0);
        ui.text(bar, "Controls", Style::Strong, ui.theme.text);
        bar.cut_right(10.0);
        let width = ui.button_width(Some(Icon::Play), "Play");
        let play = bar.cut_right(width);
        ui.button(play.middle(width, 28.0), Button::Main, Some(Icon::Play), "Play");

        let mut side = area.cut_left(self.side);
        let border = area.cut_left(ui.theme.gap.max(1.0));
        ui.splitter(Id::new("side"), border, true, 1.0, &mut self.side, [180.0, 500.0]);
        ui.fill(side, ui.theme.panel);
        let tabs = [Tab::new("Fields"), Tab { count: 2, ..Tab::new("Problems") }];
        let (_, clicked) = ui.tabs(side.cut_top(33.0), &tabs, self.tab);
        self.tab = clicked.unwrap_or(self.tab);
        let mut rows = side.inset(10.0, 10.0);
        let mut row = || {
            let row = rows.cut_top(ROW - 2.0);
            rows.cut_top(5.0);
            row
        };
        ui.live_field(Id::new("search"), row(), &mut self.search, "Search");
        if let Some(name) = ui.text_field(Id::new("name"), row(), &self.name, "") {
            self.name = name;
        }
        let bad = ui.theme.bad;
        let look = NumberField {
            text: "0.63",
            name: Some(("x", bad)),
            unit: "m",
            ..NumberField::default()
        };
        ui.number_field(Id::new("x"), row(), look);
        let look = NumberField { text: "0.35", part: Some(0.35), ..NumberField::default() };
        ui.number_field(Id::new("slider"), row(), look);
        if ui.switch(Id::new("switch"), row(), self.is_on) {
            self.is_on = !self.is_on;
        }
        if let Some(volume) = ui.slider(Id::new("volume"), row(), self.volume) {
            self.volume = volume;
        }
        if let Some(Ok(color)) = ui.color_field(Id::new("color"), row(), Some(self.color), "") {
            self.color = color;
        }
        let mut buttons = row();
        ui.button(buttons.cut_left(90.0), Button::Raised, Some(Icon::Plus), "Add");
        buttons.cut_left(6.0);
        let menu = Id::new("menu");
        let more = buttons.cut_left(28.0);
        if ui.icon_button(more, Icon::More, "More things to do", false) {
            ui.open(menu);
        }
        let entry = |icon, text: &str, hint: &str| Entry {
            icon: Some(icon),
            text: text.to_owned(),
            hint: hint.to_owned(),
            ..Entry::default()
        };
        let entries = [
            entry(Icon::Copy, "Duplicate", "Ctrl D"),
            Entry { disabled: true, ..entry(Icon::Lock, "Lock", "") },
            Entry { separate: true, ..entry(Icon::Trash, "Delete", "Delete") },
        ];
        ui.menu(menu, more, &entries);

        ui.fill(area, ui.theme.window);
        ui.scroll(Id::new("text"), area.inset(24.0, 20.0), |ui, content| {
            let mut rows = content;
            for style in [Style::Large, Style::Title, Style::Strong, Style::Body, Style::Small] {
                let text =
                    format!("{style:?}: The worm winds around 12 lanterns, 0.5 above ground.");
                ui.text(rows.cut_top(30.0), &text, style, ui.theme.text);
            }
            let theme = ui.theme.clone();
            for (text, color) in [
                ("pub fn fly(world: &mut World, _: &Tick) {", theme.code_keyword),
                ("    if speed >= 1.5 && a != b { x -> y => z }", theme.code_type),
                ("    // Colors: function, text, number and comment", theme.code_comment),
                ("\"let there be light\"  42  curiosity()", theme.code_text),
            ] {
                ui.text(rows.cut_top(22.0), text, Style::Code, color);
            }
            rows.cut_top(14.0);
            let icons = [
                Icon::Select,
                Icon::Move,
                Icon::Shapes,
                Icon::Text,
                Icon::Snap,
                Icon::Grid,
                Icon::Layers,
                Icon::Box,
                Icon::Camera,
                Icon::Collider,
                Icon::Body,
                Icon::Braces,
                Icon::FileCode,
                Icon::Folder,
                Icon::Search,
                Icon::Rewind,
                Icon::StepBack,
                Icon::Pause,
                Icon::StepForward,
                Icon::Palette,
                Icon::Trash,
                Icon::Error,
            ];
            let mut line = rows.cut_top(28.0);
            for icon in icons {
                ui.icon_button(line.cut_left(30.0), icon, &format!("{icon:?}"), icon == Icon::Move);
            }
            rows.top - content.top + 400.0
        });
        controls.cursor = ui.cursor;
        *layers = ui.end();
    }
}
