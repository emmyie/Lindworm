//! Where the regions of levels come from: the files in the folder `scenes` of a project, or a
//! pack of them that an export has beside its program.

use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lindworm_world::{Land, LandRef, Region, RegionKey, Scene, between};

/// The folder of the regions of a level ends with this.
const FOLDER: &str = ".regions";
/// And each file in it with this.
const FILE: &str = ".region";
const MAGIC: &[u8] = b"lindworm land 1\n";
/// The largest text of one region.
const MOST_TEXT: usize = 1 << 28;
/// How many regions are kept after they were read.
const KEPT: usize = 1024;

/// The regions of all levels of a game.
pub struct RegionFiles {
    shared: Arc<Shared>,
    /// Those that are wanted soon go to a thread that reads them. Without threads, such as in
    /// a browser, they are read when they are needed.
    asks: Option<Mutex<Sender<(String, RegionKey)>>>,
}

struct Shared {
    source: Source,
    levels: BTreeMap<String, BTreeMap<RegionKey, Entry>>,
    ready: Mutex<Ready>,
}

enum Source {
    Folder(PathBuf),
    Pack(Mutex<Box<dyn ReadSeek>>),
}

trait ReadSeek: Read + Seek + Send {}

impl<T: Read + Seek + Send> ReadSeek for T {}

/// Where a region is in its source.
#[derive(Clone, Copy)]
struct Entry {
    at: u64,
    length: u32,
    /// Its length as text.
    text: u32,
}

/// The regions that were read, and the order in which they were.
#[derive(Default)]
struct Ready {
    regions: BTreeMap<(String, RegionKey), Arc<Region>>,
    order: VecDeque<(String, RegionKey)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing is left half done when a thread panics here.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RegionFiles {
    /// The files `LEVEL.regions/X_Y.region` in the folder `scenes`.
    ///
    /// # Errors
    ///
    /// If the folder cannot be read.
    pub fn folder(scenes: &Path) -> io::Result<RegionFiles> {
        let mut levels = BTreeMap::new();
        for (level, key, _) in region_files(scenes)? {
            let entry = Entry { at: 0, length: 0, text: 0 };
            levels.entry(level).or_insert_with(BTreeMap::new).insert(key, entry);
        }
        Ok(RegionFiles::new(Source::Folder(scenes.to_owned()), levels))
    }

    /// A pack that [`pack`] made.
    ///
    /// # Errors
    ///
    /// If the file cannot be read, or is no pack.
    pub fn open(file: &Path) -> io::Result<RegionFiles> {
        RegionFiles::packed(Box::new(File::open(file)?))
    }

    /// The same for a pack that is in memory.
    ///
    /// # Errors
    ///
    /// If it is no pack.
    pub fn from_bytes(bytes: Vec<u8>) -> io::Result<RegionFiles> {
        RegionFiles::packed(Box::new(Cursor::new(bytes)))
    }

    fn packed(mut pack: Box<dyn ReadSeek>) -> io::Result<RegionFiles> {
        let levels = read_index(&mut *pack)?;
        Ok(RegionFiles::new(Source::Pack(Mutex::new(pack)), levels))
    }

    fn new(source: Source, levels: BTreeMap<String, BTreeMap<RegionKey, Entry>>) -> RegionFiles {
        let shared = Arc::new(Shared { source, levels, ready: Mutex::default() });
        let asks = read_ahead(&shared).map(Mutex::new);
        RegionFiles { shared, asks }
    }

    /// Gives the scenes of a game this land.
    pub fn give_to(self, scene: &mut Scene) {
        scene.land = Some(LandRef(Arc::new(self)));
    }
}

/// A thread that reads what is asked for. It ends when nobody can ask any more.
fn read_ahead(shared: &Arc<Shared>) -> Option<Sender<(String, RegionKey)>> {
    if cfg!(target_family = "wasm") {
        return None;
    }
    let (asks, wanted) = mpsc::channel::<(String, RegionKey)>();
    let shared = shared.clone();
    let reader = std::thread::Builder::new().name("lindworm land".to_owned());
    let reader = reader.spawn(move || {
        for (level, key) in wanted {
            shared.region(&level, key);
        }
    });
    reader.ok().map(|_| asks)
}

impl Shared {
    fn entry(&self, level: &str, key: RegionKey) -> Option<Entry> {
        self.levels.get(level)?.get(&key).copied()
    }

    fn region(&self, level: &str, key: RegionKey) -> Arc<Region> {
        let Some(entry) = self.entry(level, key) else { return Arc::default() };
        let name = (level.to_owned(), key);
        if let Some(region) = lock(&self.ready).regions.get(&name) {
            return region.clone();
        }
        // Not locked while it is read, so that another region is at hand meanwhile.
        let region = self.read(level, key, entry).unwrap_or_else(|problem| {
            eprintln!("The region {} {} of {level} cannot be read: {problem}", key.x, key.y);
            Region::default()
        });
        let region = Arc::new(region);
        let mut ready = lock(&self.ready);
        if ready.regions.insert(name.clone(), region.clone()).is_none() {
            ready.order.push_back(name);
        }
        while ready.order.len() > KEPT {
            let oldest = ready.order.pop_front();
            oldest.and_then(|oldest| ready.regions.remove(&oldest));
        }
        region
    }

    fn read(&self, level: &str, key: RegionKey, entry: Entry) -> io::Result<Region> {
        let text = match &self.source {
            Source::Folder(scenes) => fs::read_to_string(file_of(scenes, level, key))?,
            Source::Pack(pack) => {
                let mut packed = vec![0; entry.length as usize];
                let mut pack = lock(pack);
                pack.seek(SeekFrom::Start(entry.at))?;
                pack.read_exact(&mut packed)?;
                drop(pack);
                let text = miniz_oxide::inflate::decompress_to_vec_with_limit(
                    &packed,
                    entry.text as usize,
                );
                let text = text.map_err(|_| invalid("it is damaged"))?;
                String::from_utf8(text).map_err(|_| invalid("it is no text"))?
            }
        };
        Region::parse(&text).map_err(|error| invalid(&error.to_string()))
    }
}

impl Land for RegionFiles {
    fn keys(&self, level: &str, low: RegionKey, high: RegionKey) -> Vec<RegionKey> {
        let regions = self.shared.levels.get(level);
        regions.map(|regions| between(regions, low, high).collect()).unwrap_or_default()
    }

    fn region(&self, level: &str, key: RegionKey) -> Arc<Region> {
        self.shared.region(level, key)
    }

    fn ask(&self, level: &str, key: RegionKey) {
        if let Some(asks) = &self.asks {
            // Without the thread, it is read when it is needed.
            _ = lock(asks).send((level.to_owned(), key));
        }
    }
}

/// The file of a region of a level, in the folder `scenes`.
pub fn file_of(scenes: &Path, level: &str, key: RegionKey) -> PathBuf {
    scenes.join(format!("{level}{FOLDER}")).join(format!("{}_{}{FILE}", key.x, key.y))
}

/// Which region a file with this name is, such as `3_-2.region`.
pub fn key_of(name: &str) -> Option<RegionKey> {
    let (x, y) = name.strip_suffix(FILE)?.split_once('_')?;
    Some(RegionKey::new(x.parse().ok()?, y.parse().ok()?))
}

/// All region files in the folder `scenes`, with their level and which region they are.
///
/// # Errors
///
/// If a folder cannot be read.
pub fn region_files(scenes: &Path) -> io::Result<Vec<(String, RegionKey, PathBuf)>> {
    let mut found = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(scenes.join(&folder))? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            let in_folder = |name: &str| match folder.as_str() {
                "" => name.to_owned(),
                folder => format!("{folder}/{name}"),
            };
            if !entry.file_type()?.is_dir() {
                let level = folder.strip_suffix(FOLDER);
                if let Some((level, key)) = level.zip(key_of(&name)) {
                    found.push((level.to_owned(), key, entry.path()));
                }
            } else {
                folders.push(in_folder(&name));
            }
        }
    }
    found.sort_by(|one, other| (&one.0, one.1).cmp(&(&other.0, other.1)));
    Ok(found)
}

/// All region files of a project in one, compressed.
///
/// # Errors
///
/// If a file cannot be read, or is no region.
pub fn pack(scenes: &Path) -> io::Result<Vec<u8>> {
    let files = region_files(scenes)?;
    let mut index = MAGIC.to_vec();
    let mut regions = Vec::new();
    index.extend(length(files.len())?.to_le_bytes());
    for (level, key, path) in files {
        let text = fs::read_to_string(&path)?;
        let problem = |error| invalid(&format!("{}: {error}", path.display()));
        Region::parse(&text).map_err(problem)?;
        let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 8);
        let name = u16::try_from(level.len()).map_err(|_| invalid("the name is too long"))?;
        index.extend(name.to_le_bytes());
        index.extend(level.as_bytes());
        index.extend(key.x.to_le_bytes());
        index.extend(key.y.to_le_bytes());
        index.extend(length(packed.len())?.to_le_bytes());
        index.extend(length(text.len())?.to_le_bytes());
        regions.extend(packed);
    }
    index.extend(regions);
    Ok(index)
}

fn length(length: usize) -> io::Result<u32> {
    u32::try_from(length).map_err(|_| invalid("it is too large"))
}

fn invalid(problem: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, problem.to_owned())
}

/// The next bytes of a pack.
fn next<const N: usize>(pack: &mut dyn ReadSeek) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    pack.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Reads what [`pack`] writes before the regions themselves.
fn read_index(pack: &mut dyn ReadSeek) -> io::Result<BTreeMap<String, BTreeMap<RegionKey, Entry>>> {
    let mut magic = [0; MAGIC.len()];
    pack.read_exact(&mut magic)?;
    if magic != MAGIC {
        return Err(invalid("it is no pack of regions"));
    }
    let count = u32::from_le_bytes(next(pack)?);
    let mut found = Vec::new();
    for _ in 0..count {
        let mut name = vec![0; usize::from(u16::from_le_bytes(next(pack)?))];
        pack.read_exact(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| invalid("a name is no text"))?;
        let x = i32::from_le_bytes(next(pack)?);
        let y = i32::from_le_bytes(next(pack)?);
        let length = u32::from_le_bytes(next(pack)?);
        let text = u32::from_le_bytes(next(pack)?);
        if text as usize > MOST_TEXT || length as usize > MOST_TEXT {
            return Err(invalid("a region is too large"));
        }
        found.push((name, RegionKey::new(x, y), length, text));
    }
    let mut at = pack.stream_position()?;
    let mut levels = BTreeMap::new();
    for (name, key, length, text) in found {
        let regions = levels.entry(name).or_insert_with(BTreeMap::new);
        regions.insert(key, Entry { at, length, text });
        at += u64::from(length);
    }
    Ok(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let name =
            format!("lindworm-land-{}-{:?}", std::process::id(), std::thread::current().id());
        let folder = std::env::temp_dir().join(name);
        _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    fn write(scenes: &Path, level: &str, key: RegionKey, text: &str) {
        let file = file_of(scenes, level, key);
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        fs::write(file, text).expect("a file");
    }

    const TEXT: &str = "lindworm-region 1\n\nmap 00000001\n  0 0 1*4\n\nobject 00000002 Chest\n  \
                        place\n";

    #[test]
    fn a_pack_has_what_the_folder_has() {
        let scenes = folder();
        let keys = [RegionKey::new(-3, -1), RegionKey::new(2, -1), RegionKey::new(0, 5)];
        for key in keys {
            write(&scenes, "island", key, TEXT);
        }
        write(&scenes, "levels/cave", RegionKey::new(1, 1), "lindworm-region 1\n");
        fs::write(scenes.join("island.scene"), "lindworm-scene 1\n").expect("a scene");

        let from_folder = RegionFiles::folder(&scenes).expect("a folder");
        let packed = pack(&scenes).expect("a pack");
        let from_pack = RegionFiles::from_bytes(packed).expect("a pack");
        let file = scenes.join("land");
        fs::write(&file, pack(&scenes).expect("a pack")).expect("a file");
        let from_file = RegionFiles::open(&file).expect("a pack");

        let all = (RegionKey::new(-100, -100), RegionKey::new(100, 100));
        for land in [&from_folder, &from_pack, &from_file] {
            assert_eq!(land.keys("island", all.0, all.1), keys);
            assert_eq!(land.keys("levels/cave", all.0, all.1), [RegionKey::new(1, 1)]);
            let box_in_it = (RegionKey::new(0, -1), RegionKey::new(2, 9));
            assert_eq!(land.keys("island", box_in_it.0, box_in_it.1), keys[1..]);
            land.ask("island", keys[0]);
            let region = land.region("island", keys[0]);
            assert_eq!(region.write(), TEXT);
            assert!(land.region("island", RegionKey::new(9, 9)).is_empty());
        }
        fs::remove_dir_all(scenes).expect("gone");
    }

    #[test]
    fn a_broken_file_is_named_and_a_broken_pack_is_refused() {
        let scenes = folder();
        write(&scenes, "island", RegionKey::new(0, 0), "lindworm-region 1\nnonsense\n");
        let problem = pack(&scenes).expect_err("no region").to_string();
        assert!(problem.contains("0_0.region") && problem.contains("line 2"), "{problem}");
        assert!(RegionFiles::from_bytes(b"nonsense".to_vec()).is_err());
        assert!(RegionFiles::from_bytes([MAGIC, &[255, 255, 255, 255]].concat()).is_err());
        fs::remove_dir_all(scenes).expect("gone");
    }
}
