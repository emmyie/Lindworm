//! Takes maps of Tiled and LDtk into a project: each map becomes an ordinary scene, with
//! maps of tiles, objects and pictures.
//!
//! What was taken over is written down in the folder `imports`. Reading a map again then
//! changes only what nobody changed here since, see [`merge`].

mod build;
mod editor;
mod ldtk;
mod merge;
mod model;
mod picture;
mod record;
#[cfg(test)]
mod tests;
mod tiled;
mod unpack;
mod xml;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use lindworm_document::{Change, Document};
use lindworm_link::ComponentInfo;
use lindworm_world::{Grid, MAIN, Scene, SceneObject, Sheet};

use crate::filing::checked_name;
use crate::project::{FileChange, Folder};
use build::{Build, Keyed, Placed};
use model::{Content, Outline, Source};
use record::{PictureRecord, Record};

/// Where the records of what was taken over are.
pub const IMPORTS: &str = "imports";

/// What the project has, to fit the maps into.
pub struct Project<'a> {
    pub folder: &'a Folder,
    pub document: &'a Document,
    pub components: &'a [ComponentInfo],
    /// Scenes whose files cannot be read, which must not be written over.
    pub damaged: Vec<String>,
}

/// What taking a map over changes, all at once.
#[derive(Debug)]
pub struct Plan {
    pub files: Vec<FileChange>,
    pub changes: Vec<Change>,
    /// The scenes that the maps are in now.
    pub scenes: Vec<String>,
    /// What was not taken over, and what stayed as it is here.
    pub notes: Vec<String>,
}

/// Whether a file is a map that can be taken over.
pub fn is_map(file: &Path) -> bool {
    let ending = file.extension().map(|ending| ending.to_string_lossy().to_lowercase());
    match ending.as_deref() {
        Some("tmx" | "tmj" | "ldtk") => true,
        // Other programs write JSON as well.
        Some("json") => kind_of_json(file).is_some(),
        _ => false,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Json {
    Tiled,
    Ldtk,
}

fn kind_of_json(file: &Path) -> Option<Json> {
    let value: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let is_tiled = value["tilesets"].is_array() && value["layers"].is_array();
    let is_ldtk = value["levels"].is_array() && value["defs"].is_object();
    is_tiled.then_some(Json::Tiled).or_else(|| is_ldtk.then_some(Json::Ldtk))
}

fn read(file: &Path) -> Result<Source, String> {
    let ending = file.extension().map(|ending| ending.to_string_lossy().to_lowercase());
    match ending.as_deref() {
        Some("ldtk") => ldtk::read(file),
        Some("json") if kind_of_json(file) == Some(Json::Ldtk) => ldtk::read(file),
        _ => tiled::read(file),
    }
}

/// The map that the objects of a scene came from, if they came from one.
pub fn source_of(folder: &Folder, document: &Document, scene: &str) -> Option<PathBuf> {
    let headers = record::headers(folder);
    let found = headers.iter().find(|record| record.scene_in(document) == Some(scene));
    found.map(|record| record::resolve(folder, &record.source))
}

/// What taking over a map changes. Nothing is changed yet.
pub fn plan(project: &Project, file: &Path) -> Result<Plan, String> {
    let source = read(file)?;
    let from = record::relative(project.folder, file);
    let records = record::all(project.folder);
    let of_this: Vec<&(String, Record)> =
        records.iter().filter(|(_, record)| record.source == from).collect();
    let mut plan = Plan { files: vec![], changes: vec![], scenes: vec![], notes: vec![] };
    let pictures = Pictures::place(project, &source, &of_this, &mut plan)?;
    let mut names = Names::of(project);
    let mut unmatched = BTreeSet::new();
    let mut unused = BTreeSet::new();
    for map in &source.maps {
        let earlier = of_this.iter().find(|(_, record)| record.map == map.name);
        let scene = match earlier {
            Some((_, record)) => match record.scene_in(project.document) {
                Some(scene) => Some(scene.to_owned()),
                None => {
                    plan.notes.push(format!(
                        "the scene of {} was deleted here; delete its file in {IMPORTS} to get \
                         it back",
                        map.name
                    ));
                    continue;
                }
            },
            None => None,
        };
        let ours = scene.as_deref().and_then(|name| project.document.get(name));
        let base = earlier.map(|(_, record)| &record.base);
        let ids: HashMap<String, u32> =
            earlier.map(|(_, record)| record.ids.iter().cloned().collect()).unwrap_or_default();
        let taken: HashSet<u32> = ours
            .iter()
            .flat_map(|scene| scene.objects.iter().map(|object| object.id))
            .chain(ids.values().copied())
            .collect();
        let mut build = Build {
            all: project.document.all(),
            components: project.components,
            tilesets: &pictures.tilesets,
            pictures: &pictures.images,
            ids,
            taken,
            unmatched: BTreeSet::new(),
            unused: BTreeSet::new(),
        };
        let made = build.map(map);
        unmatched.append(&mut build.unmatched);
        unused.append(&mut build.unused);
        let theirs: Vec<SceneObject> = made.iter().map(|(_, object)| object.clone()).collect();
        let name = match scene {
            Some(name) => {
                update(&mut plan, &name, ours, base, &theirs);
                name
            }
            None => {
                let name = names.free(&map.name);
                let scene = Scene { objects: theirs.clone(), ..Scene::default() };
                let scene = Box::new(scene);
                plan.changes.push(Change::AddScene { name: name.clone(), scene });
                name
            }
        };
        let file = earlier.map(|(file, _)| file.clone());
        let file = file.unwrap_or_else(|| names.record(file_stem(Path::new(&from)), &map.name));
        let record = Record {
            source: from.clone(),
            map: map.name.clone(),
            scene: name.clone(),
            ids: keys(&made),
            pictures: pictures.records.clone(),
            base: Scene {
                objects: theirs,
                sheets: pictures.sheets_of_source(),
                ..Scene::default()
            },
        };
        let before = project.folder.read(&file).ok();
        let after = record.write();
        if before.as_ref() != Some(&after) {
            plan.files.push(FileChange::Write { path: file, before, after });
        }
        plan.scenes.push(name);
    }
    make_folders(project.folder, &mut plan.files);
    plan.notes.splice(0..0, source.notes.iter().cloned());
    if !unmatched.is_empty() {
        let classes: Vec<String> = unmatched.into_iter().collect();
        plan.notes.push(format!(
            "no scene is called {}: their objects became what they look like",
            classes.join(", ")
        ));
    }
    if !unused.is_empty() {
        let fields: Vec<String> = unused.into_iter().collect();
        plan.notes.push(format!("no field takes {}", fields.join(", ")));
    }
    Ok(plan)
}

/// Makes the folders that are not there yet, as steps of their own, so that undo takes
/// them away as well.
fn make_folders(folder: &Folder, files: &mut Vec<FileChange>) {
    for name in [IMPORTS, "pictures"] {
        let is_used = files.iter().any(|change| match change {
            FileChange::Write { path, .. } | FileChange::Add { path, .. } => {
                path.starts_with(&format!("{name}/"))
            }
            _ => false,
        });
        if is_used && !folder.path(name).exists() {
            files.insert(0, FileChange::MakeFolder { path: name.to_owned() });
        }
    }
}

fn keys(made: &[Keyed]) -> Vec<(String, u32)> {
    made.iter().map(|(key, object)| (key.clone(), object.id)).collect()
}

/// Changes a scene that the map was taken into before.
fn update(
    plan: &mut Plan,
    name: &str,
    ours: Option<&Scene>,
    base: Option<&Scene>,
    theirs: &[SceneObject],
) {
    let ours = ours.map_or(&[][..], |scene| &scene.objects);
    let base = base.map_or(&[][..], |scene| &scene.objects);
    let merged = merge::objects(base, ours, theirs);
    plan.notes.extend(merged.kept.into_iter().map(|kept| format!("{name}: {kept}")));
    if merged.objects != ours {
        let removed = ours.iter().map(|object| object.id).collect();
        let inserted = merged.objects.into_iter().enumerate().collect();
        let changes = vec![Change::Remove(removed), Change::Insert(inserted)];
        plan.changes.push(Change::In { scene: name.to_owned(), changes });
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// A name that a file or scene can have.
fn usable(name: &str) -> String {
    let name: String = name
        .chars()
        .map(
            |letter| {
                if "/\\:\"<>|?*".contains(letter) || letter.is_control() { '-' } else { letter }
            },
        )
        .collect();
    let name = name.trim().trim_start_matches('.').trim();
    checked_name(name).map_or_else(|_| "map".to_owned(), str::to_owned)
}

/// The names of scenes and records that are taken.
struct Names<'a> {
    folder: &'a Folder,
    scenes: HashSet<String>,
    records: HashSet<String>,
}

impl<'a> Names<'a> {
    fn of(project: &Project<'a>) -> Names<'a> {
        let scenes = project.document.scenes().map(|(name, _)| name.to_lowercase());
        let damaged = project.damaged.iter().map(|name| name.to_lowercase());
        let scenes = scenes.chain(damaged).chain([MAIN.to_owned()]).collect();
        Names { folder: project.folder, scenes, records: HashSet::new() }
    }

    fn free(&mut self, wanted: &str) -> String {
        let wanted = usable(wanted);
        let mut names =
            std::iter::once(wanted.clone()).chain((2..).map(|number| format!("{wanted} {number}")));
        let name = names.find(|name| !self.scenes.contains(&name.to_lowercase()));
        let name = name.expect("the search only ends with a name");
        self.scenes.insert(name.to_lowercase());
        name
    }

    fn record(&mut self, source: String, map: &str) -> String {
        let wanted = if source == map { usable(map) } else { usable(&format!("{source}-{map}")) };
        let mut names = std::iter::once(wanted.clone())
            .chain((2..).map(|number| format!("{wanted} {number}")))
            .map(|name| format!("{IMPORTS}/{name}.import"));
        let found = names.find(|path| {
            !self.folder.path(path).exists() && !self.records.contains(&path.to_lowercase())
        });
        let found = found.expect("the search only ends with a name");
        self.records.insert(found.to_lowercase());
        found
    }
}

/// The pictures that the maps need, and how they are cut.
#[derive(Default)]
struct Pictures {
    tilesets: BTreeMap<usize, Placed>,
    /// The pictures of picture layers, by the file they came from.
    images: BTreeMap<PathBuf, String>,
    /// The sheets as the source has them, for the record.
    sheets: Vec<Sheet>,
    records: Vec<PictureRecord>,
    /// What is about to be written, by name.
    planned: BTreeMap<String, Vec<u8>>,
    /// How each tileset is cut, by its key in the records.
    cuts: BTreeMap<String, Sheet>,
}

impl Pictures {
    fn place(
        project: &Project,
        source: &Source,
        earlier: &[&(String, Record)],
        plan: &mut Plan,
    ) -> Result<Pictures, String> {
        let mut pictures = Pictures::default();
        let records = || earlier.iter().flat_map(|(_, record)| &record.pictures);
        let bases = || earlier.iter().flat_map(|(_, record)| &record.base.sheets);
        for (set, grid) in used_tilesets(source) {
            let tileset = &source.tilesets[set];
            let cut = match picture::of(&tileset.pictures) {
                Ok(cut) => cut,
                Err(problem) => {
                    plan.notes.push(format!("{} is left out: {problem}", tileset.name));
                    continue;
                }
            };
            if cut.left_out {
                plan.notes
                    .push(format!("{} has more tiles than fit into one picture", tileset.name));
            }
            let mut theirs = Sheet {
                columns: cut.columns,
                rows: cut.rows,
                grid,
                ground: tileset.ground,
                forms: tileset.forms.clone(),
                motions: tileset.motions.clone(),
                ..Sheet::new("")
            };
            let file = tileset.pictures.first_file();
            let file = file.map(|file| record::relative(project.folder, file));
            let key = one_line(&format!("tileset:{} {}", tileset.name, file.unwrap_or_default()));
            let key = pictures.key_for(key, &theirs);
            let old = records().find(|record| record.tileset == key);
            let wanted = wanted_name(&tileset.pictures, &tileset.name);
            // A picture that is cut in another way, here or by a tileset before, is
            // another one.
            let taken = pictures.sheets.clone();
            let fits = |name: &str| {
                let is_the_same = |sheet: &Sheet| {
                    sheet.picture != name
                        || *sheet == Sheet { picture: name.into(), ..theirs.clone() }
                };
                let is_new = project.document.all().sheet(name).is_none_or(|sheet| {
                    (sheet.columns, sheet.rows, sheet.grid) == (cut.columns, cut.rows, grid)
                });
                is_new && taken.iter().all(is_the_same)
            };
            let name = pictures.add(project.folder, key, &wanted, cut.file, old, fits, plan);
            theirs.picture.clone_from(&name);
            let base = bases().find(|sheet| sheet.picture == name);
            let merged = match project.document.all().sheet(&name) {
                Some(ours) => merge::sheet(base, ours, &theirs),
                None => theirs.clone(),
            };
            let current = project.document.all().sheet(&name);
            if current != Some(&merged) && !(current.is_none() && merged.is_plain()) {
                let change =
                    Change::SetSheet { picture: name.clone(), sheet: Some(merged.clone()) };
                plan.changes.push(change);
            }
            pictures.sheets.retain(|sheet| sheet.picture != name);
            pictures.sheets.push(theirs);
            pictures.tilesets.insert(set, Placed { picture: name });
        }
        for map in &source.maps {
            for layer in &map.layers {
                let Content::Picture { file, .. } = &layer.content else { continue };
                if pictures.images.contains_key(file) {
                    continue;
                }
                let content =
                    fs::read(file).map_err(|error| format!("{}: {error}", model::file_name(file)));
                let key = one_line(&format!("image:{}", record::relative(project.folder, file)));
                let old = records().find(|record| record.tileset == key);
                let name = file_stem(file);
                let name = pictures.add(project.folder, key, &name, content?, old, |_| true, plan);
                pictures.images.insert(file.clone(), name);
            }
        }
        Ok(pictures)
    }

    /// The key of a tileset in the records, which is its own: a tileset with the same
    /// name and picture as one before, but cut in another way, gets a number.
    fn key_for(&mut self, wanted: String, cut: &Sheet) -> String {
        let mut keys = std::iter::once(wanted.clone())
            .chain((2..).map(|number| format!("{wanted} #{number}")));
        let key = keys.find(|key| self.cuts.get(key).is_none_or(|taken| taken == cut));
        let key = key.expect("the search only ends with a key");
        self.cuts.insert(key.clone(), cut.clone());
        key
    }

    /// Brings a picture into the folder `pictures`, and returns its name there.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        folder: &Folder,
        key: String,
        wanted: &str,
        content: Vec<u8>,
        old: Option<&PictureRecord>,
        fits: impl Fn(&str) -> bool,
        plan: &mut Plan,
    ) -> String {
        let hash = record::hash(&content);
        let path_of = |name: &str| format!("pictures/{name}");
        let current = |name: &str| fs::read(folder.path(&path_of(name))).ok();
        let name = match old {
            // The same as last time, unless it was changed here.
            Some(old) => {
                let name = old.file.clone();
                match current(&name) {
                    _ if self.planned.contains_key(&name) => {}
                    None => self.write(&name, None, content, plan),
                    Some(now) if now == content => {}
                    Some(now) if record::hash(&now) == old.hash => {
                        self.write(&name, Some(now), content, plan);
                    }
                    Some(_) => {
                        plan.notes.push(format!("{name} was changed here and stays as it is"));
                    }
                }
                name
            }
            None => {
                let wanted = usable(wanted);
                let mut names = std::iter::once(format!("{wanted}.png"))
                    .chain((2..).map(|number| format!("{wanted}-{number}.png")));
                let name = names.find(|name| {
                    let there = self.planned.get(name).cloned().or_else(|| current(name));
                    there.is_none_or(|there| there == content && fits(name))
                });
                let name = name.expect("the search only ends with a name");
                if !self.planned.contains_key(&name) && current(&name).is_none() {
                    self.write(&name, None, content, plan);
                }
                name
            }
        };
        self.records.retain(|record| record.tileset != key);
        self.records.push(PictureRecord { file: name.clone(), hash, tileset: key });
        name
    }

    fn write(&mut self, name: &str, before: Option<Vec<u8>>, content: Vec<u8>, plan: &mut Plan) {
        let path = format!("pictures/{name}");
        self.planned.insert(name.to_owned(), content.clone());
        plan.files.push(match before {
            Some(before) => FileChange::Replace { path, before, after: content },
            None => FileChange::Add { path, content },
        });
    }

    fn sheets_of_source(&self) -> Vec<Sheet> {
        let mut sheets = self.sheets.clone();
        sheets.retain(|sheet| !sheet.is_plain());
        sheets.sort_by(|one, other| one.picture.cmp(&other.picture));
        sheets
    }
}

/// The tilesets that tiles or objects show, with the grid of the maps that they are in.
/// A key in a record is the rest of a line.
fn one_line(key: &str) -> String {
    key.replace(['\t', '\n', '\r'], " ")
}

fn used_tilesets(source: &Source) -> BTreeMap<usize, Grid> {
    let mut used = BTreeMap::new();
    let layers = source.maps.iter().flat_map(|map| &map.layers);
    for layer in layers {
        match &layer.content {
            Content::Tiles(tiles) => {
                used.insert(tiles.tileset, tiles.grid);
            }
            Content::Objects(objects) => {
                for object in objects {
                    if let Outline::Tile { tileset, .. } = object.form {
                        used.entry(tileset).or_insert(Grid::Square);
                    }
                }
            }
            Content::Picture { .. } => {}
        }
    }
    used
}

/// The name of the picture of a tileset: that of its file if it has one.
fn wanted_name(pictures: &model::Pictures, tileset: &str) -> String {
    match pictures {
        model::Pictures::Cut { file, .. } => file_stem(file),
        _ => tileset.to_owned(),
    }
}

#[cfg(test)]
pub fn test_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}
