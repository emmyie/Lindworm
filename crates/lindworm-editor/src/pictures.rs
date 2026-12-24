//! The pictures in a project, kept as they are on the disk.

use std::collections::BTreeMap;
use std::fs;
use std::time::SystemTime;

use lindworm_player::Pictures;
use lindworm_world::Part;

use crate::actions::part;
use crate::project::{FileEntry, Folder};

/// Where they are in a project.
pub const FOLDER: &str = "pictures";

/// In pixel art of this size, a pixel is a sixteenth of a unit.
const PIXELS_PER_UNIT: f32 = 16.0;
/// The longer side of a new sprite is not larger than this.
const LARGEST_SPRITE: f32 = 4.0;
/// A picture with more frames next to each other is rather a long line.
const MOST_COLUMNS: u32 = 16;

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

    pub fn problem(&self, name: &str) -> Option<&str> {
        self.known.get(name)?.1.as_deref()
    }

    /// Loads what is new or has changed.
    pub fn refresh(&mut self, folder: &Folder, files: &[FileEntry]) {
        let names: Vec<&str> = files.iter().filter_map(picture_name).collect();
        let gone = |name: &String| !names.contains(&name.as_str());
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
    }

    /// A sprite with this picture, in a size that suits it. A picture that is a row
    /// of squares is most likely an animation.
    pub fn sprite(&self, name: &str) -> Part {
        let [width, height] = self.loaded.size(name).unwrap_or([16, 16]).map(|side| side.max(1));
        let squares = width / height;
        let is_row = width % height == 0 && (2..=MOST_COLUMNS).contains(&squares);
        let columns = if is_row { squares } else { 1 };
        let frame = [(width / columns) as f32, height as f32];
        let scale = (LARGEST_SPRITE / frame[0].max(frame[1])).min(1.0 / PIXELS_PER_UNIT);
        let size = crate::stage::vector(frame.map(|side| side * scale));
        let columns = columns.to_string();
        let mut fields = vec![("picture", name), ("size", size.as_str())];
        if is_row {
            fields.push(("columns", &columns));
        }
        part("sprite", &fields)
    }
}

/// The name that sprites use for a file. Nothing if it is no picture for them.
pub fn picture_name(file: &FileEntry) -> Option<&str> {
    let name = file.path.strip_prefix(FOLDER)?.strip_prefix('/')?;
    (!file.is_folder && name.to_lowercase().ends_with(".png")).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Folder, name: &str, width: u32, height: u32) {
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

        let has = |name: &str, field: &str, value: &str| {
            assert_eq!(pictures.sprite(name).field(field), Some(value), "{field} of {name}");
        };
        has("walk.png", "columns", "4");
        has("walk.png", "size", "1 1");
        has("sky/night.PNG", "columns", "2");
        has("sky/night.PNG", "size", "4 4");

        write(&folder, "walk.png", 32, 32);
        fs::remove_file(folder.path("pictures/broken.png")).unwrap();
        pictures.refresh(&folder, &folder.files());
        assert_eq!(pictures.loaded.size("walk.png"), Some([32, 32]));
        assert_eq!(pictures.names().count(), 2);
        fs::remove_dir_all(&root).unwrap();
    }
}
