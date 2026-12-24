//! Everything that is wrong with the project right now, from the compiler, the
//! scene and the files, each with a way to repair it if there is one.

use lindworm_document::Change;
use lindworm_world::SceneObject;

use crate::names::title;
use crate::project::MAIN_FILE;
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
    Objects(Vec<u32>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Repair {
    /// Takes a module without a file out of `main.rs` and the scene.
    ForgetCode(String),
    /// Removes a component from all objects.
    RemoveComponent(String),
    /// Forgets the value of a field that does not fit any more.
    ForgetValue { object: u32, component: String, field: String },
    /// For hinges that hold nothing.
    HangOnBackground(Vec<u32>),
}

/// Such a hinge holds nothing, so the object falls.
pub fn hangs_on_itself(object: &SceneObject) -> bool {
    let to = object.part("hinge").and_then(|hinge| hinge.field("to"));
    to.is_some_and(|to| u32::from_str_radix(to, 16) == Ok(object.id))
}

impl Workspace {
    pub fn findings(&self) -> Vec<Finding> {
        let mut findings = self.missing_code();
        // Without the file, the compiler finds nothing that would help.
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
        findings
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
        let mut unknown: Vec<(&str, Vec<u32>)> = Vec::new();
        for object in &self.document.scene().objects {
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
        let finding = |(name, objects): (&str, Vec<u32>)| Finding {
            is_error: false,
            text: format!("The game has no component {}", title(name)),
            details: vec![format!("It does nothing on {}.", self.names_of(&objects))],
            full: String::new(),
            goal: Goal::Objects(objects),
            repair: Some(("Remove it", Repair::RemoveComponent(name.to_owned()))),
        };
        unknown.into_iter().map(finding).collect()
    }

    fn values_that_do_not_fit(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for issue in &self.run.issues {
            // The scene may have changed since the game was started.
            let object = self.document.scene().get(issue.object);
            let part = object.and_then(|object| object.part(&issue.component));
            let Some(object) = object.filter(|_| {
                !issue.field.is_empty()
                    && part.is_some_and(|part| part.field(&issue.field).is_some())
            }) else {
                continue;
            };
            let (component, field) = (title(&issue.component), title(&issue.field).to_lowercase());
            findings.push(Finding {
                is_error: false,
                text: format!("{}, {component}, {field}: {}", object.name, issue.problem),
                details: Vec::new(),
                full: String::new(),
                goal: Goal::Objects(vec![object.id]),
                repair: Some((
                    "Use the default",
                    Repair::ForgetValue {
                        object: object.id,
                        component: issue.component.clone(),
                        field: issue.field.clone(),
                    },
                )),
            });
        }
        findings
    }

    fn loose_hinges(&self) -> Option<Finding> {
        let loose = self.document.scene().objects.iter().filter(|object| hangs_on_itself(object));
        let loose: Vec<u32> = loose.map(|object| object.id).collect();
        (!loose.is_empty()).then(|| Finding {
            is_error: false,
            text: format!("The hinge of {} hangs on itself", self.names_of(&loose)),
            details: vec!["It holds nothing that way.".to_owned()],
            full: String::new(),
            goal: Goal::Objects(loose.clone()),
            repair: Some(("Hang it on the background", Repair::HangOnBackground(loose))),
        })
    }

    /// Such as "Box, Circle and 3 more".
    fn names_of(&self, objects: &[u32]) -> String {
        const SHOWN: usize = 3;
        let scene = self.document.scene();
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

    pub fn repair(&mut self, repair: &Repair) {
        let done = match repair {
            Repair::ForgetCode(module) => {
                let result = self.forget_missing(module);
                self.check_done(result).map(|()| format!("{} is out of the game", title(module)))
            }
            Repair::RemoveComponent(component) => {
                let changes = self.removing_everywhere(&[component]);
                let name = title(component);
                let is_done = self.document.apply(&format!("Remove {name}"), changes);
                is_done.then(|| format!("{name} removed from all objects"))
            }
            Repair::ForgetValue { object, component, field } => {
                let change = Change::SetField {
                    object: *object,
                    component: component.clone(),
                    field: field.clone(),
                    value: None,
                };
                let is_done = self.document.apply(&format!("Reset {}", title(field)), [change]);
                is_done.then(|| format!("{} uses the default", title(field)))
            }
            Repair::HangOnBackground(objects) => {
                let changes = objects.iter().map(|object| Change::SetField {
                    object: *object,
                    component: "hinge".to_owned(),
                    field: "to".to_owned(),
                    value: None,
                });
                let is_done = self.document.apply("Hang on the background", changes);
                is_done.then(|| format!("{} hangs on the background", self.names_of(objects)))
            }
        };
        if let Some(text) = done {
            self.say_with_undo(text);
        }
    }
}
