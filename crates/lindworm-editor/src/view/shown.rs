//! The page of a picture, a sound or a font. It takes the place of the inspector while the file
//! is open.

use lindworm_ui::{Icon, Id, Rect, Style, Tab, Ui};

use super::{HEADER, asset_icon, font, picture, sound};
use crate::actions;
use crate::assets::Asset;
use crate::names::title;
use crate::workspace::{Focus, Workspace};

#[derive(Default)]
pub struct ShownFile {
    open: Option<(Asset, String)>,
    /// What was selected then. Selecting something else brings the inspector back.
    selection: Vec<u32>,
    pub(super) picture: picture::PictureState,
    pub(super) sound: sound::SoundState,
}

impl ShownFile {
    pub fn open(&mut self, asset: Asset, name: &str, selection: &[u32]) {
        if !self.is_open(asset, name) {
            *self = ShownFile { open: Some((asset, name.to_owned())), ..ShownFile::default() };
        }
        self.selection = selection.to_vec();
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn is_open(&self, asset: Asset, name: &str) -> bool {
        self.open.as_ref().is_some_and(|(open, known)| *open == asset && known == name)
    }

    /// Follows the file to its new name.
    pub fn follow(&mut self, asset: Asset, renamed: &[(String, String)]) {
        let new = renamed.iter().find(|(old, _)| self.is_open(asset, old));
        if let Some((_, new)) = new {
            self.open = Some((asset, new.clone()));
        }
    }
}

/// Returns whether a file is open.
pub fn show(workspace: &mut Workspace, ui: &mut Ui, mut area: Rect) -> bool {
    let Some((asset, name)) = workspace.view.shown_file.open.clone() else { return false };
    let is_there = workspace.assets(asset).contains(&name);
    if !is_there || workspace.view.shown_file.selection != workspace.selection {
        workspace.view.shown_file.close();
        return false;
    }
    ui.fill(area, ui.theme.panel);
    let tab = title(asset.word());
    let (mut rest, _) = ui.tabs(area.cut_top(HEADER), &[Tab::new(&tab)], 0);
    rest.cut_right(5.0);
    let close = rest.cut_right(26.0).middle(26.0, 26.0);
    if ui.icon_button(close, Icon::Close, "Back to the inspector", false) {
        workspace.view.shown_file.close();
    }
    if ui.clicks(area) {
        // So that Delete and Rename mean the file, and not a selected object.
        workspace.focus = Focus::Files;
        workspace.view.files.marked = Some(asset.path_of(&name));
    }
    ui.scroll(Id::new("shown file"), area, |ui, content| {
        let mut rest = content;
        show_name(workspace, ui, &mut rest, asset, &name);
        match asset {
            Asset::Picture => picture::show(workspace, ui, &mut rest, &name),
            Asset::Sound => sound::show(workspace, ui, &mut rest, &name),
            Asset::Font => font::show(workspace, ui, &mut rest, &name),
        }
        rest.top - content.top + 12.0
    });
    true
}

fn show_name(workspace: &mut Workspace, ui: &mut Ui, rest: &mut Rect, asset: Asset, name: &str) {
    let mut row = rest.cut_top(40.0).inset(12.0, 0.0);
    let (open_in, cannot) = match asset {
        Asset::Picture => ("Open it in a drawing program", "shown"),
        Asset::Sound => ("Open it in another program", "played"),
        Asset::Font => ("Open it in another program", "used"),
    };
    ui.icon(row.cut_left(20.0), asset_icon(asset), 18.0, ui.accent);
    row.cut_left(8.0);
    let open = row.cut_right(26.0).middle(26.0, 26.0);
    if ui.icon_button(open, Icon::External, open_in, false) {
        let path = workspace.folder.path(&asset.path_of(name));
        actions::open_elsewhere(workspace, &path);
    }
    ui.text(row, name, Style::Strong, ui.theme.text);
    if let Some(problem) = workspace.problem_of(asset, name) {
        show_note(ui, rest, &format!("It cannot be {cannot}: {problem}"));
    }
}

/// A line in the color of a warning.
pub(super) fn show_note(ui: &mut Ui, rest: &mut Rect, text: &str) {
    for line in ui.wrap(text, Style::Small, rest.width - 24.0) {
        ui.text(rest.cut_top(17.0).inset(12.0, 0.0), &line, Style::Small, ui.theme.warning);
    }
    rest.cut_top(5.0);
}
