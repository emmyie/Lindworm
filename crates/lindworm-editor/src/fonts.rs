//! The fonts in a project, kept as they are on the disk.

use lindworm_player::{Fonts, Media};
use lindworm_world::Part;

use crate::actions::part;
use crate::assets::{Asset, KnownFiles};
use crate::names::title;
use crate::outline::At;
use crate::project::files::name;
use crate::project::{Folder, OnDisk};
use crate::workspace::Workspace;

/// A new text gets a font with small letters.
pub fn new_text() -> Part {
    part("text", &[("font", "pixel")])
}

#[derive(Default)]
pub struct FontFiles {
    pub loaded: Fonts,
    files: KnownFiles,
}

impl FontFiles {
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.files.names()
    }

    pub fn exists(&self, name: &str) -> bool {
        self.files.exists(name)
    }

    pub fn problem(&self, name: &str) -> Option<&str> {
        self.files.problem(name)
    }

    /// Changes together with the files of this kind.
    pub fn version(&self) -> u64 {
        self.files.version()
    }

    /// Loads what is new or has changed.
    pub fn refresh(&mut self, folder: &Folder, on_disk: &OnDisk) {
        let loaded = &mut self.loaded;
        self.files.refresh(Asset::Font, folder, on_disk, |name, file| match file {
            Some(file) => loaded.add(name, file),
            None => {
                loaded.remove(name);
                Ok(())
            }
        });
    }
}

impl Workspace {
    /// What scenes and games are drawn with.
    pub fn media(&self) -> Media<'_> {
        Media { pictures: &self.pictures.loaded, fonts: &self.fonts.loaded }
    }

    /// Adds a text that is written with a font.
    pub fn add_font_object(&mut self, font: &str, at: At) {
        let file = name(font);
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        self.add_object(&title(stem), None, at, vec![part("text", &[("font", font)])]);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::pictures::tests::write;
    use crate::trial::Bench;

    const PIXEL: &[u8] = include_bytes!("../../lindworm-player/fonts/Pixel.ttf");

    /// A text with a font and a picture of its own, and code that names both.
    fn sign(name: &str) -> Bench {
        let mut bench = Bench::empty(name, "Signs");
        let workspace = &mut bench.workspace;
        fs::create_dir_all(workspace.folder.path("fonts")).unwrap();
        fs::write(workspace.folder.path("fonts/title.ttf"), PIXEL).unwrap();
        write(&workspace.folder, "coin.png", 8, 8);
        workspace.look_at_files();
        workspace.add_font_object("title.ttf", [1.0, 2.0]);
        let text = workspace.selection[0];
        let set = |field, value: &str| crate::stage::set(text, "text", field, value.to_owned());
        let changes = [set("text", "Pay 5 {coin.png}, {coin.png 0}")];
        workspace.document.apply("Write", changes);
        workspace.selection.clear();
        workspace.new_component("Shop", "src").unwrap();
        let code = "pub fn sell(text: &mut Text) {\n    text.font = \"title.ttf\".into();\n    \
                    text.say(\"5 {coin.png}\");\n}\n";
        workspace.code.current().unwrap().edit.insert(code);
        assert!(workspace.save());
        workspace.look_at_files();
        bench
    }

    fn field(workspace: &Workspace, name: &str) -> String {
        let texts = workspace.document.scene().objects.iter();
        let text = texts.filter_map(|object| object.part("text")).next().unwrap();
        text.field(name).unwrap().to_owned()
    }

    #[test]
    fn everything_follows_a_renamed_font_and_picture() {
        let mut bench = sign("rename-font");
        assert_eq!(bench.workspace.fonts.loaded.squares("title.ttf"), Some(9.0));
        assert!(bench.workspace.findings().is_empty());
        let before = bench.state();
        bench.workspace.rename_file("fonts/title.ttf", "large").unwrap();
        assert_eq!(field(&bench.workspace, "font"), "large.ttf");
        assert!(bench.workspace.code_text("shop.rs").unwrap().contains("\"large.ttf\""));
        assert!(bench.workspace.findings().is_empty());
        bench.workspace.save();
        bench.check_undo(&before);

        bench.workspace.rename_file("pictures/coin.png", "gem").unwrap();
        assert_eq!(field(&bench.workspace, "text"), "Pay 5 {gem.png}, {gem.png 0}");
        assert!(bench.workspace.code_text("shop.rs").unwrap().contains("\"5 {gem.png}\""));
        assert!(bench.workspace.findings().is_empty());
    }

    #[test]
    fn missing_and_damaged_fonts_are_found() {
        let mut bench = sign("missing-font");
        let deletion = bench.workspace.deletion("fonts").unwrap();
        assert_eq!(deletion.without_font, ["Title"]);
        assert_eq!(deletion.uses, [("shop.rs".to_owned(), 1)]);
        let deletion = bench.workspace.deletion("pictures/coin.png").unwrap();
        assert_eq!(deletion.without_picture, ["Title"]);

        let path = bench.workspace.folder.path("fonts/title.ttf");
        fs::write(&path, "no font").unwrap();
        bench.workspace.look_at_files();
        let texts = |bench: &Bench| -> Vec<String> {
            bench.workspace.findings().into_iter().map(|finding| finding.text).collect()
        };
        assert_eq!(texts(&bench), ["title.ttf cannot be used"]);
        fs::remove_file(path).unwrap();
        bench.workspace.look_at_files();
        let texts = texts(&bench);
        assert!(texts.contains(&"There is no font title.ttf".to_owned()), "{texts:?}");
    }
}
