use lindworm_app::CursorIcon;
use lindworm_draw::Color;
use lindworm_ui::{Icon, Id, Key, Rect, Style, Tab, TabClick, Theme, Ui};

use super::{HEADER, action_menu, find, focus_on_click};
use crate::actions::{self, Action};
use crate::code::{CodeFile, TokenKind};
use crate::workspace::{Focus, Workspace};

const LINE: f32 = 20.0;
const NUMBERS: f32 = 50.0;

/// Something to say about a line of code.
struct Note {
    line: u32,
    column: u32,
    length: u32,
    text: String,
    is_error: bool,
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    ui.fill(area, ui.theme.panel);
    show_tabs(workspace, ui, area.cut_top(HEADER));
    focus_on_click(workspace, ui, area, Focus::Code);
    let is_active =
        workspace.focus == Focus::Code && !ui.is_typing() && workspace.view.dialogs.are_closed();
    let Some(name) = workspace.code.current().map(|file| file.name.clone()) else {
        let text = "Open a file on the left, or make a component of your own.";
        ui.text_at(area, text, Style::Body, ui.theme.faint, 0.5);
        return;
    };
    let notes = notes_for(workspace, &name);
    let Some(file) = workspace.code.current() else { return };
    let page = (area.height / LINE).max(2.0) as usize - 1;
    if is_active {
        type_code(ui, file, page);
    }
    let follows_name = follow_mouse(ui, file, area);
    let matches = find::matches(workspace);
    if let Some(file) = workspace.code.current() {
        show_text(ui, file, area, &notes, &matches, is_active);
    }
    find::show(workspace, ui, area, &matches);
    if follows_name {
        actions::perform(workspace, ui, Action::GoToDefinition);
    }
    show_menu(workspace, ui, area);
}

fn show_menu(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    const LIST: [(Action, bool); 9] = [
        (Action::GoToDefinition, false),
        (Action::Cut, true),
        (Action::Copy, false),
        (Action::Paste, false),
        (Action::SelectAll, false),
        (Action::Duplicate, true),
        (Action::CommentLines, false),
        (Action::Find, true),
        (Action::FindEverywhere, false),
    ];
    let menu = Id::new("code menu");
    if ui.hovers(area) && ui.input.right_clicked {
        workspace.focus = Focus::Code;
        if let Some(file) = workspace.code.current() {
            let place = place_at(ui, file, area);
            let selection = file.edit.selection();
            if !(selection.start..=selection.end).contains(&place) {
                file.edit.move_to(place, false);
            }
        }
        let [left, top] = ui.input.mouse;
        workspace.view.code_menu = Rect::new(left, top, 0.0, 0.0);
        ui.open(menu);
    }
    let anchor = workspace.view.code_menu;
    if let Some(action) = action_menu(workspace, ui, menu, anchor, &LIST) {
        actions::perform(workspace, ui, action);
    }
}

fn show_tabs(workspace: &mut Workspace, ui: &mut Ui, mut header: Rect) {
    let file = |file: &CodeFile| (file.name.clone(), !file.is_saved());
    let files: Vec<(String, bool)> = workspace.code.open.iter().map(file).collect();
    let tabs: Vec<Tab> = files
        .iter()
        .map(|(name, is_changed)| Tab {
            icon: Some(Icon::FileCode),
            is_changed: *is_changed,
            ..Tab::new(name)
        })
        .collect();
    let mut buttons = header.cut_right(68.0);
    ui.fill(buttons, ui.theme.bar);
    match ui.file_tabs(Id::new("code tabs"), header, &tabs, workspace.code.current) {
        Some(TabClick::Show(place)) => {
            workspace.code.current = place;
            workspace.focus = Focus::Code;
        }
        Some(TabClick::Close(place)) => workspace.close_code(place),
        None => {}
    }
    if tabs.is_empty() {
        return;
    }
    buttons.cut_right(6.0);
    for action in [Action::OpenCodeElsewhere, Action::Find] {
        let button = buttons.cut_right(28.0).middle(26.0, 26.0);
        if super::action_button(workspace, ui, button, action) {
            actions::perform(workspace, ui, action);
        }
    }
}

/// What the compiler and the running game say about a file.
fn notes_for(workspace: &mut Workspace, name: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    for problem in &workspace.builder.problems {
        if let Some((file, line, column)) = &problem.place
            && file == name
        {
            notes.push(Note {
                line: *line,
                column: *column,
                length: problem.length,
                text: problem.text.clone(),
                is_error: problem.is_error,
            });
        }
    }
    if let Some(crash) = workspace.run.crash()
        && let Some((file, line)) = &crash.place
        && file.replace('\\', "/") == format!("src/{name}")
    {
        let text = format!("stopped here in tick {}: {}", crash.tick, crash.message);
        notes.push(Note { line: *line, column: 0, length: 0, text, is_error: true });
    }
    if let Some(file) = workspace.code.current() {
        notes.retain(|note| file.is_same_line(note.line));
    }
    notes
}

fn type_code(ui: &mut Ui, file: &mut CodeFile, page: usize) {
    let before = (file.edit.cursor(), file.edit.text().len());
    ui.edit_shortcuts(&mut file.edit);
    if ui.input.shortcut('d') {
        file.edit.duplicate_lines();
    }
    for key in ui.input.keys.clone() {
        // These move lines.
        if ui.input.alt && matches!(key, Key::Up | Key::Down) {
            continue;
        }
        file.edit.press_in_lines(key, ui.input.shift, ui.input.command, page);
    }
    if !ui.input.text.is_empty() {
        file.edit.insert(&ui.input.text);
    }
    file.must_show_cursor |= before != (file.edit.cursor(), file.edit.text().len());
}

fn scroll_id(file: &CodeFile) -> Id {
    Id::new(("code", &file.name))
}

/// The place in the text that the mouse points at.
fn place_at(ui: &mut Ui, file: &CodeFile, area: Rect) -> usize {
    let [x, y] = ui.input.mouse;
    let top = area.top - ui.scrolled(scroll_id(file));
    let line = ((y - top) / LINE).max(0.0) as usize;
    let text = file.edit.text();
    let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let in_line = &text[file.edit.line_at(start)];
    let laid_out = ui.lay_out(in_line, Style::Code);
    let distance = (x - area.left - NUMBERS + file.shift) * ui.scale();
    start + laid_out.byte_at(in_line, distance.max(0.0))
}

/// Returns whether the user wants to see where the name under the mouse comes
/// from.
fn follow_mouse(ui: &mut Ui, file: &mut CodeFile, area: Rect) -> bool {
    let text_area = Rect { width: area.width - 8.0, ..area };
    if ui.hovers(text_area) {
        ui.cursor = if ui.input.command { CursorIcon::Pointer } else { CursorIcon::Text };
    }
    if !ui.drags(scroll_id(file).with("select"), text_area) {
        return false;
    }
    let place = place_at(ui, file, area);
    if ui.input.clicked && ui.input.command {
        file.edit.move_to(place, false);
        return true;
    }
    if ui.input.double_clicked {
        file.edit.select_word(place);
    } else if ui.input.clicked {
        file.edit.move_to(place, ui.input.shift);
    } else if ui.drag_distance().iter().any(|distance| distance.abs() > 3.0) {
        file.edit.move_to(place, true);
        // Scrolls on when the mouse leaves the panel.
        file.must_show_cursor = true;
    }
    false
}

fn show_text(
    ui: &mut Ui,
    file: &mut CodeFile,
    area: Rect,
    notes: &[Note],
    matches: &[std::ops::Range<usize>],
    is_active: bool,
) {
    let id = scroll_id(file);
    let cursor = file.edit.cursor();
    let cursor_line = file.edit.text()[..cursor].matches('\n').count();
    if std::mem::take(&mut file.must_show_cursor) {
        ui.scroll_to(id, area.height, cursor_line as f32 * LINE, LINE);
        let line = file.edit.line_at(cursor);
        let laid_out = ui.lay_out(&file.edit.text()[line.clone()], Style::Code);
        let left = laid_out.position_of(cursor - line.start) / ui.scale();
        let space = area.width - NUMBERS - 24.0;
        file.shift = file.shift.min((left - 24.0).max(0.0)).max(left - space).max(0.0);
    }
    let shift = file.shift;
    let selection = file.edit.selection();
    let tokens = file.tokens().to_vec();
    let text = file.edit.text();
    ui.scroll(id, area, |ui, content| {
        let first = ((area.top - content.top) / LINE).max(0.0) as usize;
        let last = first + (area.height / LINE) as usize + 2;
        let mut start = 0;
        let mut count = 0;
        for (number, line) in text.split('\n').enumerate() {
            count = number + 1;
            let range = start..start + line.len();
            start = range.end + 1;
            if number < first || number > last {
                continue;
            }
            let top = content.top + number as f32 * LINE;
            let row = Rect::new(area.left, top, area.width, LINE);
            let is_current = is_active && number == cursor_line;
            if is_current && selection.is_empty() {
                ui.fill(row, ui.theme.raised.opacity(0.55));
            }
            let color = if is_current { ui.theme.muted } else { ui.theme.faint };
            let numbers = Rect { width: NUMBERS - 16.0, ..row };
            ui.text_at(numbers, &(number + 1).to_string(), Style::SmallCode, color, 1.0);

            let inside = Rect { left: row.left + NUMBERS, width: row.width - NUMBERS, ..row };
            let laid_out = ui.lay_out(line, Style::Code);
            let left = inside.left - shift;
            let at = |ui: &Ui, byte: usize| left + laid_out.position_of(byte) / ui.scale();
            ui.clipped(Rect { left: inside.left - 2.0, ..inside }, |ui| {
                if selection.start <= range.end && selection.end > range.start {
                    let from = at(ui, selection.start.max(range.start) - range.start);
                    let to = at(ui, selection.end.min(range.end) - range.start);
                    // The line break is selected as well.
                    let more = if selection.end > range.end { 7.0 } else { 0.0 };
                    let marked = Rect { left: from, width: to - from + more, ..row };
                    ui.fill(marked, ui.accent.opacity(0.3));
                }
                let in_line = |found: &&std::ops::Range<usize>| {
                    found.start >= range.start && found.end <= range.end
                };
                for found in matches.iter().filter(in_line) {
                    let from = at(ui, found.start - range.start);
                    let to = at(ui, found.end - range.start);
                    let marked = Rect { left: from, width: to - from, ..row.inset(0.0, 1.0) };
                    ui.fill(marked, ui.theme.warning.opacity(0.26));
                }
                let mut done = 0;
                for (token, kind) in &tokens[number] {
                    show_piece(ui, line, done..token.start, TokenKind::Plain, at(ui, done), row);
                    show_piece(ui, line, token.clone(), *kind, at(ui, token.start), row);
                    done = token.end;
                }
                show_piece(ui, line, done..line.len(), TokenKind::Plain, at(ui, done), row);

                let notes = notes.iter().filter(|note| note.line as usize == number + 1);
                let mut end = at(ui, line.len()) + 26.0;
                for note in notes {
                    end = show_note(ui, line, note, row, &at, end);
                }
                if is_current {
                    let cursor = at(ui, cursor - range.start);
                    ui.fill(
                        Rect { left: cursor - 0.75, width: 1.5, ..row.inset(0.0, 1.5) },
                        ui.accent,
                    );
                }
            });
        }
        // Some space to scroll the last line up.
        count as f32 * LINE + area.height * 0.4
    });
}

fn show_piece(
    ui: &mut Ui,
    line: &str,
    range: std::ops::Range<usize>,
    kind: TokenKind,
    left: f32,
    row: Rect,
) {
    let piece = &line[range];
    if !piece.trim().is_empty() {
        let laid_out = ui.lay_out(piece, Style::Code);
        let color = color_of(&ui.theme, kind);
        ui.draw_line(&laid_out, left, row.center()[1], Style::Code, color);
    }
}

/// Marks what a note is about, and writes it behind the line. Returns where the
/// next note can start.
fn show_note(
    ui: &mut Ui,
    line: &str,
    note: &Note,
    row: Rect,
    at: &impl Fn(&Ui, usize) -> f32,
    left: f32,
) -> f32 {
    let color = if note.is_error { ui.theme.bad } else { ui.theme.warning };
    if note.length > 0 {
        let byte = |letters: u32| {
            line.char_indices().nth(letters as usize).map_or(line.len(), |(place, _)| place)
        };
        let from = at(ui, byte(note.column.saturating_sub(1)));
        let to = at(ui, byte(note.column.saturating_sub(1) + note.length));
        let below = Rect::new(from, row.bottom() - 2.5, (to - from).max(4.0), 1.5);
        ui.fill(below, color);
    }
    let width = ui.text_width(&note.text, Style::Small) + 16.0;
    let shown = width.min((row.right() - left - 8.0).max(120.0));
    let bubble = Rect::new(left, row.top + 1.0, shown, LINE - 2.0);
    ui.push(ui.shape(bubble, color.opacity(0.13)).rounded(ui.theme.corner));
    ui.text(bubble.inset(8.0, 0.0), &note.text, Style::Small, color);
    if shown < width {
        ui.tip(bubble, &note.text);
    }
    left + shown + 8.0
}

fn color_of(theme: &Theme, kind: TokenKind) -> Color {
    match kind {
        TokenKind::Plain => theme.text,
        TokenKind::Keyword => theme.code_keyword,
        TokenKind::Type => theme.code_type,
        TokenKind::Function => theme.code_function,
        TokenKind::Text => theme.code_text,
        TokenKind::Number => theme.code_number,
        TokenKind::Comment => theme.code_comment,
    }
}
