//! Which objects are hidden or locked in the editor. The game knows nothing
//! about it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use lindworm_world::{MAIN, Scene};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    /// It cannot be seen in the scene.
    Hidden,
    /// It can be seen, but the mouse does not find it in the scene.
    Locked,
}

#[derive(Default)]
pub struct Marks {
    file: PathBuf,
    /// The scene that all functions are about.
    scene: String,
    /// Each with the name of the scene that it is in.
    hidden: BTreeSet<(String, u32)>,
    locked: BTreeSet<(String, u32)>,
}

impl Marks {
    /// Nothing is marked if the file is missing.
    pub fn open(file: PathBuf) -> Marks {
        let mut marks = Marks { file, scene: MAIN.to_owned(), ..Marks::default() };
        // Older editors only knew the main scene.
        let mut scene = MAIN;
        let text = match fs::read_to_string(&marks.file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                eprintln!("Cannot read {}: {error}", marks.file.display());
                String::new()
            }
        };
        for line in text.lines() {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            let set = match word {
                "scene" => {
                    scene = rest;
                    continue;
                }
                "hidden" => &mut marks.hidden,
                "locked" => &mut marks.locked,
                _ => continue,
            };
            let ids = rest.split(' ').filter_map(|word| word.parse::<u32>().ok());
            set.extend(ids.map(|id| (scene.to_owned(), id)));
        }
        marks
    }

    pub fn go_to(&mut self, scene: &str) {
        scene.clone_into(&mut self.scene);
    }

    fn save(&self) {
        let mut text = String::new();
        let mut scenes: Vec<&String> =
            self.hidden.iter().chain(&self.locked).map(|(scene, _)| scene).collect();
        scenes.sort_unstable();
        scenes.dedup();
        for scene in scenes {
            text.push_str(&format!("scene {scene}\n"));
            for (name, set) in [("hidden", &self.hidden), ("locked", &self.locked)] {
                text.push_str(name);
                for (_, id) in set.iter().filter(|(other, _)| other == scene) {
                    text.push_str(&format!(" {id}"));
                }
                text.push('\n');
            }
        }
        // Losing this is no reason to disturb the user. It is written in one step,
        // so that a full disk does not leave half of it.
        let _ = lindworm_document::write_file(&self.file, text.as_bytes());
    }

    /// Lets the marks of a scene go along when it gets another name.
    pub fn rename_scene(&mut self, old: &str, new: &str) {
        for set in [&mut self.hidden, &mut self.locked] {
            let marked: Vec<(String, u32)> =
                set.extract_if(.., |(scene, _)| scene == old).collect();
            set.extend(marked.into_iter().map(|(_, id)| (new.to_owned(), id)));
        }
        self.save();
    }

    /// Whether the object itself is marked, and not only something around it.
    pub fn is_marked(&self, mark: Mark, id: u32) -> bool {
        let set = match mark {
            Mark::Hidden => &self.hidden,
            Mark::Locked => &self.locked,
        };
        set.contains(&(self.scene.clone(), id))
    }

    pub fn set(&mut self, mark: Mark, ids: &[u32], on: bool) {
        let set = match mark {
            Mark::Hidden => &mut self.hidden,
            Mark::Locked => &mut self.locked,
        };
        for id in ids {
            let marked = (self.scene.clone(), *id);
            if on {
                set.insert(marked);
            } else {
                set.remove(&marked);
            }
        }
        self.save();
    }

    /// The marked objects with everything inside of them.
    pub fn with_contents(&self, mark: Mark, scene: &Scene) -> HashSet<u32> {
        let mut found: HashSet<u32> = scene
            .objects
            .iter()
            .map(|object| object.id)
            .filter(|id| self.is_marked(mark, *id))
            .collect();
        // Contents may be listed before what they are in, so they are looked up.
        let mut inside: HashMap<u32, Vec<u32>> = HashMap::new();
        for object in &scene.objects {
            if let Some(parent) = object.parent {
                inside.entry(parent).or_default().push(object.id);
            }
        }
        let mut waiting: Vec<u32> = found.iter().copied().collect();
        while let Some(id) = waiting.pop() {
            for &child in inside.get(&id).into_iter().flatten() {
                if found.insert(child) {
                    waiting.push(child);
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::SceneObject;

    use super::*;

    #[test]
    fn marks_reach_what_is_inside_and_are_remembered() {
        // Contents listed before what they are in.
        let object = |id: u32, parent| SceneObject {
            id,
            name: "Box".to_owned(),
            from: None,
            parent,
            parts: Vec::new(),
        };
        let objects =
            vec![object(3, Some(2)), object(1, None), object(2, Some(1)), object(4, None)];
        let scene = Scene { objects, ..Scene::default() };
        let name = format!("lindworm-marks-file-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let mut marks = Marks::open(file.clone());
        marks.set(Mark::Hidden, &[1], true);
        marks.set(Mark::Locked, &[4, 9], true);
        marks.set(Mark::Locked, &[9], false);
        marks.go_to("big cave");
        marks.set(Mark::Hidden, &[4], true);
        let mut marks = Marks::open(file.clone());
        let mut hidden: Vec<u32> = marks.with_contents(Mark::Hidden, &scene).into_iter().collect();
        hidden.sort_unstable();
        assert_eq!(hidden, [1, 2, 3]);
        assert!(marks.is_marked(Mark::Locked, 4) && !marks.is_marked(Mark::Locked, 9));
        marks.go_to("big cave");
        assert!(marks.is_marked(Mark::Hidden, 4) && !marks.is_marked(Mark::Locked, 4));
        marks.rename_scene("big cave", "hut");
        assert!(!marks.is_marked(Mark::Hidden, 4));
        marks.go_to("hut");
        assert!(marks.is_marked(Mark::Hidden, 4));
        std::fs::write(&file, "hidden 1\nlocked 7\n").unwrap();
        assert!(Marks::open(file.clone()).is_marked(Mark::Locked, 7), "of an older editor");
        std::fs::remove_file(file).unwrap();
    }
}
