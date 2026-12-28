//! What the game says, with a column for every other language. It is a part of the page Data.

use lindworm_ui::{Button, Entry, Icon, Id, Key, ROW, Rect, Style, Ui};
use lindworm_world::{Language, is_language_code};

use super::search::go_to;
use super::tables::{BESIDE, SCROLL_BAR, Sideways};
use crate::languages::{Said, State, open_texts, state, to_sheet};
use crate::workspace::{Focus, Screen, Workspace};

/// The least room for the column of a language, and for the one with the texts.
const COLUMN: f32 = 230.0;
/// From one line of a text to the next.
const STEP: f32 = 18.0;
/// The room between two rows.
const GAP: f32 = 5.0;

#[derive(Default)]
pub struct LanguagesState {
    search: String,
    /// Only what is missing or has to be checked.
    only_open: bool,
    /// The text that was used last.
    marked: String,
    must_show: bool,
    /// The code of a language and the text that is translated next.
    next: Option<[String; 2]>,
    columns: Sideways,
    listed: Listed,
    /// What is typed into the list of languages.
    typed: String,
}

/// The texts of the game, which are only collected again when something changed.
#[derive(Default)]
struct Listed {
    version: Option<[u64; 3]>,
    texts: Vec<Said>,
    /// The width of the columns for which the heights are.
    width: f32,
    heights: Vec<f32>,
}

/// Shows a text and its translations, or only the page if it is empty.
pub fn show_text(workspace: &mut Workspace, text: &str) {
    workspace.screen = Screen::Data;
    workspace.focus = Focus::Panels;
    workspace.view.tables.show_languages();
    if !text.is_empty() {
        let state = &mut workspace.view.languages;
        text.clone_into(&mut state.marked);
        state.search.clear();
        (state.only_open, state.must_show) = (false, true);
    }
}

/// What was done on the page. There is never more than one of these per frame.
enum Done {
    Say {
        code: String,
        text: String,
        words: String,
    },
    Accept {
        code: String,
        text: String,
    },
    /// A text that nothing says any more, and the one that gets its translations.
    Give {
        old: String,
        new: String,
    },
    Forget(Vec<String>),
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    show_top(workspace, ui, &mut area);
    if workspace.document.all().languages.is_empty() {
        area.cut_top(4.0);
        let text = "Players can read your game in several languages. You go on writing in your \
                    own, in the scenes, tables and code. Add another language, and all of these \
                    texts are listed here with a field for the translation.";
        area.width = area.width.min(620.0);
        return ui.paragraph(&mut area, text, Style::Body, ui.theme.muted);
    }
    if workspace.components().is_empty() {
        let text = "The texts are listed as soon as the game was built.";
        return ui.paragraph(&mut area, text, Style::Body, ui.theme.muted);
    }
    // Taken out while the page is drawn, which changes other things of the workspace.
    let mut listed = std::mem::take(&mut workspace.view.languages.listed);
    let version = Some(workspace.texts_version());
    if listed.version != version {
        listed = Listed { version, texts: workspace.texts(), ..Listed::default() };
    }
    let done = show_grid(workspace, ui, area, &mut listed);
    workspace.view.languages.listed = listed;
    match done {
        Some(Done::Say { code, text, words }) => workspace.translate(&code, &text, &words),
        Some(Done::Accept { code, text }) => workspace.accept_words(&code, &text),
        Some(Done::Give { old, new }) => workspace.give_words_to(&old, &new),
        Some(Done::Forget(texts)) => {
            workspace.forget_texts(&texts);
            workspace.say_with_undo("What the game does not say any more is removed");
        }
        None => {}
    }
}

/// The buttons above the texts.
fn show_top(workspace: &mut Workspace, ui: &mut Ui, area: &mut Rect) {
    let mut row = area.cut_top(28.0);
    area.cut_top(8.0);
    let button = row.cut_left(ui.button_width(Some(Icon::Plus), "Add language"));
    let menu = Id::new("add a language");
    if ui.button(button, Button::Main, Some(Icon::Plus), "Add language") {
        workspace.view.languages.typed.clear();
        ui.open(menu);
        ui.type_in(menu.with("search"), "");
    }
    let known: Vec<String> = workspace.document.all().languages().map(str::to_owned).collect();
    let mut typed = std::mem::take(&mut workspace.view.languages.typed);
    let chosen =
        choose_language(ui, menu, button, &mut typed, |code| !known.iter().any(|it| it == code));
    workspace.view.languages.typed = typed;
    if let Some(code) = chosen {
        workspace.add_language(&code);
    }
    if known.len() < 2 {
        return;
    }
    let more = Id::new("more about translations");
    let button = row.cut_right(28.0);
    if ui.icon_button(button, Icon::More, "More", ui.is_open(more)) {
        ui.open(more);
    }
    row.cut_right(6.0);
    show_more(workspace, ui, more, button);
    show_preview(workspace, ui, &mut row);
    row.cut_left(8.0);
    let only_open = workspace.view.languages.only_open;
    let name = "Only what is open";
    let toggle = row.cut_left(ui.button_width(None, name));
    ui.tip(toggle, "Texts without a translation, and those that were changed since");
    let look = if only_open { Button::Main } else { Button::Raised };
    if ui.button(toggle, look, None, name) {
        workspace.view.languages.only_open = !only_open;
    }
    row.cut_left(8.0);
    let search = row.cut_left(row.width.min(200.0));
    let mut text = workspace.view.languages.search.clone();
    ui.live_field(Id::new("search in translations"), search, &mut text, "Find a text");
    workspace.view.languages.search = text;
}

/// In which language the scene and new runs are shown.
fn show_preview(workspace: &mut Workspace, ui: &mut Ui, row: &mut Rect) {
    let now = workspace.shown_language().to_owned();
    let text = format!("Show {}", Language::name(&now));
    let button = row.cut_right(ui.button_width(Some(Icon::Eye), &text));
    row.cut_right(6.0);
    ui.tip(button, "The language of the scene view, and of games that you start here");
    let menu = Id::new("language of the scene");
    if ui.button(button, Button::Plain, Some(Icon::Eye), &text) {
        ui.open(menu);
    }
    if let Some(code) = language_menu(workspace, ui, menu, button) {
        workspace.show_language(&code);
    }
}

/// A menu with all languages of the game. Returns the code of the one that was chosen.
pub fn language_menu(workspace: &Workspace, ui: &mut Ui, menu: Id, anchor: Rect) -> Option<String> {
    let codes: Vec<&str> = workspace.document.all().languages().collect();
    let entry = |code: &&str| Entry {
        icon: (*code == workspace.shown_language()).then_some(Icon::Check),
        text: Language::name(code).to_owned(),
        hint: (*code).to_owned(),
        ..Entry::default()
    };
    let entries: Vec<Entry> = codes.iter().map(entry).collect();
    ui.menu(menu, anchor, &entries).map(|chosen| codes[chosen].to_owned())
}

fn show_more(workspace: &mut Workspace, ui: &mut Ui, menu: Id, button: Rect) {
    let entry =
        |icon, text: &str| Entry { icon: Some(icon), text: text.into(), ..Entry::default() };
    let entries = [
        entry(Icon::Copy, "Copy everything for a spreadsheet"),
        entry(Icon::Languages, "Paste translations from a spreadsheet"),
    ];
    match ui.menu(menu, button, &entries) {
        Some(0) => {
            let texts = workspace.texts();
            ui.copy(&to_sheet(&texts, workspace.document.all()));
            let count = texts.iter().filter(|said| !said.is_lost).count();
            workspace.say(format!("{count} texts copied. Paste them into a sheet."));
        }
        Some(_) => match workspace.paste_words(&ui.paste()) {
            Ok(count) => workspace.say_with_undo(format!("{count} translations are new")),
            Err(problem) => workspace.complain(problem),
        },
        None => {}
    }
}

/// A list of all known languages below a button, with a field to search them. Any other code
/// can be typed there. Returns the code of the one that was chosen.
pub fn choose_language(
    ui: &mut Ui,
    menu: Id,
    anchor: Rect,
    typed: &mut String,
    is_free: impl Fn(&str) -> bool,
) -> Option<String> {
    let chosen = ui.menu_area(menu, anchor, [260.0, 330.0], |ui, area| {
        let mut area = area.inset(6.0, 6.0);
        ui.live_field(menu.with("search"), area.cut_top(30.0), typed, "Find a language");
        area.cut_top(5.0);
        let wanted = typed.trim().to_lowercase();
        let fits = |code: &&str| {
            let names = [Language::name(code), Language::english_name(code)];
            let is_named = names.iter().any(|name| name.to_lowercase().contains(&wanted));
            code.starts_with(&wanted) || is_named
        };
        let mut codes: Vec<&str> = Language::known().filter(fits).collect();
        let own = typed.trim();
        if is_language_code(own) && codes.is_empty() {
            codes.push(own);
        }
        codes.retain(|code| is_free(code));
        let mut chosen = None;
        ui.scroll(menu.with("list"), area, |ui, content| {
            let mut rest = content;
            for code in &codes {
                let text = Language::name(code).to_owned();
                let hint = format!("{}  {code}", Language::english_name(code));
                if ui.entry(rest.cut_top(ROW), &Entry { text, hint, ..Entry::default() }, false) {
                    chosen = Some((*code).to_owned());
                }
            }
            rest.top - content.top
        });
        let enter = ui.input.key(Key::Enter);
        chosen.or_else(|| codes.first().filter(|_| enter).map(|code| (*code).to_owned()))
    });
    let chosen = chosen??;
    ui.close();
    ui.finish_typing();
    Some(chosen)
}

/// The columns, and how far they are moved.
struct Columns {
    width: f32,
    sideways: f32,
}

fn show_grid(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut area: Rect,
    listed: &mut Listed,
) -> Option<Done> {
    let count = workspace.document.all().languages.len() as f32;
    let width = ((area.width - SCROLL_BAR) / (count + 1.0)).max(COLUMN).floor();
    let hidden = (width * (count + 1.0) - (area.width - SCROLL_BAR)).max(0.0);
    let state = &mut workspace.view.languages;
    state.columns.move_below(ui, &mut area, width, width * count, hidden);
    let columns = Columns { width, sideways: state.columns.by };

    let header = area.cut_top(24.0);
    show_header(workspace, ui, header, &columns, &listed.texts);
    ui.fill(area.cut_top(1.0), ui.theme.line);
    if listed.width != width || listed.heights.len() != listed.texts.len() {
        let height = |said: &Said| row_height(workspace, ui, &said.text, width);
        listed.heights = listed.texts.iter().map(height).collect();
        listed.width = width;
    }
    let shown = shown_texts(workspace, &listed.texts);
    // What is typed can need more lines.
    let marked =
        shown.iter().copied().find(|at| listed.texts[*at].text == workspace.view.languages.marked);
    if let Some(at) = marked {
        listed.heights[at] = row_height(workspace, ui, &listed.texts[at].text, width);
    }
    let mut tops = vec![0.0];
    for at in &shown {
        tops.push(tops[tops.len() - 1] + listed.heights[*at]);
    }
    let list = Id::new("translations");
    let place = marked.and_then(|marked| shown.iter().position(|at| *at == marked));
    if std::mem::take(&mut workspace.view.languages.must_show)
        && let Some(place) = place
    {
        ui.scroll_to(list, area.height, tops[place], tops[place + 1] - tops[place]);
    }
    let lost: Vec<String> =
        listed.texts.iter().filter(|said| said.is_lost).map(|said| said.text.clone()).collect();
    let mut done = None;
    ui.scroll(list, area, |ui, content| {
        let above = tops.partition_point(|top| content.top + top < area.top).saturating_sub(1);
        let below = tops.partition_point(|top| content.top + top < area.bottom());
        let places = above.min(shown.len())..below.min(shown.len());
        // What is typed into the row that was used last must not get lost.
        let marked = place.filter(|place| !places.contains(place));
        for place in places.chain(marked) {
            let top = content.top + tops[place];
            let line =
                Rect::new(area.left, top, area.width - SCROLL_BAR, tops[place + 1] - tops[place]);
            let said = &listed.texts[shown[place]];
            let next = shown.get(place + 1).map(|next| listed.texts[*next].text.as_str());
            let about = Line { said, next, columns: &columns };
            done = show_line(workspace, ui, line, &about, &listed.texts).or(done.take());
        }
        let mut height = tops[shown.len()];
        if !lost.is_empty() {
            let button = Rect::new(area.left, content.top + height + 8.0, 0.0, 28.0);
            let text = format!("Remove {} that the game does not say any more", lost.len());
            let button = Rect { width: ui.button_width(Some(Icon::Trash), &text), ..button };
            if ui.button(button, Button::Raised, Some(Icon::Trash), &text) {
                done = Some(Done::Forget(lost.clone()));
            }
            height += 44.0;
        }
        height
    });
    // Only now, or the same press of Enter would go through all of them.
    if let Some([code, text]) = workspace.view.languages.next.take() {
        let language = workspace.document.all().language(&code);
        let words = language.and_then(|language| language.texts.get(&text));
        ui.type_in(cell_id(&code, &text), words.map_or("", |translated| &translated.words));
        let state = &mut workspace.view.languages;
        (state.marked, state.must_show) = (text, true);
    }
    done
}

fn row_height(workspace: &Workspace, ui: &mut Ui, text: &str, width: f32) -> f32 {
    let lines = ui.wrap(text, Style::Body, width - BESIDE - 16.0).len().max(1);
    let mut height = ROW + (lines - 1) as f32 * STEP;
    for language in &workspace.document.all().languages {
        let words = language.texts.get(text).map_or("", |translated| &translated.words);
        let cell = cell_id(&language.code, text);
        height = height.max(ui.lines_height(cell, width - BESIDE - 6.0, words));
    }
    height + GAP
}

fn cell_id(code: &str, text: &str) -> Id {
    Id::new(("words of a text", code, text))
}

/// The places in the list of the texts that fit the search. What nothing says any more comes
/// last anyway.
fn shown_texts(workspace: &Workspace, texts: &[Said]) -> Vec<usize> {
    let LanguagesState { search, only_open, marked, .. } = &workspace.view.languages;
    let search = search.trim().to_lowercase();
    let languages = &workspace.document.all().languages;
    let fits = |said: &Said| {
        let has_it = |text: &str| text.to_lowercase().contains(&search);
        let words = languages.iter().filter_map(|language| language.texts.get(&said.text));
        has_it(&said.text) || words.into_iter().any(|translated| has_it(&translated.words))
    };
    // The one that was just translated stays, so that nothing jumps away under the mouse.
    let is_open = |said: &Said| {
        said.text == *marked
            || languages.iter().any(|language| state(language, &said.text) != State::Done)
    };
    let shown = texts.iter().enumerate().filter(|(_, said)| {
        (search.is_empty() || fits(said)) && (!only_open || said.is_lost || is_open(said))
    });
    shown.map(|(place, _)| place).collect()
}

fn show_header(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut header: Rect,
    columns: &Columns,
    texts: &[Said],
) {
    let own = header.cut_left(columns.width).inset(8.0, 0.0);
    let name = Language::name(&workspace.document.all().game.language).to_owned();
    ui.text(own, &name, Style::Small, ui.theme.muted);
    ui.tip(own, "What the scenes, tables and code say. It is changed there");
    let languages = workspace.document.all().languages.clone();
    let mut removed = None;
    ui.clipped(header, |ui| {
        let mut rest = Rect { left: header.left - columns.sideways, width: f32::MAX, ..header };
        for language in &languages {
            let mut column = rest.cut_left(columns.width).inset(8.0, 0.0);
            let menu = Id::new(("menu of a language", &language.code));
            let button = column.cut_right(22.0).middle(20.0, 20.0);
            if ui.icon_button(button, Icon::More, "", ui.is_open(menu)) {
                ui.open(menu);
            }
            let name = Language::name(&language.code);
            let is_saved = workspace.is_language_saved(&language.code);
            let color = if is_saved { ui.theme.muted } else { ui.theme.warning };
            let width = ui.text_width(name, Style::Small);
            let tip =
                format!("Forms after a number: {}", Language::forms(&language.code).join(", "));
            ui.tip(column, &tip);
            ui.text(column.cut_left(width + 8.0), name, Style::Small, color);
            ui.text(column, &open_in_words(language, texts), Style::Small, ui.theme.faint);
            let text = format!("Remove {name}");
            let remove = Entry { icon: Some(Icon::Trash), text, ..Entry::default() };
            if ui.menu(menu, button, &[remove]).is_some() {
                removed = Some(language.code.clone());
            }
        }
    });
    if let Some(code) = removed {
        workspace.remove_language(&code);
        workspace.say_with_undo(format!("{} is removed", Language::name(&code)));
    }
}

fn open_in_words(language: &Language, texts: &[Said]) -> String {
    match open_texts(language, texts) {
        [0, 0] => "complete".to_owned(),
        [missing, 0] => format!("{missing} missing"),
        [0, check] => format!("{check} to check"),
        [missing, check] => format!("{missing} missing, {check} to check"),
    }
}

/// What a line of the grid is about.
struct Line<'a> {
    said: &'a Said,
    /// The text in the line below.
    next: Option<&'a str>,
    columns: &'a Columns,
}

fn show_line(
    workspace: &mut Workspace,
    ui: &mut Ui,
    line: Rect,
    &Line { said, next, columns }: &Line,
    texts: &[Said],
) -> Option<Done> {
    let hovered = ui.hovers(line);
    if workspace.view.languages.marked == said.text {
        ui.round(line, ui.accent.opacity(0.1));
    } else if hovered {
        ui.round(line, ui.theme.raised.opacity(0.45));
    }
    if ui.clicks(line) {
        said.text.clone_into(&mut workspace.view.languages.marked);
    }
    let mut rest = line;
    let own = rest.cut_left(columns.width);
    let mut done = show_source(workspace, ui, own, said, texts, hovered);
    let languages = workspace.document.all().languages.clone();
    ui.clipped(rest, |ui| {
        let clip = rest;
        let mut rest = Rect { left: rest.left - columns.sideways, width: f32::MAX, ..rest };
        for language in &languages {
            let cell = rest.cut_left(columns.width);
            if cell.right() > clip.left && cell.left < clip.right() {
                let id = cell_id(&language.code, &said.text);
                let goes_on = ui.is_typing_in(id) && ui.input.key(Key::Enter) && !ui.input.shift;
                done = show_cell(ui, cell, language, &said.text).or(done.take());
                if let Some(next) = next.filter(|_| goes_on) {
                    let next = [language.code.clone(), next.to_owned()];
                    workspace.view.languages.next = Some(next);
                }
            }
        }
    });
    done
}

/// What the game says in its own language, with a button that leads to it.
fn show_source(
    workspace: &mut Workspace,
    ui: &mut Ui,
    mut area: Rect,
    said: &Said,
    texts: &[Said],
    hovered: bool,
) -> Option<Done> {
    let beside = Rect { height: ROW, ..area.cut_right(BESIDE) }.middle(20.0, 20.0);
    let color = if said.is_lost { ui.theme.faint } else { ui.theme.text };
    let mut rows = area.inset(8.0, GAP / 2.0);
    let mut row = rows.cut_top(ROW);
    for text in ui.wrap(&said.text, Style::Body, area.width - 16.0) {
        ui.text(row, &text, Style::Body, color);
        row = Rect { top: row.top + STEP, ..row };
    }
    if said.is_lost {
        ui.tip(area, "Nothing in the scenes, tables or code says this any more");
        return show_ways_out(ui, beside, said, texts);
    }
    if let Some(place) = said.places.first() {
        let more = said.places.len() - 1;
        let tip = if more == 0 {
            "Show it".to_owned()
        } else {
            format!("Show it, there are {more} more")
        };
        if hovered && ui.icon_button(beside, Icon::Target, &tip, false) {
            go_to(workspace, place);
        }
    }
    None
}

/// What to do with the translations of a text that is gone.
fn show_ways_out(ui: &mut Ui, button: Rect, said: &Said, texts: &[Said]) -> Option<Done> {
    let menu = Id::new(("lost text", &said.text));
    if ui.icon_button(button, Icon::More, "", ui.is_open(menu)) {
        ui.open(menu);
    }
    if !ui.is_open(menu) {
        return None;
    }
    let others: Vec<&Said> = texts.iter().filter(|said| !said.is_lost).collect();
    let remove = Entry { icon: Some(Icon::Trash), text: "Remove".to_owned(), ..Entry::default() };
    let give = others.iter().zip(0..).map(|(other, place)| Entry {
        text: format!("Use it for \u{201c}{}\u{201d}", first_words(&other.text)),
        separate: place == 0,
        ..Entry::default()
    });
    let entries: Vec<Entry> = [remove].into_iter().chain(give).collect();
    let chosen = ui.menu(menu, button, &entries)?;
    Some(match chosen.checked_sub(1) {
        None => Done::Forget(vec![said.text.clone()]),
        Some(place) => Done::Give { old: said.text.clone(), new: others[place].text.clone() },
    })
}

/// Enough of a text to know it again.
fn first_words(text: &str) -> String {
    const MOST: usize = 40;
    let line = text.lines().next().unwrap_or_default();
    let mut short: String = line.chars().take(MOST).collect();
    if short.len() < text.len() {
        short.push('\u{2026}');
    }
    short
}

fn show_cell(ui: &mut Ui, mut cell: Rect, language: &Language, text: &str) -> Option<Done> {
    let translated = language.texts.get(text);
    let (code, text) = (language.code.clone(), text.to_owned());
    let beside = Rect { height: ROW, ..cell.cut_right(BESIDE) };
    match state(language, &text) {
        State::Check => {
            let tip = "The text was changed since. Click if this still fits";
            ui.push(
                ui.shape(beside.middle(18.0, 18.0), ui.theme.warning.opacity(0.3)).rounded(4.0),
            );
            if ui.icon_button(beside.middle(18.0, 18.0), Icon::Check, tip, false) {
                return Some(Done::Accept { code, text });
            }
        }
        State::Missing => {
            let dot = ui.shape(beside.middle(5.0, 5.0), ui.theme.warning.opacity(0.8));
            ui.push(dot.rounded(2.5));
        }
        State::Done => {}
    }
    let words = translated.map_or("", |translated| &translated.words);
    let field = cell.inset(3.0, GAP / 2.0);
    let words = ui.lines_field(cell_id(&code, &text), field, words, "")?;
    Some(Done::Say { code, text, words })
}
