//! What the user does with pictures: adding them, putting them on objects, cutting
//! them into frames and naming their animations.

use std::fs;
use std::path::{Path, PathBuf};

use lindworm_document::Change;
use lindworm_player::Pictures;
use lindworm_world::{Sheet, is_clip_name};

use crate::browse::Browse;
use crate::checks::{uses_of_animations, uses_of_pictures};
use crate::code::mentions::{self, Mention, Named};
use crate::names::title;
use crate::pictures::{self, is_picture};
use crate::project::FileChange;
use crate::project::files::{is_inside, join, name, parent};
use crate::stage;
use crate::view;
use crate::workspace::{Focus, Workspace};

impl Workspace {
    /// How a picture is cut into frames.
    pub fn sheet(&self, picture: &str) -> Sheet {
        let sheet = self.document.all().sheet(picture);
        sheet.cloned().unwrap_or_else(|| Sheet::new(picture))
    }

    pub fn set_sheet(&mut self, step: &str, sheet: Sheet, gesture: Option<u64>) {
        let change = Change::SetSheet { picture: sheet.picture.clone(), sheet: Some(sheet) };
        match gesture {
            Some(gesture) => self.document.apply_during(gesture, step, [change]),
            None => self.document.apply(step, [change]),
        };
    }

    /// The sheet of a picture. One that was never used gets a guess.
    fn sheet_for_use(&self, picture: &str) -> Sheet {
        let mut uses = self
            .document
            .scenes()
            .flat_map(|(_, scene)| uses_of_pictures(scene, self.components()));
        let is_known = self.document.all().sheet(picture).is_some()
            || uses.any(|found| found.picture == picture);
        if is_known { self.sheet(picture) } else { self.pictures.guess(picture) }
    }

    /// Gives a picture to the selected objects.
    pub fn choose_picture(&mut self, component: &str, field: &str, picture: &str) {
        let sheet = self.sheet_for_use(picture);
        let sprite = self.pictures.sprite(&sheet);
        let mut changes = Vec::new();
        for object in &self.selection {
            changes.push(stage::set(*object, component, field, picture.to_owned()));
            // A new sprite is a square, which would distort most pictures.
            let found = self.document.scene().get(*object).map(|found| self.document.whole(found));
            let found = found.as_ref().and_then(|found| found.part(component));
            let is_new = found.is_some_and(|part| part.field("size").is_none());
            if component == "sprite"
                && is_new
                && let Some(size) = sprite.field("size")
            {
                changes.push(stage::set(*object, component, "size", size.to_owned()));
            }
        }
        changes.push(Change::SetSheet { picture: picture.to_owned(), sheet: Some(sheet) });
        self.document.apply("Change picture", changes);
    }

    /// Makes an object that shows a picture.
    pub fn add_picture_object(&mut self, picture: &str, at: [f32; 2]) {
        let sheet = self.sheet_for_use(picture);
        let stem = name(picture).rsplit_once('.').map_or(picture, |(stem, _)| stem);
        let sprite = self.pictures.sprite(&sheet);
        let sheet = Change::SetSheet { picture: picture.to_owned(), sheet: Some(sheet) };
        self.add_object_with(&title(&stem.replace('-', "_")), None, at, vec![sprite], vec![sheet]);
    }

    /// Renames an animation of a picture, also on the objects that show it and in
    /// the code.
    pub fn rename_clip(&mut self, picture: &str, old: &str, typed: &str) -> Result<(), String> {
        let new = typed.trim();
        if new == old {
            return Ok(());
        }
        if !is_clip_name(new) {
            return Err("Use a name that starts with a letter, without quotation marks.".to_owned());
        }
        let mut sheet = self.sheet(picture);
        if sheet.clip(new).is_some() {
            return Err(format!("{picture} already has an animation called {new}."));
        }
        let Some(clip) = sheet.clips.iter_mut().find(|clip| clip.name == old) else {
            return Ok(());
        };
        new.clone_into(&mut clip.name);
        let mut changes = self.in_every_scene(|scene| {
            let found = uses_of_animations(self.document.all(), scene, self.components());
            let of_it =
                found.into_iter().filter(|found| found.picture == picture && found.name == old);
            let set = of_it.map(|found| {
                stage::set(found.object.id, found.component, found.field, new.to_owned())
            });
            set.collect()
        });
        changes.push(Change::SetSheet { picture: picture.to_owned(), sheet: Some(sheet) });
        // The same name in the code may mean another picture.
        let sheets = &self.document.all().sheets;
        let others = sheets.iter().filter(|sheet| sheet.picture != picture);
        let mut others = others.filter(|sheet| self.pictures.exists(&sheet.picture));
        let other = others.find(|sheet| sheet.clip(old).is_some());
        let other = other.map(|sheet| sheet.picture.clone());
        let step = format!("Rename {old} to {new}");
        if let Some(other) = other {
            self.document.apply(&step, changes);
            self.tell_what_still_plays(old, &other);
            return Ok(());
        }
        let renamed = [(old.to_owned(), new.to_owned())];
        let files = self.renaming_in_code(Named::Animation, &renamed)?;
        if files.is_empty() {
            self.document.apply(&step, changes);
            return Ok(());
        }
        self.change_files(&step, files, changes)
    }

    /// The code keeps the name of an animation that another picture has as well.
    fn tell_what_still_plays(&mut self, name: &str, other: &str) {
        let is_it =
            |found: &&(&str, &Mention)| found.1.what == Named::Animation && found.1.name == name;
        let found: Vec<_> = self.code_mentions.iter().collect();
        let found: Vec<_> = found.iter().filter(is_it).collect();
        let Some((file, first)) = found.first() else { return };
        let more = match found.len() - 1 {
            0 => String::new(),
            1 => " and one more place".to_owned(),
            more => format!(" and {more} more places"),
        };
        let place = format!("{file}, line {}{more}", first.line);
        self.say(format!("{other} has {name} too, so the code still plays {name}: {place}"));
    }

    /// Changes names of pictures or animations in all code files.
    pub fn renaming_in_code(
        &mut self,
        what: Named,
        renamed: &[(String, String)],
    ) -> Result<Vec<FileChange>, String> {
        let rename = |before: &str| {
            let mut after = before.to_owned();
            for (old, new) in renamed {
                after = mentions::rename(&after, what, old, new).unwrap_or(after);
            }
            (after != before).then_some(after)
        };
        let is_changed = |file: &&String| rename(&self.code_text(file)).is_some();
        let files: Vec<String> = self.code_files.iter().filter(is_changed).cloned().collect();
        if files.is_empty() {
            return Ok(Vec::new());
        }
        self.code.save_all()?;
        let change = |file: String| {
            let path = format!("src/{file}");
            let before = self.folder.read(&path).map_err(|error| format!("{path}: {error}"))?;
            let after = rename(&before).unwrap_or_else(|| before.clone());
            Ok(FileChange::Write { path, before: Some(before), after })
        };
        files.into_iter().map(change).collect()
    }

    // Adding files

    /// Asks for pictures from anywhere on the computer.
    pub fn browse_for_pictures(&mut self) {
        if self.browse.is_none() {
            self.browse = Some(Browse::for_pictures());
        }
    }

    pub fn look_at_browse(&mut self) {
        let Some(answer) = self.browse.as_ref().and_then(Browse::answer) else { return };
        self.browse = None;
        if let Some(files) = answer {
            self.add_pictures(&files);
        }
    }

    /// Copies pictures into the project.
    pub fn add_pictures(&mut self, files: &[PathBuf]) {
        let marked = self.view.files.marked.clone().unwrap_or_default();
        let marked = if self.folder.path(&marked).is_dir() { &marked } else { parent(&marked) };
        let is_there = marked == pictures::FOLDER || is_inside(marked, pictures::FOLDER);
        let folder = if is_there { marked } else { pictures::FOLDER };
        let mut changes = Vec::new();
        let mut added: Vec<String> = Vec::new();
        let mut problems = Vec::new();
        for file in files {
            match self.adding_picture(file, folder, &added) {
                Ok((path, change)) => {
                    added.push(path);
                    changes.extend(change);
                }
                Err(problem) => problems.push(problem),
            }
        }
        let Some(first) = added.first().cloned() else {
            return problems.first().map_or((), |problem| self.complain(problem));
        };
        let what = match added.as_slice() {
            [one] => name(one).to_owned(),
            many => format!("{} pictures", many.len()),
        };
        let is_new = !changes.is_empty();
        if is_new {
            let result = self.change_files(&format!("Add {what}"), changes, Vec::new());
            if self.check_done(result).is_none() {
                return;
            }
        }
        view::reveal(self, &first);
        self.focus = Focus::Files;
        match problems.first() {
            Some(problem) => self.complain(format!("{what} added, but not all: {problem}")),
            None if is_new => {
                let them = if added.len() == 1 { "it" } else { "them" };
                self.say_with_undo(format!("{what} added. Drag {them} into the scene"));
            }
            None => self.say(format!("Already in the project: {what}")),
        }
    }

    /// Where a picture goes, and what brings it there if it is not there yet.
    fn adding_picture(
        &self,
        file: &Path,
        folder: &str,
        taken: &[String],
    ) -> Result<(String, Option<FileChange>), String> {
        let file_name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !is_picture(&file_name) {
            return Err(format!("{file_name} is no PNG file."));
        }
        if let Ok(inside) = file.strip_prefix(self.folder.path(pictures::FOLDER)) {
            let inside = inside.to_string_lossy().replace('\\', "/");
            return Ok((join(pictures::FOLDER, &inside), None));
        }
        let content = fs::read(file).map_err(|error| format!("{file_name}: {error}"))?;
        let shown = Pictures::default().add(&file_name, &content);
        shown.map_err(|problem| format!("{file_name}: {problem}"))?;
        let is_same = |path: &str| fs::read(self.folder.path(path)).is_ok_and(|old| old == content);
        let path = join(folder, &file_name);
        if is_same(&path) {
            return Ok((path, None));
        }
        let path = self.free_path(&path, taken);
        Ok((path.clone(), Some(FileChange::Add { path, content })))
    }

    /// The same path, or one with a number if there already is such a file.
    pub fn free_path(&self, path: &str, taken: &[String]) -> String {
        let is_free = |path: &String| !taken.contains(path) && !self.folder.path(path).exists();
        let file = name(path);
        let (stem, ending) =
            file.split_at(file.rfind('.').filter(|at| *at > 0).unwrap_or(file.len()));
        let numbered = (2..).map(|number| join(parent(path), &format!("{stem}_{number}{ending}")));
        let mut paths = std::iter::once(path.to_owned()).chain(numbered);
        paths.find(is_free).unwrap_or_default()
    }

    // Files that move

    /// What pictures are called before and after a file or folder moves.
    pub fn moving_pictures(&self, from: &str, to: &str) -> Vec<(String, String)> {
        let files = self.files.iter().filter(|entry| !entry.is_folder);
        let moved = files.filter_map(|entry| {
            let rest = entry
                .path
                .strip_prefix(from)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))?;
            let to = format!("{to}{rest}");
            let new = to.strip_prefix(pictures::FOLDER)?.strip_prefix('/')?;
            Some((pictures::picture_name(entry)?.to_owned(), new.to_owned()))
        });
        moved.collect()
    }

    /// The pictures in a file or folder.
    pub fn pictures_in(&self, path: &str) -> Vec<String> {
        self.moving_pictures(path, path).into_iter().map(|(picture, _)| picture).collect()
    }

    /// Lets objects and sheets follow pictures to their new names.
    pub fn renaming_pictures(&self, renamed: &[(String, String)]) -> Vec<Change> {
        let new_name = |old: &str| renamed.iter().find(|(name, _)| name == old).map(|(_, new)| new);
        let mut changes = self.in_every_scene(|scene| {
            let found = uses_of_pictures(scene, self.components());
            let set = found.filter_map(|found| {
                let new = new_name(found.picture)?.clone();
                Some(stage::set(found.object.id, found.component, found.field, new))
            });
            set.collect()
        });
        for (old, new) in renamed {
            if let Some(sheet) = self.document.all().sheet(old) {
                changes.push(Change::SetSheet { picture: old.clone(), sheet: None });
                let sheet = Some(Sheet { picture: new.clone(), ..sheet.clone() });
                changes.push(Change::SetSheet { picture: new.clone(), sheet });
            }
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Clip, Part, SceneObject};

    use super::*;
    use crate::findings::{Goal, Repair};
    use crate::pictures::tests::write;
    use crate::project::{Builder, Folder, MAIN_FILE};

    /// A project in a folder of its own, which is deleted at the end.
    struct Bench {
        workspace: Workspace,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.workspace.folder.root());
        }
    }

    impl Bench {
        /// Two moths with the same picture, whose rule plays its animations.
        fn new(name: &str) -> Bench {
            let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", std::process::id()));
            let folder = Folder::create(&root, "Moths").unwrap();
            write(&folder, "moth.png", 64, 16);
            let mut workspace = Workspace::open_with(&root, Builder::idle).unwrap();
            workspace.add_picture_object("moth.png", [0.0; 2]);
            workspace.add_component("animation");
            workspace.duplicate_selected(None);
            let mut sheet = workspace.sheet("moth.png");
            sheet.clips.push(Clip::new("fly", 0, 2));
            workspace.set_sheet("Add animation", sheet, None);
            let values = vec![(workspace.selection[0], "fly".to_owned())];
            workspace.set_fields("animation", "frames", values, None);
            workspace.new_code_file("Wings", "src").unwrap();
            let code = "fn fly(world: &mut World) {\n    let _ = \"moth.png\";\n    \
                        world.animation[id].play(\"fly\");\n}\n";
            workspace.code.current().unwrap().edit.insert(code);
            assert!(workspace.save());
            workspace.look_at_files();
            assert_eq!(problems(&workspace), Vec::<String>::new());
            Bench { workspace }
        }

        /// All scenes, the names of all files, and the code.
        fn state(&self) -> (String, Vec<String>, String) {
            assert!(self.workspace.is_saved(), "the files and the scene fit together");
            let files = self.workspace.folder.files().into_iter().map(|file| file.path);
            let code = self.workspace.folder.read("src/wings.rs").unwrap();
            (self.workspace.document.all().write(), files.collect(), code)
        }

        fn exists(&self, path: &str) -> bool {
            self.workspace.folder.path(path).exists()
        }

        /// Undoes and repeats the last step, and compares everything.
        fn check_undo(&mut self, before: &(String, Vec<String>, String)) {
            let after = self.state();
            assert_ne!(after, *before);
            self.workspace.undo().unwrap();
            assert_eq!(self.state(), *before);
            self.workspace.redo().unwrap();
            assert_eq!(self.state(), after);
            self.workspace.undo().unwrap();
            assert_eq!(self.state(), *before);
        }
    }

    fn problems(workspace: &Workspace) -> Vec<String> {
        workspace.findings().into_iter().map(|finding| finding.text).collect()
    }

    /// The pictures of all objects.
    fn pictures(workspace: &Workspace) -> Vec<&str> {
        let objects = &workspace.document.scene().objects;
        objects.iter().filter_map(|object| object.part("sprite")?.field("picture")).collect()
    }

    #[test]
    fn everything_follows_a_renamed_picture() {
        let mut bench = Bench::new("follow");
        // The component of a game that is not built yet.
        let object = bench.workspace.selection[0];
        let part =
            Part { component: "trap".into(), fields: vec![("look".into(), "moth.png".into())] };
        bench.workspace.document.apply("Add trap", [Change::AddPart { object, place: 0, part }]);
        assert!(bench.workspace.save());
        let trap = |bench: &Bench| {
            let object = bench.workspace.document.scene().get(object).unwrap();
            object.part("trap").unwrap().field("look").unwrap().to_owned()
        };
        let before = bench.state();
        let new = bench.workspace.rename_file("pictures/moth.png", "night moth").unwrap();
        assert_eq!(new, "pictures/night moth.png");
        assert_eq!(pictures(&bench.workspace), ["night moth.png"; 2]);
        assert_eq!(trap(&bench), "night moth.png");
        assert_eq!(bench.workspace.sheet("night moth.png").columns, 4);
        assert!(bench.exists("animations/night moth.png.frames"));
        assert!(!bench.exists("animations/moth.png.frames"));
        assert!(
            bench.workspace.folder.read("src/wings.rs").unwrap().contains("\"night moth.png\"")
        );
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
        bench.check_undo(&before);

        bench.workspace.new_folder("insects", "pictures").unwrap();
        let before = bench.state();
        bench.workspace.move_file("pictures/moth.png", "pictures/insects").unwrap();
        assert_eq!(pictures(&bench.workspace), ["insects/moth.png"; 2]);
        assert!(bench.exists("animations/insects/moth.png.frames"));
        bench.check_undo(&before);
        bench.workspace.redo().unwrap();
        bench.workspace.rename_file("pictures/insects", "bugs").unwrap();
        assert_eq!(pictures(&bench.workspace), ["bugs/moth.png"; 2]);
        assert_eq!(bench.workspace.sheet("bugs/moth.png").clips.len(), 1);
        assert!(!bench.exists("animations/insects"));

        for path in ["pictures", "animations", "animations/bugs/moth.png.frames"] {
            assert!(bench.workspace.rename_file(path, "other").is_err(), "{path}");
        }
        assert!(bench.workspace.move_file("pictures/bugs", "src").is_err());
        assert!(bench.workspace.move_file("src/wings.rs", "animations").is_err());
    }

    #[test]
    fn moving_a_picture_leaves_main_as_it_is() {
        let mut bench = Bench::new("endings");
        let main = bench.workspace.folder.read(MAIN_FILE).unwrap().replace('\n', "\r\n");
        bench.workspace.folder.write(MAIN_FILE, &main).unwrap();
        bench.workspace.rename_file("pictures/moth.png", "owl").unwrap();
        assert_eq!(bench.workspace.folder.read(MAIN_FILE).unwrap(), main);
    }

    #[test]
    fn a_refused_rename_leaves_the_picture_panel() {
        let mut bench = Bench::new("refused");
        write(&bench.workspace.folder, "bat.png", 16, 16);
        bench.workspace.look_at_files();
        let selection = bench.workspace.selection.clone();
        bench.workspace.view.picture.open("moth.png", &selection);
        assert!(bench.workspace.rename_file("pictures/moth.png", "bat").is_err());
        assert!(bench.workspace.view.picture.is_open("moth.png"));
        bench.workspace.rename_file("pictures/moth.png", "owl").unwrap();
        assert!(bench.workspace.view.picture.is_open("owl.png"));
    }

    #[test]
    fn a_deleted_picture_takes_its_animations_along() {
        let mut bench = Bench::new("delete-picture");
        let before = bench.state();
        let deletion = bench.workspace.deletion("pictures/moth.png").unwrap();
        assert_eq!(deletion.without_picture, ["Moth", "Moth 2"]);
        assert_eq!(deletion.uses, [("wings.rs".to_owned(), 1)]);
        bench.workspace.delete_file("pictures/moth.png").unwrap();
        assert!(!bench.exists("animations/moth.png.frames"));
        let found = problems(&bench.workspace);
        assert_eq!(found[0], "There is no picture moth.png");
        assert_eq!(found.len(), 3, "in the scene, in the code, and the animation: {found:?}");
        bench.check_undo(&before);

        let copy = bench.workspace.duplicate_file("pictures/moth.png").unwrap();
        assert_eq!(copy, "pictures/moth_2.png");
        assert_eq!(bench.workspace.sheet("moth_2.png").clips[0].name, "fly");
        bench.check_undo(&before);
    }

    #[test]
    fn a_renamed_animation_goes_on_everywhere() {
        let mut bench = Bench::new("clips");
        let before = bench.state();
        bench.workspace.rename_clip("moth.png", "fly", " glide ").unwrap();
        assert_eq!(bench.workspace.sheet("moth.png").clips[0].name, "glide");
        let object = bench.workspace.first_selected().unwrap();
        assert_eq!(object.part("animation").unwrap().field("frames"), Some("glide"));
        assert!(bench.workspace.folder.read("src/wings.rs").unwrap().contains("play(\"glide\")"));
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
        bench.check_undo(&before);
        for name in ["", "3-4", "a\"b"] {
            assert!(bench.workspace.rename_clip("moth.png", "fly", name).is_err(), "{name}");
        }

        // The code may mean the one of the other picture.
        write(&bench.workspace.folder, "bee.png", 32, 16);
        bench.workspace.look_at_files();
        let mut bee = bench.workspace.pictures.guess("bee.png");
        assert_eq!(bee.columns, 1);
        bee.columns = 2;
        bee.clips.push(Clip::new("fly", 0, 1));
        bench.workspace.set_sheet("Add animation", bee, None);
        bench.workspace.rename_clip("moth.png", "fly", "glide").unwrap();
        assert!(bench.workspace.code_text("wings.rs").contains("play(\"fly\")"));
        let notice = &bench.workspace.notice.as_ref().unwrap().text;
        let expected = "bee.png has fly too, so the code still plays fly: wings.rs, line 3";
        assert_eq!(notice, expected);
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
    }

    #[test]
    fn pictures_and_animations_change_in_all_scenes() {
        let mut bench = Bench::new("two-scenes");
        let workspace = &mut bench.workspace;
        workspace.new_scene("nest", "scenes").unwrap();
        let top = workspace.document.scene().objects[0].id;
        workspace.selection = vec![top];
        workspace.add_component("sprite");
        workspace.choose_picture("sprite", "picture", "moth.png");
        workspace.show_scene("main");
        // A copy with an animation of its own, which shows the picture of its scene.
        let copy = SceneObject {
            id: workspace.document.new_id(),
            name: "Young moth".to_owned(),
            from: Some("nest".to_owned()),
            parent: None,
            parts: vec![Part {
                component: "animation".into(),
                fields: vec![("frames".into(), "fly".into())],
            }],
        };
        workspace.document.apply("Place", [Change::Insert(vec![(0, copy)])]);
        assert!(workspace.save());
        workspace.look_at_files();
        let young = |bench: &Bench| {
            let object = &bench.workspace.document.all().objects[0];
            object.part("animation").unwrap().field("frames").unwrap().to_owned()
        };
        let nest = |bench: &Bench| {
            let object = &bench.workspace.document.get("nest").unwrap().objects[0];
            object.part("sprite").unwrap().field("picture").unwrap().to_owned()
        };

        let before = bench.state();
        bench.workspace.rename_clip("moth.png", "fly", "glide").unwrap();
        assert_eq!(young(&bench), "glide");
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
        bench.check_undo(&before);
        bench.workspace.rename_file("pictures/moth.png", "night").unwrap();
        assert_eq!(nest(&bench), "night.png");
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
        bench.check_undo(&before);

        let deletion = bench.workspace.deletion("pictures/moth.png").unwrap();
        assert_eq!(deletion.without_picture, ["Moth", "Moth 2", "Nest in nest"]);
        bench.workspace.delete_file("pictures/moth.png").unwrap();
        let found = problems(&bench.workspace);
        assert!(found.contains(&"There is no picture moth.png (in nest)".to_owned()), "{found:?}");
        bench.check_undo(&before);
    }

    #[test]
    fn a_damaged_file_is_the_only_problem() {
        let mut bench = Bench::new("damaged");
        let file = bench.workspace.folder.path("animations/moth.png.frames");
        fs::write(&file, "lindworm-frames 1\n\n<<<<<<< HEAD\n").unwrap();
        bench.workspace.look_at_files();
        assert_eq!(problems(&bench.workspace), Vec::<String>::new());
        assert_eq!(bench.workspace.sheet("moth.png").columns, 4, "an open project keeps it");

        let root = bench.workspace.folder.root().to_owned();
        bench.workspace.let_go();
        bench.workspace = Workspace::open_with(&root, Builder::idle).unwrap();
        assert_eq!(problems(&bench.workspace), ["animations/moth.png.frames is damaged"]);
        bench.workspace.add_picture_object("moth.png", [1.0; 2]);
        assert!(bench.workspace.save());
        assert!(fs::read_to_string(&file).unwrap().ends_with("HEAD\n"));
    }

    #[test]
    fn wrong_names_are_found() {
        let mut bench = Bench::new("wrong-names");
        let workspace = &mut bench.workspace;
        workspace.show_code("wings.rs", None);
        workspace.code.current().unwrap().edit.insert("// animation\nfn a() { b.play(\"fyl\") }\n");
        workspace.look_at_code();
        let findings = workspace.findings();
        assert_eq!(findings[0].text, "No picture has an animation called fyl");
        assert_eq!(findings[0].details, ["Do you mean fly?"]);
        assert!(matches!(&findings[0].goal, Goal::Code(file, _, 18) if file == "wings.rs"));
        workspace.code.current().unwrap().edit.undo();
        workspace.look_at_code();
        assert!(workspace.findings().is_empty());

        let object = workspace.selection[0];
        workspace.set_fields("animation", "frames", vec![(object, "land".to_owned())], None);
        let mut sheet = workspace.sheet("moth.png");
        sheet.columns = 2;
        workspace.set_sheet("Cut", sheet, None);
        let findings = workspace.findings();
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].text, "Moth 2: moth.png has no animation called land");
        workspace.repair(&findings[0].repair.as_ref().unwrap().1);
        assert_eq!(findings[1].text, "fly of moth.png has frames that do not exist");
        assert_eq!(workspace.findings().len(), 1);

        fs::remove_file(workspace.folder.path("pictures/moth.png")).unwrap();
        workspace.look_at_files();
        let findings = workspace.findings();
        let orphan = findings.iter().find(|finding| finding.repair.is_some()).unwrap();
        assert_eq!(orphan.repair.as_ref().unwrap().1, Repair::ForgetSheet("moth.png".to_owned()));
        workspace.repair(&orphan.repair.as_ref().unwrap().1);
        assert!(workspace.document.all().sheets.is_empty());
    }

    #[test]
    fn pictures_from_elsewhere_are_copied() {
        let mut bench = Bench::new("adding");
        let before = bench.state();
        let other = Folder::create(
            &std::env::temp_dir().join(format!("lindworm-elsewhere-{}", std::process::id())),
            "Elsewhere",
        );
        let other = other.unwrap();
        write(&other, "moth.png", 20, 10);
        write(&other, "bee.png", 48, 16);
        other.write("pictures/bad.png", "no picture").unwrap();
        let path = |name: &str| other.path("pictures").join(name);
        bench.workspace.add_pictures(&[path("moth.png"), path("bee.png"), path("bad.png")]);
        let notice = bench.workspace.notice.as_ref().unwrap();
        assert!(
            notice.text.starts_with("2 pictures added, but not all: bad.png"),
            "{}",
            notice.text
        );
        assert_eq!(bench.workspace.pictures.loaded.size("moth_2.png"), Some([20, 10]));
        assert_eq!(bench.workspace.pictures.loaded.size("moth.png"), Some([64, 16]));
        bench.check_undo(&before);
        bench.workspace.redo().unwrap();

        let revision = bench.workspace.document.revision();
        bench.workspace.add_pictures(&[path("bee.png")]);
        assert_eq!(bench.workspace.document.revision(), revision, "it is there already");
        assert_eq!(bench.workspace.notice.as_ref().unwrap().step, None, "nothing to undo");
        bench.workspace.add_pictures(&[other.path("Cargo.toml")]);
        assert!(bench.workspace.notice.as_ref().unwrap().is_error);

        // The first use cuts it, and the size of one frame suits it.
        bench.workspace.add_object("Bee", None, [0.0; 2], Vec::new());
        bench.workspace.add_component("sprite");
        bench.workspace.choose_picture("sprite", "picture", "bee.png");
        assert_eq!(bench.workspace.sheet("bee.png").columns, 3);
        let bee = bench.workspace.first_selected().unwrap().part("sprite").unwrap();
        assert_eq!((bee.field("picture"), bee.field("size")), (Some("bee.png"), Some("1 1")));
        fs::remove_dir_all(other.root()).unwrap();
    }
}
