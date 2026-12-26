//! Finds buttons that nobody can press, and what else does not work in an interface.

use std::iter::successors;

use lindworm_document::Document;
use lindworm_world::{MAIN, Scene, SceneObject};

use super::{Checked, scenes_of};
use crate::findings::{Finding, Goal, in_scene, names_of, warning};
use crate::stage::Stage;

/// What the player can choose.
const CHOICES: [&str; 4] = ["button", "slider", "picker", "entry"];

impl Checked<'_> {
    pub(super) fn interface_mistakes(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, scene) in scenes_of(self.scene) {
            let mut find = |mistake: Option<Mistake>, objects: Vec<u32>| {
                findings
                    .extend(mistake.map(|mistake| self.finding(name, scene, &mistake, objects)));
            };
            let (is_out, has_no_size) =
                (self.out_of_reach(name, scene), self.without_a_size(scene));
            find((!is_out.is_empty()).then_some(Mistake::OUT_OF_REACH), is_out);
            find((!has_no_size.is_empty()).then_some(Mistake::NO_SIZE), has_no_size);
            let inside: Vec<u32> = self
                .with(scene, &["overlay"])
                .filter(|it| it.parent.is_some())
                .map(|object| object.id)
                .collect();
            find((!inside.is_empty()).then_some(Mistake::INSIDE), inside);
            for object in &scene.objects {
                // The outermost object of a part gets this in each of its copies.
                let is_part = name != MAIN && scene.top().is_some_and(|top| top.id == object.id);
                find(self.unfinished(object).filter(|_| !is_part), vec![object.id]);
            }
        }
        findings
    }

    /// What the player cannot see all of, in any scene. This loads every scene with an
    /// interface, which is too slow for every frame of the editor.
    pub fn beyond_the_screen(&self) -> Vec<Finding> {
        let mut document = Document::new(self.scene.clone());
        let scenes = scenes_of(self.scene).filter(|(_, scene)| has_overlay(scene));
        let mut find = |name: &str| {
            document.open(name);
            beyond_the_screen(self.scene, name, &Stage::new(&document.alone()))
        };
        scenes.filter_map(|(name, _)| find(name)).collect()
    }

    fn finding(&self, name: &str, scene: &Scene, mistake: &Mistake, ids: Vec<u32>) -> Finding {
        let place = in_scene(self.scene, name);
        let text = format!("{}{place} {}", names_of(scene, &ids), mistake.text);
        let goal = Goal::Objects(name.to_owned(), ids);
        Finding { goal, ..warning(text, mistake.details.to_owned()) }
    }

    /// The object, and the outermost ones of the scenes that it is a copy of.
    fn sources<'a>(&'a self, object: &'a SceneObject) -> impl Iterator<Item = &'a SceneObject> {
        let all = self.scene;
        let source = |object: &&'a SceneObject| all.other(object.from.as_deref()?)?.top();
        // A damaged file could have a scene inside of itself.
        successors(Some(object), source).take(all.others.len() + 1)
    }

    fn has_any(&self, object: &SceneObject, components: &[&str]) -> bool {
        let has = |component: &&str| self.sources(object).any(|it| it.part(component).is_some());
        components.iter().any(has)
    }

    fn value<'a>(&'a self, object: &'a SceneObject, component: &str, field: &str) -> &'a str {
        let value = self.sources(object).find_map(|it| it.part(component)?.field(field));
        value.unwrap_or_default()
    }

    fn with<'a>(
        &'a self,
        scene: &'a Scene,
        components: &'a [&str],
    ) -> impl Iterator<Item = &'a SceneObject> {
        scene.objects.iter().filter(|object| self.has_any(object, components))
    }

    /// What can be chosen, but is in no overlay.
    fn out_of_reach(&self, name: &str, scene: &Scene) -> Vec<u32> {
        // A scene that can be placed may be a part of an interface.
        if name != MAIN && scene.top().is_some() {
            return Vec::new();
        }
        let is_out = |object: &&SceneObject| {
            let parent = |object: &&SceneObject| scene.get(object.parent?);
            let around = successors(Some(*object), parent).take(scene.objects.len());
            !around.into_iter().any(|object| self.has_any(object, &["overlay"]))
        };
        self.with(scene, &CHOICES).filter(is_out).map(|object| object.id).collect()
    }

    /// What the mouse cannot find.
    fn without_a_size(&self, scene: &Scene) -> Vec<u32> {
        let found = self.with(scene, &CHOICES);
        found.filter(|it| !self.has_any(it, &["shape", "sprite"])).map(|object| object.id).collect()
    }

    /// Whether a level can change behind this scene, or without any.
    fn is_transition(&self, scene: &str) -> bool {
        let top = self.scene.other(scene).and_then(Scene::top);
        scene.is_empty() || top.is_some_and(|top| self.has_any(top, &["transition"]))
    }

    /// Something that nobody has said yet what it is for.
    fn unfinished(&self, object: &SceneObject) -> Option<Mistake> {
        let value = |field| self.value(object, "button", field);
        let button = match value("does") {
            "Open" | "OpenLevel" if value("scene").is_empty() => Some(Mistake::NO_SCENE),
            "OpenLevel" if !self.is_transition(value("through")) => Some(Mistake::NO_TRANSITION),
            "ShowPage" if value("page").is_empty() => Some(Mistake::NO_PAGE),
            "ChangeKey" if self.scene.actions.get(value("action")).is_none() => {
                Some(Mistake::NO_ACTION)
            }
            _ => None,
        };
        let is_nameless = |component: &&str| {
            let sets = self.value(object, component, "sets");
            matches!(sets, "Volume" | "Own") && self.value(object, component, "name").is_empty()
        };
        let sets = ["slider", "picker"].iter().any(is_nameless);
        button.or(sets.then_some(Mistake::NO_NAME))
    }
}

fn has_overlay(scene: &Scene) -> bool {
    scene.objects.iter().any(|object| object.part("overlay").is_some())
}

/// What the player cannot see all of. `stage` shows the scene. Windows of other shapes than
/// 16 by 9 only show more, so there it can only be less.
pub fn beyond_the_screen(all: &Scene, name: &str, stage: &Stage) -> Option<Finding> {
    let ids = Some(stage.beyond_the_screen()).filter(|ids| !ids.is_empty())?;
    let names = names_of(all.other(name).unwrap_or(all), &ids);
    let text = format!("{names}{} cannot be seen in full", in_scene(all, name));
    let details = "It leaves the screen. Pin it to an edge, make it smaller, or let the stack \
                   around it show less, so that it scrolls.";
    let goal = Goal::Objects(name.to_owned(), ids);
    Some(Finding { goal, ..warning(text, details.to_owned()) })
}

/// What comes after the names of the objects, and what helps.
struct Mistake {
    text: &'static str,
    details: &'static str,
}

impl Mistake {
    const OUT_OF_REACH: Mistake = Mistake {
        text: "cannot be chosen",
        details: "Buttons, sliders, pickers and entries only work inside of an object with the \
                  component overlay.",
    };
    const NO_SIZE: Mistake = Mistake {
        text: "cannot be pressed with the mouse",
        details: "The mouse finds it by its shape or its sprite, and it has neither.",
    };
    const INSIDE: Mistake = Mistake {
        text: "has an overlay, but is inside of another object",
        details: "An overlay stays on the screen, and belongs on the outermost object.",
    };
    const NO_SCENE: Mistake =
        Mistake { text: "opens nothing", details: "Choose the scene of its component button." };
    const NO_TRANSITION: Mistake = Mistake {
        text: "cannot change the level",
        details: "The scene in Through of its component button needs the component transition on \
                  its outermost object. Object > Add effect has some that are finished.",
    };
    const NO_PAGE: Mistake =
        Mistake { text: "shows no page", details: "Choose the page of its component button." };
    const NO_ACTION: Mistake = Mistake {
        text: "changes no key",
        details: "The action of its component button has to be the name of one on the page Input.",
    };
    const NO_NAME: Mistake = Mistake {
        text: "sets nothing",
        details: "Its name has to be that of a group of sounds, such as music, or of a setting.",
    };
}

#[cfg(test)]
mod tests {
    use lindworm_document::Damaged;
    use lindworm_world::Actions;

    use super::*;
    use crate::code::mentions::CodeMentions;
    use crate::fonts::FontFiles;
    use crate::pictures::PictureFiles;
    use crate::sounds::SoundFiles;
    use crate::stage::{Sight, Window};

    fn mistakes(scene: &Scene) -> Vec<String> {
        let checked = Checked {
            pictures: &PictureFiles::default(),
            sounds: &SoundFiles::default(),
            fonts: &FontFiles::default(),
            scene,
            sheets: &[],
            components: &[],
            tables: &[],
            code: &CodeMentions::default(),
            damaged: &Damaged::default(),
        };
        checked.interface_mistakes().into_iter().map(|finding| finding.text).collect()
    }

    fn scene(objects: &str) -> Scene {
        Scene::parse(&format!("lindworm-scene 1\n{objects}")).unwrap()
    }

    #[test]
    fn what_leaves_the_screen_is_found() {
        let menu = |x: i32| {
            scene(&format!(
                "\nobject 1 Menu\n  overlay\n\nobject 2 Play\n  in 1\n  place\n    \
                 position {x} 0\n  shape\n    size 6 1\n  button\n"
            ))
        };
        let found = |x: i32, window| {
            let all = menu(x);
            let stage = Stage::seen(&all, Sight { window, ..Sight::default() });
            beyond_the_screen(&all, MAIN, &stage).map(|finding| finding.text)
        };
        for window in Window::ALL {
            // 20 units are as high as the screen, so half of its width is 17.8.
            assert_eq!(found(14, window), None);
        }
        assert_eq!(found(16, Window::Normal).as_deref(), Some("Play cannot be seen in full"));
        assert_eq!(found(16, Window::Wide), None);
    }

    #[test]
    fn buttons_that_do_nothing_are_found() {
        // A part may lack what only its copies have.
        let part = scene("\nobject 1 Button\n  shape\n  button\n    does Open\n");
        let mut all = scene(
            "
object 1 Menu
  overlay

object 2 Play
  from parts/button
  in 1

object 3 Settings
  from parts/button
  in 1
  button
    scene settings

object 4 Jump
  from parts/button
  in 1
  button
    action jump
    does ChangeKey

object 9 Walk
  from parts/button
  in 1
  button
    action walk
    does ChangeKey

object 5 Music
  in 1
  shape
  slider
    sets Volume

object 6 Bare
  in 1
  button

object 7 Lost
  from parts/button
  button
    does Close

object 8 Second
  in 1
  overlay

object 10 Cave
  from parts/button
  in 1
  button
    does OpenLevel
    scene cave
    through cave

object 11 Forest
  from parts/button
  in 1
  button
    does OpenLevel
    scene cave
    through parts/fade
",
        );
        all.others.push(("parts/button".to_owned(), part));
        all.others.push(("cave".to_owned(), scene("\nobject 1 Cave\n")));
        let fade = scene("\nobject 1 Fade\n  overlay\n  transition\n");
        all.others.push(("parts/fade".to_owned(), fade));
        let expected = [
            "Lost (in main) cannot be chosen",
            "Bare (in main) cannot be pressed with the mouse",
            "Second (in main) has an overlay, but is inside of another object",
            "Play (in main) opens nothing",
            "Jump (in main) changes no key",
            "Walk (in main) changes no key",
            "Music (in main) sets nothing",
            "Cave (in main) cannot change the level",
        ];
        assert_eq!(mistakes(&all), expected);

        // The player can also change the keys of a direction.
        let actions = "lindworm-actions 1\n\nbutton jump\n  Space\n\ndirection walk\n  W A S D\n";
        all.actions = Actions::parse(actions).unwrap();
        assert!(!mistakes(&all).iter().any(|text| text.contains("changes no key")));
    }
}
