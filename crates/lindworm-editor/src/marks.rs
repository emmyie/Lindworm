//! Which objects are hidden or locked in the editor. The game knows nothing
//! about it.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use lindworm_world::{Scene, SceneObject};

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
    hidden: HashSet<u32>,
    locked: HashSet<u32>,
}

impl Marks {
    /// Nothing is marked if the file is missing.
    pub fn open(file: PathBuf) -> Marks {
        let mut marks = Marks { file, ..Marks::default() };
        for line in fs::read_to_string(&marks.file).unwrap_or_default().lines() {
            let mut words = line.split_whitespace();
            let set = match words.next() {
                Some("hidden") => &mut marks.hidden,
                Some("locked") => &mut marks.locked,
                _ => continue,
            };
            set.extend(words.filter_map(|word| word.parse::<u32>().ok()));
        }
        marks
    }

    fn save(&self) {
        let list = |name: &str, ids: &HashSet<u32>| {
            let mut ids: Vec<u32> = ids.iter().copied().collect();
            ids.sort_unstable();
            ids.iter().fold(name.to_owned(), |line, id| format!("{line} {id}"))
        };
        let text = format!("{}\n{}\n", list("hidden", &self.hidden), list("locked", &self.locked));
        // Losing this is no reason to disturb the user.
        let _ = self.file.parent().map(fs::create_dir_all);
        let _ = fs::write(&self.file, text);
    }

    fn set_of(&mut self, mark: Mark) -> &mut HashSet<u32> {
        match mark {
            Mark::Hidden => &mut self.hidden,
            Mark::Locked => &mut self.locked,
        }
    }

    /// Whether the object itself is marked, and not only something around it.
    pub fn is_marked(&self, mark: Mark, id: u32) -> bool {
        match mark {
            Mark::Hidden => self.hidden.contains(&id),
            Mark::Locked => self.locked.contains(&id),
        }
    }

    pub fn set(&mut self, mark: Mark, ids: &[u32], on: bool) {
        for id in ids {
            if on {
                self.set_of(mark).insert(*id);
            } else {
                self.set_of(mark).remove(id);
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
        // Contents may be listed before what they are in.
        loop {
            let is_new = |object: &&SceneObject| {
                !found.contains(&object.id)
                    && object.parent.is_some_and(|parent| found.contains(&parent))
            };
            let new = scene.objects.iter().filter(is_new).map(|object| object.id);
            let new: Vec<u32> = new.collect();
            if new.is_empty() {
                return found;
            }
            found.extend(new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_reach_what_is_inside_and_are_remembered() {
        // Contents listed before what they are in.
        let object =
            |id: u32, parent| SceneObject { id, name: "Box".to_owned(), parent, parts: Vec::new() };
        let objects =
            vec![object(3, Some(2)), object(1, None), object(2, Some(1)), object(4, None)];
        let scene = Scene { objects, ..Scene::default() };
        let file = std::env::temp_dir().join(format!("lindworm-marks-{}", std::process::id()));
        let mut marks = Marks::open(file.clone());
        marks.set(Mark::Hidden, &[1], true);
        marks.set(Mark::Locked, &[4, 9], true);
        marks.set(Mark::Locked, &[9], false);
        let marks = Marks::open(file.clone());
        let mut hidden: Vec<u32> = marks.with_contents(Mark::Hidden, &scene).into_iter().collect();
        hidden.sort_unstable();
        assert_eq!(hidden, [1, 2, 3]);
        assert!(marks.is_marked(Mark::Locked, 4) && !marks.is_marked(Mark::Locked, 9));
        std::fs::remove_file(file).unwrap();
    }
}
