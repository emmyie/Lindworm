//! What was taken over from a map, in a file in the folder `imports`: where the map is,
//! which object of it is which one here, and what it said then.
//!
//! ```text
//! lindworm-import 1
//! source ../maps/island.tmx
//! map island
//! scene island
//! object 3fa91c02 layer:1
//! picture 9f86d081884c7d65 tiles.png <tab> tileset:ground
//!
//! lindworm-scene 1
//! ...
//! ```

use std::fs;
use std::path::{Component, Path, PathBuf};

use lindworm_document::Document;
use lindworm_world::Scene;

use super::IMPORTS;
use crate::project::Folder;

const HEADER: &str = "lindworm-import 1";
/// The first line of the scene after the header.
const SCENE: &str = "lindworm-scene 1";

#[derive(Debug, PartialEq)]
pub struct Record {
    /// The path of the map, from the project if it is near.
    pub source: String,
    /// Which map of the file it is, such as a level of LDtk.
    pub map: String,
    /// The scene it was taken into. It may have been renamed since.
    pub scene: String,
    /// Which object is which of the map.
    pub ids: Vec<(String, u32)>,
    pub pictures: Vec<PictureRecord>,
    /// The scene as the map made it.
    pub base: Scene,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureRecord {
    /// The name in the folder `pictures`.
    pub file: String,
    /// Of what was written, to notice if it was changed here.
    pub hash: u64,
    /// What it was made of.
    pub tileset: String,
}

impl Record {
    /// The scene that holds most of the objects, or else the one with its name. Objects
    /// have random ids, so a renamed scene is found as well.
    pub fn scene_in<'a>(&self, document: &'a Document) -> Option<&'a str> {
        let shared =
            |scene: &Scene| self.ids.iter().filter(|(_, id)| scene.get(*id).is_some()).count();
        let best = document.scenes().map(|(name, scene)| (shared(scene), name));
        let best = best.filter(|(count, _)| *count > 0).max_by_key(|(count, _)| *count);
        let named = || document.scenes().find(|(name, _)| *name == self.scene);
        best.map(|(_, name)| name).or_else(|| named().map(|(name, _)| name))
    }

    pub fn write(&self) -> String {
        let Record { source, map, scene, ids, pictures, base } = self;
        let mut text = format!("{HEADER}\nsource {source}\nmap {map}\nscene {scene}\n");
        for (key, id) in ids {
            text.push_str(&format!("object {id:08x} {key}\n"));
        }
        for PictureRecord { file, hash, tileset } in pictures {
            text.push_str(&format!("picture {hash:016x} {file}\t{tileset}\n"));
        }
        format!("{text}\n{}", base.write())
    }

    pub fn parse(text: &str) -> Option<Record> {
        let (header, base) = text.split_once(SCENE)?;
        let base = Scene::parse(&format!("{SCENE}{base}")).ok()?;
        Some(Record { base, ..Record::parse_header(header)? })
    }

    /// All but the scene, which can be large.
    fn parse_header(header: &str) -> Option<Record> {
        let mut lines = header.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut record = Record {
            source: String::new(),
            map: String::new(),
            scene: String::new(),
            ids: Vec::new(),
            pictures: Vec::new(),
            base: Scene::default(),
        };
        for line in lines.filter(|line| !line.is_empty()) {
            let (word, rest) = line.split_once(' ')?;
            match word {
                "source" => rest.clone_into(&mut record.source),
                "map" => rest.clone_into(&mut record.map),
                "scene" => rest.clone_into(&mut record.scene),
                "object" => {
                    let (id, key) = rest.split_once(' ')?;
                    record.ids.push((key.to_owned(), u32::from_str_radix(id, 16).ok()?));
                }
                "picture" => {
                    let (hash, rest) = rest.split_once(' ')?;
                    let (file, tileset) = rest.split_once('\t')?;
                    let hash = u64::from_str_radix(hash, 16).ok()?;
                    let (file, tileset) = (file.to_owned(), tileset.to_owned());
                    // Importing writes to this name, so it must not lead anywhere else.
                    if is_plain_name(&file) {
                        record.pictures.push(PictureRecord { file, hash, tileset });
                    }
                }
                _ => return None,
            }
        }
        Some(record)
    }
}

/// Whether a name is that of a file right in a folder. Windows also cuts a name at a dot or
/// a space at its end, reads a colon as another stream of the file, and gives the names of
/// its devices to every folder, so those lead somewhere else as well.
fn is_plain_name(file: &str) -> bool {
    let plain = !file.contains(['/', '\\', ':'])
        && !matches!(file, "" | "." | "..")
        && !file.ends_with(['.', ' ']);
    let device = file.split('.').next().unwrap_or(file).to_ascii_uppercase();
    let number = device.strip_prefix("COM").or_else(|| device.strip_prefix("LPT"));
    let is_device = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || number.is_some_and(|number| number.parse::<u32>().is_ok_and(|n| (1..=9).contains(&n)));
    plain && !is_device
}

/// All records of a project with their paths. Files that cannot be read are left alone.
pub fn all(folder: &Folder) -> Vec<(String, Record)> {
    let Ok(entries) = fs::read_dir(folder.path(IMPORTS)) else { return Vec::new() };
    let mut found: Vec<(String, Record)> = entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let path = format!("{IMPORTS}/{name}");
            let record = Record::parse(&folder.read(&path).ok()?)?;
            name.ends_with(".import").then_some((path, record))
        })
        .collect();
    found.sort_by(|(one, _), (other, _)| one.cmp(other));
    found
}

/// The records without their scenes, to know quickly what came from where.
pub fn headers(folder: &Folder) -> Vec<Record> {
    let Ok(entries) = fs::read_dir(folder.path(IMPORTS)) else { return Vec::new() };
    let paths = entries.filter_map(|entry| Some(entry.ok()?.path()));
    let records = paths.filter(|path| path.extension().is_some_and(|ending| ending == "import"));
    records
        .filter_map(|path| {
            let text = fs::read_to_string(path).ok()?;
            Record::parse_header(text.split_once(SCENE)?.0)
        })
        .collect()
}

/// The way from the project to a file, with `/`.
pub fn relative(folder: &Folder, file: &Path) -> String {
    let full = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let (root, file) = (full(&folder.path("")), full(file));
    let root: Vec<Component> = root.components().collect();
    let of_file: Vec<Component> = file.components().collect();
    let shared = root.iter().zip(&of_file).take_while(|(one, other)| one == other).count();
    // Another drive on Windows.
    if shared == 0 {
        return file.to_string_lossy().into_owned();
    }
    let up = std::iter::repeat_n("..".to_owned(), root.len() - shared);
    let down = of_file[shared..].iter().map(|part| part.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}

pub fn resolve(folder: &Folder, source: &str) -> PathBuf {
    let source = Path::new(source);
    if source.is_absolute() { source.to_owned() } else { folder.path("").join(source) }
}

/// FNV-1a, which is enough to notice a change.
pub fn hash(content: &[u8]) -> u64 {
    let step = |hash: u64, byte: &u8| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    content.iter().fold(0xcbf2_9ce4_8422_2325, step)
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Part, SceneObject};

    use super::*;

    #[test]
    fn a_picture_name_that_leads_out_of_the_folder_is_left_out() {
        let names = [
            "../../x.png",
            "..",
            ".. ",
            "a/b.png",
            "a\\b.png",
            "a:b.png",
            "con",
            "NUL.txt",
            "COM1",
            "lpt9.png",
            "tiles.",
            "tiles.png",
        ];
        let lines = names.map(|name| format!("picture 0000000000000000 {name}\ttileset:a\n"));
        let header = format!("{HEADER}\n{}", lines.concat());
        let record = Record::parse_header(&header).expect("a record");
        let kept: Vec<&str> = record.pictures.iter().map(|picture| picture.file.as_str()).collect();
        assert_eq!(kept, ["tiles.png"]);
    }

    #[test]
    fn a_record_is_read_as_it_was_written() {
        let part = Part {
            component: "text".to_owned(),
            fields: vec![("text".to_owned(), "two\nlines".to_owned())],
        };
        let object = SceneObject {
            id: 0x3fa9_1c02,
            name: "A sign".to_owned(),
            from: None,
            parent: None,
            parts: vec![part],
        };
        let record = Record {
            source: "../maps/my island.tmx".to_owned(),
            map: "my island".to_owned(),
            scene: "my island 2".to_owned(),
            ids: vec![("layer:1/big rocks".to_owned(), 0x3fa9_1c02)],
            pictures: vec![PictureRecord {
                file: "big rocks.png".to_owned(),
                hash: hash(b"picture"),
                tileset: "tileset:big rocks".to_owned(),
            }],
            base: Scene { objects: vec![object], ..Scene::default() },
        };
        assert_eq!(Record::parse(&record.write()), Some(record));
    }
}
