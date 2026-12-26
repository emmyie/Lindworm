//! The page with the tables of data: all tables on the left, and the rows of one of them.

use std::ops::Range;

use lindworm_link::{ComponentInfo, FieldInfo, FieldKind};
use lindworm_ui::{Button, Entry, Icon, Id, ROW, Rect, Style, Tab, Ui};
use lindworm_world::{DataRow, DataTable};

use super::dialogs::{Dialog, NewFile, NewKind};
use super::inspector::{Edit, step, value_field};
use super::{HEADER, focus_on_click};
use crate::names::{ComponentNames, title};
use crate::tables::{from_sheet, to_sheet, value_of};
use crate::workspace::{Focus, Screen, Workspace, check};

/// The list of tables.
const LIST: f32 = 168.0;
/// The column with the names of the rows, which stays where it is.
const NAMES: f32 = 196.0;
const LINE: f32 = 29.0;
/// The room behind a value for the button that takes it back.
pub const BESIDE: f32 = 20.0;
const HANDLE: f32 = 9.0;
/// The room for the bar on the right.
pub const SCROLL_BAR: f32 = 8.0;

/// What is shown of the tables.
#[derive(Default)]
pub struct TablesState {
    /// The name of the table that is shown.
    open: String,
    /// The row that was used last.
    marked: String,
    must_show: bool,
    search: String,
    columns: Sideways,
    /// The translations are shown, and no table.
    is_translating: bool,
}

/// How far the columns of a grid are moved to the left.
#[derive(Default)]
pub struct Sideways {
    pub by: f32,
    /// The same when the bar below them was taken.
    grabbed: f32,
}

impl TablesState {
    pub fn shows_languages(&self) -> bool {
        self.is_translating
    }

    pub fn show_languages(&mut self) {
        self.is_translating = true;
    }

    /// The name of the table that is shown.
    pub fn shown(&self) -> &str {
        &self.open
    }
}

/// Shows a row, or only its table if the name is empty.
pub fn show_row(workspace: &mut Workspace, table: &str, row: &str) {
    workspace.screen = Screen::Data;
    workspace.focus = Focus::Panels;
    let state = &mut workspace.view.tables;
    if state.open != table {
        state.columns.by = 0.0;
    }
    state.is_translating = false;
    (state.open, state.marked) = (table.to_owned(), row.to_owned());
    state.search.clear();
    state.must_show = !row.is_empty();
}

/// What was done with a row. There is never more than one of these per frame.
enum Done {
    Rename(String),
    Change(FieldInfo, Edit),
    Forget(String),
    Base(Option<String>),
    AddBelow,
    Duplicate,
    BuildOn,
    Move(isize),
    Remove,
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    ui.fill(area, ui.theme.panel);
    let header = area.cut_top(HEADER);
    let names = workspace.table_names();
    let mut codes = workspace.document.all().languages.iter().map(|language| &language.code);
    let is_changed = names.iter().any(|name| !workspace.is_table_saved(name))
        || codes.any(|code| !workspace.is_language_saved(code));
    let tab = Tab { icon: Some(Icon::Table), is_changed, ..Tab::new("Data") };
    ui.tabs(header, &[tab], 0);
    focus_on_click(workspace, ui, area, Focus::Panels);
    if !names.contains(&workspace.view.tables.open) {
        workspace.view.tables.open = names.first().cloned().unwrap_or_default();
    }
    let list = area.cut_left(LIST);
    ui.fill(area.cut_left(1.0), ui.theme.line);
    show_list(workspace, ui, list, &names);
    if workspace.view.tables.is_translating {
        return super::languages::show(workspace, ui, area.inset(12.0, 10.0));
    }
    if names.is_empty() {
        return show_first(workspace, ui, area);
    }
    let name = workspace.view.tables.open.clone();
    show_table(workspace, ui, area.inset(12.0, 10.0), &name);
}

fn show_first(workspace: &mut Workspace, ui: &mut Ui, area: Rect) {
    let mut area = area.inset(16.0, 14.0);
    area.width = area.width.min(620.0);
    let text = "A table holds many things of one kind, such as all weapons with their damage and \
                price, or the waves of a level. Each is a row that you fill here. Rules read it, \
                and objects can name it.";
    ui.paragraph(&mut area, text, Style::Body, ui.theme.muted);
    area.cut_top(10.0);
    let button = area.cut_top(30.0).cut_left(ui.button_width(Some(Icon::Plus), "New table"));
    if ui.button(button, Button::Main, Some(Icon::Plus), "New table") {
        ask_for_new(workspace);
    }
}

fn ask_for_new(workspace: &mut Workspace) {
    let new = NewFile::new(NewKind::Table, "src".to_owned());
    workspace.view.dialogs.open(Dialog::NewFile(new));
}

fn show_list(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect, names: &[String]) {
    let button = area.cut_bottom(42.0).inset(10.0, 6.0);
    if ui.button(button, Button::Raised, Some(Icon::Plus), "New table") {
        ask_for_new(workspace);
    }
    ui.scroll(Id::new("tables of data"), area, |ui, content| {
        let mut rest = content;
        rest.cut_top(6.0);
        show_translations(workspace, ui, rest.cut_top(ROW));
        rest.cut_top(6.0);
        for name in names {
            let line = rest.cut_top(ROW);
            let back = line.inset(6.0, 0.0);
            let tables = &workspace.view.tables;
            if tables.open == *name && !tables.is_translating {
                ui.round(back, ui.accent.opacity(0.2));
            } else if ui.hovers(line) {
                ui.round(back, ui.theme.raised);
            }
            let mut inside = back.inset(8.0, 0.0);
            let count = workspace.table(name).map_or(0, |table| table.rows.len()).to_string();
            let hint = inside.cut_right(ui.text_width(&count, Style::Small));
            ui.text(hint, &count, Style::Small, ui.theme.faint);
            inside.cut_right(6.0);
            if !workspace.is_table_saved(name) {
                let dot = inside.cut_right(9.0).middle(7.0, 7.0);
                ui.push(ui.shape(dot, ui.theme.warning).rounded(3.5));
            }
            ui.text(inside, &title(name), Style::Body, ui.theme.text);
            if ui.clicks(line) {
                show_row(workspace, name, "");
            }
        }
        rest.top - content.top
    });
}

/// The first line of the list, which is no table.
fn show_translations(workspace: &mut Workspace, ui: &mut Ui, line: Rect) {
    let back = line.inset(6.0, 0.0);
    if workspace.view.tables.is_translating {
        ui.round(back, ui.accent.opacity(0.2));
    } else if ui.hovers(line) {
        ui.round(back, ui.theme.raised);
    }
    let mut inside = back.inset(8.0, 0.0);
    ui.icon(inside.cut_left(16.0), Icon::Languages, 15.0, ui.theme.muted);
    inside.cut_left(7.0);
    ui.text(inside, "Translations", Style::Body, ui.theme.text);
    if ui.clicks(line) {
        super::show_text(workspace, "");
    }
}

fn show_table(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect, name: &str) {
    if let Some(problem) = workspace.damaged_files().tables.get(name).cloned() {
        let text = format!(
            "tables/{name}.table is damaged, so the table is empty: {problem}. Repair it with a \
             text editor, or delete it to start over."
        );
        return ui.paragraph(&mut area, &text, Style::Body, ui.theme.muted);
    }
    let Some(info) = workspace.table_info(name).cloned() else {
        let is_listed = workspace.own_code.iter().any(|own| own.tables.iter().any(|it| it == name));
        let text = if is_listed {
            "Its columns are shown as soon as the code is built."
        } else {
            "The code has no table with this name, so nothing reads these rows. Problems offers to \
             remove them."
        };
        return ui.paragraph(&mut area, text, Style::Body, ui.theme.muted);
    };
    let new = show_top(workspace, ui, &mut area, &info);
    if let Some(new) = new {
        ui.type_in(name_field(name, &new), &new);
        (workspace.view.tables.marked, workspace.view.tables.must_show) = (new, true);
    }
    show_grid(workspace, ui, area, &info);
}

fn name_field(table: &str, row: &str) -> Id {
    Id::new(("name of a row", table, row))
}

/// The buttons above a table, and what it is for. Returns the name of a new row.
fn show_top(
    workspace: &mut Workspace,
    ui: &mut Ui,
    area: &mut Rect,
    info: &ComponentInfo,
) -> Option<String> {
    let mut row = area.cut_top(28.0);
    let mut added = None;
    let button = row.cut_left(ui.button_width(Some(Icon::Plus), "Add row"));
    if ui.button(button, Button::Main, Some(Icon::Plus), "Add row") {
        // At the end, where the eye goes on, and not below what was used last.
        added = Some(workspace.add_row(&info.name, None, new_row(&info.name)));
    }
    row.cut_left(8.0);
    let more = Id::new("more about a table");
    let button = row.cut_right(28.0);
    if ui.icon_button(button, Icon::More, "More", ui.is_open(more)) {
        ui.open(more);
    }
    row.cut_right(6.0);
    let code = workspace.own_code.iter().find(|own| own.tables.contains(&info.name));
    if let Some(file) = code.map(|own| own.file.clone()) {
        let button = row.cut_right(ui.button_width(Some(Icon::Braces), "Columns"));
        ui.tip(button, "The code, where each field is a column of the table");
        if ui.button(button, Button::Plain, Some(Icon::Braces), "Columns") {
            workspace.show_code(&file, None);
        }
        row.cut_right(6.0);
    }
    let search = row.cut_left(row.width.min(200.0));
    let mut text = workspace.view.tables.search.clone();
    ui.live_field(Id::new("search in a table"), search, &mut text, "Find a row");
    workspace.view.tables.search = text;
    show_more(workspace, ui, more, button, info);
    area.cut_top(8.0);
    let doc = info.doc.split_whitespace().collect::<Vec<_>>().join(" ");
    if !doc.is_empty() {
        ui.paragraph(area, &doc, Style::Body, ui.theme.muted);
        area.cut_top(6.0);
    }
    added
}

/// What a new row of a table is called first, such as `weapon` in `weapons`.
fn new_row(table: &str) -> DataRow {
    let names = ComponentNames::of_existing(table).map(ComponentNames::for_rows);
    let one = names.map(|names| names.type_name).unwrap_or_default();
    let one = ComponentNames::of_existing(&one).map(|names| names.table.replace('_', " "));
    let name = one.ok().filter(|_| table.ends_with('s')).unwrap_or_else(|| "row".to_owned());
    DataRow { name, ..DataRow::default() }
}

fn show_more(workspace: &mut Workspace, ui: &mut Ui, menu: Id, button: Rect, info: &ComponentInfo) {
    let entry =
        |icon, text: &str| Entry { icon: Some(icon), text: text.into(), ..Entry::default() };
    let entries = [
        entry(Icon::Copy, "Copy all rows for a spreadsheet"),
        entry(Icon::Table, "Paste rows from a spreadsheet"),
    ];
    let known =
        || workspace.table(&info.name).cloned().unwrap_or_else(|| DataTable::new(&info.name));
    match ui.menu(menu, button, &entries) {
        Some(0) => {
            let table = known();
            ui.copy(&to_sheet(&table, info));
            workspace.say(format!("{} rows copied. Paste them into a sheet.", table.rows.len()));
        }
        Some(_) => match from_sheet(&ui.paste(), &known(), info) {
            Ok((table, count)) => {
                workspace.change_table("Paste rows", &info.name, None, |old| *old = table);
                workspace.say_with_undo(format!("{count} rows are new or different"));
            }
            Err(problem) => workspace.complain(problem),
        },
        None => {}
    }
}

/// A column with its width.
fn columns(ui: &mut Ui, info: &ComponentInfo) -> Vec<(FieldInfo, f32)> {
    let fields = info.fields.iter().filter(|field| field.kind != FieldKind::Hidden);
    let width = |field: &FieldInfo| match &field.kind {
        FieldKind::Switch => 60.0,
        FieldKind::Number | FieldKind::Whole | FieldKind::Angle => 84.0,
        FieldKind::Color => 104.0,
        FieldKind::Choice(_) => 124.0,
        FieldKind::Vector => 148.0,
        FieldKind::Text | FieldKind::Name | FieldKind::List(_) | FieldKind::Layers => 210.0,
        _ => 158.0,
    };
    let widths = fields.map(|field| {
        let name = ui.text_width(&title(&field.name), Style::Small) + 12.0;
        (field.clone(), f32::max(width(field), name) + BESIDE)
    });
    widths.collect()
}

fn show_grid(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect, info: &ComponentInfo) {
    let columns = columns(ui, info);
    let table = workspace.table(&info.name);
    let has_bases = table.is_some_and(|table| table.rows.iter().any(|row| row.base.is_some()));
    let base = if has_bases { 140.0 } else { 0.0 };
    let width = base + columns.iter().map(|(_, width)| width).sum::<f32>();
    let hidden = (NAMES + width - (area.width - SCROLL_BAR)).max(0.0);
    workspace.view.tables.columns.move_below(ui, &mut area, NAMES, width, hidden);
    let sideways = workspace.view.tables.columns.by;

    let mut header = area.cut_top(24.0);
    let names = header.cut_left(NAMES);
    ui.text(names.inset(30.0, 0.0), "Name", Style::Small, ui.theme.muted);
    ui.clipped(header, |ui| {
        let mut rest = Rect { left: header.left - sideways, width: f32::MAX, ..header };
        if has_bases {
            let title = rest.cut_left(base);
            ui.tip(title, "What a row does not say itself, it has from this one");
            ui.text(title.inset(7.0, 0.0), "Builds on", Style::Small, ui.theme.muted);
        }
        for (field, width) in &columns {
            let column = rest.cut_left(*width);
            ui.text(column.inset(7.0, 0.0), &title(&field.name), Style::Small, ui.theme.muted);
            ui.tip(column, &field.doc);
        }
    });
    ui.fill(area.cut_top(1.0), ui.theme.line);

    let shown = shown_rows(workspace, &info.name);
    let list = Id::new(("rows", &info.name));
    if std::mem::take(&mut workspace.view.tables.must_show)
        && let Some(place) = shown.iter().position(|(_, row)| *row == workspace.view.tables.marked)
    {
        ui.scroll_to(list, area.height, place as f32 * LINE, LINE);
    }
    let mut done = None;
    ui.scroll(list, area, |ui, content| {
        let height = shown.len() as f32 * LINE;
        let marked = shown.iter().position(|(_, row)| *row == workspace.view.tables.marked);
        // What is typed into the row that was used last must not get lost.
        let places = visible(area, content.top, shown.len());
        let marked = marked.filter(|place| !places.contains(place));
        for place in places.chain(marked) {
            let line = Rect { top: content.top + place as f32 * LINE, height: LINE, ..content };
            let line = Rect { width: area.width - SCROLL_BAR, ..line };
            let (number, name) = &shown[place];
            let about = Line { number: *number, name, base, sideways, columns: &columns };
            let answer = show_line(workspace, ui, line, &info.name, &about);
            done = answer.map(|answer| (name.clone(), answer)).or(done.take());
        }
        height
    });
    if let Some((row, done)) = done {
        answer(workspace, ui, &info.name, &row, done);
    }
}

/// The place in the table and the name of every row that fits the search.
fn shown_rows(workspace: &Workspace, table: &str) -> Vec<(usize, String)> {
    let search = workspace.view.tables.search.trim().to_lowercase();
    let rows = workspace.table(table).map_or(&[][..], |table| &table.rows);
    let rows = rows.iter().enumerate();
    let fits = |row: &DataRow| {
        let has_it = |text: &str| text.to_lowercase().contains(&search);
        has_it(&row.name) || row.fields.iter().any(|(_, value)| has_it(value))
    };
    let shown = rows.filter(|(_, row)| search.is_empty() || fits(row));
    shown.map(|(place, row)| (place, row.name.clone())).collect()
}

/// The rows that are inside of the area, so that the others cost nothing.
fn visible(area: Rect, top: f32, count: usize) -> Range<usize> {
    let first = ((area.top - top) / LINE).max(0.0) as usize;
    let last = ((area.bottom() - top) / LINE).ceil().max(0.0) as usize;
    first.min(count)..last.min(count)
}

impl Sideways {
    /// Moves the columns with the bar below them, or with the wheel while Shift is down.
    /// Those on the left stay. `hidden` is how much of the others does not fit.
    pub fn move_below(
        &mut self,
        ui: &mut Ui,
        area: &mut Rect,
        fixed: f32,
        width: f32,
        hidden: f32,
    ) {
        if hidden > 0.0 {
            let mut bar = area.cut_bottom(HANDLE);
            bar.cut_left(fixed);
            let part = (bar.width / width).min(1.0);
            let length = (bar.width * part).max(30.0);
            let id = Id::new("columns of a table");
            let place = self.by / hidden * (bar.width - length);
            let handle = Rect { left: bar.left + place, width: length, ..bar };
            if ui.clicks(handle) {
                self.grabbed = self.by;
            }
            if ui.drags(id, handle) {
                let part = ui.drag_distance()[0] / (bar.width - length).max(1.0);
                self.by = self.grabbed + part * hidden;
            }
            let glow = ui.fade(id, ui.hovers(handle) || ui.is_dragging(id));
            let color = ui.theme.raised_hover.opacity(0.35 + 0.65 * glow);
            ui.push(ui.shape(handle.inset(1.0, 2.0), color).rounded(2.5));
        }
        if ui.input.shift && ui.hovers(*area) {
            self.by -= std::mem::take(&mut ui.input.scrolled) * 60.0;
        }
        self.by = self.by.clamp(0.0, hidden).round();
    }
}

/// What a line of the grid is about.
struct Line<'a> {
    number: usize,
    name: &'a str,
    /// How wide the column with what it builds on is.
    base: f32,
    sideways: f32,
    columns: &'a [(FieldInfo, f32)],
}

fn show_line(
    workspace: &mut Workspace,
    ui: &mut Ui,
    line: Rect,
    table: &str,
    about: &Line,
) -> Option<Done> {
    let hovered = ui.hovers(line);
    if workspace.view.tables.marked == about.name {
        ui.round(line, ui.accent.opacity(0.1));
    } else if hovered {
        ui.round(line, ui.theme.raised.opacity(0.45));
    }
    if ui.clicks(line) {
        about.name.clone_into(&mut workspace.view.tables.marked);
    }
    let mut rest = line;
    let mut done = show_name(workspace, ui, rest.cut_left(NAMES), table, about, hovered);
    ui.clipped(rest, |ui| {
        let clip = rest;
        let mut rest = Rect { left: rest.left - about.sideways, width: f32::MAX, ..rest };
        if about.base > 0.0 {
            let cell = rest.cut_left(about.base).inset(3.0, 2.5);
            done = show_base(workspace, ui, cell, table, about).or(done.take());
        }
        for (field, width) in about.columns {
            let cell = rest.cut_left(*width);
            if cell.right() > clip.left && cell.left < clip.right() {
                done = show_cell(workspace, ui, cell, table, about, field).or(done.take());
            }
        }
    });
    done
}

fn show_name(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut area: Rect,
    table: &str,
    about: &Line,
    hovered: bool,
) -> Option<Done> {
    let name = about.name;
    let number = area.cut_left(28.0);
    ui.text_at(number, &(about.number + 1).to_string(), Style::Small, ui.theme.faint, 0.5);
    let menu = Id::new(("menu of a row", table, name));
    let button = area.cut_right(24.0).middle(22.0, 22.0);
    let is_shown = hovered || ui.is_open(menu);
    let is_wanted = is_shown && ui.icon_button(button, Icon::More, "", ui.is_open(menu));
    if is_wanted || hovered && ui.input.right_clicked {
        name.clone_into(&mut workspace.view.tables.marked);
        ui.open(menu);
    }
    let field = name_field(table, name);
    let renamed = ui.text_field(field, area.inset(2.0, 2.5), name, "Name").map(Done::Rename);
    let count = workspace.table(table).map_or(0, |table| table.rows.len());
    let entry =
        |icon, text: &str| Entry { icon: Some(icon), text: text.into(), ..Entry::default() };
    let entries = [
        entry(Icon::Plus, "Add a row below"),
        entry(Icon::Copy, "Duplicate"),
        entry(Icon::Layers, "Add one that builds on it"),
        Entry { separate: true, disabled: about.number == 0, ..entry(Icon::ChevronUp, "Move up") },
        Entry { disabled: about.number + 1 >= count, ..entry(Icon::ChevronDown, "Move down") },
        Entry { separate: true, ..entry(Icon::Trash, "Remove") },
    ];
    let chosen = ui.menu(menu, button, &entries).map(|chosen| match chosen {
        0 => Done::AddBelow,
        1 => Done::Duplicate,
        2 => Done::BuildOn,
        3 => Done::Move(-1),
        4 => Done::Move(1),
        _ => Done::Remove,
    });
    chosen.or(renamed)
}

/// The row that another one has everything from that it does not say itself.
fn show_base(
    workspace: &mut Workspace,
    ui: &mut Ui,
    cell: Rect,
    table: &str,
    &Line { number, name, .. }: &Line,
) -> Option<Done> {
    let rows = workspace.table(table)?;
    let base = rows.rows.get(number)?.base.clone().unwrap_or_default();
    let id = Id::new(("base of a row", table, name));
    super::inspector::drop_down(
        ui,
        id,
        cell,
        if base.is_empty() { "Nothing" } else { &base },
        None,
    );
    if !ui.is_open(id) {
        return None;
    }
    // None that builds on this one, which would lead in a circle.
    let others = rows.rows.iter().filter(|row| !rows.builds_on(&row.name, name));
    let names = std::iter::once("").chain(others.map(|row| row.name.as_str()));
    let names: Vec<String> = names.map(str::to_owned).collect();
    let entry = |name: &String| Entry {
        icon: (*name == base).then_some(Icon::Check),
        text: if name.is_empty() { "Nothing".to_owned() } else { name.clone() },
        ..Entry::default()
    };
    let entries: Vec<Entry> = names.iter().map(entry).collect();
    let chosen = names[ui.menu(id, cell, &entries)?].clone();
    Some(Done::Base(Some(chosen).filter(|name| !name.is_empty())))
}

fn show_cell(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut cell: Rect,
    table: &str,
    &Line { number, name, .. }: &Line,
    field: &FieldInfo,
) -> Option<Done> {
    let rows = workspace.table(table)?;
    let row = rows.rows.get(number)?;
    let is_own = row.field(&field.name).is_some();
    let base = row.base.clone().filter(|_| rows.inherited(row, &field.name).is_some());
    let value = value_of(rows, row, field).to_owned();
    let hovered = ui.hovers(cell);
    let beside = cell.cut_right(BESIDE);
    if is_own && hovered {
        let tip = match base {
            Some(base) => format!("Use the value of {base}"),
            None => "Use the default".to_owned(),
        };
        if ui.icon_button(beside.middle(18.0, 18.0), Icon::Undo, &tip, false) {
            return Some(Done::Forget(field.name.clone()));
        }
    } else if is_own {
        // The value is its own, and not one that others have as well.
        ui.push(ui.shape(beside.middle(4.0, 4.0), ui.accent.opacity(0.8)).rounded(2.0));
    }
    let id = Id::new(("cell", table, name, &field.name));
    // A slider would run through the number in a cell this narrow.
    let shown = FieldInfo { range: None, ..field.clone() };
    let edit = value_field(workspace, ui, id, cell.inset(3.0, 2.5), &shown, Some(&value))?;
    Some(Done::Change(field.clone(), edit))
}

fn answer(workspace: &mut Workspace, ui: &mut Ui, table: &str, row: &str, done: Done) {
    let known = workspace.table(table).cloned().unwrap_or_default();
    let Some(old) = known.row(row).cloned() else { return };
    let mut added = None;
    match done {
        Done::Rename(new) => {
            let is_marked = workspace.view.tables.marked == row;
            let renamed = workspace.rename_row(table, row, &new);
            if workspace.check_done(renamed).is_some() && is_marked {
                new.trim().clone_into(&mut workspace.view.tables.marked);
            }
        }
        Done::Change(field, edit) => {
            let value = edit.apply(value_of(&known, &old, &field), &field, step(ui, &field));
            let Some(value) = check(&field.kind, &value) else {
                let name = title(&field.name);
                return workspace.complain(format!("\u{201c}{value}\u{201d} does not fit {name}."));
            };
            let gesture = edit.is_a_drag().then_some(workspace.view.gesture);
            workspace.set_cell(table, row, &field.name, Some(value), gesture);
        }
        Done::Forget(field) => workspace.set_cell(table, row, &field, None, None),
        Done::Base(base) => workspace.set_base(table, row, base),
        Done::AddBelow => added = Some(new_row(table)),
        Done::Duplicate => added = Some(old),
        Done::BuildOn => {
            added = Some(DataRow { base: Some(row.to_owned()), ..new_row(table) });
        }
        Done::Move(by) => workspace.move_row(table, row, by),
        Done::Remove => {
            workspace.remove_row(table, row);
            workspace.say_with_undo(format!("{row} is removed"));
        }
    }
    if let Some(new) = added {
        let name = workspace.add_row(table, Some(row), new);
        ui.type_in(name_field(table, &name), &name);
        (workspace.view.tables.marked, workspace.view.tables.must_show) = (name, true);
    }
}
