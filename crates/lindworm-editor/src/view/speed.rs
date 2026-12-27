//! How long the rules of the run took, over all its ticks.

use lindworm_ui::{Button, Id, Rect, Style, Ui};

use super::bottom::show_empty;
use super::timeline::{Axis, LABELS, PIECE, Rows, show_over_time};
use crate::stats::{RULES, Worry, time_text, worry};
use crate::workspace::Workspace;

const ROW: f32 = 28.0;
/// Of the columns to the right of the graphs.
const COLUMN: f32 = 62.0;
const ADVICE: f32 = 28.0;

pub fn show(workspace: &mut Workspace, ui: &mut Ui, header: Rect, mut area: Rect) {
    show_advice(workspace, ui, &mut area);
    let promise = "Here you see how long each rule took, and when it was slow.";
    let rows = Rows { promise, right: 2.0 * COLUMN + 28.0, show: show_rules };
    show_over_time(workspace, ui, header, area, &rows);
}

/// What would make the game run faster, one line each, with what to do about it.
fn show_advice(workspace: &mut Workspace, ui: &mut Ui, area: &mut Rect) {
    let (mut followed, mut dismissed) = (None, None);
    for advice in workspace.advice() {
        let row = area.cut_top(ADVICE);
        ui.fill(Rect { height: 1.0, top: row.bottom() - 1.0, ..row }, ui.theme.line);
        let mut inside = row.inset(16.0, 0.0);
        let button = inside.cut_right(COLUMN + 12.0).middle(COLUMN + 12.0, 22.0);
        if ui.button(button, Button::Plain, None, "Not for me") {
            dismissed = Some(advice.clone());
        }
        if advice.change.is_some() {
            inside.cut_right(4.0);
            let button = inside.cut_right(COLUMN).middle(COLUMN, 22.0);
            if ui.button(button, Button::Raised, None, "Do it") {
                followed = Some(advice.clone());
            }
        }
        inside.cut_right(8.0);
        let width = ui.text_width(advice.title, Style::Small);
        ui.text(inside.cut_left(width + 12.0), advice.title, Style::Small, ui.theme.text);
        ui.text(inside, &advice.why, Style::Small, ui.theme.muted);
        // The rest of the line is often too long for the panel.
        if ui.hovers(inside) {
            ui.tip(inside, &advice.why);
        }
    }
    if let Some(advice) = followed {
        workspace.follow_advice(&advice);
    }
    if let Some(advice) = dismissed {
        workspace.dismiss_advice(&advice);
    }
}

/// A row for all rules together, and one for each of them. The slowest one comes first.
fn show_rules(workspace: &mut Workspace, ui: &mut Ui, area: Rect, axis: Axis, tick: u32) {
    let speed = workspace.run.speed();
    let Some((average, worst_tick, worst)) = speed.total_of_last(u32::MAX) else {
        return show_empty(ui, area, "Nobody measured this run. Play it again.");
    };
    let all = (None, "All rules".to_owned(), average, worst, worst_tick);
    let rules = speed.of_rules().into_iter();
    let rules =
        rules.map(|rule| (Some(rule.rule), rule.name, rule.average, rule.worst, rule.worst_tick));
    let mut chosen = None;
    let titles = Rect { top: area.top - 26.0, height: 20.0, ..area };
    show_columns(ui, titles, [("Average", None), ("Worst", None)]);
    ui.scroll(Id::new("speed"), area, |ui, content| {
        let mut rest = content;
        for (rule, name, average, worst, worst_tick) in std::iter::once(all).chain(rules) {
            let row = rest.cut_top(ROW);
            // Of a long run, only what is in sight is gone through.
            if row.bottom() < area.top || row.top > area.bottom() {
                continue;
            }
            ui.fill(Rect { height: 1.0, ..row }, ui.theme.line);
            let mut label = Rect { width: LABELS - 12.0, ..row }.inset(16.0, 0.0);
            let now = speed.at(tick, rule).map_or(String::new(), time_text);
            let width = ui.text_width(&now, Style::Small);
            ui.text(label.cut_right(width), &now, Style::Small, ui.accent);
            label.cut_right(6.0);
            let (style, color) = match rule {
                None => (Style::Body, ui.theme.text),
                Some(_) => (Style::Small, ui.theme.muted),
            };
            ui.text(label, &name, style, color);

            let mut graph = row.inset(0.0, 4.0);
            (graph.left, graph.width) = (axis.left, axis.width);
            let slowest = |range| speed.slowest_in(range, rule);
            show_bars(ui, graph, axis, worst, slowest);
            if ui.hovers(graph) {
                let left = ui.input.mouse[0] - PIECE;
                if let Some((tick, time)) =
                    slowest(axis.tick(left)..axis.tick(left + 2.0 * PIECE) + 1)
                {
                    ui.tip(graph, &format!("Tick {tick}: {} ms", time_text(time)));
                    chosen = ui.clicks(graph).then_some(tick).or(chosen);
                }
            }
            show_columns(
                ui,
                row,
                [(&time_text(average), Some(average)), (&time_text(worst), Some(worst))],
            );
            let button = Rect { left: row.right() - COLUMN - 16.0, width: COLUMN, ..row };
            if ui.hovers(button) {
                ui.tip(button, &format!("In tick {worst_tick}"));
                chosen = ui.clicks(button).then_some(worst_tick).or(chosen);
            }
        }
        rest.top - content.top + 4.0
    });
    if let Some(tick) = chosen {
        workspace.run.show(tick);
    }
}

/// The two columns at the right end of a row, with the time that gives them their color.
fn show_columns(ui: &mut Ui, mut row: Rect, columns: [(&str, Option<f32>); 2]) {
    row.cut_right(16.0);
    for (text, time) in columns.into_iter().rev() {
        let color = match time.map(|time| worry(time, RULES)) {
            None => ui.theme.faint,
            Some(Worry::None) => ui.theme.text,
            Some(Worry::Some) => ui.theme.warning,
            Some(Worry::Much) => ui.theme.bad,
        };
        ui.text_at(row.cut_right(COLUMN), text, Style::Small, color, 1.0);
    }
}

/// Each bar shows the slowest of its ticks. The highest one fills the row.
fn show_bars(
    ui: &mut Ui,
    row: Rect,
    axis: Axis,
    worst: f32,
    slowest: impl Fn(std::ops::Range<u32>) -> Option<(u32, f32)>,
) {
    for piece in 0..(axis.width / PIECE) as u32 {
        let left = axis.left + piece as f32 * PIECE;
        let first = axis.tick(left);
        let Some((_, time)) = slowest(first..axis.tick(left + PIECE).max(first + 1)) else {
            continue;
        };
        let height = (time / worst.max(f32::MIN_POSITIVE) * row.height).max(1.0);
        let color = match worry(time, RULES) {
            Worry::None => ui.accent,
            Worry::Some => ui.theme.warning,
            Worry::Much => ui.theme.bad,
        };
        let bar = Rect::new(left, row.bottom() - height, PIECE, height);
        ui.fill(bar, color.opacity(0.85));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, Screen};
    use lindworm_link::Moment;
    use lindworm_ui::Theme;

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn a_click_goes_to_the_slow_tick() {
        let mut bench = Bench::empty("speed", "Trial");
        let workspace = &mut bench.workspace;
        workspace.run.pretend(Moment { tick: 600, end: 600, ..Moment::default() }, &[]);
        let quick = [1_000_000, 0];
        let mut ticks = vec![quick.to_vec(); 600];
        (ticks[99][0], ticks[299][1]) = (9_000_000, 5_000_000);
        workspace.run.pretend_speed(&["walk", "fall"], ticks);
        let mut ui = Ui::new(Theme::default());
        let size = [1000.0, 200.0];
        // Clicks into a row, of which the first one is about all rules.
        let mut click = |left: f32, row: f32| {
            let window = Screen { size, scale: 1.0 };
            let mut area = ui.begin(&Controls::default(), window, Duration::from_millis(16));
            let header = area.cut_top(30.0);
            ui.input.mouse = [left, 64.0 + (row + 0.5) * ROW];
            ui.input.clicked = true;
            show(workspace, &mut ui, header, area);
            ui.end();
            workspace.run.wanted_tick()
        };
        let worst = size[0] - 30.0;
        assert_eq!([click(worst, 0.0), click(worst, 2.0), click(worst, 1.0)], [100, 300, 100]);
        // A little beside of the bar, as nobody hits a single tick.
        let width = size[0] - LABELS - 2.0 * COLUMN - 28.0;
        assert_eq!(click(LABELS + 0.5 * width + 1.0, 2.0), 300);
    }
}
