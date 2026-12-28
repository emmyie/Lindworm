//! The menu of the scene. It names what is under the mouse, so that covered objects
//! can be selected, and then lists what can be done.

use std::collections::HashSet;

use lindworm_ui::{Entry, Icon, Id, Rect, Ui};

use super::entry_for;
use super::tree::object_icon;
use crate::actions::{Action, ActionInfo};
use crate::workspace::Workspace;

/// What was chosen from the menu.
pub enum Choice {
    Select(u32),
    Do(Action),
}

/// Draws the menu, if it is open. `under` are the objects that it names, and `list`
/// the actions below them, each with whether a line is drawn above it.
pub fn menu(
    workspace: &Workspace,
    ui: &mut Ui,
    id: Id,
    anchor: Rect,
    under: &[u32],
    list: &[(Action, bool)],
) -> Option<Choice> {
    if !ui.is_open(id) {
        return None;
    }
    let found: Vec<_> = under.iter().filter_map(|id| workspace.document.scene().get(*id)).collect();
    let selected: HashSet<u32> = workspace.selection.iter().copied().collect();
    let mut entries: Vec<Entry> = found
        .iter()
        .map(|object| {
            let is_selected = selected.contains(&object.id);
            let icon =
                if is_selected { Icon::Check } else { object_icon(workspace, Some(object)).0 };
            let (text, hint) = (object.name.clone(), "Select".to_owned());
            Entry { icon: Some(icon), text, hint, ..Entry::default() }
        })
        .collect();
    for (place, (action, separate)) in list.iter().enumerate() {
        // A line parts the names from what can be done.
        let separate = *separate || place == 0 && !found.is_empty();
        entries.push(Entry { separate, ..entry_for(workspace, ActionInfo::of(*action)) });
    }
    let chosen = ui.menu(id, anchor, &entries)?;
    Some(match found.get(chosen) {
        Some(object) => Choice::Select(object.id),
        None => Choice::Do(list[chosen - found.len()].0),
    })
}
