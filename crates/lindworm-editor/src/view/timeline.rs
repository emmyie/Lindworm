use lindworm_link::{FieldTrace, Traces};
use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};
use lindworm_world::TICKS_PER_SECOND;

use super::bottom::show_empty;
use crate::actions::{self, Action};
use crate::names::title;
use crate::run::Phase;
use crate::stage::decimal;
use crate::workspace::{Focus, Workspace};

pub const LABELS: f32 = 190.0;
const RULER: f32 = 34.0;
const GRAPH: f32 = 30.0;
/// How much of the row each button takes.
const BUTTON: f32 = 28.0;
/// The width of one piece of a graph.
pub const PIECE: f32 = 2.0;
/// A short run does not fill the whole width.
const SHORTEST: u32 = 10 * TICKS_PER_SECOND;

/// Where ticks are in the window.
#[derive(Clone, Copy)]
pub struct Axis {
    pub left: f32,
    pub width: f32,
    ticks: f32,
}

impl Axis {
    fn place(self, tick: u32) -> f32 {
        self.left + tick as f32 / self.ticks * self.width
    }

    pub fn tick(self, x: f32) -> u32 {
        ((x - self.left) / self.width * self.ticks).round().max(0.0) as u32
    }
}

/// What stands below the ruler with all moments.
pub struct Rows {
    /// What there is to see after playing.
    pub promise: &'static str,
    /// How much room it needs to the right of the ticks.
    pub right: f32,
    pub show: fn(&mut Workspace, &mut Ui, Rect, Axis, u32),
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, header: Rect, area: Rect) {
    let promise = "Afterwards you can go back to every moment of the run, and change the code or \
                   the scene while you look at it.";
    let rows = Rows { promise, right: 18.0, show: show_graphs };
    show_over_time(workspace, ui, header, area, &rows);
}

pub fn show_over_time(
    workspace: &mut Workspace,
    ui: &mut Ui,
    header: Rect,
    mut area: Rect,
    rows: &Rows,
) {
    show_controls(workspace, ui, header);
    if workspace.run.moment().is_none() {
        let play = workspace.commands.key(Action::PlayOrStop);
        let text = format!("Press {play} to play. {}", rows.promise);
        let mut lines = area.inset(16.0, 10.0);
        lines.width = lines.width.min(620.0);
        ui.paragraph(&mut lines, &text, Style::Body, ui.theme.faint);
        return;
    }
    let (tick, end) = workspace.run.ticks();
    let axis = Axis {
        left: area.left + LABELS,
        width: (area.width - LABELS - rows.right).max(1.0),
        ticks: end.max(SHORTEST) as f32,
    };
    let whole = area;
    show_ruler(workspace, ui, area.cut_top(RULER), axis);
    (rows.show)(workspace, ui, area, axis, tick);

    // The playhead goes over everything.
    let x = axis.place(tick);
    ui.clipped(whole, |ui| {
        ui.fill(Rect::new(x - 0.75, whole.top + 4.0, 1.5, whole.height - 4.0), ui.accent);
        let head = Rect::new(x - 5.0, whole.top + 3.0, 10.0, 13.0);
        ui.push(ui.shape(head, ui.accent).rounded(3.0));
    });
}

fn show_controls(workspace: &mut Workspace, ui: &mut Ui, header: Rect) {
    let mut row = header;
    row.cut_left(10.0);
    let (tick, end) = workspace.run.ticks();
    let number_width = ui.text_width(&tick.to_string(), Style::Strong);
    for action in buttons_in(row.width - number_width - 2.0) {
        let button = row.cut_left(BUTTON).middle(26.0, 26.0);
        if super::action_button(workspace, ui, button, action) {
            actions::perform(workspace, ui, action);
        }
    }
    if workspace.run.moment().is_none() {
        return;
    }
    // In a narrow panel, the number needs the gap too.
    row.cut_left((row.width - number_width).clamp(2.0, 12.0));
    let (text, time) = tick_texts(ui, tick, row.width);
    let width = ui.text_width(&text, Style::Strong) + 10.0;
    ui.text(row.cut_left(width), &text, Style::Strong, ui.accent);
    if let Some(time) = time {
        let width = ui.text_width(&time, Style::Small) + 16.0;
        ui.text(row.cut_left(width), &time, Style::Small, ui.theme.muted);
    }

    row.cut_right(8.0);
    let text = "Play on from here";
    let width = ui.button_width(Some(Icon::Play), text);
    let is_frozen = workspace.run.phase() == Phase::Frozen && !workspace.run.is_watching();
    if is_frozen && tick < end && row.width > width {
        let button = row.cut_right(width).middle(width, 25.0);
        ui.tip(button, "Starts a new run from here. The old one stays under Runs.");
        if ui.button(button, Button::Raised, Some(Icon::Play), text) {
            actions::perform(workspace, ui, Action::FreezeOrPlayOn);
        }
        row.cut_right(10.0);
    }
    let events = workspace.run.log().iter().filter(|(at, _)| *at == tick);
    let events: Vec<&str> = events.map(|(_, text)| text.as_str()).collect();
    ui.text(row, &events.join("   "), Style::Small, ui.theme.text);
}

/// The buttons that fit. Those that are needed least go first. All are in the menu Game too.
fn buttons_in(room: f32) -> Vec<Action> {
    let mut buttons = vec![
        Action::PreviousEvent,
        Action::StepBack,
        Action::FreezeOrPlayOn,
        Action::StepForward,
        Action::NextEvent,
        Action::WatchAgain,
        Action::SlowMotion,
    ];
    for least in [Action::SlowMotion, Action::WatchAgain, Action::NextEvent, Action::PreviousEvent]
    {
        if buttons.len() as f32 * BUTTON > room {
            buttons.retain(|button| *button != least);
        }
    }
    buttons
}

/// The tick and its time in seconds, as far as there is room for them. The time goes
/// first, and then the word "Tick", so that the number is never cut.
fn tick_texts(ui: &mut Ui, tick: u32, room: f32) -> (String, Option<String>) {
    let text = format!("Tick {tick}");
    let width = ui.text_width(&text, Style::Strong);
    if width > room {
        return (tick.to_string(), None);
    }
    let seconds = tick as f32 / TICKS_PER_SECOND as f32;
    let time = format!("{seconds:.2} s");
    let fits = width + 10.0 + ui.text_width(&time, Style::Small) <= room;
    (text, fits.then_some(time))
}

fn show_ruler(workspace: &mut Workspace, ui: &mut Ui, area: Rect, axis: Axis) {
    let (_, end) = workspace.run.ticks();
    ui.text(area.inset(16.0, 0.0), "Moments", Style::Small, ui.theme.faint);
    let track = Rect::new(axis.left, area.top + 17.0, axis.width, 6.0);
    ui.push(ui.shape(track, ui.theme.field).rounded(3.0));
    let played = Rect { width: axis.place(end) - axis.left, ..track };
    ui.push(ui.shape(played, ui.accent.opacity(0.35)).rounded(3.0));

    // One label at every round number of seconds that has enough space.
    let steps = [1, 2, 5, 10, 20, 30, 60, 120, 300, 600, 1200, 3600];
    let points = axis.width / axis.ticks * TICKS_PER_SECOND as f32;
    let step = steps.into_iter().find(|step| *step as f32 * points > 46.0).unwrap_or(3600);
    let mut second = 0;
    while second * TICKS_PER_SECOND <= axis.ticks as u32 {
        let x = axis.place(second * TICKS_PER_SECOND);
        ui.fill(Rect::new(x, area.top + 13.0, 1.0, 4.0), ui.theme.faint);
        let label = Rect::new(x + 3.0, area.top + 1.0, 44.0, 14.0);
        if label.left + 30.0 < area.right() {
            ui.text(label, &format!("{second} s"), Style::Small, ui.theme.faint);
        }
        second += step;
    }

    let mut hovered = None;
    let mut last = f32::MIN;
    for (tick, text) in workspace.run.log() {
        let x = axis.place(*tick);
        let mark = Rect::new(x - 3.0, area.top + 16.0, 6.0, 8.0);
        if mark.inset(-2.0, -3.0).contains(ui.input.mouse) {
            hovered = Some((mark, *tick, text.clone()));
        }
        // Marks on top of each other look like one.
        if x - last > 1.0 {
            ui.push(ui.shape(mark, ui.theme.text).rounded(2.0));
            last = x;
        }
    }
    let grip = Rect { left: axis.left - 6.0, width: axis.width + 12.0, ..area };
    let is_new = ui.clicks(grip);
    if ui.drags(Id::new("playhead"), grip) {
        workspace.focus = Focus::Panels;
        let tick = match &hovered {
            Some((_, tick, _)) if is_new => *tick,
            _ => axis.tick(ui.input.mouse[0]),
        };
        if tick != workspace.run.ticks().0 || workspace.run.phase() == Phase::Running {
            workspace.run.show(tick);
        }
    }
    if let Some((mark, tick, text)) = hovered {
        ui.tip(mark.inset(-2.0, -3.0), &format!("Tick {tick}: {text}"));
    }
}

fn show_graphs(workspace: &mut Workspace, ui: &mut Ui, area: Rect, axis: Axis, tick: u32) {
    let Some(traces) = workspace.run.traces() else {
        let text = match (workspace.run.phase(), workspace.run.watched()) {
            (Phase::Running, _) => "Freeze the game to look at how things changed.",
            (_, None) => "Select an object to see how its values changed.",
            _ => "",
        };
        return show_empty(ui, area, text);
    };
    ui.scroll(Id::new("graphs"), area, |ui, content| {
        let mut rest = content;
        for FieldTrace { component, field, axis: part, values } in &traces.fields {
            let known = || values.iter().copied().flatten();
            let low = known().fold(f32::MAX, f32::min);
            let high = known().fold(f32::MIN, f32::max);
            // Things at rest still shiver a little, which would fill the whole row.
            let is_physics = matches!(component.as_str(), "place" | "body");
            if low >= high || is_physics && high - low < 0.01 {
                continue;
            }
            let row = rest.cut_top(GRAPH);
            ui.fill(Rect { height: 1.0, ..row }, ui.theme.line);
            let mut label = Rect { width: LABELS - 12.0, ..row }.inset(16.0, 0.0);
            let place = tick.checked_sub(traces.first).map(|place| place as usize);
            let now = place.and_then(|place| values.get(place).copied().flatten());
            let now = now.map_or(String::new(), |now| decimal(now, 2));
            let width = ui.text_width(&now, Style::Small);
            ui.text(label.cut_right(width), &now, Style::Small, ui.accent);
            label.cut_right(6.0);
            let name = format!("{} {} {part}", title(component), title(field).to_lowercase());
            ui.text(label, &name, Style::Small, ui.theme.muted);
            show_graph(ui, row.inset(0.0, 5.0), axis, traces, values, [low, high]);
        }
        if rest.top == content.top {
            let text = "None of its numbers changed so far.";
            show_empty(ui, rest.cut_top(30.0), text);
        }
        rest.top - content.top + 4.0
    });
}

fn show_graph(
    ui: &mut Ui,
    row: Rect,
    axis: Axis,
    traces: &Traces,
    values: &[Option<f32>],
    [low, high]: [f32; 2],
) {
    let height = |value: f32| row.bottom() - (value - low) / (high - low) * row.height;
    let mut before: Option<f32> = None;
    let pieces = (axis.width / PIECE) as u32;
    for piece in 0..pieces {
        let left = axis.left + piece as f32 * PIECE;
        let first = axis.tick(left).max(traces.first) - traces.first;
        let last = (axis.tick(left + PIECE).max(traces.first) - traces.first).max(first + 1);
        let Some(part) = values.get(first as usize..(last as usize).min(values.len())) else {
            break;
        };
        // Everything that happened in this piece, joined to the one before.
        let known = part.iter().copied().flatten();
        let Some(last_value) = known.clone().last() else {
            before = None;
            continue;
        };
        let start = before.unwrap_or(last_value);
        let top = height(known.clone().fold(start, f32::max));
        let bottom = height(known.fold(start, f32::min));
        ui.fill(Rect::new(left, top - 0.75, PIECE, bottom - top + 1.5), ui.accent.opacity(0.85));
        before = Some(last_value);
    }
}

#[cfg(test)]
mod tests {
    use lindworm_ui::Theme;

    use super::*;

    #[test]
    fn the_tick_number_is_never_cut() {
        let mut ui = Ui::new(Theme::default());
        let mut at = |room| tick_texts(&mut ui, 888, room);
        assert_eq!(at(300.0), ("Tick 888".to_owned(), Some("14.80 s".to_owned())));
        assert_eq!(at(80.0), ("Tick 888".to_owned(), None));
        assert_eq!(at(31.0), ("888".to_owned(), None));
    }

    #[test]
    fn buttons_that_do_not_fit_are_left_out() {
        assert_eq!(buttons_in(7.0 * BUTTON).len(), 7);
        let most = [Action::PreviousEvent, Action::StepBack, Action::FreezeOrPlayOn];
        assert_eq!(buttons_in(5.5 * BUTTON)[..3], most);
        assert_eq!(buttons_in(5.5 * BUTTON).len(), 5);
        let least = [Action::StepBack, Action::FreezeOrPlayOn, Action::StepForward];
        assert_eq!(buttons_in(10.0), least);
    }
}
