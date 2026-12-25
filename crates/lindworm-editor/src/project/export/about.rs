//! What an exported game tells about itself.

use std::fs;

use lindworm_app::Icon;
use lindworm_player::icon_of;
use lindworm_world::{Scene, Sheet};

use crate::assets::Asset;
use crate::names;
use crate::project::{Folder, GAME_SETTINGS};

pub struct About {
    pub title: String,
    pub version: String,
    /// The file with the icon, and how its frames are cut.
    picture: Option<(Vec<u8>, Option<Sheet>)>,
}

impl About {
    /// # Errors
    ///
    /// If the project cannot be read, or if its settings are damaged. The game could not
    /// start with those.
    pub fn read(folder: &Folder) -> Result<About, String> {
        let (files, document) = folder.open_files()?;
        if let Some(problem) = &files.damaged().game {
            return Err(format!("{GAME_SETTINGS} is damaged: {problem}"));
        }
        let Scene { game, sheets, .. } = document.all();
        let first_title = names::title(&folder.package());
        let has_title = !game.title.trim().is_empty();
        // A picture that is missing or damaged is a finding, and no reason to stop.
        let picture = Some(&game.icon).filter(|icon| !icon.is_empty());
        let picture = picture.and_then(|icon| {
            let file = fs::read(folder.path(&Asset::Picture.path_of(icon))).ok()?;
            let sheet = sheets.iter().find(|sheet| sheet.picture == *icon).cloned();
            Some((file, sheet))
        });
        Ok(About {
            title: if has_title { game.title.clone() } else { first_title },
            version: game.version.clone(),
            picture,
        })
    }

    /// The icon with so many pixels at each side, if there is one that can be read.
    pub fn icon(&self, side: u32) -> Option<Icon> {
        let (file, sheet) = self.picture.as_ref()?;
        icon_of(file, sheet.as_ref(), side).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_tells_what_its_settings_say() {
        let root = std::env::temp_dir().join(format!("lindworm-about-{}", std::process::id()));
        let folder = Folder::create(&root, "Night garden").unwrap();
        let about = About::read(&folder).unwrap();
        assert_eq!((about.title.as_str(), about.version.as_str()), ("Night garden", ""));
        assert!(about.icon(16).is_none());

        crate::pictures::tests::write(&folder, "moth.png", 32, 16);
        let text = "lindworm-game 1\n\ntitle Moths & more\nversion 1.2\nicon moth.png\n";
        folder.write(GAME_SETTINGS, text).unwrap();
        let about = About::read(&folder).unwrap();
        assert_eq!((about.title.as_str(), about.version.as_str()), ("Moths & more", "1.2"));
        assert_eq!(about.icon(16).map(|icon| icon.pixels.len()), Some(16 * 16 * 4));

        // Without the picture, the game is still a game.
        fs::remove_file(folder.path("pictures/moth.png")).unwrap();
        assert!(About::read(&folder).unwrap().icon(16).is_none());
        folder.write(GAME_SETTINGS, "lindworm-game 1\n\nspeed 3\n").unwrap();
        let problem = About::read(&folder).err().unwrap();
        assert_eq!(problem, "game.settings is damaged: line 3: there is no such setting");
        fs::remove_dir_all(&root).unwrap();
    }
}
