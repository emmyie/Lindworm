use lindworm_ui::{Button, Entry, Icon, Id, ROW, Rect, Style, Tab, Ui};

use super::toast::is_toast;
use super::{
    HEADER, drawing, find, focus_on_click, has_controls, pick, runs, show_file, speed, timeline,
};
use crate::actions::Action;
use crate::assets::Asset;
use crate::findings::{Finding, Goal, Repair};
use crate::run::Phase;
use crate::stage::decimal;
use crate::workspace::{Focus, Screen, Tool, Workspace};

const OUTPUT_LINE: f32 = 18.0;
/// The height of a line below the first one of a problem.
const DETAIL_LINE: f32 = 17.0;

#[derive(Clone, Copy, PartialEq)]
pub enum BottomTab {
    Problems,
    Output,
    /// What the rules wrote, with the tick.
    Log,
    Timeline,
    /// How long the rules took.
    Speed,
    /// What was found in all code.
    Find,
    Runs,
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) {
    ui.fill(area, ui.theme.panel);
    let findings = workspace.findings();
    let count = findings.len();
    let tabs = [
        Tab { icon: Some(Icon::Warning), count, ..Tab::new("Problems") },
        Tab { icon: Some(Icon::Terminal), ..Tab::new("Output") },
        Tab { icon: Some(Icon::Text), ..Tab::new("Log") },
        Tab { icon: Some(Icon::Clock), ..Tab::new("Timeline") },
        Tab { icon: Some(Icon::Gauge), ..Tab::new("Speed") },
        Tab { icon: Some(Icon::Rewind), ..Tab::new("Runs") },
        Tab { icon: Some(Icon::Search), ..Tab::new("Find") },
    ];
    let all = [
        BottomTab::Problems,
        BottomTab::Output,
        BottomTab::Log,
        BottomTab::Timeline,
        BottomTab::Speed,
        BottomTab::Runs,
        BottomTab::Find,
    ];
    let current = all.iter().position(|tab| *tab == workspace.view.bottom_tab).unwrap_or(0);
    let (rest, clicked) = ui.tabs(area.cut_top(HEADER), &tabs, current);
    if let Some(clicked) = clicked {
        workspace.view.bottom_tab = all[clicked];
    }
    if area.height < 10.0 {
        return;
    }
    focus_on_click(workspace, ui, area, Focus::Panels);
    match workspace.view.bottom_tab {
        BottomTab::Problems => show_problems(workspace, ui, area, &findings),
        BottomTab::Output => show_output(workspace, ui, rest, area),
        BottomTab::Log => show_log(workspace, ui, rest, area),
        BottomTab::Timeline => timeline::show(workspace, ui, rest, area),
        BottomTab::Speed => speed::show(workspace, ui, rest, area),
        BottomTab::Runs => runs::show(workspace, ui, area),
        BottomTab::Find => find::show_everywhere(workspace, ui, rest, area),
    }
}

pub fn show_empty(ui: &mut Ui, area: Rect, text: &str) {
    ui.text(Rect { height: 34.0, ..area }.inset(16.0, 0.0), text, Style::Body, ui.theme.faint);
}

fn show_problems(workspace: &mut Workspace, ui: &mut Ui, area: Rect, findings: &[Finding]) {
    if findings.is_empty() {
        return show_empty(ui, area, "No problems.");
    }
    let mut repair = None;
    ui.scroll(Id::new("problems"), area, |ui, content| {
        let mut rest = content;
        rest.cut_top(5.0);
        for finding in findings {
            repair = show_finding(workspace, ui, &mut rest, finding).or(repair.take());
            rest.cut_top(3.0);
        }
        rest.top - content.top + 6.0
    });
    if let Some(repair) = repair {
        workspace.repair(&repair);
    }
}

/// Returns the repair if its button was clicked.
fn show_finding(
    workspace: &mut Workspace,
    ui: &mut Ui,
    rest: &mut Rect,
    finding: &Finding,
) -> Option<Repair> {
    let row = rest.cut_top(ROW).inset(6.0, 0.0);
    let is_open = workspace.view.full_problem.as_ref() == Some(&finding.full);
    let details = if is_open { &[][..] } else { &finding.details };
    let width = rest.width - 60.0;
    let details: Vec<String> =
        details.iter().flat_map(|detail| ui.wrap(detail, Style::Small, width)).collect();
    // The lines below belong to the problem, and are as good to click as the first.
    let whole = Rect { height: row.height + details.len() as f32 * DETAIL_LINE, ..row };
    let is_link = finding.goal != Goal::Nowhere;
    if ui.hovers(whole) && is_link {
        ui.round(whole, ui.theme.raised);
    }
    let mut inside = row.inset(8.0, 0.0);
    let (icon, color) = if finding.is_error {
        (Icon::Error, ui.theme.bad)
    } else {
        (Icon::Warning, ui.theme.warning)
    };
    ui.icon(inside.cut_left(16.0), icon, 15.0, color);
    inside.cut_left(8.0);

    let mut buttons = Rect::default();
    let mut repair = None;
    if let Some((text, action)) = &finding.repair {
        let width = ui.text_width(text, Style::Body) + 18.0;
        buttons = inside.cut_right(width);
        let button = buttons.middle(width, 22.0);
        let is_clicked = ui.button(button, Button::Raised, None, text);
        repair = match action {
            Repair::Choose(ways) => {
                let menu = Id::new(("ways to repair", &finding.text));
                if is_clicked {
                    ui.open(menu);
                }
                choose(ui, menu, button, ways)
            }
            action => is_clicked.then(|| action.clone()),
        };
    }
    if !finding.full.is_empty() {
        let text = if is_open { "Less" } else { "Details" };
        let width = ui.text_width("Details", Style::Body) + 14.0;
        buttons = inside.cut_right(width);
        let look = if is_open { Button::On } else { Button::Plain };
        ui.tip(buttons, "What the compiler wrote");
        if ui.button(buttons.middle(width, 22.0), look, None, text) {
            workspace.view.full_problem = (!is_open).then(|| finding.full.clone());
        }
    }
    if let Goal::Code(file, line, _) = &finding.goal {
        let place = format!("{file}:{line}");
        inside.cut_right(8.0);
        let area = inside.cut_right(ui.text_width(&place, Style::SmallCode));
        ui.text(area, &place, Style::SmallCode, ui.theme.faint);
    }
    inside.cut_right(12.0);
    ui.text(inside, &finding.text, Style::Body, ui.theme.text);
    if ui.clicks(whole) && !buttons.contains(ui.input.mouse) && repair.is_none() {
        match &finding.goal {
            Goal::Nowhere => {}
            Goal::Code(file, line, column) => workspace.show_code(file, Some((*line, *column))),
            Goal::Objects(scene, objects) => {
                workspace.show_scene(scene);
                workspace.selection.clone_from(objects);
                workspace.watch_selection();
            }
            Goal::File(asset, name) => show_file(workspace, *asset, name),
            Goal::Tick(tick) => workspace.run.show(*tick),
            Goal::GameSettings => workspace.view.wants_game_settings = true,
            Goal::Row(table, row) => super::show_row(workspace, table, row),
            Goal::Text(text) => super::show_text(workspace, text),
        }
    }

    let text_area = |row: Rect| Rect { left: row.left + 38.0, width: row.width - 48.0, ..row };
    if is_open {
        let mut lines = finding.full.trim_end().lines();
        // The first line is above already.
        lines.next();
        let count = lines.clone().count() as f32;
        let back = text_area(Rect { height: count * 16.0 + 12.0, ..*rest });
        ui.round(back, ui.theme.field);
        let copy = Rect::new(back.right() - 30.0, back.top + 4.0, 26.0, 24.0);
        rest.cut_top(6.0);
        for line in lines {
            let mut row = text_area(rest.cut_top(16.0));
            row.cut_left(8.0);
            ui.text(row, line, Style::SmallCode, ui.theme.muted);
        }
        rest.cut_top(8.0);
        if ui.icon_button(copy, Icon::Copy, "Copy all of it", false) {
            ui.copy(&finding.full);
            workspace.say("Copied");
        }
        return repair;
    }
    for line in details {
        let area = text_area(rest.cut_top(DETAIL_LINE));
        ui.text(area, &line, Style::Small, ui.theme.muted);
    }
    repair
}

/// The menu of a button that can repair something in several ways. The last one is to give up.
fn choose(ui: &mut Ui, menu: Id, button: Rect, ways: &[(String, Repair)]) -> Option<Repair> {
    if ways.is_empty() {
        return None;
    }
    let last = ways.len() - 1;
    let entry = |(number, (text, _)): (usize, &(String, Repair))| Entry {
        text: text.clone(),
        separate: number == last,
        ..Entry::default()
    };
    let entries: Vec<Entry> = ways.iter().enumerate().map(entry).collect();
    ui.menu(menu, button, &entries).map(|chosen| ways[chosen].1.clone())
}

fn show_output(workspace: &mut Workspace, ui: &mut Ui, header: Rect, area: Rect) {
    let mut row = header.inset(6.0, 0.0);
    let clear = row.cut_right(28.0).middle(26.0, 26.0);
    let id = Id::new("output");
    let fits = show_filter(ui, id, row, &mut workspace.view.output_filter);
    let lines: Vec<&str> = workspace
        .run
        .output()
        .iter()
        .map(|line| line.trim_end())
        .filter(|line| fits(line))
        .collect();
    let copied = copy_button(ui, row, || lines.join("\n"));
    let cleared = ui.icon_button(clear, Icon::Broom, "Clear", false);
    if lines.is_empty() {
        let text = if workspace.run.output().is_empty() {
            "What the game prints with `println!` is listed here."
        } else {
            "No line fits."
        };
        show_empty(ui, area, text);
    }
    show_lines(ui, id, area, lines.len(), &mut workspace.view.output_lines, |ui, number, row| {
        ui.text(row.inset(14.0, 0.0), lines[number], Style::SmallCode, ui.theme.text);
    });
    if copied {
        workspace.say("Copied");
    }
    if cleared {
        workspace.run.clear_output();
    }
}

/// The log of the run. A click shows the tick of a line.
fn show_log(workspace: &mut Workspace, ui: &mut Ui, header: Rect, area: Rect) {
    let row = header.inset(6.0, 0.0);
    let id = Id::new("log");
    let fits = show_filter(ui, id, row, &mut workspace.view.log_filter);
    let log = workspace.run.log();
    let found = &mut workspace.view.log_found;
    found.follow(log, workspace.run.log_version(), &workspace.view.log_filter, fits);
    let lines = &found.places;
    let copied = copy_button(ui, row, || {
        let lines = lines.iter().map(|&place| &log[place]);
        let lines = lines.map(|(tick, line)| format!("{tick}: {line}"));
        lines.collect::<Vec<_>>().join("\n")
    });
    if lines.is_empty() {
        let text = if log.is_empty() {
            "What rules write with `world.log.write` is listed here."
        } else {
            "No line fits."
        };
        show_empty(ui, area, text);
    }
    let shown = (workspace.run.phase() == Phase::Frozen).then(|| workspace.run.ticks().0);
    let mut clicked = None;
    show_lines(ui, id, area, lines.len(), &mut workspace.view.log_lines, |ui, number, row| {
        let (tick, line) = &log[lines[number]];
        let is_shown = shown == Some(*tick);
        let back = row.inset(6.0, 0.0);
        if ui.hovers(back) || is_shown {
            ui.round(back, if is_shown { ui.accent.opacity(0.18) } else { ui.theme.raised });
        }
        let mut inside = back.inset(8.0, 0.0);
        let color = if is_shown { ui.accent } else { ui.theme.faint };
        ui.text_at(inside.cut_left(52.0), &tick.to_string(), Style::SmallCode, color, 1.0);
        inside.cut_left(14.0);
        ui.text(inside, line, Style::SmallCode, ui.theme.text);
        if ui.clicks(back) {
            clicked = Some(*tick);
        }
    });
    if copied {
        workspace.say("Copied");
    }
    if let Some(tick) = clicked {
        workspace.run.show(tick);
    }
}

/// The lines of the log that have what is typed. They are found as they come, so that a long
/// log is not searched in every frame.
#[derive(Default)]
pub struct Found {
    filter: String,
    version: u32,
    /// How many lines of the log were looked at.
    upto: usize,
    /// Where those are that fit.
    places: Vec<usize>,
}

impl Found {
    fn follow(
        &mut self,
        log: &[(u32, String)],
        version: u32,
        filter: &str,
        fits: impl Fn(&str) -> bool,
    ) {
        if self.filter != filter || self.version != version || self.upto > log.len() {
            *self = Found { filter: filter.to_owned(), version, ..Found::default() };
        }
        let new = (self.upto..log.len()).filter(|&place| fits(&log[place].1));
        self.places.extend(new);
        self.upto = log.len();
    }
}

/// A field at the right end of a row. Returns whether a line has what is typed there.
fn show_filter(
    ui: &mut Ui,
    id: Id,
    mut row: Rect,
    filter: &mut String,
) -> impl Fn(&str) -> bool + use<> {
    // The button to copy is there.
    row.cut_right(34.0);
    let width = row.width.min(240.0);
    let field = row.cut_right(width).middle(width, 26.0);
    ui.live_field(id.with("filter"), field, filter, "Only lines with");
    let wanted = filter.trim().to_lowercase();
    move |line| wanted.is_empty() || line.to_lowercase().contains(&wanted)
}

fn copy_button(ui: &mut Ui, mut row: Rect, text: impl Fn() -> String) -> bool {
    let copy = row.cut_right(28.0).middle(26.0, 26.0);
    let is_clicked = ui.icon_button(copy, Icon::Copy, "Copy these lines", false);
    if is_clicked {
        ui.copy(&text());
    }
    is_clicked
}

/// A list of which only the lines in sight are drawn. If its end is in sight, it stays
/// there when lines are added. `known` is how many there were in the last frame.
fn show_lines(
    ui: &mut Ui,
    id: Id,
    area: Rect,
    count: usize,
    known: &mut usize,
    mut show_line: impl FnMut(&mut Ui, usize, Rect),
) {
    let was_at_end = ui.scrolled(id) + area.height + OUTPUT_LINE * 2.0 >= ui.scrolled_height(id);
    let is_new = std::mem::replace(known, count) != count;
    if is_new && was_at_end {
        ui.scroll_to(id, area.height, count as f32 * OUTPUT_LINE + 12.0, 0.0);
    }
    ui.scroll(id, area, |ui, content| {
        let first = ((area.top - content.top) / OUTPUT_LINE).max(0.0) as usize;
        let many = (area.height / OUTPUT_LINE) as usize + 2;
        for number in (first..count).take(many) {
            let top = content.top + 6.0 + number as f32 * OUTPUT_LINE;
            show_line(ui, number, Rect::new(area.left, top, area.width, OUTPUT_LINE));
        }
        count as f32 * OUTPUT_LINE + 12.0
    });
}

pub fn status_bar(workspace: &mut Workspace, ui: &mut Ui, bar: Rect) {
    ui.fill(bar, ui.theme.bar);
    // A line in the color of the phase: live, frozen or watching.
    let phase = workspace.run.phase();
    let glow = ui.fade(Id::new("status glow"), phase != Phase::Stopped);
    ui.fill(Rect { height: 1.0, ..bar }, ui.accent.opacity(0.75 * glow));
    let mut bar = bar.inset(12.0, 0.0);

    let (tick, end) = workspace.run.ticks();
    let repeating = workspace.run.repeating().filter(|_| phase != Phase::Stopped);
    let mut state = match phase {
        Phase::Stopped => "Editing".to_owned(),
        _ if let Some((done, all)) = repeating => format!("Repeating, tick {done} of {all}"),
        Phase::Running => format!("Running, tick {tick}"),
        Phase::Frozen if workspace.run.is_watching() => format!("Watching tick {tick} of {end}"),
        Phase::Frozen => format!("Frozen at tick {tick} of {end}"),
    };
    if phase != Phase::Stopped && workspace.run.is_slow() {
        state += ", slow motion";
    }
    let width = ui.text_width(&state, Style::Small);
    let area = bar.cut_right(width);
    ui.text(area, &state, Style::Small, ui.accent);
    bar.cut_right(8.0);
    ui.push(ui.shape(bar.cut_right(7.0).middle(7.0, 7.0), ui.accent).rounded(3.5));
    bar.cut_right(18.0);
    if let Some([x, y]) = workspace.view.scene.mouse.filter(|_| workspace.screen == Screen::Scene) {
        let place = format!("{}, {}", decimal(x, 2), decimal(y, 2));
        // Wider for places far away, but never so narrow that it moves with every digit.
        let width = ui.text_width(&place, Style::Small).max(110.0);
        ui.text_at(bar.cut_right(width), &place, Style::Small, ui.theme.muted, 1.0);
        bar.cut_right(18.0);
    }

    if let Some(notice) = workspace.notice.as_ref().filter(|notice| !is_toast(notice)) {
        ui.icon(bar.cut_left(14.0), Icon::Check, 13.0, ui.theme.good);
        bar.cut_left(7.0);
        ui.text(bar, &notice.text, Style::Small, ui.theme.text);
    } else {
        ui.text(bar, &hint(workspace, ui), Style::Small, ui.theme.faint);
    }
}

/// Why the selected object cannot be seen or taken in the scene, if it cannot.
fn out_of_reach(workspace: &Workspace) -> Option<String> {
    let &[id] = workspace.selection.as_slice() else { return None };
    let name = &workspace.document.scene().get(id)?.name;
    let text = if workspace.stage.is_hidden(id) {
        format!(
            "{name} is hidden in the editor. {} shows it.",
            workspace.commands.key(Action::Hide)
        )
    } else if workspace.is_locked(id) {
        let unlock = workspace.commands.key(Action::Lock);
        format!("{name} is locked, so the mouse leaves it alone here. {unlock} unlocks it.")
    } else if !workspace.view.scene.sees(&workspace.stage.bounds(id)) {
        format!(
            "{name} is outside of the view. {} shows it.",
            workspace.commands.key(Action::ZoomToSelection)
        )
    } else {
        return None;
    };
    Some(text)
}

/// What the mouse and the keys do right now.
fn hint(workspace: &Workspace, ui: &Ui) -> String {
    let in_scene = matches!(workspace.focus, Focus::Panels | Focus::Tree);
    if workspace.screen == Screen::Scene
        && in_scene
        && let Some(why) = out_of_reach(workspace)
    {
        return why;
    }
    let text = match (workspace.screen, workspace.focus) {
        _ if has_controls(workspace, ui) => {
            let [freeze, stop] = [Action::FreezeOrPlayOn, Action::PlayOrStop]
                .map(|action| workspace.commands.key(action));
            return format!("The game gets your keys. {freeze} freezes it, {stop} stops it.");
        }
        (Screen::Scene | Screen::Code | Screen::Input | Screen::Data, Focus::Tree)
            if !workspace.selection.is_empty() =>
        {
            "Shift selects up to a row, Ctrl one more. Drag to put objects into others."
        }
        (_, Focus::Files) => {
            let rename = workspace.commands.key(Action::Rename);
            let marked = workspace.view.files.marked.as_deref().unwrap_or_default();
            if Asset::of(marked).is_some() {
                return format!(
                    "Drag it into the scene. {rename} renames it everywhere, a double click opens it."
                );
            }
            return format!("Enter opens it, {rename} renames it. Drag files into folders.");
        }
        (_, Focus::Component) => {
            let [copy, delete] =
                [Action::Copy, Action::Delete].map(|action| workspace.commands.key(action));
            return format!(
                "{copy} copies it with its values, {delete} removes it. Drag it to change the \
                 order."
            );
        }
        (Screen::Code, _) => {
            let save = workspace.commands.key(Action::Save);
            return format!("{save} saves and builds. A running game goes on with the new code.");
        }
        (Screen::Input, _) => {
            "Hold a key or a button to see what it does. Play the game to try it out here."
        }
        (Screen::Data, _) if workspace.view.tables.shows_languages() => {
            "Enter goes on to the next text, and Shift Enter starts a new line."
        }
        (Screen::Data, _) => {
            "A dot marks a value that the row has itself. Shift and the wheel move the columns."
        }
        (Screen::Play, _) => return play_hint(workspace),
        (Screen::Scene, _) => match workspace.tool {
            Tool::Select if workspace.view.scene.draws_box() => {
                "Selects what is inside of the box. Shift or Ctrl keeps what was selected before."
            }
            Tool::Select if workspace.selection.is_empty() => {
                let tools = [Action::ToolBox, Action::ToolRound, Action::ToolText];
                let [draw_box, round, text] = tools.map(|action| workspace.commands.key(action));
                let find = workspace.commands.key(Action::Search);
                return format!(
                    "{draw_box} draws a box, {round} a circle, {text} writes text. {find} finds \
                     everything."
                );
            }
            Tool::Select if workspace.view.scene.is_dragging() => {
                "Shift keeps a move straight. Ctrl turns snapping off. Esc puts it back."
            }
            Tool::Select if shows_corners(workspace) => {
                "Drag the dots to move corners and to make new ones. The right button removes a \
                 corner."
            }
            Tool::Select => {
                "Shift keeps a move straight. Alt moves a copy. Ctrl turns snapping off."
            }
            Tool::Text => "Click where the text goes.",
            Tool::Paint => {
                "The right button erases. Shift paints a rectangle, and Alt takes tiles from the \
                 map. Esc ends painting."
            }
            Tool::Form(_) => "Drag to draw. Shift keeps the sides equal.",
            Tool::Free if drawing::is_line(workspace) => {
                if drawing::has_begun(workspace) {
                    "Enter or a double click ends the line, and a click on its start closes it. \
                     The right button takes a point back."
                } else {
                    "Click point by point, or hold the button and draw."
                }
            }
            Tool::Free if drawing::has_begun(workspace) => {
                "Click the first corner or press Enter to close it. The right button takes a \
                 corner back. Esc starts over."
            }
            Tool::Free => "Click corner by corner, or hold the button and draw.",
        },
    };
    text.to_owned()
}

/// Whether the corners of a free form can be moved.
fn shows_corners(workspace: &Workspace) -> bool {
    let &[id] = workspace.selection.as_slice() else { return false };
    pick::is_in_reach(workspace, id) && drawing::edited(workspace, id).is_some()
}

/// What can be done with the game on the screen for it.
fn play_hint(workspace: &Workspace) -> String {
    match workspace.run.phase() {
        Phase::Stopped => format!("{} plays the game.", workspace.commands.key(Action::PlayOrStop)),
        Phase::Running => {
            format!(
                "{} freezes the game, to look at it.",
                workspace.commands.key(Action::FreezeOrPlayOn)
            )
        }
        Phase::Frozen => {
            let again = workspace.commands.key(Action::WatchAgain);
            format!("Click an object to follow its values. {again} shows the run again.")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lindworm_app::{Controls, Screen as Window};
    use lindworm_link::{BrokenCheck, Moment};
    use lindworm_ui::Theme;

    use super::*;
    use crate::trial::Bench;

    #[test]
    fn a_broken_check_leads_to_its_tick() {
        let mut bench = Bench::empty("broken-check", "Trial");
        let workspace = &mut bench.workspace;
        let (check, message) = ("checks::lives".to_owned(), "health is -3".to_owned());
        let broken = Some(BrokenCheck { tick: 42, check, message });
        workspace.run.pretend(Moment { end: 90, broken, ..Moment::default() }, &[]);
        let findings = workspace.findings();
        let finding = findings.iter().find(|finding| finding.goal == Goal::Tick(42)).unwrap();
        assert_eq!(finding.text, "The check checks::lives does not hold in tick 42");
        assert_eq!(finding.details, ["health is -3"]);
    }

    #[test]
    fn a_click_in_the_log_goes_to_its_tick() {
        let mut bench = Bench::empty("log", "Trial");
        let workspace = &mut bench.workspace;
        let log = [(7, "Caught a star"), (30, "Lost"), (60, "Caught two stars")];
        workspace.run.pretend(Moment { end: 90, ..Moment::default() }, &log);
        workspace.view.open_bottom(BottomTab::Log);
        let mut ui = Ui::new(Theme::default());
        // Clicks into a row of the list, counted from 0.
        let mut click = |workspace: &mut Workspace, row: usize| {
            let window = Window { size: [900.0, 200.0], scale: 1.0 };
            let area = ui.begin(&Controls::default(), window, Duration::from_millis(16));
            ui.input.mouse = [300.0, HEADER + 6.0 + (row as f32 + 0.5) * OUTPUT_LINE];
            ui.input.clicked = true;
            show(workspace, &mut ui, area);
            ui.end();
            workspace.run.wanted_tick()
        };
        assert_eq!([0, 2, 1].map(|row| click(workspace, row)), [7, 60, 30]);
        assert_eq!(click(workspace, 3), 30, "there is no fourth line");
        workspace.view.log_filter = " caught".to_owned();
        assert_eq!([1, 0].map(|row| click(workspace, row)), [60, 7]);
    }

    #[test]
    fn the_log_is_searched_as_it_grows() {
        let line = |tick: u32, text: &str| (tick, text.to_owned());
        let fits = |text: &str| text.contains("a");
        let mut found = Found::default();
        let mut log = vec![line(1, "a"), line(2, "b")];
        found.follow(&log, 0, "a", fits);
        log.push(line(3, "ab"));
        found.follow(&log, 0, "a", fits);
        assert_eq!(found.places, [0, 2]);
        // Another run can have as many lines, or more.
        let log = [line(1, "b"), line(2, "a"), line(3, "b")];
        found.follow(&log, 1, "a", fits);
        assert_eq!(found.places, [1]);
        found.follow(&log, 1, "b", |text| text.contains("b"));
        assert_eq!(found.places, [0, 2]);
    }
}
