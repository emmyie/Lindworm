use std::fs;
use std::path::{Path, PathBuf};

use lindworm_draw::{Color, Shape};
use lindworm_ui::{Button, Icon, Id, Key, Rect, Style, Ui};

use crate::project::SCENE_FILE;
use crate::settings::{self, Settings};
use crate::{names, programs};

/// What is shown while no project is open.
pub struct StartScreen {
    name: String,
    /// The folder that the new project's folder goes into.
    folder: String,
    other: String,
    pub problem: Option<String>,
    /// Without Rust, no game can be built.
    has_rust: bool,
}

pub enum StartRequest {
    Open(PathBuf),
    Create {
        root: PathBuf,
        name: String,
    },
    /// Lets the user choose the folder of a project.
    Browse,
    /// Lets the user choose where new projects go.
    BrowseForNew,
    /// Opens the page that Rust can be installed from.
    GetRust,
    /// Takes a project off the list. Its files stay.
    Forget(PathBuf),
    /// Opens the window with the settings.
    Settings,
}

impl Default for StartScreen {
    fn default() -> StartScreen {
        StartScreen {
            name: String::new(),
            folder: settings::projects_folder().display().to_string(),
            other: String::new(),
            problem: None,
            has_rust: programs::has_rust(),
        }
    }
}

impl StartScreen {
    pub fn folder(&self) -> PathBuf {
        self.folder.trim().into()
    }

    pub fn set_folder(&mut self, folder: &Path) {
        self.folder = folder.display().to_string();
    }

    pub fn show(&mut self, ui: &mut Ui, settings: &Settings, window: Rect) -> Option<StartRequest> {
        ui.accent = ui.theme.accent;
        ui.fill(window, ui.theme.window);
        let mut area = window.middle(860.0_f32.min(window.width - 40.0), 460.0);
        draw_skins(ui, window, area);
        let mut title = area.cut_top(58.0);
        ui.icon(title.cut_left(44.0), Icon::Worm, 44.0, ui.accent);
        title.cut_left(12.0);
        let gear = title.cut_right(32.0).middle(32.0, 32.0);
        let opens_settings = ui.icon_button(gear, Icon::Settings, "Settings", false);
        ui.text(title, "Lindworm", Style::Large, ui.theme.text);
        area.cut_top(18.0);
        let mut left = area;
        let right = left.cut_right(area.width * 0.46);
        left.cut_right(18.0);
        let created = self.show_new(ui, left);
        let opened = self.show_open(ui, settings, right);
        let request = created.or(opened);
        // What went wrong before says nothing about what is tried now.
        if request.is_some() {
            self.problem = None;
        }
        let top = (area.bottom() + 18.0).min(window.bottom() - 40.0);
        let mut below = Rect { top, height: 32.0, ..area };
        let rust = self.show_missing_rust(ui, below);
        if !self.has_rust {
            below.top += below.height;
        }
        self.show_problem(ui, below);
        request.or(rust).or(opens_settings.then_some(StartRequest::Settings))
    }

    /// Below both cards, because either of them may be what it is about.
    fn show_problem(&self, ui: &mut Ui, mut area: Rect) {
        let Some(problem) = &self.problem else { return };
        ui.paragraph(&mut area, problem, Style::Small, ui.theme.bad);
    }

    fn show_missing_rust(&mut self, ui: &mut Ui, mut row: Rect) -> Option<StartRequest> {
        // It may be installed while the editor is open.
        self.has_rust = self.has_rust || programs::has_rust();
        if self.has_rust {
            return None;
        }
        let width = ui.button_width(Some(Icon::External), "Get Rust");
        let button = row.cut_right(width);
        let text = "Games are built with Rust, which is not installed yet.";
        ui.text(row, text, Style::Body, ui.theme.bad);
        ui.button(button, Button::Main, Some(Icon::External), "Get Rust")
            .then_some(StartRequest::GetRust)
    }

    fn show_new(&mut self, ui: &mut Ui, area: Rect) -> Option<StartRequest> {
        let mut area = card(ui, area, "New project");
        label(ui, &mut area, "Name");
        let name = Id::new("project name");
        if ui.live_field(name, area.cut_top(32.0), &mut self.name, "My game") {
            self.problem = None;
        }
        area.cut_top(14.0);
        label(ui, &mut area, "In this folder");
        let folder = Id::new("project folder");
        let mut row = area.cut_top(32.0);
        let browse = row.cut_right(34.0);
        row.cut_right(6.0);
        if ui.live_field(folder, row, &mut self.folder, "") {
            self.problem = None;
        }
        if ui.icon_button(browse.middle(32.0, 32.0), Icon::FolderOpen, "Choose a folder", false) {
            return Some(StartRequest::BrowseForNew);
        }
        area.cut_top(12.0);

        let mut root = None;
        if !self.name.trim().is_empty() {
            match names::package(&self.name) {
                Ok(package) => {
                    let text = format!("Makes the folder {package} there.");
                    ui.text(area.cut_top(19.0), &text, Style::Small, ui.theme.muted);
                    root = Some(Path::new(self.folder.trim()).join(package));
                }
                Err(problem) => {
                    ui.text(area.cut_top(19.0), &problem, Style::Small, ui.theme.bad);
                }
            }
        }
        let mut row = area.cut_bottom(32.0);
        let look = if root.is_some() { Button::Main } else { Button::Raised };
        let width = ui.button_width(Some(Icon::Plus), "Create empty project");
        let clicked =
            ui.button(row.cut_right(width), look, Some(Icon::Plus), "Create empty project");
        let is_in_card = ui.is_typing_in(name) || ui.is_typing_in(folder);
        let is_entered = is_in_card && ui.input.key(Key::Enter);
        let root = root.filter(|_| clicked || is_entered)?;
        Some(StartRequest::Create { root, name: self.name.trim().to_owned() })
    }

    fn show_open(&mut self, ui: &mut Ui, settings: &Settings, area: Rect) -> Option<StartRequest> {
        let mut area = card(ui, area, "Open");
        let mut other = area.cut_bottom(32.0);
        area.cut_bottom(12.0);
        let button = other.cut_right(ui.button_width(Some(Icon::FolderOpen), "Browse"));
        other.cut_right(8.0);
        let field = Id::new("other project");
        if ui.live_field(field, other, &mut self.other, "Or type the folder of a project") {
            self.problem = None;
        }
        // Whoever has typed a folder does not need to choose one.
        let is_typed = !self.other.trim().is_empty();
        let (icon, text) =
            if is_typed { (None, "Open") } else { (Some(Icon::FolderOpen), "Browse") };
        let clicked = ui.button(button, Button::Raised, icon, text);
        if clicked && !is_typed {
            return Some(StartRequest::Browse);
        }
        let is_entered = ui.is_typing_in(field) && ui.input.key(Key::Enter);
        if (clicked || is_entered) && is_typed {
            return Some(StartRequest::Open(self.other.trim().into()));
        }

        if settings.recent.is_empty() {
            let text = "Your projects will be listed here.";
            ui.text(area.cut_top(20.0), text, Style::Body, ui.theme.faint);
        }
        let mut chosen = None;
        for path in &settings.recent {
            if area.height < 44.0 {
                break;
            }
            chosen = show_recent(ui, area.cut_top(44.0), path).or(chosen);
        }
        chosen
    }
}

fn show_recent(ui: &mut Ui, row: Rect, path: &Path) -> Option<StartRequest> {
    let hovered = ui.hovers(row);
    let glow = ui.fade(Id::new(("recent", path)), hovered);
    ui.round(row, ui.theme.raised.opacity(glow));
    let changed = fs::metadata(path.join(SCENE_FILE)).and_then(|data| data.modified());
    let is_there = changed.is_ok();
    let when = changed.map_or("Not there any more".to_owned(), names::time_since);

    let mut inside = row.inset(8.0, 4.0);
    let icon = inside.cut_left(22.0);
    ui.icon(icon, Icon::Folder, 18.0, ui.theme.muted.mix(ui.accent, glow));
    inside.cut_left(8.0);
    let close = inside.cut_right(24.0).middle(22.0, 22.0);
    if hovered
        && ui.icon_button(close, Icon::Close, "Take it off this list. Its files stay.", false)
    {
        return Some(StartRequest::Forget(path.to_owned()));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut first = inside.cut_top(19.0);
    let color = if is_there { ui.theme.text } else { ui.theme.faint };
    let time = first.cut_right(ui.text_width(&when, Style::Small));
    ui.text(time, &when, Style::Small, ui.theme.faint);
    first.cut_right(8.0);
    ui.text(first, &names::title(&name), Style::Strong, color);
    let shown = end_of_path(ui, path, inside.width);
    ui.text(inside, &shown, Style::Small, ui.theme.faint);
    ui.tip(row, &path.display().to_string());
    (ui.clicks(row) && is_there).then(|| StartRequest::Open(path.to_owned()))
}

/// Leaves out the first folders if there is no room for all. The last ones tell
/// more.
fn end_of_path(ui: &mut Ui, path: &Path, width: f32) -> String {
    let full = path.display().to_string();
    let mut rest = full.as_str();
    let mut shown = full.clone();
    while ui.text_width(&shown, Style::Small) > width {
        // Skip the first letter, then cut at the next folder sign.
        let Some(first) = rest.char_indices().nth(1).map(|(place, _)| place) else { break };
        let Some(place) = rest[first..].find(['/', '\\']) else { break };
        rest = &rest[first + place..];
        shown = format!("\u{2026}{rest}");
    }
    shown
}

fn card(ui: &mut Ui, area: Rect, title: &str) -> Rect {
    ui.floating_box(area);
    let mut inside = area.inset(20.0, 18.0);
    ui.text(inside.cut_top(22.0), title, Style::Title, ui.theme.text);
    inside.cut_top(14.0);
    inside
}

fn label(ui: &mut Ui, area: &mut Rect, text: &str) {
    ui.text(area.cut_top(20.0), text, Style::Small, ui.theme.muted);
}

/// The skins that the worm of the logo has shed. They end before `cards`.
fn draw_skins(ui: &mut Ui, window: Rect, cards: Rect) {
    const WIDTHS: [f32; 5] = [104.0, 70.0, 44.0, 26.0, 14.0];
    const GAP: f32 = 34.0;
    /// Half the height of the straight part between the slanted ones.
    const STRAIGHT: f32 = 140.0;
    let back = ui.theme.window;
    let ink = ui.theme.text.mix(ui.theme.accent, 0.3);
    let middle = window.center()[1];
    let half = (window.height / 2.0).max(STRAIGHT) + 10.0;
    let cut = half - STRAIGHT;
    let mut fill_until = |right: f32, color: Color| {
        let width = half * 2.0;
        let rect = Rect::new(right - width, middle - half, width, half * 2.0);
        let shape = ui.shape(rect, color);
        ui.push(Shape { corners: [0.0, -cut, -cut, 0.0], ..shape });
    };
    let mut right = cards.left - 40.0;
    for (place, width) in WIDTHS.into_iter().enumerate() {
        let strength = 1.0 - place as f32 / WIDTHS.len() as f32;
        // Every skin covers the left part of the one before it.
        fill_until(right, back.mix(ink, 0.045 * strength));
        fill_until(right - width, back);
        right -= width + GAP;
    }
}
