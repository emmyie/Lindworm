use lindworm_app::{Controls, Layer};
use lindworm_draw::{Canvas, Color};
use lindworm_link::{Drawn, DrawnLook, Inputs, PointerInfo, Scenery};
use lindworm_player::{Fit, KeyReader, fill_layers, paint_crosshair};
use lindworm_ui::{Icon, Rect, Style, Tab, Theme, Ui};
use lindworm_world::Pads;

use super::paint::Sketch;
use super::sound::show_volume;
use super::{HEADER, action_button, focus_on_click, paint, stats};
use crate::actions::{self, Action};
use crate::outline::At;
use crate::run::Phase;
use crate::workspace::{Focus, Workspace};

/// Whether keys and mouse are for the game now, and not for the editor.
pub fn has_controls(workspace: &Workspace, ui: &Ui) -> bool {
    workspace.focus == Focus::Game && workspace.view.dialogs.are_closed() && !ui.is_typing()
}

/// Gives the mouse to a game that wants it, and shakes the controller, for as long as it also
/// gets the keys.
pub fn hold_mouse(workspace: &Workspace, ui: &Ui, controls: &mut Controls) {
    let is_played = has_controls(workspace, ui) && workspace.run.phase() == Phase::Running;
    let area = workspace.view.game_area.filter(|_| is_played);
    if let (Some(area), Some(moment)) = (area, workspace.run.moment()) {
        lindworm_player::hold_mouse(controls, area, &moment.settings);
        controls.rumble = workspace.keys.rumble(&moment.settings);
    }
}

/// Everybody is still there and does nothing, in the window that the game is seen in.
pub fn nothing_held(workspace: &Workspace) -> Inputs {
    in_window(workspace.keys.idle(), workspace.view.game_window).to_bits()
}

fn in_window(pads: Pads, window: u16) -> Pads {
    let first = pads.first().with_window(window);
    pads.with_first(first)
}

/// What the player does in each of the next ticks.
pub fn input(workspace: &Workspace, ui: &Ui) -> impl Fn(&KeyReader) -> Inputs + use<> {
    let has_controls = has_controls(workspace, ui);
    let view = &workspace.view;
    let (mouse, window, is_mouse_on_game) =
        (view.game_mouse, view.game_window, view.is_mouse_on_game);
    move |keys| {
        if !has_controls {
            return in_window(keys.idle(), window).to_bits();
        }
        let mut pads = keys.pads(mouse);
        if !is_mouse_on_game {
            // Elsewhere, the wheel scrolls another panel and not a list in the game.
            pads = pads.without_wheel();
        }
        in_window(pads, window).to_bits()
    }
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    let header = area.cut_top(HEADER);
    let (mut rest, _) = ui.tabs(header, &[Tab { icon: Some(Icon::Play), ..Tab::new("Game") }], 0);
    rest.cut_right(6.0);
    let button = rest.cut_right(26.0).middle(26.0, 26.0);
    let is_on = workspace.view.paths;
    if ui.icon_button(button, Icon::Body, "Show the path of the selected object", is_on) {
        workspace.view.paths = !is_on;
    }
    let button = rest.cut_right(28.0).middle(26.0, 26.0);
    if action_button(workspace, ui, button, Action::Statistics) {
        actions::perform(workspace, ui, Action::Statistics);
    }
    rest.cut_right(8.0);
    show_volume(workspace, ui, rest.cut_right(84.0));
    let button = rest.cut_right(28.0).middle(26.0, 26.0);
    if action_button(workspace, ui, button, Action::Mute) {
        actions::perform(workspace, ui, Action::Mute);
    }

    let Some(mut views) = workspace.run.views() else {
        ui.fill(area, ui.theme.window);
        return show_not_running(workspace, ui, area);
    };
    if views.is_empty() {
        ui.fill(area, ui.theme.window);
        return show_not_running(workspace, ui, area);
    }
    for view in &mut views {
        workspace.keys.fill_in(view);
        workspace.fonts.loaded.measure(view, &workspace.pictures.loaded);
    }
    let whole = [area.left, area.top, area.width, area.height];
    let mut layers = Vec::new();
    fill_layers(&mut layers, &views, whole, workspace.media());
    let parts: Vec<Shown> =
        views.iter().zip(&layers).map(|(view, layer)| Shown::new(view, layer.viewport)).collect();
    let fit = Fit::new(&views[0], [area.width, area.height]);

    workspace.view.game_area = Some(ui.pixels(area));
    workspace.view.is_mouse_on_game = ui.hovers(area);
    let mouse = ui.input.mouse;
    let from_middle = [mouse[0] - area.center()[0], area.center()[1] - mouse[1]];
    workspace.view.game_mouse = fit.mouse(from_middle);
    workspace.view.game_window = fit.window();

    let is_frozen = workspace.run.phase() == Phase::Frozen;
    if is_frozen {
        focus_on_click(workspace, ui, area, Focus::Panels);
        let found = parts.iter().map(|part| part.item_at(mouse)).enumerate();
        let found = found.filter_map(|(place, item)| Some((place, item?))).next_back();
        if let Some((place, item)) = found.filter(|_| ui.hovers(area)) {
            let part = &parts[place];
            let figure = paint::figure(part.view, item);
            let color = ui.accent.opacity(0.6);
            part.sketch(&mut layers[place].canvas).outline_figure(&figure, 1.0, color);
        }
        if ui.clicks(area) {
            let object = found.map(|(_, item)| item.object);
            workspace.select_running(object);
        }
    } else {
        focus_on_click(workspace, ui, area, Focus::Game);
    }
    let misses_path = workspace.view.paths && is_frozen && workspace.run.watched().is_none();
    let watched = workspace.run.watched();
    for (part, layer) in parts.iter().zip(&mut layers) {
        let mut sketch = part.sketch(&mut layer.canvas);
        if workspace.view.paths && is_frozen && !part.view.is_clear {
            draw_path(workspace, ui, &mut sketch, part.fit.point);
        }
        if !part.view.is_clear {
            draw_way(workspace, ui, &mut sketch);
        }
        // The rows of a map have the same object as the map, which is outlined as a whole.
        let items = part.view.items.iter().filter(|it| !matches!(it.look, DrawnLook::TileRow(_)));
        for item in items.filter(|item| Some(item.object) == watched) {
            sketch.outline_figure(&paint::figure(part.view, item), 1.5, ui.accent);
        }
    }
    let pointer = workspace.run.moment().map(|moment| moment.settings.pointer);
    if pointer == Some(PointerInfo::Crosshair) && !is_frozen && has_controls(workspace, ui) {
        // The last one always covers all of the area.
        if let (Some(part), Some(layer)) = (parts.last(), layers.last_mut()) {
            paint_crosshair(&mut layer.canvas, part.world(mouse));
        }
    }
    let ink = Theme::text_on(layers[0].canvas.background).opacity(0.6);
    for Layer { viewport: [left, top, width, height], canvas } in layers {
        ui.embed(Rect::new(left, top, width, height), canvas);
    }

    stats::show(&workspace.stats, ui, area);
    if has_controls(workspace, ui) {
        // The keys go to the game now, which must be easy to see.
        let border = ui.shape(area, Color::CLEAR).bordered(2.0, ui.accent);
        ui.push(border);
    } else if !is_frozen || misses_path {
        let hint = Rect::new(area.left, area.bottom() - 34.0, area.width, 24.0);
        let text = if is_frozen {
            "Click an object to see the line it moved along"
        } else {
            "Click to play with the keyboard"
        };
        ui.text_at(hint, text, Style::Body, ink, 0.5);
    }
    show_trouble(workspace, ui, area);
}

/// What one camera shows, and where on the screen.
struct Shown<'a> {
    view: &'a Scenery,
    area: Rect,
    fit: Fit,
}

impl Shown<'_> {
    fn new(view: &Scenery, [left, top, width, height]: [f32; 4]) -> Shown<'_> {
        let area = Rect::new(left, top, width, height);
        Shown { view, area, fit: Fit::new(view, [width, height]) }
    }

    fn world(&self, mouse: [f32; 2]) -> [f32; 2] {
        let middle = self.area.center();
        self.fit.world([mouse[0] - middle[0], middle[1] - mouse[1]])
    }

    fn sketch<'a>(&'a self, canvas: &'a mut Canvas) -> Sketch<'a> {
        Sketch::new(canvas, self.view, self.fit.point)
    }

    /// The topmost thing at a point on the screen.
    fn item_at(&self, mouse: [f32; 2]) -> Option<&Drawn> {
        let at = self.view.in_world(self.world(mouse));
        let item = paint::item_at(self.view, at, f64::from(3.0 * self.fit.point));
        item.filter(|_| self.area.contains(mouse))
    }
}

/// Where the selected object was, and in fainter color where it will be.
fn draw_path(workspace: &Workspace, ui: &Ui, sketch: &mut Sketch, point: f32) {
    let Some(traces) = workspace.run.traces() else { return };
    let now = workspace.run.ticks().0.saturating_sub(traces.first) as usize;
    let mut last: Option<At> = None;
    for (tick, place) in traces.path.iter().enumerate() {
        let Some(place) = *place else {
            last = None;
            continue;
        };
        let Some(from) = last else {
            last = Some(place);
            continue;
        };
        let length = (place[0] - from[0]).hypot(place[1] - from[1]);
        // Short pieces would only cost time.
        if length < f64::from(5.0 * point) && tick != now {
            continue;
        }
        // Not transparent, because the pieces overlap.
        let color = sketch.canvas.background.mix(ui.accent, if tick <= now { 0.85 } else { 0.3 });
        sketch.line(from, place, 2.0, color);
        last = Some(place);
    }
}

/// Where the selected pathfinder is walking: a thin line with a dot at each corner, unlike the
/// trail of where an object was.
fn draw_way(workspace: &Workspace, ui: &Ui, sketch: &mut Sketch) {
    let watched = workspace.run.moment().and_then(|moment| moment.watched.as_ref());
    let Some(watched) = watched.filter(|it| Some(it.object) == workspace.run.watched()) else {
        return;
    };
    for pair in watched.way.windows(2) {
        sketch.line(pair[0], pair[1], 1.0, ui.accent);
        sketch.dot(pair[1], 3.5, ui.accent);
    }
}

fn show_not_running(workspace: &Workspace, ui: &mut Ui, area: Rect) {
    let mut lines = area.middle(420.0, 60.0);
    let (title, text) = if let Some(failure) = workspace.run.failure() {
        ("There is no game to play", failure.to_owned())
    } else if workspace.builder.building_for().is_some() && !workspace.run.is_ready() {
        let text = match workspace.builder.last {
            None => "The first build also builds the engine. Later ones only take a moment.",
            Some(_) => "It can be played as soon as it is built.",
        };
        ("The game is being built", text.to_owned())
    } else if !workspace.run.is_ready() {
        ("The game does not build", "The problems are listed below.".to_owned())
    } else {
        ("Not running", format!("Press {} to play.", workspace.commands.key(Action::PlayOrStop)))
    };
    ui.text_at(lines.cut_top(28.0), title, Style::Title, ui.theme.text, 0.5);
    for line in ui.wrap(&text, Style::Body, lines.width) {
        ui.text_at(lines.cut_top(20.0), &line, Style::Body, ui.theme.muted, 0.5);
    }
}

/// Tells why the game cannot go on, at the moment where that matters.
fn show_trouble(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let (tick, end) = workspace.run.ticks();
    let crash = workspace.run.crash().filter(|_| tick == end).cloned();
    let (title, text, place) = match (crash, workspace.run.failure()) {
        // The crash may be of an older build.
        (_, Some(failure)) => ("The game was lost".to_owned(), failure.to_owned(), None),
        (Some(crash), None) => (
            format!("`{}` stopped in tick {}", crash.system, crash.tick),
            crash.message,
            crash.place,
        ),
        (None, None) => return,
    };
    let width = (area.width - 24.0).min(560.0);
    let lines = ui.wrap(&text, Style::Body, width - 60.0);
    let height = 46.0 + lines.len() as f32 * 19.0;
    let card = Rect::new(area.left + 12.0, area.bottom() - height - 12.0, width, height);
    ui.floating_box(card);
    let mut inside = card.inset(12.0, 8.0);
    ui.icon(inside.cut_left(18.0).cut_top(24.0), Icon::Error, 17.0, ui.theme.bad);
    inside.cut_left(9.0);
    let mut title_row = inside.cut_top(24.0);
    if let Some((file, line)) = place {
        let file = file.replace('\\', "/");
        let name = file.strip_prefix("src/").unwrap_or(&file).to_owned();
        if workspace.code_files.contains(&name) {
            let text = format!("{name}:{line}");
            let button = title_row.cut_right(ui.button_width(Some(Icon::FileCode), &text));
            if ui.button(button, lindworm_ui::Button::Raised, Some(Icon::FileCode), &text) {
                workspace.show_code(&name, Some((line, 1)));
            }
        }
    }
    ui.text(title_row, &title, Style::Strong, ui.theme.text);
    inside.cut_top(3.0);
    for line in lines {
        ui.text(inside.cut_top(19.0), &line, Style::Body, ui.theme.muted);
    }
}
