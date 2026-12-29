use std::ops::Range;
use std::time::{Duration, Instant};

use lindworm_ui::{Button, Icon, Id, Key, ROW, Rect, Style, Ui};

use super::bottom::show_empty;
use crate::code::CodeFile;
use crate::code::find::find;
use crate::workspace::{Focus, Workspace};

const WIDTH: f32 = 430.0;
const ROW_HEIGHT: f32 = 28.0;
const SEARCH_AGAIN_EVERY: Duration = Duration::from_secs(1);
/// More than anybody reads. The list says so if there are more.
const MOST_HITS: usize = 500;

/// The box at the top of the code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FindBox {
    Find,
    Replace,
    GoToLine,
}

#[derive(Default)]
pub struct FindState {
    pub shown: Option<FindBox>,
    text: String,
    new: String,
    line: String,
    exactly: bool,
    /// What is searched in all files, and what was found.
    everywhere: String,
    hits: Vec<Hit>,
    searched: Option<Instant>,
}

/// A line of code that contains what is searched for.
struct Hit {
    file: String,
    /// From 1.
    line: u32,
    text: String,
    /// The place in `text`.
    range: Range<usize>,
}

fn text_field() -> Id {
    Id::new("find in code")
}

fn new_field() -> Id {
    Id::new("replace in code")
}

fn line_field() -> Id {
    Id::new("go to line")
}

fn everywhere_field() -> Id {
    Id::new("find everywhere")
}

/// What is selected, if it is in one line.
fn selected(workspace: &mut Workspace) -> Option<String> {
    let text = workspace.code.current()?.edit.selected().to_owned();
    Some(text).filter(|text| !text.is_empty() && !text.contains('\n'))
}

pub fn open(workspace: &mut Workspace, ui: &mut Ui, which: FindBox) {
    let selected = selected(workspace);
    let state = &mut workspace.view.find;
    state.shown = Some(which);
    if which != FindBox::GoToLine
        && let Some(selected) = selected
    {
        state.text = selected;
    }
    state.line.clear();
    match which {
        FindBox::GoToLine => ui.type_in(line_field(), ""),
        _ => ui.type_in(text_field(), &state.text),
    }
}

pub fn open_everywhere(workspace: &mut Workspace, ui: &mut Ui) {
    let selected = selected(workspace);
    let state = &mut workspace.view.find;
    state.everywhere = selected.unwrap_or(std::mem::take(&mut state.everywhere));
    state.searched = None;
    ui.type_in(everywhere_field(), &state.everywhere);
}

/// What to mark in the code.
pub fn matches(workspace: &mut Workspace) -> Vec<Range<usize>> {
    let state = &workspace.view.find;
    if !matches!(state.shown, Some(FindBox::Find | FindBox::Replace)) {
        return Vec::new();
    }
    let (text, exactly) = (state.text.clone(), state.exactly);
    let file = workspace.code.current();
    file.map(|file| find(file.edit.text(), &text, exactly)).unwrap_or_default()
}

/// Selects the next match after the selection, or before it. After the last one
/// comes the first one.
fn go_on(file: &mut CodeFile, matches: &[Range<usize>], forward: bool) {
    let selection = file.edit.selection();
    let next = if forward {
        matches.iter().find(|range| range.start >= selection.end).or(matches.first())
    } else {
        matches.iter().rev().find(|range| range.end <= selection.start).or(matches.last())
    };
    if let Some(range) = next {
        file.edit.select(range.clone());
        file.must_show_cursor = true;
    }
}

/// Shows the box over the code.
pub fn show(workspace: &mut Workspace, ui: &mut Ui, code: Rect, matches: &[Range<usize>]) {
    let Some(which) = workspace.view.find.shown else { return };
    let Some(file) = workspace.code.current() else { return };
    let mut state = std::mem::take(&mut workspace.view.find);
    let rows = if which == FindBox::Replace { 2.0 } else { 1.0 };
    let width = if which == FindBox::GoToLine { 230.0 } else { WIDTH.min(code.width - 24.0) };
    let height = rows * (ROW_HEIGHT + 5.0) + 7.0;
    let area = Rect::new(code.right() - width - 14.0, code.top + 6.0, width, height);
    let closed = ui.over(area, |ui| {
        ui.floating_box(area);
        let mut inside = area.inset(6.0, 6.0);
        let mut row = inside.cut_top(ROW_HEIGHT);
        let close = row.cut_right(26.0).middle(24.0, 24.0);
        let closed = ui.icon_button(close, Icon::Close, "Close (Esc)", false);
        if which == FindBox::GoToLine {
            show_line(ui, file, row, &mut state);
        } else {
            show_find(ui, file, row, &mut state, matches);
            inside.cut_top(5.0);
            if which == FindBox::Replace {
                show_replace(ui, file, inside.cut_top(ROW_HEIGHT), &mut state, matches);
            }
        }
        closed
    });
    let is_typing = [text_field(), new_field(), line_field()].iter().any(|id| ui.is_typing_in(*id));
    // The first Escape in the code itself closes it as well.
    let is_left = ui.input.escape && (is_typing || !ui.is_typing() && !ui.has_menu());
    if closed || is_left {
        state.shown = None;
    }
    if state.shown.is_none() {
        if is_typing {
            ui.finish_typing();
        }
        workspace.focus = Focus::Code;
    }
    workspace.view.find = state;
}

fn show_line(ui: &mut Ui, file: &mut CodeFile, row: Rect, state: &mut FindState) {
    let lines = file.edit.text().split('\n').count();
    let hint = format!("Line, 1 to {lines}");
    ui.live_field(line_field(), row, &mut state.line, &hint);
    if ui.is_typing_in(line_field())
        && ui.input.key(Key::Enter)
        && let Ok(line) = state.line.trim().parse::<u32>()
    {
        file.go_to(line.clamp(1, lines as u32), 1);
        state.shown = None;
    }
}

fn show_find(
    ui: &mut Ui,
    file: &mut CodeFile,
    mut row: Rect,
    state: &mut FindState,
    matches: &[Range<usize>],
) {
    let mut goes = None;
    for (icon, tip, forward) in [
        (Icon::ChevronDown, "Next one (Enter)", true),
        (Icon::ChevronUp, "The one before (Shift Enter)", false),
    ] {
        if ui.icon_button(row.cut_right(26.0).middle(24.0, 24.0), icon, tip, false) {
            goes = Some(forward);
        }
    }
    show_exactly(ui, row.cut_right(32.0).middle(28.0, 24.0), state);
    let selection = file.edit.selection();
    let current = matches.iter().position(|range| *range == selection);
    let count = match (state.text.is_empty(), matches.len(), current) {
        (true, ..) => String::new(),
        (_, 0, _) => "Nothing".to_owned(),
        (_, count, None) => count.to_string(),
        (_, count, Some(current)) => format!("{} of {count}", current + 1),
    };
    let color = if matches.is_empty() { ui.theme.bad } else { ui.theme.muted };
    ui.text_at(row.cut_right(66.0), &count, Style::Small, color, 0.5);
    let is_new = ui.live_field(text_field(), row, &mut state.text, "Find in this file");
    if is_new {
        // Stays where it is as long as the longer text fits there, too.
        let start = selection.start;
        let new = find(file.edit.text(), &state.text, state.exactly);
        if let Some(range) = new.iter().find(|range| range.start >= start).or(new.first()) {
            file.edit.select(range.clone());
            file.must_show_cursor = true;
        }
    } else if ui.is_typing_in(text_field()) && ui.input.key(Key::Enter) {
        goes = Some(!ui.input.shift);
    }
    if let Some(forward) = goes {
        go_on(file, matches, forward);
    }
}

/// The switch for telling large from small letters. Returns whether it was used.
fn show_exactly(ui: &mut Ui, rect: Rect, state: &mut FindState) -> bool {
    ui.tip(rect, "Tell large from small letters");
    let look = if state.exactly { Button::On } else { Button::Plain };
    let is_clicked = ui.button(rect, look, None, "Aa");
    state.exactly ^= is_clicked;
    is_clicked
}

fn show_replace(
    ui: &mut Ui,
    file: &mut CodeFile,
    mut row: Rect,
    state: &mut FindState,
    matches: &[Range<usize>],
) {
    let all = ui.button(row.cut_right(46.0).middle(42.0, 24.0), Button::Raised, None, "All");
    let one = ui.button(row.cut_right(72.0).middle(68.0, 24.0), Button::Raised, None, "Replace");
    row.cut_right(4.0);
    ui.live_field(new_field(), row, &mut state.new, "Replace with");
    let is_entered = ui.is_typing_in(new_field()) && ui.input.key(Key::Enter);
    let (Some(first), Some(last)) = (matches.first(), matches.last()) else { return };
    if all {
        let mut new = String::new();
        let mut done = first.start;
        for range in matches {
            new.push_str(&file.edit.text()[done..range.start]);
            new.push_str(&state.new);
            done = range.end;
        }
        // One step takes all of them back.
        file.edit.replace(first.start..last.end, &new);
        file.must_show_cursor = true;
    } else if one || is_entered {
        let selection = file.edit.selection();
        if matches.contains(&selection) {
            file.edit.insert(&state.new);
        }
        let now = find(file.edit.text(), &state.text, state.exactly);
        go_on(file, &now, true);
    }
}

/// The list at the bottom of the window. `header` is the space next to its tabs.
pub fn show_everywhere(workspace: &mut Workspace, ui: &mut Ui, header: Rect, area: Rect) {
    let mut state = std::mem::take(&mut workspace.view.find);
    let mut field = header.inset(8.0, 0.0);
    if show_exactly(ui, field.cut_right(32.0).middle(28.0, 24.0), &mut state) {
        state.searched = None;
    }
    field.cut_right(4.0);
    let width = field.width.min(320.0);
    let field = field.cut_right(width).middle(width, 26.0);
    if ui.live_field(everywhere_field(), field, &mut state.everywhere, "Find in all code") {
        state.searched = None;
    }
    let is_old = state.searched.is_none_or(|time| time.elapsed() > SEARCH_AGAIN_EVERY);
    if is_old {
        state.searched = Some(Instant::now());
        state.hits = search(workspace, state.everywhere.trim(), state.exactly);
    }
    show_hits(workspace, ui, area, &state);
    workspace.view.find = state;
}

fn search(workspace: &Workspace, wanted: &str, exactly: bool) -> Vec<Hit> {
    let mut hits = Vec::new();
    for file in &workspace.code_files {
        // One more than is shown, to know that there are more.
        if hits.len() > MOST_HITS {
            break;
        }
        let Some(text) = workspace.code_text(file) else { continue };
        for (number, line) in text.split('\n').enumerate() {
            for range in find(line, wanted, exactly) {
                hits.push(Hit {
                    file: file.clone(),
                    line: number as u32 + 1,
                    text: line.to_owned(),
                    range,
                });
            }
        }
    }
    hits.truncate(MOST_HITS + 1);
    hits
}

fn show_hits(workspace: &mut Workspace, ui: &mut Ui, area: Rect, state: &FindState) {
    if state.hits.is_empty() {
        let text = if state.everywhere.trim().is_empty() {
            "Type on the right what you are looking for."
        } else {
            "It is in none of your files."
        };
        return show_empty(ui, area, text);
    }
    ui.scroll(Id::new("hits"), area, |ui, content| {
        let mut rest = content;
        rest.cut_top(5.0);
        let mut file = "";
        for hit in state.hits.iter().take(MOST_HITS) {
            if hit.file != file {
                file = &hit.file;
                let mut row = rest.cut_top(ROW).inset(12.0, 0.0);
                ui.icon(row.cut_left(16.0), Icon::FileCode, 14.0, ui.accent);
                row.cut_left(7.0);
                ui.text(row, file, Style::Strong, ui.theme.text);
            }
            let row = rest.cut_top(21.0).inset(6.0, 0.0);
            if ui.hovers(row) {
                ui.round(row, ui.theme.raised);
            }
            let mut inside = row.inset(8.0, 0.0);
            let number = inside.cut_left(44.0);
            ui.text_at(number, &hit.line.to_string(), Style::SmallCode, ui.theme.faint, 1.0);
            inside.cut_left(14.0);
            let skipped = hit.text.len() - hit.text.trim_start().len();
            let shown = &hit.text[skipped..];
            // A match can lie inside the leading whitespace, so clamp the range to what is shown.
            let start = hit.range.start.max(skipped);
            let end = hit.range.end.min(hit.text.len());
            let before = &hit.text[skipped..start];
            let left = inside.left + ui.text_width(before, Style::SmallCode);
            let found = &hit.text[start..end];
            let width = ui.text_width(found, Style::SmallCode);
            if left + width < inside.right() {
                let mark = Rect::new(left - 1.0, row.top + 2.0, width + 2.0, row.height - 4.0);
                ui.fill(mark, ui.theme.warning.opacity(0.28));
            }
            ui.text(inside, shown, Style::SmallCode, ui.theme.muted);
            if ui.clicks(row) {
                let column = hit.text[..hit.range.start].chars().count() as u32 + 1;
                workspace.show_code(&hit.file, Some((hit.line, column)));
                if let Some(file) = workspace.code.current() {
                    let start = file.edit.cursor();
                    file.edit.select(start..start + hit.range.len());
                }
            }
        }
        if state.hits.len() > MOST_HITS {
            let row = rest.cut_top(ROW).inset(12.0, 0.0);
            let text = format!("Only the first {MOST_HITS} are listed. There are more.");
            ui.text(row, &text, Style::Body, ui.theme.faint);
        }
        rest.top - content.top + 6.0
    });
}
