use lindworm_ui::{Button, Icon, Id, Rect, Style, Ui};

use super::dialogs::{buttons, dialog};
use crate::actions::open_elsewhere;
use crate::names::time_since;
use crate::project::Platform;
use crate::workspace::Workspace;

const WIDTH: f32 = 560.0;
const ROW: f32 = 58.0;
const LINE: f32 = 17.0;
/// More of an error is only in what the copy button copies.
const MOST_LINES: usize = 6;
const ABOUT: &str = "Makes a game that runs without the editor. \
     Exporting for another system downloads some parts of Rust the first time.";
const DEVELOPMENT: &str = "For development: F3 shows how long the game takes. Not for players.";

enum Wish {
    Export(Platform),
    Stop(Platform),
    /// Opens the folder that the game is in.
    Show(Platform),
    Play(Platform),
}

/// Asks what to export for, and shows how it goes. Returns whether it stays open.
pub fn show(workspace: &mut Workspace, ui: &mut Ui) -> bool {
    let about = ui.wrap(ABOUT, Style::Body, WIDTH - 40.0);
    let mut height = 40.0 + about.len() as f32 * 19.0 + 12.0 + 36.0 + 46.0 + 32.0;
    let mut rows = Vec::new();
    let development = workspace.exporter.development;
    for platform in Platform::all() {
        let problem =
            workspace.exporter.problem(*platform, development).unwrap_or_default().to_owned();
        let mut lines = ui.wrap(&problem, Style::Small, WIDTH - 40.0 - 66.0);
        lines.truncate(MOST_LINES);
        let more = if lines.is_empty() { 0.0 } else { lines.len() as f32 * LINE + 10.0 };
        height += ROW + more;
        rows.push((*platform, problem, lines, more));
    }
    let mut wish = None;
    let closed = dialog(ui, "Export", [WIDTH, height], |ui, mut area| {
        for line in &about {
            ui.text(area.cut_top(19.0), line, Style::Body, ui.theme.muted);
        }
        area.cut_top(12.0);
        let mut choice = area.cut_top(28.0);
        let switch = choice.cut_right(36.0);
        ui.text(choice, DEVELOPMENT, Style::Small, ui.theme.text);
        let exporter = &mut workspace.exporter;
        exporter.development ^=
            ui.switch(Id::new("development export"), switch, exporter.development);
        area.cut_top(8.0);
        for (platform, problem, lines, more) in &rows {
            let row = area.cut_top(ROW);
            ui.fill(Rect { height: 1.0, ..row }, ui.theme.raised);
            wish = show_platform(workspace, ui, row, *platform).or(wish.take());
            let mut below = area.cut_top(*more);
            below.cut_left(34.0);
            if !lines.is_empty() {
                let copy = below.cut_right(28.0);
                let copy = Rect { height: 26.0, ..copy };
                if ui.icon_button(copy, Icon::Copy, "Copy the whole message", false) {
                    ui.copy(problem);
                }
            }
            for line in lines {
                ui.text(below.cut_top(LINE), line, Style::Small, ui.theme.bad);
            }
        }
        buttons(ui, area, &["Close"]).is_some()
    });
    let mut stays = !(closed || ui.input.escape);
    match wish {
        Some(Wish::Export(platform)) => stays &= export(workspace, platform),
        Some(Wish::Stop(platform)) => workspace.exporter.stop(platform),
        Some(Wish::Show(platform)) => {
            let game = workspace.exporter.exported(platform);
            if let Some(folder) = game.as_ref().and_then(|(path, _)| path.parent()) {
                open_elsewhere(workspace, folder);
            }
        }
        Some(Wish::Play(platform)) => play(workspace, platform),
        None => {}
    }
    stays
}

fn show_platform(
    workspace: &Workspace,
    ui: &mut Ui,
    mut row: Rect,
    platform: Platform,
) -> Option<Wish> {
    let exporter = &workspace.exporter;
    let progress = exporter.progress().filter(|(running, ..)| *running == platform);
    let exported = exporter.exported(platform);
    let mut wish = None;

    let mut button = |ui: &mut Ui, look: Button, text: &str, chosen: Wish| {
        let width = ui.button_width(None, text).max(70.0);
        if ui.button(row.cut_right(width).middle(width, 28.0), look, None, text) {
            wish = Some(chosen);
        }
        row.cut_right(6.0);
    };
    if progress.is_some() || exporter.is_waiting(platform) {
        button(ui, Button::Raised, "Stop", Wish::Stop(platform));
    } else {
        button(ui, Button::On, "Export", Wish::Export(platform));
        if exported.is_some() {
            button(ui, Button::Plain, "Folder", Wish::Show(platform));
            if platform.is_here() || platform == Platform::Web {
                button(ui, Button::Plain, "Play", Wish::Play(platform));
            }
        }
    }

    let (icon, about) = match platform {
        Platform::Web => (Icon::Web, "One page for every browser, for example for itch.io"),
        Platform::Windows if !platform.is_here() => {
            (Icon::Computer, "Windows 10 and 11, with 64 bits")
        }
        _ => (Icon::Computer, "For computers like this one"),
    };
    let (state, color) = if let Some((_, step, time)) = progress {
        (format!("{step}, {} s", time.as_secs()), ui.theme.warning)
    } else if exporter.is_waiting(platform) {
        ("Waiting".to_owned(), ui.theme.warning)
    } else if exporter.problem(platform, exporter.development).is_some() {
        ("It did not work:".to_owned(), ui.theme.bad)
    } else if let Some((_, time)) = exported {
        (format!("Exported {}", time_since(time)), ui.theme.good)
    } else {
        (about.to_owned(), ui.theme.muted)
    };
    ui.icon(row.cut_left(20.0), icon, 18.0, ui.theme.text);
    row.cut_left(14.0);
    let mut words = row.middle(row.width, 38.0);
    ui.text(words.cut_top(20.0), platform.name(), Style::Strong, ui.theme.text);
    ui.text(words, &state, Style::Small, color);
    wish
}

/// Exports what the user sees, so everything is saved first. Returns whether
/// this dialog stays open. If saving fails, it would only hide the reason,
/// except when that is a question above it.
fn export(workspace: &mut Workspace, platform: Platform) -> bool {
    if !workspace.save() {
        return !workspace.view.dialogs.are_closed();
    }
    let started = workspace.exporter.start(platform);
    workspace.check_done(started).is_some()
}

fn play(workspace: &mut Workspace, platform: Platform) {
    let Some((game, _)) = workspace.exporter.exported(platform) else { return };
    if platform == Platform::Web {
        open_elsewhere(workspace, &game);
    } else {
        match std::process::Command::new(&game).spawn() {
            Ok(mut child) => {
                // A program that has ended stays in the list of processes until it is waited for.
                std::thread::spawn(move || child.wait());
            }
            Err(error) => {
                workspace.complain(format!("Cannot start {}: {error}", game.display()));
            }
        }
    }
}
