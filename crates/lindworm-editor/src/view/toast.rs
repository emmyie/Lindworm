use std::time::{Duration, Instant};

use lindworm_ui::{Button, Icon, Rect, Style, Ui};

use super::STATUS_BAR;
use crate::actions::{self, Action};
use crate::workspace::{Notice, Workspace};

const NOTICE_FOR: Duration = Duration::from_secs(7);
const LINE: f32 = 18.0;

/// Whether a message is worth more than a line in the status bar.
pub fn is_toast(notice: &Notice) -> bool {
    notice.is_error || notice.step.is_some()
}

/// Shows what went wrong, or what was just done and can be taken back.
pub fn show(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.notice.take_if(|notice| notice.since.elapsed() > NOTICE_FOR);
    let Some(notice) = workspace.notice.as_ref().filter(|notice| is_toast(notice)) else { return };
    let last = workspace.document.next_undo().map(|step| step.name.to_owned());
    // The button takes back the last step, so it is only there for that one.
    let can_undo = notice.step.is_some() && notice.step == last;
    let undo_width = if can_undo { ui.button_width(None, "Undo") } else { 0.0 };
    let lines = ui.wrap(&notice.text, Style::Body, 480.0);
    let mut width: f32 = 0.0;
    for line in &lines {
        width = width.max(ui.text_width(line, Style::Body));
    }
    let [window_width, window_height] = ui.window_size();
    let size = [width + undo_width + 50.0 + 26.0, (lines.len() as f32 * LINE + 18.0).max(40.0)];
    let top = window_height - STATUS_BAR - 16.0 - size[1];
    let area = Rect::new(((window_width - size[0]) / 2.0).round(), top, size[0], size[1]);
    let (icon, color) =
        if notice.is_error { (Icon::Error, ui.theme.bad) } else { (Icon::Check, ui.theme.good) };
    let (undone, closed) = ui.over(area, |ui| {
        ui.floating_box(area);
        let mut row = area.inset(12.0, 0.0);
        ui.icon(row.cut_left(16.0), icon, 15.0, color);
        row.cut_left(9.0);
        let close = row.cut_right(24.0).middle(24.0, 24.0);
        let undo = row.cut_right(undo_width).middle(undo_width, 26.0);
        let mut words = row.middle(row.width, lines.len() as f32 * LINE);
        for line in &lines {
            ui.text(words.cut_top(LINE), line, Style::Body, ui.theme.text);
        }
        let undone = can_undo && ui.button(undo, Button::On, None, "Undo");
        (undone, ui.icon_button(close, Icon::Close, "", false))
    });
    let is_read = area.contains(ui.input.mouse);
    if undone {
        workspace.notice = None;
        actions::perform(workspace, ui, Action::Undo);
    } else if closed {
        workspace.notice = None;
    } else if is_read && let Some(notice) = &mut workspace.notice {
        // It stays while the mouse is on it.
        notice.since = Instant::now();
    }
}
