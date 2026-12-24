use lindworm_ui::{Icon, Id, Rect, Style, Ui};

use crate::actions::{ACTIONS, Menu};
use crate::workspace::Workspace;

const SIZE: [f32; 2] = [960.0, 720.0];
const LINE: f32 = 23.0;
const HEADING: f32 = 34.0;

/// What the mouse does, and keys that are held while it is used.
const MOUSE: [(&str, &str); 7] = [
    ("Zoom", "Scroll"),
    ("Move the view", "Middle button"),
    ("Menu", "Right button"),
    ("Select several", "Shift or Ctrl"),
    ("Move a copy", "Alt"),
    ("Keep a move straight", "Shift"),
    ("Turn snapping off", "Ctrl"),
];

const TYPING: [(&str, &str); 6] = [
    ("Go to where a name is made", "Ctrl click"),
    ("Select a word", "Double click"),
    ("More or less space in front", "Tab, Shift Tab"),
    ("Next or previous field", "Tab, Shift Tab"),
    ("Jump over words", "Ctrl Left, Ctrl Right"),
    ("Next or last match", "Enter, Shift Enter"),
];

/// A page with all keys, made from the list of actions.
pub fn show(workspace: &mut Workspace, ui: &mut Ui) {
    if !workspace.view.shows_shortcuts {
        return;
    }
    let of_menu = |menu: Menu| {
        let with_key = ACTIONS.iter().filter(|info| info.menu == menu);
        let rows = with_key.map(|info| (info.name, info.shortcut.text()));
        rows.filter(|(_, key)| !key.is_empty()).collect::<Vec<_>>()
    };
    let fixed = |list: &[(&'static str, &str)]| {
        list.iter().map(|(name, key)| (*name, (*key).to_owned())).collect::<Vec<_>>()
    };
    let mut project = of_menu(Menu::Project);
    project.extend(of_menu(Menu::Edit));
    let columns = [
        vec![
            ("Project and changes", project),
            ("Objects", of_menu(Menu::Object)),
            ("Tools in the scene", of_menu(Menu::None)),
        ],
        vec![
            ("Code", of_menu(Menu::Code)),
            ("While you write", fixed(&TYPING)),
            ("Mouse in the scene", fixed(&MOUSE)),
        ],
        vec![("View", of_menu(Menu::View)), ("Game", of_menu(Menu::Game))],
    ];

    let [width, height] = ui.window_size();
    let window = Rect::new(0.0, 0.0, width, height);
    let area = window.middle(SIZE[0].min(width - 40.0), SIZE[1].min(height - 40.0));
    let closed = ui.over(window, |ui| {
        ui.fill(window, ui.theme.window.opacity(0.6));
        ui.floating_box(area);
        let mut inside = area.inset(24.0, 18.0);
        let mut title = inside.cut_top(28.0);
        let close = title.cut_right(28.0).middle(26.0, 26.0);
        ui.text(title, "Keys and mouse", Style::Title, ui.theme.text);
        let closed = ui.icon_button(close, Icon::Close, "Close (Esc)", false);
        let version = concat!("Lindworm ", env!("CARGO_PKG_VERSION"));
        ui.text_at(inside.cut_bottom(18.0), version, Style::Small, ui.theme.faint, 1.0);
        ui.scroll(Id::new("shortcuts"), inside, |ui, content| {
            let width = (content.width - 56.0) / 3.0;
            let mut most: f32 = 0.0;
            for (place, groups) in columns.iter().enumerate() {
                let left = content.left + place as f32 * (width + 28.0);
                let mut rest = Rect { left, width, height: f32::MAX, ..content };
                for (name, rows) in groups {
                    let heading = rest.cut_top(HEADING);
                    let text = Rect { top: heading.top + 8.0, height: 22.0, ..heading };
                    ui.text(text, name, Style::Strong, ui.accent);
                    for (name, key) in rows {
                        show_key(ui, rest.cut_top(LINE), name, key);
                    }
                }
                most = most.max(rest.top - content.top);
            }
            most + 8.0
        });
        closed
    });
    let is_outside = ui.input.clicked && !area.contains(ui.input.mouse);
    // The click that opened it is still going on in the first frame.
    let is_new = !std::mem::replace(&mut workspace.view.shortcuts_drawn, true);
    if closed || ui.input.escape || is_outside && !is_new {
        workspace.view.shows_shortcuts = false;
        workspace.view.shortcuts_drawn = false;
    }
}

fn show_key(ui: &mut Ui, mut row: Rect, name: &str, key: &str) {
    let width = ui.text_width(key, Style::Small) + 14.0;
    let chip = row.cut_right(width).middle(width, 19.0);
    ui.round(chip, ui.theme.raised);
    ui.text_at(chip, key, Style::Small, ui.theme.muted, 0.5);
    row.cut_right(8.0);
    ui.text(row, name, Style::Body, ui.theme.text);
}
