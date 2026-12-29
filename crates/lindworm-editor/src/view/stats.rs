//! Draws the statistics over the game.

use lindworm_draw::Color;
use lindworm_ui::{Rect, Style, Ui};
use lindworm_world::TICKS_PER_SECOND;

use crate::stats::{GRAPH, Line, Stats, Worry};

/// Always the same colors, because they lie on the game and not on the editor.
const BACK: Color = Color::hex(0x0B0D12);
const TEXT: Color = Color::hex(0xF1F3F7);
const NAME: Color = Color::hex(0xAEB5C2);
const CALM: Color = Color::hex(0x7CDB8A);
const YELLOW: Color = Color::hex(0xFFCB57);
const RED: Color = Color::hex(0xFF7A70);

const WIDTH: f32 = 288.0;
const ROW: f32 = 17.0;
const GRAPH_HEIGHT: f32 = 44.0;
/// For the average, and the same for the worst.
const TIME: f32 = 48.0;
/// The longest frame that the graph shows as such, in milliseconds.
const LONGEST: f32 = 50.0;

pub fn show(stats: &Stats, ui: &mut Ui, area: Rect) {
    let lines = stats.lines();
    if lines.is_empty() {
        return;
    }
    let height = ROW + lines.iter().map(height_of).sum::<f32>() + 14.0;
    let left = (area.right() - WIDTH - 10.0).max(area.left);
    let back = Rect::new(left, area.top + 10.0, WIDTH, height);
    ui.clipped(area, |ui| {
        ui.push(ui.shape(back, BACK.opacity(0.8)).rounded(6.0));
        let mut rest = back.inset(10.0, 7.0);
        let mut titles = rest.cut_top(ROW);
        for title in ["worst", "average"] {
            ui.text_at(titles.cut_right(TIME), title, Style::Small, NAME, 1.0);
        }
        ui.text(titles, "Milliseconds", Style::Small, NAME);
        for line in lines {
            let mut row = rest.cut_top(height_of(line));
            match line {
                Line::Heading(text) => {
                    row.cut_top(6.0);
                    ui.text(row, text, Style::Small, TEXT);
                }
                Line::Graph => show_graph(stats, ui, row.inset(0.0, 4.0)),
                Line::Value { name, text, times, worry } => {
                    if let Some([average, worst]) = times {
                        for (time, worry) in [worst, average] {
                            let color = color_of(*worry, TEXT);
                            ui.text_at(row.cut_right(TIME), time, Style::SmallCode, color, 1.0);
                        }
                        row.cut_right(6.0);
                    }
                    let width = ui.text_width(text, Style::SmallCode);
                    let color = color_of(*worry, TEXT);
                    ui.text(row.cut_right(width), text, Style::SmallCode, color);
                    row.cut_right(6.0);
                    ui.text(row, name, Style::Small, NAME);
                }
            }
        }
    });
}

fn height_of(line: &Line) -> f32 {
    match line {
        Line::Heading(_) => ROW + 6.0,
        Line::Graph => GRAPH_HEIGHT + 8.0,
        Line::Value { .. } => ROW,
    }
}

/// One bar for each frame, the newest one at the right.
fn show_graph(stats: &Stats, ui: &mut Ui, area: Rect) {
    ui.fill(area, TEXT.opacity(0.05));
    let width = area.width / GRAPH as f32;
    let height = |time: f32| (time / LONGEST).min(1.0) * area.height;
    let count = stats.graph().count();
    let mut left = area.right() - count as f32 * width;
    for (time, worry) in stats.graph() {
        let height = height(time);
        let bar = Rect::new(left, area.bottom() - height, width, height);
        ui.fill(bar, color_of(worry, CALM).opacity(0.85));
        left += width;
    }
    // Where a frame takes as long as a tick of the rules.
    let line = area.bottom() - height(1000.0 / TICKS_PER_SECOND as f32);
    ui.fill(Rect::new(area.left, line, area.width, 1.0), TEXT.opacity(0.35));
}

fn color_of(worry: Worry, calm: Color) -> Color {
    match worry {
        Worry::None => calm,
        Worry::Some => YELLOW,
        Worry::Much => RED,
    }
}
