//! Everything that is wrong with the project right now, from the compiler, the
//! scene and the files, each with a way to repair it if there is one.

use lindworm_document::Change;
use lindworm_link::{FieldKind, IssueInfo};
use lindworm_world::{MAIN, Scene, SceneObject};

use crate::checks::Checked;
use crate::filing::removing;
use crate::names::title;
use crate::project::MAIN_FILE;
use crate::view;
use crate::workspace::Workspace;

pub struct Finding {
    pub is_error: bool,
    pub text: String,
    pub details: Vec<String>,
    /// Everything that the compiler wrote about it.
    pub full: String,
    pub goal: Goal,
    /// What the button says, and what it does.
    pub repair: Option<(&'static str, Repair)>,
}

/// Where a click leads.
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    Nowhere,
    /// The file relative to `src`, the line and the column.
    Code(String, u32, u32),
    /// The name of a scene, and objects in it.
    Objects(String, Vec<u32>),
    /// The frames of a picture.
    Picture(String),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Repair {
    /// Takes a module without a file out of `main.rs` and the scene.
    ForgetCode(String),
    /// Removes a component from all objects of a scene.
    RemoveComponent { scene: String, component: String },
    /// Forgets the value of a field that does not fit any more.
    ForgetValue { scene: String, object: u32, component: String, field: String },
    /// For hinges that hold nothing.
    HangOnBackground { scene: String, objects: Vec<u32> },
    /// Forgets the frames of a picture that is gone.
    ForgetSheet(String),
    /// Asks for a new name for a file.
    RenameFile(String),
}

/// Says which scene a problem is in, once there is more than one.
pub fn in_scene(all: &Scene, name: &str) -> String {
    if all.others.is_empty() { String::new() } else { format!(" (in {name})") }
}

/// Such as "Box, Circle and 3 more".
pub fn names_of(scene: &Scene, objects: &[u32]) -> String {
    const SHOWN: usize = 3;
    let names = objects.iter().filter_map(|id| Some(scene.get(*id)?.name.as_str()));
    let names: Vec<&str> = names.collect();
    match names.as_slice() {
        [first @ .., last] if (1..SHOWN).contains(&first.len()) => {
            format!("{} and {last}", first.join(", "))
        }
        names if names.len() > SHOWN => {
            let more = names.len() - SHOWN + 1;
            format!("{} and {more} more", names[..SHOWN - 1].join(", "))
        }
        names => names.join(", "),
    }
}

/// Such a hinge holds nothing, so the object falls.
pub fn hangs_on_itself(object: &SceneObject) -> bool {
    let to = object.part("hinge").and_then(|hinge| hinge.field("to"));
    to.is_some_and(|to| u32::from_str_radix(to, 16) == Ok(object.id))
}

impl Workspace {
    pub fn findings(&self) -> Vec<Finding> {
        let mut findings = self.missing_code();
        findings.extend(self.components_of_the_engine());
        // The compiler finds nothing that would help with these.
        let is_code_gone = !findings.is_empty();
        let main = MAIN_FILE.trim_start_matches("src/");
        for problem in &self.builder.problems {
            let place = problem.place.as_ref();
            if is_code_gone && place.is_some_and(|(file, ..)| file == main) {
                continue;
            }
            findings.push(Finding {
                is_error: problem.is_error,
                text: problem.text.clone(),
                details: problem.details.clone(),
                full: problem.full.clone(),
                goal: match place {
                    Some((file, line, column)) => Goal::Code(file.clone(), *line, *column),
                    None => Goal::Nowhere,
                },
                repair: None,
            });
        }
        findings.extend(self.unknown_components());
        findings.extend(self.values_that_do_not_fit());
        findings.extend(self.loose_hinges());
        let pictures = &self.pictures;
        let scene = self.document.all();
        let (components, damaged) = (self.components(), self.damaged_files());
        let (sheets, code) = (&scene.sheets, &self.code_mentions);
        let checked = Checked { pictures, scene, sheets, components, code, damaged };
        findings.extend(checked.findings());
        findings
    }

    /// A newer engine can bring a component that the game already has.
    fn components_of_the_engine(&self) -> Vec<Finding> {
        let own = self.own_code.iter().filter(|own| own.exists);
        let own = own.filter(|own| own.components.iter().any(|name| self.is_block(name)));
        own.map(|own| {
            let name = title(&own.module);
            Finding {
                is_error: true,
                text: format!("The engine has a component called {name} as well"),
                details: vec![format!(
                    "Give the one in src/{} another name. The code and all objects follow.",
                    own.file
                )],
                full: String::new(),
                goal: Goal::Code(own.file.clone(), 1, 1),
                repair: Some(("Rename it", Repair::RenameFile(format!("src/{}", own.file)))),
            }
        })
        .collect()
    }

    fn missing_code(&self) -> Vec<Finding> {
        let missing = self.own_code.iter().filter(|own| !own.exists);
        missing
            .map(|own| Finding {
                is_error: true,
                text: format!("The code of {} is gone", title(&own.module)),
                details: vec![format!(
                    "There is no src/{} any more, but main.rs still lists it. Bring the file back, \
                     or take it out of the game.",
                    own.file
                )],
                full: String::new(),
                goal: Goal::Nowhere,
                repair: Some(("Take it out", Repair::ForgetCode(own.module.clone()))),
            })
            .collect()
    }

    fn unknown_components(&self) -> Vec<Finding> {
        if !self.run.is_ready() {
            return Vec::new();
        }
        let mut findings = Vec::new();
        for (scene_name, scene) in self.document.scenes() {
            let mut unknown: Vec<(&str, Vec<u32>)> = Vec::new();
            for object in &scene.objects {
                for part in &object.parts {
                    let name = part.component.as_str();
                    // Its code may be there, but not built yet.
                    let is_listed = || {
                        let mut own = self.own_code.iter().flat_map(|own| &own.components);
                        own.any(|component| component == name)
                    };
                    if self.component(name).is_some() || is_listed() {
                        continue;
                    }
                    match unknown.iter_mut().find(|(other, _)| *other == name) {
                        Some((_, objects)) => objects.push(object.id),
                        None => unknown.push((name, vec![object.id])),
                    }
                }
            }
            for (name, objects) in unknown {
                let place = in_scene(self.document.all(), scene_name);
                let repair = Repair::RemoveComponent {
                    scene: scene_name.to_owned(),
                    component: name.to_owned(),
                };
                findings.push(Finding {
                    is_error: false,
                    text: format!("The game has no component {}{place}", title(name)),
                    details: vec![format!("It does nothing on {}.", names_of(scene, &objects))],
                    full: String::new(),
                    goal: Goal::Objects(scene_name.to_owned(), objects),
                    repair: Some(("Remove it", repair)),
                });
            }
        }
        findings
    }

    /// Whether the editor finds this by itself, with or without a game.
    fn is_checked_already(&self, issue: &IssueInfo) -> bool {
        let field = self
            .component(&issue.component)
            .and_then(|component| component.fields.iter().find(|field| field.name == issue.field));
        (&*issue.component, &*issue.field) == ("animation", "frames")
            || field.is_some_and(|field| field.kind == FieldKind::Scene)
    }

    fn values_that_do_not_fit(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        let issues = &self.run.issues;
        for (place, issue) in issues.iter().enumerate() {
            // A scene that others have a copy of is checked once with each of them.
            if issues[..place].contains(issue) || self.is_checked_already(issue) {
                continue;
            }
            let scene_name = if issue.scene.is_empty() { MAIN } else { &issue.scene };
            // The scene may have changed since the game was started.
            let scene = self.document.get(scene_name);
            let object = scene.and_then(|scene| scene.get(issue.object));
            let part = object.and_then(|object| object.part(&issue.component));
            let Some(object) = object.filter(|_| {
                !issue.field.is_empty()
                    && part.is_some_and(|part| part.field(&issue.field).is_some())
            }) else {
                continue;
            };
            let (component, field) = (title(&issue.component), title(&issue.field).to_lowercase());
            let place = in_scene(self.document.all(), scene_name);
            findings.push(Finding {
                is_error: false,
                text: format!("{}, {component}, {field}: {}{place}", object.name, issue.problem),
                details: Vec::new(),
                full: String::new(),
                goal: Goal::Objects(scene_name.to_owned(), vec![object.id]),
                repair: Some((
                    "Use the default",
                    Repair::ForgetValue {
                        scene: scene_name.to_owned(),
                        object: object.id,
                        component: issue.component.clone(),
                        field: issue.field.clone(),
                    },
                )),
            });
        }
        findings
    }

    fn loose_hinges(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, scene) in self.document.scenes() {
            let loose = scene.objects.iter().filter(|object| hangs_on_itself(object));
            let loose: Vec<u32> = loose.map(|object| object.id).collect();
            if loose.is_empty() {
                continue;
            }
            let place = in_scene(self.document.all(), name);
            let repair =
                Repair::HangOnBackground { scene: name.to_owned(), objects: loose.clone() };
            findings.push(Finding {
                is_error: false,
                text: format!("The hinge of {} hangs on itself{place}", names_of(scene, &loose)),
                details: vec!["It holds nothing that way.".to_owned()],
                full: String::new(),
                goal: Goal::Objects(name.to_owned(), loose),
                repair: Some(("Hang it on the background", repair)),
            });
        }
        findings
    }

    pub fn repair(&mut self, repair: &Repair) {
        let done = match repair {
            Repair::ForgetCode(module) => {
                let result = self.forget_missing(module);
                self.check_done(result).map(|()| format!("{} is out of the game", title(module)))
            }
            Repair::RemoveComponent { scene, component } => {
                let found = self.document.get(scene);
                let changes = found.map_or(Vec::new(), |found| removing(found, &[component]));
                let name = title(component);
                let is_done = self.apply_in(scene, &format!("Remove {name}"), changes);
                let place = in_scene(self.document.all(), scene);
                is_done.then(|| format!("{name} removed from all objects{place}"))
            }
            Repair::ForgetValue { scene, object, component, field } => {
                let change = Change::SetField {
                    object: *object,
                    component: component.clone(),
                    field: field.clone(),
                    value: None,
                };
                let step = format!("Reset {}", title(field));
                let is_done = self.apply_in(scene, &step, vec![change]);
                is_done.then(|| format!("{} uses the default", title(field)))
            }
            Repair::HangOnBackground { scene, objects } => {
                let changes = objects.iter().map(|object| Change::SetField {
                    object: *object,
                    component: "hinge".to_owned(),
                    field: "to".to_owned(),
                    value: None,
                });
                let is_done = self.apply_in(scene, "Hang on the background", changes.collect());
                let found = self.document.get(scene).filter(|_| is_done);
                found.map(|found| format!("{} hangs on the background", names_of(found, objects)))
            }
            Repair::ForgetSheet(picture) => {
                let change = Change::SetSheet { picture: picture.clone(), sheet: None };
                let is_done = self.document.apply("Remove the animations", [change]);
                is_done.then(|| format!("The animations of {picture} are removed"))
            }
            Repair::RenameFile(path) => {
                view::rename_file(self, path);
                None
            }
        };
        if let Some(text) = done {
            self.say_with_undo(text);
        }
    }

    /// Changes a scene, which does not have to be the open one.
    fn apply_in(&mut self, scene: &str, step: &str, changes: Vec<Change>) -> bool {
        self.document.apply(step, [Change::In { scene: scene.to_owned(), changes }])
    }
}
