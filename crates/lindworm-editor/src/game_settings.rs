//! The settings of the game that is open, which are in the file `game.settings`.

use lindworm_document::Change;
use lindworm_link::ComponentInfo;
use lindworm_world::GameSettings;

use crate::workspace::Workspace;

/// Gives fields that start with a value from the settings that value as their default. A
/// game that describes its components does not know the settings.
pub fn use_defaults_of(game: &GameSettings, components: &mut [ComponentInfo]) {
    for component in components {
        let Some((name, value)) = game.default_of(&component.name) else { continue };
        let field = component.fields.iter_mut().find(|field| field.name == name);
        if let Some(field) = field.filter(|field| field.default != value) {
            field.default = value;
        }
    }
}

impl Workspace {
    /// `is_drag` is for a change that goes on, and is undone at once.
    pub fn change_game(&mut self, step: &str, game: GameSettings, is_drag: bool) {
        let gesture = is_drag.then_some(self.view.gesture);
        self.apply(step, vec![Change::SetGame(game)], gesture);
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::fx;

    use super::*;
    use crate::project::Folder;
    use crate::project::GAME_SETTINGS;

    fn default_of(workspace: &Workspace, component: &str, field: &str) -> String {
        let info = workspace.component(component).unwrap();
        info.fields.iter().find(|info| info.name == field).unwrap().default.clone()
    }

    #[test]
    fn defaults_follow_the_settings_and_come_back_with_undo() {
        let root = std::env::temp_dir().join(format!("lindworm-defaults-{}", std::process::id()));
        Folder::create(&root, "defaults").unwrap();
        let mut workspace = Workspace::open(&root).unwrap();
        let workspace = &mut workspace;
        assert_eq!(default_of(workspace, "body", "gravity"), "20");
        let game = GameSettings { gravity: fx!(9.8), ..GameSettings::default() };
        workspace.change_game("Change the gravity", game, false);
        workspace.update_stage();
        assert_eq!(default_of(workspace, "body", "gravity"), "9.8");
        assert!(!workspace.is_game_saved());
        assert!(workspace.save() && workspace.is_game_saved());
        let written = workspace.folder.read(GAME_SETTINGS).unwrap();
        assert_eq!(written, "lindworm-game 1\n\ngravity 9.8\n");

        workspace.document.undo();
        workspace.follow_document();
        assert_eq!(default_of(workspace, "body", "gravity"), "20");
        assert!(workspace.save());
        assert_eq!(workspace.folder.read(GAME_SETTINGS).unwrap(), "lindworm-game 1\n");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
