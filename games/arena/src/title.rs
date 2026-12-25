use lindworm::prelude::*;

/// The title screen. The game starts from here.
#[derive(Component)]
pub struct Title {
    /// The level that the game starts with.
    pub leads_to: SceneFile,
}
