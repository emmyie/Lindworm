//! The menu of ready-made parts of interfaces.

use lindworm_ui::{Entry, Icon, Id, Rect, Ui};

use crate::ready::Ready;
use crate::workspace::Workspace;

fn menu() -> Id {
    Id::new("parts of an interface")
}

/// Opens the menu at the mouse.
pub fn open(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.view.parts_at = ui.open_at_mouse(menu());
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui) {
    if !ui.is_open(menu()) {
        return;
    }
    let entry = |ready: Ready| Entry {
        icon: Some(icon_of(ready)),
        text: ready.name().to_owned(),
        hint: ready.about().to_owned(),
        // What holds others comes after what the player uses.
        separate: matches!(ready, Ready::List | Ready::Overlay),
        ..Entry::default()
    };
    let entries: Vec<Entry> = Ready::ALL.into_iter().map(entry).collect();
    let anchor: Rect = workspace.view.parts_at;
    if let Some(chosen) = ui.menu(menu(), anchor, &entries) {
        workspace.add_ready(Ready::ALL[chosen]);
    }
}

fn icon_of(ready: Ready) -> Icon {
    let component = match ready {
        Ready::Button => "button",
        Ready::Switch | Ready::Choice => "picker",
        Ready::Slider => "slider",
        Ready::Entry => "entry",
        Ready::Bar => "bar",
        Ready::List => "stack",
        Ready::Panel => "shape",
        Ready::Tabs => "pages",
        Ready::Overlay => "overlay",
    };
    super::component_icon(component)
}
