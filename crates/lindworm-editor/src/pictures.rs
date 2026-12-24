//! The pictures in a project, kept as they are on the disk.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::SystemTime;

use lindworm_player::{Pictures, TOO_MANY};
use lindworm_world::{Part, Sheet};

use crate::actions::part;
use crate::project::{FileEntry, Folder};

/// Where they are in a project.
pub const FOLDER: &str = "pictures";

/// In pixel art of this size, a pixel is a sixteenth of a unit.
const PIXELS_PER_UNIT: f32 = 16.0;
/// The longer side of a new sprite is not larger than this.
const LARGEST_SPRITE: f32 = 4.0;
/// A picture with more frames next to each other is rather a long line.
const MOST_COLUMNS: i32 = 16;

#[derive(Default)]
pub struct PictureFiles {
    pub loaded: Pictures,
    /// When a file was changed, how large it is, and why it cannot be shown.
    known: BTreeMap<String, (Stamp, Option<String>)>,
}

type Stamp = (Option<SystemTime>, u64);

impl PictureFiles {
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.known.keys()
    }

    pub fn exists(&self, name: &str) -> bool {
        self.known.contains_key(name)
    }

    pub fn problem(&self, name: &str) -> Option<&str> {
        let problem = self.known.get(name)?.1.as_deref();
        problem.or_else(|| self.loaded.is_left_out(name).then_some(TOO_MANY))
    }

    /// Loads what is new or has changed.
    pub fn refresh(&mut self, folder: &Folder, files: &[FileEntry]) {
        let names: BTreeSet<&str> = files.iter().filter_map(picture_name).collect();
        let gone = |name: &String| !names.contains(name.as_str());
        for name in self.known.keys().filter(|name| gone(name)).cloned().collect::<Vec<_>>() {
            self.known.remove(&name);
            self.loaded.remove(&name);
        }
        for name in names {
            let path = folder.path(FOLDER).join(name);
            let Ok(data) = path.metadata() else { continue };
            let stamp = (data.modified().ok(), data.len());
            if self.known.get(name).is_some_and(|(known, _)| *known == stamp) {
                continue;
            }
            let file = fs::read(&path).map_err(|error| error.to_string());
            let problem = file.and_then(|file| self.loaded.add(name, &file)).err();
            self.known.insert(name.to_owned(), (stamp, problem));
        }
        self.loaded.arrange();
    }

    /// How a picture is most likely cut into frames. A row of squares is an
    /// animation, but two squares can as well be one wide picture.
    pub fn guess(&self, name: &str) -> Sheet {
        let columns = self.squares(name).filter(|squares| *squares > 2).unwrap_or(1);
        Sheet { columns, ..Sheet::new(name) }
    }

    /// How many squares a picture has next to each other, if it is a row of them.
    pub fn squares(&self, name: &str) -> Option<i32> {
        let [width, height] = self.loaded.size(name)?;
        let is_row = height > 0 && width % height == 0;
        let squares = i32::try_from(width / height.max(1)).ok()?;
        (is_row && (2..=MOST_COLUMNS).contains(&squares)).then_some(squares)
    }

    /// A sprite with a picture, in a size that suits it.
    pub fn sprite(&self, sheet: &Sheet) -> Part {
        let [width, height] = self.loaded.size(&sheet.picture).unwrap_or([16, 16]);
        let side = |pixels: u32, count: i32| (pixels as f32 / count as f32).max(1.0);
        let frame = [side(width, sheet.columns), side(height, sheet.rows)];
        let scale = (LARGEST_SPRITE / frame[0].max(frame[1])).min(1.0 / PIXELS_PER_UNIT);
        let size = crate::stage::vector(frame.map(|side| side * scale));
        part("sprite", &[("picture", &sheet.picture), ("size", &size)])
    }
}

/// Whether a file is one that sprites can show, by its name.
pub fn is_picture(name: &str) -> bool {
    name.to_lowercase().ends_with(".png")
}

/// The name that sprites use for a file. Nothing if it is no picture for them.
pub fn picture_name(file: &FileEntry) -> Option<&str> {
    let name = file.path.strip_prefix(FOLDER)?.strip_prefix('/')?;
    (!file.is_folder && is_picture(name)).then_some(name)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Makes a black picture.
    pub fn write(folder: &Folder, name: &str, width: u32, height: u32) {
        let path = folder.path(FOLDER).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), width, height);
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&vec![0; (width * height) as usize]).unwrap();
    }

    #[test]
    fn pictures_follow_their_files() {
        let root = std::env::temp_dir().join(format!("lindworm-pictures-{}", std::process::id()));
        let folder = Folder::create(&root, "gallery").unwrap();
        write(&folder, "walk.png", 64, 16);
        write(&folder, "sky/night.PNG", 800, 400);
        folder.write("pictures/broken.png", "no picture").unwrap();
        folder.write("pictures/notes.txt", "").unwrap();
        let mut pictures = PictureFiles::default();
        pictures.refresh(&folder, &folder.files());
        let names: Vec<&String> = pictures.names().collect();
        assert_eq!(names, ["broken.png", "sky/night.PNG", "walk.png"]);
        assert!(pictures.problem("broken.png").is_some_and(|text| text.contains("no PNG file")));
        assert_eq!(pictures.problem("walk.png"), None);

        let walk = pictures.guess("walk.png");
        assert_eq!(walk.columns, 4);
        assert_eq!(pictures.sprite(&walk).field("size"), Some("1 1"));
        let night = pictures.guess("sky/night.PNG");
        assert!(night.is_plain(), "it may well be one wide picture");
        assert_eq!(pictures.squares("sky/night.PNG"), Some(2));
        assert_eq!(pictures.sprite(&night).field("size"), Some("4 2"));

        write(&folder, "walk.png", 32, 32);
        fs::remove_file(folder.path("pictures/broken.png")).unwrap();
        pictures.refresh(&folder, &folder.files());
        assert_eq!(pictures.loaded.size("walk.png"), Some([32, 32]));
        assert_eq!(pictures.names().count(), 2);
        fs::remove_dir_all(&root).unwrap();
    }
}
