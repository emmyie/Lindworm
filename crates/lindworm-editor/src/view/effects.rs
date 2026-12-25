//! The menu of ready-made effects.

use lindworm_ui::{Entry, Icon, Id, Ui};

use crate::effects::Effect;
use crate::workspace::Workspace;

fn menu() -> Id {
    Id::new("ready-made effects")
}

/// Opens the menu at the mouse.
pub fn open(workspace: &mut Workspace, ui: &mut Ui) {
    workspace.view.parts_at = ui.open_at_mouse(menu());
}

pub fn show(workspace: &mut Workspace, ui: &mut Ui) {
    if !ui.is_open(menu()) {
        return;
    }
    let entry = |effect: Effect| Entry {
        icon: Some(if effect.is_transition() { Icon::Transition } else { Icon::Sparkles }),
        text: effect.name().to_owned(),
        hint: effect.about().to_owned(),
        separate: effect == Effect::Fade,
        ..Entry::default()
    };
    let entries: Vec<Entry> = Effect::ALL.into_iter().map(entry).collect();
    if let Some(chosen) = ui.menu(menu(), workspace.view.parts_at, &entries) {
        workspace.add_effect(Effect::ALL[chosen]);
    }
}
