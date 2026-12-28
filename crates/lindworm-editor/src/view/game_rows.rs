//! The settings of the game, as they are on the page Project of the window with all
//! settings.

use lindworm_ui::{Button, Entry, Icon, Id, NumberEdit, NumberField, Rect, Style, Ui};
use lindworm_world::{Color, FarObjects, Fx, GameSettings, Language, Settings, Sheet, WhenFar};

use super::languages::choose_language;
use super::picture::{frame_of, whole_number};
use super::settings::{line, reset_button};
use crate::pictures::PictureFiles;

/// The smallest window that the page offers.
const SMALLEST_WINDOW: i32 = 64;
const LIST_ROW: f32 = 34.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameRow {
    Title,
    Version,
    Icon,
    Language,
    Window,
    Resizable,
    FullScreen,
    Vsync,
    FpsCap,
    BackgroundFpsCap,
    LowLatency,
    Background,
    Resolution,
    WholePixels,
    SmoothEdges,
    SmoothPictures,
    Gravity,
    Sleeping,
    Cores,
    WaySteps,
    Far,
    FarEvery,
    FarScreens,
    FarObjects,
    LoadTicks,
}

/// What the page reads, and what it changes.
pub struct GamePage<'a> {
    pub game: GameSettings,
    /// What was changed about it, such as "Change the title".
    pub step: Option<String>,
    pub pictures: &'a PictureFiles,
    /// How they are cut into frames.
    pub sheets: &'a [Sheet],
    /// What is wrong with the file.
    pub damaged: Option<&'a str>,
    /// The title of a game that has none.
    pub first_title: String,
}

/// The files, and how they are cut into frames.
type Pictures<'a> = (&'a PictureFiles, &'a [Sheet]);

impl GameRow {
    pub const ALL: [(&'static str, GameRow); 25] = [
        ("Game", GameRow::Title),
        ("Game", GameRow::Version),
        ("Game", GameRow::Icon),
        ("Game", GameRow::Language),
        ("Window", GameRow::Window),
        ("Window", GameRow::Resizable),
        ("Window", GameRow::FullScreen),
        ("Window", GameRow::Vsync),
        ("Window", GameRow::FpsCap),
        ("Window", GameRow::BackgroundFpsCap),
        ("Window", GameRow::LowLatency),
        ("Pictures", GameRow::Background),
        ("Pictures", GameRow::Resolution),
        ("Pictures", GameRow::WholePixels),
        ("Pictures", GameRow::SmoothEdges),
        ("Pictures", GameRow::SmoothPictures),
        ("Physics", GameRow::Gravity),
        ("Physics", GameRow::Sleeping),
        ("Speed", GameRow::Cores),
        ("Speed", GameRow::WaySteps),
        ("Far from the players", GameRow::Far),
        ("Far from the players", GameRow::FarEvery),
        ("Far from the players", GameRow::FarScreens),
        ("Levels in regions", GameRow::FarObjects),
        ("Levels in regions", GameRow::LoadTicks),
    ];

    /// The name of the setting in the file.
    fn key(self) -> &'static str {
        match self {
            GameRow::Title => "title",
            GameRow::Version => "version",
            GameRow::Icon => "icon",
            GameRow::Language => "language",
            GameRow::Window => "window",
            GameRow::Resizable => "resizable",
            GameRow::FullScreen => "full_screen",
            GameRow::Vsync => "vsync",
            GameRow::FpsCap => "fps_cap",
            GameRow::BackgroundFpsCap => "background_fps_cap",
            GameRow::LowLatency => "low_latency",
            GameRow::Resolution => "resolution",
            GameRow::WholePixels => "whole_pixels",
            GameRow::Background => "background",
            GameRow::SmoothEdges => "smooth_edges",
            GameRow::SmoothPictures => "smooth_pictures",
            GameRow::Gravity => "gravity",
            GameRow::Sleeping => "sleeping",
            GameRow::Cores => "cores",
            GameRow::WaySteps => "way_steps",
            GameRow::Far => "far",
            GameRow::FarEvery => "far_every",
            GameRow::FarScreens => "far_screens",
            GameRow::FarObjects => "far_objects",
            GameRow::LoadTicks => "load_ticks",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GameRow::Title => "Title",
            GameRow::Version => "Version",
            GameRow::Icon => "Icon",
            GameRow::Language => "Language",
            GameRow::Window => "Size of the window",
            GameRow::Resizable => "Resizable window",
            GameRow::FullScreen => "Full screen",
            GameRow::Vsync => "Wait for the screen (vsync)",
            GameRow::FpsCap => "FPS cap",
            GameRow::BackgroundFpsCap => "FPS cap in the background",
            GameRow::LowLatency => "Low latency",
            GameRow::Resolution => "Rows of pixels",
            GameRow::WholePixels => "Whole pixels (for pixel art)",
            GameRow::Background => "Background",
            GameRow::SmoothEdges => "Smooth edges (anti-aliasing)",
            GameRow::SmoothPictures => "Smooth pictures",
            GameRow::Gravity => "Gravity",
            GameRow::Sleeping => "Bodies that lie still sleep",
            GameRow::Cores => "Cores of the processor",
            GameRow::WaySteps => "Steps to find ways in a tick",
            GameRow::Far => "What far things do",
            GameRow::FarEvery => "When run slower, every",
            GameRow::FarScreens => "Far begins after",
            GameRow::FarObjects => "Objects of far regions",
            GameRow::LoadTicks => "A region arrives after",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            GameRow::Title => "At the top of the window",
            GameRow::Version => "Of your game, such as 1.2",
            GameRow::Icon => "The first frame of a picture",
            GameRow::Language => "What you write your texts in",
            GameRow::Window => "When the game starts",
            GameRow::Resizable => "Players can drag its edges",
            GameRow::FullScreen => "Until the player chooses something else",
            GameRow::Vsync => "Until the player chooses something else",
            GameRow::FpsCap => "Up to 1000, or 0 for none. Rules can change it",
            GameRow::BackgroundFpsCap => "While another window is in front, or 0",
            GameRow::LowLatency => "Keys show sooner, but slow computers stutter",
            GameRow::Resolution => "Such as 180 for pixel art, or 0 for all of the window",
            GameRow::WholePixels => "Sharp, and all of the same size",
            GameRow::Background => "For cameras without a color of their own",
            GameRow::SmoothEdges => "Without steps. Rules can change it for the player",
            GameRow::SmoothPictures => "Not for pixel art. A picture can differ",
            GameRow::Gravity => "For bodies without a gravity of their own",
            GameRow::Sleeping => "Saves time. A body can differ",
            GameRow::Cores => "0 for all of them. The game plays the same",
            GameRow::WaySteps => "0 for no limit. Walkers wait their turn",
            GameRow::Far => "Resting saves time. An object can differ",
            GameRow::FarEvery => "Ticks. There are 60 of them in a second",
            GameRow::FarScreens => "Screens beyond what a player sees",
            GameRow::FarObjects => "Leaving saves memory. An object can differ",
            GameRow::LoadTicks => "Ticks. The disk has that long",
        }
    }

    fn value(self, game: &GameSettings) -> String {
        let mut values = game.values().into_iter();
        values.find(|(key, _)| *key == self.key()).map(|(_, value)| value).unwrap_or_default()
    }

    /// What it is called in the list of steps to undo.
    fn step(self) -> String {
        let name = self.name().split(" (").next().unwrap_or_default();
        format!("Change {}", name.to_lowercase())
    }
}

/// `typed` is what is typed into a list to find something there.
pub fn show(ui: &mut Ui, rest: &mut Rect, row: GameRow, page: &mut GamePage, typed: &mut String) {
    let before = page.game.clone();
    let (area, arrow) = line(ui, rest, row.name(), row.about());
    let id = Id::new(("game setting", row.key()));
    let field = area.inset(0.0, 2.0);
    let game = &mut page.game;
    match row {
        GameRow::Title => {
            let new = ui.text_field(id, field, &game.title, &page.first_title);
            game.title = new.map_or_else(|| game.title.clone(), |new| new.trim().to_owned());
        }
        GameRow::Version => {
            let new = ui.text_field(id, field, &game.version, "none");
            game.version = new.map_or_else(|| game.version.clone(), |new| new.trim().to_owned());
        }
        GameRow::Icon => choose_icon(ui, id, area, game, (page.pictures, page.sheets)),
        GameRow::Language => show_language(ui, id, field, game, typed),
        GameRow::Window => show_size(ui, id, area, &mut game.window),
        GameRow::Resizable => switch(ui, id, area, &mut game.resizable),
        GameRow::FullScreen => switch(ui, id, area, &mut game.full_screen),
        GameRow::Vsync => switch(ui, id, area, &mut game.vsync),
        GameRow::FpsCap => show_number(ui, id, field, &mut game.fps_cap, Settings::MOST_FPS),
        GameRow::BackgroundFpsCap => {
            show_number(ui, id, field, &mut game.background_fps_cap, Settings::MOST_FPS);
        }
        GameRow::LowLatency => switch(ui, id, area, &mut game.low_latency),
        GameRow::Resolution => {
            show_number(ui, id, field, &mut game.resolution, GameSettings::LARGEST_WINDOW);
        }
        GameRow::WholePixels => switch(ui, id, area, &mut game.whole_pixels),
        GameRow::Background => show_color(ui, id, area, &mut game.background),
        GameRow::SmoothEdges => switch(ui, id, area, &mut game.smooth_edges),
        GameRow::SmoothPictures => switch(ui, id, area, &mut game.smooth_pictures),
        GameRow::Gravity => show_gravity(ui, id, area, &mut game.gravity),
        GameRow::Sleeping => switch(ui, id, area, &mut game.sleeping),
        GameRow::Cores => show_number(ui, id, field, &mut game.cores, i32::MAX),
        GameRow::WaySteps => show_number(ui, id, field, &mut game.way_steps, i32::MAX),
        GameRow::Far => show_far(ui, id, field, &mut game.far),
        GameRow::FarEvery => show_number(ui, id, field, &mut game.far_every, i32::MAX),
        GameRow::FarScreens => show_screens(ui, id, area, &mut game.far_screens),
        GameRow::FarObjects => {
            let now = game.far_objects;
            game.far_objects = choose(ui, id, field, &FAR_OBJECTS, now);
        }
        GameRow::LoadTicks => show_number(ui, id, field, &mut game.load_ticks, i32::MAX),
    }
    let usual = row.value(&GameSettings::default());
    if row.value(&before) != usual && reset_button(ui, arrow, &tip(&usual)) {
        let fits = page.game.set(row.key(), &usual);
        debug_assert!(fits.is_ok(), "{usual} is no {}", row.key());
    }
    if page.game != before {
        page.step = Some(row.step());
    }
}

fn show_language(ui: &mut Ui, id: Id, field: Rect, game: &mut GameSettings, typed: &mut String) {
    let name = Language::name(&game.language).to_owned();
    if ui.button(field, Button::Raised, None, &name) {
        typed.clear();
        ui.open(id);
        // The click is not for what the list has at the same place.
        return ui.type_in(id.with("search"), "");
    }
    if let Some(code) = choose_language(ui, id, field, typed, |_| true) {
        game.language = code;
    }
}

fn tip(usual: &str) -> String {
    match usual {
        "" => "Take it away".to_owned(),
        "true" => "Turn it on again".to_owned(),
        "false" => "Turn it off again".to_owned(),
        usual => format!("Use {usual} again"),
    }
}

fn switch(ui: &mut Ui, id: Id, mut area: Rect, is_on: &mut bool) {
    *is_on ^= ui.switch(id, area.cut_right(36.0), *is_on);
}

/// A whole number from 0 to the most.
fn show_number(ui: &mut Ui, id: Id, field: Rect, number: &mut i32, most: i32) {
    let new = whole_number(ui, id, field, None, *number, [0, most]);
    *number = new.unwrap_or(*number);
}

fn show_size(ui: &mut Ui, id: Id, area: Rect, size: &mut [i32; 2]) {
    let limits = [SMALLEST_WINDOW, GameSettings::LARGEST_WINDOW];
    let mut left = area.inset(0.0, 2.0);
    let right = left.cut_right((area.width - 6.0) / 2.0);
    left.cut_right(6.0);
    for (side, (row, name)) in size.iter_mut().zip([(left, "wide"), (right, "high")]) {
        if let Some(new) = whole_number(ui, id.with(name), row, Some(name), *side, limits) {
            *side = new;
        }
    }
}

fn show_gravity(ui: &mut Ui, id: Id, area: Rect, gravity: &mut Fx) {
    let text = crate::stage::decimal(lindworm_link::number(*gravity), 3);
    let field = NumberField { text: &text, ..NumberField::default() };
    let new = match ui.number_field(id, area.inset(0.0, 2.0), field) {
        Some(NumberEdit::Typed(typed)) => Fx::parse(&typed.trim().replace(',', ".")),
        Some(NumberEdit::Steps(steps)) => {
            Some(gravity.saturating_add(Fx::ratio(1, 2).saturating_mul(Fx::int(steps))))
        }
        _ => None,
    };
    *gravity = new.unwrap_or(*gravity);
}

const WHEN_FAR: [(WhenFar, &str); 3] =
    [(WhenFar::Rests, "Rest"), (WhenFar::RunsSlower, "Run slower"), (WhenFar::Runs, "Run")];

const FAR_OBJECTS: [(FarObjects, &str); 2] =
    [(FarObjects::Stay, "Stay"), (FarObjects::Leave, "Leave with it")];

fn show_far(ui: &mut Ui, id: Id, field: Rect, far: &mut WhenFar) {
    // `AsGame` means nothing for the game itself, and so it runs.
    let now = if *far == WhenFar::AsGame { WhenFar::Runs } else { *far };
    let chosen = choose(ui, id, field, &WHEN_FAR, now);
    if chosen != now {
        *far = chosen;
    }
}

/// A button that opens a list of these, and returns the one that is chosen.
fn choose<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: Id,
    field: Rect,
    choices: &[(T, &str)],
    now: T,
) -> T {
    let name = choices.iter().find(|(choice, _)| *choice == now).map_or("", |(_, name)| name);
    if ui.button(field, Button::Raised, None, name) {
        ui.open(id);
        return now;
    }
    let entry = |(choice, name): &(T, &str)| Entry {
        icon: (*choice == now).then_some(Icon::Check),
        text: (*name).to_owned(),
        ..Entry::default()
    };
    let entries: Vec<Entry> = choices.iter().map(entry).collect();
    ui.menu(id, field, &entries).map_or(now, |chosen| choices[chosen].0)
}

fn show_screens(ui: &mut Ui, id: Id, area: Rect, screens: &mut Fx) {
    let text = crate::stage::decimal(lindworm_link::number(*screens), 3);
    let field = NumberField { text: &text, ..NumberField::default() };
    let new = match ui.number_field(id, area.inset(0.0, 2.0), field) {
        Some(NumberEdit::Typed(typed)) => Fx::parse(&typed.trim().replace(',', ".")),
        Some(NumberEdit::Steps(steps)) => {
            Some(screens.saturating_add(Fx::ratio(1, 2).saturating_mul(Fx::int(steps))))
        }
        _ => None,
    };
    *screens = new.unwrap_or(*screens).max(Fx::ZERO);
}

fn show_color(ui: &mut Ui, id: Id, area: Rect, color: &mut Color) {
    let now = lindworm_draw::Color(color.0);
    let new = ui.color_field(id, area.inset(0.0, 2.0), Some(now), "");
    let new = new.and_then(|new| match new {
        Ok(new) => Some(Color(new.0)),
        // With the opacity, for example.
        Err(typed) => Color::parse(typed.trim()),
    });
    *color = new.unwrap_or(*color);
}

/// Shows a list of all pictures below a button.
fn choose_icon(ui: &mut Ui, id: Id, area: Rect, game: &mut GameSettings, all: Pictures) {
    let icon = game.icon.clone();
    let mut row = area.inset(0.0, 2.0);
    let shown = row.cut_left(row.height);
    row.cut_left(6.0);
    show_picture(ui, shown, all, &icon);
    let text = if icon.is_empty() { "Choose a picture" } else { &icon };
    if ui.button(row, Button::Raised, None, text) {
        ui.open(id);
        // The click is not for what the list has at the same place.
        return;
    }
    let (files, _) = all;
    let names = files.names().filter(|name| files.problem(name).is_none());
    let names: Vec<&String> = names.collect();
    let height = (names.len().max(1) as f32 * LIST_ROW + 12.0).min(330.0);
    let chosen = ui.menu_area(id, row, [row.width, height], |ui, area| {
        let mut chosen = None;
        ui.scroll(id.with("list"), area.inset(6.0, 6.0), |ui, content| {
            let mut rest = content;
            if names.is_empty() {
                let text = "There is no picture in this project.";
                ui.text(rest.cut_top(LIST_ROW), text, Style::Small, ui.theme.faint);
            }
            for name in &names {
                let row = rest.cut_top(LIST_ROW);
                if ui.hovers(row) || **name == icon {
                    ui.round(row, ui.theme.raised);
                }
                let mut inside = row.inset(6.0, 3.0);
                show_picture(ui, inside.cut_left(inside.height), all, name);
                inside.cut_left(8.0);
                ui.text(inside, name, Style::Body, ui.theme.text);
                if ui.clicks(row) {
                    chosen = Some((*name).clone());
                }
            }
            rest.top - content.top
        });
        chosen
    });
    if let Some(chosen) = chosen.flatten() {
        ui.close();
        game.icon = chosen;
    }
}

/// The first frame of a picture in a square, or a sign if it cannot be shown.
fn show_picture(ui: &mut Ui, area: Rect, (files, sheets): Pictures, name: &str) {
    let sheet = sheets.iter().find(|sheet| sheet.picture == name).cloned();
    let sheet = sheet.unwrap_or_else(|| Sheet::new(name));
    let Some(spot) = files.loaded.spot(&frame_of(&sheet, 0)) else {
        ui.round(area, ui.theme.field);
        return ui.icon(area, Icon::Image, 14.0, ui.theme.faint);
    };
    let scale = area.height / spot.width.max(spot.height).max(1) as f32;
    ui.picture(area.middle(spot.width as f32 * scale, spot.height as f32 * scale), spot, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_a_row() {
        let keys = GameRow::ALL.map(|(_, row)| row.key());
        for (key, _) in GameSettings::default().values() {
            assert!(keys.contains(&key), "{key}");
        }
        assert_eq!(keys.len(), GameSettings::default().values().len());
    }

    #[test]
    fn steps_are_named_without_what_is_in_brackets() {
        assert_eq!(GameRow::SmoothEdges.step(), "Change smooth edges");
        assert_eq!(GameRow::Window.step(), "Change size of the window");
    }
}
