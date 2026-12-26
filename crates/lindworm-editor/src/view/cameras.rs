//! What the scene shows about its cameras: their names, and which of them the game
//! looks through.

use lindworm_draw::Color;
use lindworm_ui::{Rect, Style, Ui};

use crate::stage::{SeenBy, Sized};
use crate::workspace::Workspace;

/// The color of a camera's frame. One that is not used is fainter.
pub fn frame_color(workspace: &Workspace, ui: &Ui, id: u32) -> Color {
    let opacity = if workspace.stage.is_looked_through(id) { 0.9 } else { 0.35 };
    ui.theme.muted.opacity(opacity)
}

/// What stands next to the mark of a camera.
fn label(workspace: &Workspace, id: u32) -> Option<String> {
    let name = &workspace.document.scene().get(id)?.name;
    let state = match workspace.stage.seen_by(id) {
        SeenBy::Nobody => "not used",
        SeenBy::Everybody => "what the player sees",
        SeenBy::Player(number) => &format!("what player {number} sees"),
        SeenBy::Small => "a part of the window",
    };
    Some(format!("{name}, {state}"))
}

/// Writes the label of a camera, if the object is one, next to its mark.
pub fn show_label(workspace: &Workspace, ui: &mut Ui, id: u32, [x, y]: [f32; 2]) {
    let is_overlay = workspace.stage.is_overlay(id);
    if workspace.stage.sized(id) != Sized::Camera && !is_overlay {
        return;
    }
    let name = |id| Some(workspace.document.scene().get(id)?.name.clone());
    let text = if is_overlay {
        name(id).map(|name| format!("{name}, on the screen"))
    } else {
        label(workspace, id)
    };
    let Some(text) = text else { return };
    let color = if workspace.selection.contains(&id) {
        ui.accent
    } else if is_overlay || workspace.stage.is_looked_through(id) {
        ui.theme.muted
    } else {
        ui.theme.faint
    };
    ui.text(Rect::new(x + 14.0, y - 9.0, 260.0, 18.0), &text, Style::Small, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::part;
    use crate::trial::Bench;

    fn add_camera(workspace: &mut Workspace, name: &str) -> u32 {
        workspace.add_object(name, None, [0.0; 2], vec![part("camera", &[])])
    }

    fn update(workspace: &mut Workspace) {
        workspace.update(std::time::Duration::ZERO, |_| lindworm_link::Inputs::default());
    }

    /// The labels of the cameras of the open scene.
    fn labels(workspace: &Workspace, cameras: &[u32]) -> Vec<String> {
        cameras.iter().filter_map(|id| label(workspace, *id)).collect()
    }

    #[test]
    fn the_game_looks_through_the_first_camera_of_the_main_scene() {
        let mut bench = Bench::empty("cameras", "Cameras");
        let workspace = &mut bench.workspace;
        // Without a camera in the main scene, the level uses its own.
        workspace.new_scene("cave", "scenes").unwrap();
        let near = add_camera(workspace, "Near");
        update(workspace);
        assert_eq!(labels(workspace, &[near]), ["Near, what the player sees"]);

        workspace.show_scene("main");
        let first = add_camera(workspace, "First");
        let second = add_camera(workspace, "Second");
        update(workspace);
        let expected = ["First, what the player sees", "Second, not used"];
        assert_eq!(labels(workspace, &[first, second]), expected);

        workspace.show_scene("cave");
        update(workspace);
        assert_eq!(labels(workspace, &[near]), ["Near, not used"]);

        // Two players and a map.
        let set = |workspace: &mut Workspace, id: u32, field: &str, value: &str| {
            workspace.set_fields("camera", field, vec![(id, value.to_owned())], None);
        };
        workspace.show_scene("main");
        let map = add_camera(workspace, "Map");
        set(workspace, first, "player", "1");
        set(workspace, second, "player", "2");
        set(workspace, map, "part", "0.25 0.25");
        update(workspace);
        let expected = [
            "First, what player 1 sees",
            "Second, what player 2 sees",
            "Map, a part of the window",
        ];
        assert_eq!(labels(workspace, &[first, second, map]), expected);
    }
}
