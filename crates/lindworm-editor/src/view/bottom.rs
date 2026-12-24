use lindworm_ui::{Button, Icon, Id, ROW, Rect, Style, Tab, Ui};

use super::toast::is_toast;
use super::{HEADER, find, focus_on_click, has_controls, runs, show_file, timeline};
use crate::actions::{Action, keys};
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
    Timeline,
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
        Tab { icon: Some(Icon::Clock), ..Tab::new("Timeline") },
        Tab { icon: Some(Icon::Rewind), ..Tab::new("Runs") },
        Tab { icon: Some(Icon::Search), ..Tab::new("Find") },
    ];
    let all = [
        BottomTab::Problems,
        BottomTab::Output,
        BottomTab::Timeline,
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
        BottomTab::Timeline => timeline::show(workspace, ui, rest, area),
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
        if ui.button(buttons.middle(width, 22.0), Button::Raised, None, text) {
            repair = Some(action.clone());
        }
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

fn show_output(workspace: &mut Workspace, ui: &mut Ui, header: Rect, area: Rect) {
    let mut row = header.inset(6.0, 0.0);
    let clear = row.cut_right(28.0).middle(26.0, 26.0);
    let copy = row.cut_right(28.0).middle(26.0, 26.0);
    row.cut_right(6.0);
    let width = row.width.min(240.0);
    let field = row.cut_right(width).middle(width, 26.0);
    let mut filter = std::mem::take(&mut workspace.view.output_filter);
    ui.live_field(Id::new("filter output"), field, &mut filter, "Only lines with");
    let wanted = filter.trim().to_lowercase();
    let fits = |line: &&String| wanted.is_empty() || line.to_lowercase().contains(&wanted);
    let lines: Vec<&String> = workspace.run.output().iter().filter(fits).collect();
    let copied = ui.icon_button(copy, Icon::Copy, "Copy these lines", false);
    let cleared = ui.icon_button(clear, Icon::Broom, "Clear", false);
    if copied {
        let text: Vec<&str> = lines.iter().map(|line| line.trim_end()).collect();
        ui.copy(&text.join("\n"));
    }

    let id = Id::new("output");
    let count = lines.len();
    if count == 0 {
        let text = if workspace.run.output().is_empty() {
            "What the game prints with `println!` is listed here."
        } else {
            "No line fits."
        };
        show_empty(ui, area, text);
    }
    let was_at_end = ui.scrolled(id) + area.height + OUTPUT_LINE * 2.0 >= ui.scrolled_height(id);
    let is_new = std::mem::replace(&mut workspace.view.output_lines, count) != count;
    if is_new && was_at_end {
        ui.scroll_to(id, area.height, count as f32 * OUTPUT_LINE + 12.0, 0.0);
    }
    ui.scroll(id, area, |ui, content| {
        let first = ((area.top - content.top) / OUTPUT_LINE).max(0.0) as usize;
        let many = (area.height / OUTPUT_LINE) as usize + 2;
        for (number, line) in lines.iter().enumerate().skip(first).take(many) {
            let top = content.top + 6.0 + number as f32 * OUTPUT_LINE;
            let row = Rect::new(area.left, top, area.width, OUTPUT_LINE).inset(14.0, 0.0);
            ui.text(row, line.trim_end(), Style::SmallCode, ui.theme.text);
        }
        count as f32 * OUTPUT_LINE + 12.0
    });
    workspace.view.output_filter = filter;
    if copied {
        workspace.say("Copied");
    }
    if cleared {
        workspace.run.clear_output();
    }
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
        ui.text_at(bar.cut_right(110.0), &place, Style::Small, ui.theme.muted, 1.0);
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
        format!("{name} is hidden in the editor. {} shows it.", keys(Action::Hide))
    } else if workspace.is_locked(id) {
        let unlock = keys(Action::Lock);
        format!("{name} is locked, so the mouse leaves it alone here. {unlock} unlocks it.")
    } else if !workspace.view.scene.sees(&workspace.stage.bounds(id)) {
        format!("{name} is outside of the view. {} shows it.", keys(Action::ZoomToSelection))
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
            let [freeze, stop] = [Action::FreezeOrPlayOn, Action::PlayOrStop].map(keys);
            return format!("The game gets your keys. {freeze} freezes it, {stop} stops it.");
        }
        (Screen::Scene | Screen::Code | Screen::Input, Focus::Tree)
            if !workspace.selection.is_empty() =>
        {
            "Shift selects up to a row, Ctrl one more. Drag to put objects into others."
        }
        (_, Focus::Files) => {
            let rename = keys(Action::Rename);
            let marked = workspace.view.files.marked.as_deref().unwrap_or_default();
            if Asset::of(marked).is_some() {
                return format!(
                    "Drag it into the scene. {rename} renames it everywhere, a double click opens it."
                );
            }
            return format!("Enter opens it, {rename} renames it. Drag files into folders.");
        }
        (_, Focus::Component) => {
            let [copy, delete] = [Action::Copy, Action::Delete].map(keys);
            return format!(
                "{copy} copies it with its values, {delete} removes it. Drag it to change the \
                 order."
            );
        }
        (Screen::Code, _) => {
            let save = keys(Action::Save);
            return format!("{save} saves and builds. A running game goes on with the new code.");
        }
        (Screen::Input, _) => {
            "Hold a key or a button to see what it does. Play the game to try it out here."
        }
        (Screen::Play, _) => return play_hint(workspace.run.phase()),
        (Screen::Scene, _) => match workspace.tool {
            Tool::Select if workspace.view.scene.draws_box() => {
                "Selects what is inside of the box. Shift or Ctrl keeps what was selected before."
            }
            Tool::Select if workspace.selection.is_empty() => {
                let tools = [Action::ToolBox, Action::ToolRound, Action::ToolText];
                let [draw_box, round, text] = tools.map(keys);
                let find = keys(Action::Search);
                return format!(
                    "{draw_box} draws a box, {round} a circle, {text} writes text. {find} finds \
                     everything."
                );
            }
            Tool::Select if workspace.view.scene.is_dragging() => {
                "Shift keeps a move straight. Ctrl turns snapping off. Esc puts it back."
            }
            Tool::Select => {
                "Shift keeps a move straight. Alt moves a copy. Ctrl turns snapping off."
            }
            Tool::Text => "Click where the text goes.",
            Tool::Paint => {
                "The right button erases. Shift paints a rectangle, and Alt takes tiles from the \
                 map. Esc ends painting."
            }
            Tool::Box | Tool::Round => "Drag to draw. Shift keeps the sides equal.",
        },
    };
    text.to_owned()
}

/// What can be done with the game on the screen for it.
fn play_hint(phase: Phase) -> String {
    match phase {
        Phase::Stopped => format!("{} plays the game.", keys(Action::PlayOrStop)),
        Phase::Running => {
            format!("{} freezes the game, to look at it.", keys(Action::FreezeOrPlayOn))
        }
        Phase::Frozen => {
            let again = keys(Action::WatchAgain);
            format!("Click an object to follow its values. {again} shows the run again.")
        }
    }
}
