use lindworm_ui::{Icon, Id, ROW, Rect, Style, Ui};
use lindworm_world::TICKS_PER_SECOND;

use super::bottom::show_empty;
use crate::names::time_since;
use crate::runs::{Player, Summary};
use crate::workspace::Workspace;

/// The columns, from the left.
const PLAYER: f32 = 46.0;
const LENGTH: f32 = 70.0;
const TIME: f32 = 120.0;

/// Lists the saved runs. A click shows one again.
pub fn show(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    if workspace.runs.is_empty() {
        let text = "What you play is kept here once you freeze or stop it, and so is what an AI \
                    plays.";
        return show_empty(ui, area, text);
    }
    let mut chosen = None;
    ui.scroll(Id::new("runs"), area, |ui, content| {
        let mut rest = Rect { height: f32::MAX, ..content };
        rest.cut_top(5.0);
        for run in &workspace.runs {
            if show_run(ui, rest.cut_top(ROW).inset(6.0, 0.0), run) {
                chosen = Some(run.listed.name.clone());
            }
        }
        rest.top - content.top + 6.0
    });
    if let Some(name) = chosen {
        workspace.open_run(&name);
    }
}

/// Returns whether it was clicked.
fn show_run(ui: &mut Ui, row: Rect, run: &Summary) -> bool {
    if ui.hovers(row) {
        ui.round(row, ui.theme.raised);
    }
    let mut inside = row.inset(8.0, 0.0);
    let (icon, color) = match &run.crash {
        Some(_) => (Icon::Error, ui.theme.bad),
        None if !run.is_readable => (Icon::Warning, ui.theme.warning),
        None => (Icon::Play, ui.theme.muted),
    };
    ui.icon(inside.cut_left(16.0), icon, 14.0, color);
    inside.cut_left(8.0);
    let player = match run.player {
        Player::User => "You",
        Player::Ai => "AI",
    };
    ui.text(inside.cut_left(PLAYER), player, Style::Strong, ui.theme.text);
    let seconds = run.ticks as f32 / TICKS_PER_SECOND as f32;
    let length = if run.is_readable { format!("{seconds:.1} s") } else { String::new() };
    ui.text(inside.cut_left(LENGTH), &length, Style::Body, ui.theme.muted);
    ui.text(inside.cut_left(TIME), &time_since(run.listed.saved), Style::Body, ui.theme.muted);
    let mut about = run.note.clone();
    if let Some((tick, message)) = &run.crash {
        let message = message.lines().next().unwrap_or_default();
        let gap = if about.is_empty() { "" } else { ". " };
        about = format!("{about}{gap}Crash in tick {tick}: {message}");
    }
    ui.text(inside, &about, Style::Body, ui.theme.text);
    // The row may be too narrow for all of it.
    let tip =
        if about.is_empty() { "Show it again. Freeze it to look at any moment." } else { &about };
    ui.tip(row, tip);
    ui.clicks(row)
}
