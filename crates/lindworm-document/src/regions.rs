//! The region files of levels. In the document each level is in one piece: they are read into
//! it, and written from it again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use std::{fs, io};

use lindworm_world::{MAIN, Region, RegionKey, Scene, join, split};

use crate::Document;
use crate::file::{Content, Damaged, NewFile, Texts, find_files, naming, read_text};

/// What the folder of the regions of a level ends with.
const FOLDER: &str = ".regions";
/// And each file in it.
const FILE: &str = ".region";

/// The text of each region file, by names such as `island.regions/3_-2`.
pub(crate) type RegionTexts = BTreeMap<String, Arc<Content>>;

/// Which level a region file belongs to.
pub(crate) fn level_of(name: &str) -> Option<&str> {
    name.rsplit_once('/')?.0.strip_suffix(FOLDER)
}

fn key_of(name: &str) -> Option<RegionKey> {
    RegionKey::from_name(name.rsplit_once('/')?.1)
}

/// The region files of this level.
pub(crate) fn of<'a>(
    texts: &'a RegionTexts,
    level: &str,
) -> impl Iterator<Item = (&'a String, &'a Arc<Content>)> {
    let folder = format!("{level}{FOLDER}/");
    let after = texts.range(folder.clone()..);
    let in_folder = after.take_while(move |(name, _)| name.starts_with(&folder));
    in_folder.filter(move |(name, _)| level_of(name) == Some(level))
}

/// When a file was written, and how long it is.
type Stamp = (Option<SystemTime>, u64);

/// What was read, so that only files that changed are read again. A large world has many.
#[derive(Default)]
pub(crate) struct Cache(BTreeMap<String, (Stamp, Arc<Content>)>);

impl Cache {
    pub fn read(&mut self, scenes: &Path) -> io::Result<RegionTexts> {
        let mut found = BTreeMap::new();
        for (name, path) in find_files(scenes, FILE)? {
            // Another file with this ending is none of ours.
            if level_of(&name).is_none() || key_of(&name).is_none() {
                continue;
            }
            let data = fs::metadata(&path).map_err(|error| naming(&path, &error))?;
            let stamp = (data.modified().ok(), data.len());
            let same = self.0.remove(&name).filter(|(known, _)| *known == stamp);
            let content = match same {
                Some((_, content)) => content,
                None => Arc::new(read_text(&path)?),
            };
            found.insert(name, (stamp, content));
        }
        self.0 = found;
        Ok(self.0.iter().map(|(name, (_, content))| (name.clone(), content.clone())).collect())
    }
}

/// Puts what the region files have into their levels. Returns the levels where that is not
/// possible, and why.
pub(crate) fn join_into(all: &mut Scene, texts: &RegionTexts) -> Vec<(String, String)> {
    let mut problems = Vec::new();
    for (name, level) in &mut all.others {
        if of(texts, name).next().is_none() {
            continue;
        }
        if level.regions == 0 {
            // Saving it like this would remove them.
            let problem = format!("there is a folder {name}{FOLDER}, but no line `regions`");
            problems.push((name.clone(), problem));
            continue;
        }
        match parsed(of(texts, name)) {
            Ok(regions) => {
                let own = std::mem::take(&mut level.objects);
                let (objects, lost) = join(own, regions.into_values());
                level.objects = objects;
                if let Some(map) = lost.first() {
                    let problem =
                        format!("its regions have tiles of a map {map:08x} that it lacks");
                    problems.push((name.clone(), problem));
                }
            }
            Err(problem) => problems.push((name.clone(), problem)),
        }
    }
    problems
}

/// The regions that these files stand for, in the order of their keys.
fn parsed<'a>(
    files: impl Iterator<Item = (&'a String, &'a Arc<Content>)>,
) -> Result<BTreeMap<RegionKey, Region>, String> {
    let mut regions = BTreeMap::new();
    for (name, content) in files {
        let region =
            content.as_ref().as_ref().map_err(|problem| format!("{name}{FILE}, {problem}"))?;
        let region = Region::parse(region);
        let region = region.map_err(|error| format!("{name}{FILE}, {error}"))?;
        regions.extend(key_of(name).map(|key| (key, region)));
    }
    Ok(regions)
}

/// The text of each scene file, and of each region file, by their names.
pub(crate) fn divide(document: &Document) -> (Vec<(String, String)>, BTreeMap<String, String>) {
    let all = document.all();
    let mut scenes = Vec::new();
    let mut files = BTreeMap::new();
    for (name, scene) in document.scenes() {
        if name == MAIN || scene.regions == 0 {
            scenes.push((name.to_owned(), scene.write_objects()));
            continue;
        }
        let (own, regions) = split(all, scene);
        let level = Scene { objects: own, regions: scene.regions, ..Scene::default() };
        scenes.push((name.to_owned(), level.write_objects()));
        for (key, region) in regions {
            files.insert(format!("{name}{FOLDER}/{}", key.name()), region.write());
        }
    }
    (scenes, files)
}

/// What saving does to the region files.
pub(crate) struct Changes {
    /// Those that have to be written, with their new text.
    written: Vec<(String, String, NewFile)>,
    unneeded: Vec<String>,
}

fn path_of(scenes: &Path, name: &str) -> PathBuf {
    scenes.join(format!("{name}{FILE}"))
}

/// Finds what is to do, and writes the new files without putting them in place.
pub(crate) fn prepare(
    scenes: &Path,
    wanted: BTreeMap<String, String>,
    known: &Texts,
    damaged: &Damaged,
) -> io::Result<Changes> {
    let mut old = find_files(scenes, FILE)?.into_iter().collect::<BTreeMap<_, _>>();
    let mut changes = Changes { written: Vec::new(), unneeded: Vec::new() };
    for (name, text) in wanted {
        let is_there = old.remove(&name).is_some();
        let same = known.regions().get(&name).filter(|_| is_there);
        // A file that says the same in another way stays as it is.
        let is_same = same.and_then(|content| content.as_ref().as_ref().ok()).is_some_and(|old| {
            *old == text || Region::parse(old).is_ok_and(|old| old.write() == text)
        });
        if !is_same {
            let path = path_of(scenes, &name);
            let file = NewFile::write(&path, text.as_bytes());
            let file = file.map_err(|error| naming(&path, &error))?;
            changes.written.push((name, text, file));
        }
    }
    let had_level = |level: &str| known.scene_names().any(|scene| scene == level);
    for name in old.into_keys() {
        let Some(level) = level_of(&name).filter(|_| key_of(&name).is_some()) else { continue };
        // Those of a damaged level are kept to be repaired, those without a level were never
        // read, and one that another program made just now is not ours to remove.
        let is_ours = had_level(level) && !damaged.scenes.contains_key(level);
        if is_ours && known.regions().contains_key(&name) {
            changes.unneeded.push(name);
        }
    }
    Ok(changes)
}

impl Changes {
    pub fn put(&mut self, known: &mut RegionTexts) -> io::Result<()> {
        for (name, text, file) in self.written.drain(..) {
            file.put()?;
            known.insert(name, Arc::new(Ok(text)));
        }
        Ok(())
    }

    pub fn remove(self, scenes: &Path, known: &mut RegionTexts) -> io::Result<()> {
        for name in self.unneeded {
            let path = path_of(scenes, &name);
            fs::remove_file(&path).map_err(|error| naming(&path, &error))?;
            known.remove(&name);
            // Only works once the folder is empty.
            _ = path.parent().map(fs::remove_dir);
        }
        Ok(())
    }
}
