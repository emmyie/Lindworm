use lindworm_ui::{Icon, Id, ROW, Rect, Style, Ui};
use lindworm_world::TICKS_PER_SECOND;

use super::bottom::show_empty;
use super::dialogs::{Dialog, KeptRun};
use crate::names::time_since;
use crate::runs::{Player, Summary};
use crate::workspace::Workspace;

/// The columns, from the left.
const PLAYER: f32 = 46.0;
const LENGTH: f32 = 70.0;
const TIME: f32 = 120.0;

enum Click {
    Show,
    Keep,
}

/// Lists the saved runs. A click shows one again, and a button keeps it for a test.
pub fn show(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    if workspace.runs.is_empty() {
        let text = "What you play is kept here once you freeze or stop it, and so is what an AI \
                    plays.";
        return show_empty(ui, area, text);
    }
    let mut chosen = None;
    ui.scroll(Id::new("runs"), area, |ui, content| {
        let mut rest = content;
        rest.cut_top(5.0);
        for run in &workspace.runs {
            if let Some(click) = show_run(ui, rest.cut_top(ROW).inset(6.0, 0.0), run) {
                chosen = Some((run.listed.name.clone(), click));
            }
        }
        rest.top - content.top + 6.0
    });
    match chosen {
        Some((name, Click::Show)) => workspace.open_run(&name),
        Some((name, Click::Keep)) => {
            workspace.view.dialogs.open(Dialog::KeepRun(KeptRun::new(name)));
        }
        None => {}
    }
}

fn show_run(ui: &mut Ui, row: Rect, run: &Summary) -> Option<Click> {
    if ui.hovers(row) {
        ui.round(row, ui.theme.raised);
    }
    let mut inside = row.inset(8.0, 0.0);
    let button = inside.cut_right(24.0).middle(24.0, 24.0);
    if run.is_readable
        && ui.hovers(row)
        && ui.icon_button(button, Icon::Save, "Keep it for a test", false)
    {
        return Some(Click::Keep);
    }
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
    let row = Rect { width: button.left - row.left, ..row };
    ui.tip(row, tip);
    ui.clicks(row).then_some(Click::Show)
}
