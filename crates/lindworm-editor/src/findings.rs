//! Everything that is wrong with the project right now, from the compiler, the
//! scene and the files, each with a way to repair it if there is one.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use lindworm_document::{Change, Damaged};
use lindworm_link::{ComponentInfo, FieldInfo, FieldKind, IssueInfo};
use lindworm_world::{MAIN, Scene, SceneObject};

use crate::assets::Asset;
use crate::checks::{Checked, beyond_the_screen, is_checked_here};
use crate::filing::removing;
use crate::names::title;
use crate::project::MAIN_FILE;
use crate::view;
use crate::workspace::{Workspace, check};

/// The findings as they were made last, so that they are not made anew in every frame, which
/// takes long for a large project.
pub struct Found {
    made: Made,
    at: Instant,
    findings: Vec<Finding>,
}

/// What the findings are made of.
#[derive(PartialEq)]
struct Made {
    document: u64,
    staged: (u64, String),
    built: (u32, usize),
    /// The files of the project, the pictures, sounds and fonts, and the names in the code.
    files: [u64; 5],
    damaged: Damaged,
    components: [usize; 2],
    /// The tick from which the run strays, and the tick of a check that does not hold.
    run: [Option<u32>; 2],
    sounds_missing: usize,
    /// How many modules `main.rs` names.
    modules: usize,
}

/// They are made anew after this long in any case, should [`Made`] miss something.
const STALE: Duration = Duration::from_secs(5);

#[derive(Clone)]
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

/// Something that the game works without, with one line about it.
pub fn warning(text: String, details: String) -> Finding {
    Finding {
        is_error: false,
        text,
        details: vec![details],
        full: String::new(),
        goal: Goal::Nowhere,
        repair: None,
    }
}

/// What it means if a run comes out differently when its ticks are done again. `tick`
/// is the first one that was compared and was different.
pub fn why_it_strays(tick: u32) -> String {
    format!(
        "From about tick {tick} on, it came out differently when its ticks were played again, so \
         looking back does not show what happened. A rule uses something outside of the world, \
         such as a `static`, a clock or a `HashMap`."
    )
}

/// Gives a field its default again.
pub fn forget(object: u32, component: &str, field: &str) -> Change {
    let (component, field) = (component.to_owned(), field.to_owned());
    Change::SetField { object, component, field, value: None }
}

/// Where a click leads.
#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    Nowhere,
    /// The file relative to `src`, the line and the column.
    Code(String, u32, u32),
    /// The name of a scene, and objects in it.
    Objects(String, Vec<u32>),
    /// The page of a picture or a sound.
    File(Asset, String),
    /// Of the run that is shown.
    Tick(u32),
    /// The page Project of the settings.
    GameSettings,
    /// A table of data and a row in it, which can be empty.
    Row(String, String),
    /// The translations, and one text of them, which can be empty.
    Text(String),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Repair {
    /// Takes a module without a file out of `main.rs` and the scene.
    ForgetCode(String),
    /// Removes a component from all objects of a scene.
    RemoveComponent {
        scene: String,
        component: String,
    },
    /// Forgets the value of a field that does not fit any more.
    ForgetValue {
        scene: String,
        object: u32,
        component: String,
        field: String,
    },
    /// For hinges and rails that hold nothing.
    HangOnBackground {
        scene: String,
        component: String,
        objects: Vec<u32>,
    },
    /// Forgets the frames of a picture that is gone.
    ForgetSheet(String),
    /// Asks for a new name for a file.
    RenameFile(String),
    /// Moves the values of a field that is gone to another one, wherever they fit.
    MoveValues {
        component: String,
        field: String,
        to: String,
    },
    /// Forgets the values of a field that is gone, in all scenes.
    ForgetValues {
        component: String,
        field: String,
    },
    /// Deletes the rows of a table that the code does not have any more.
    RemoveTable(String),
    /// These are about rows of a table, as those above are about objects.
    ForgetCell {
        table: String,
        row: String,
        field: String,
    },
    ForgetBase {
        table: String,
        row: String,
    },
    MoveColumn {
        table: String,
        field: String,
        to: String,
    },
    ForgetColumn {
        table: String,
        field: String,
    },
    /// Lets the user choose one of these.
    Choose(Vec<(String, Repair)>),
}

/// Says which scene a problem is in, once there is more than one.
pub fn in_scene(all: &Scene, name: &str) -> String {
    if all.others.is_empty() { String::new() } else { format!(" (in {name})") }
}

/// Such as "Box, Circle and 3 more".
pub fn names_of(scene: &Scene, objects: &[u32]) -> String {
    const SHOWN: usize = 3;
    // Only as many are looked up as are shown, since there can be very many.
    let named = objects.iter().filter(|id| scene.get(**id).is_some()).count();
    let names = objects.iter().filter_map(|id| Some(scene.get(*id)?.name.as_str()));
    let names: Vec<&str> = names.take(SHOWN + 1).collect();
    match names.as_slice() {
        [first @ .., last] if (1..SHOWN).contains(&first.len()) => {
            format!("{} and {last}", first.join(", "))
        }
        names if names.len() > SHOWN => {
            let more = named - (SHOWN - 1);
            format!("{} and {more} more", names[..SHOWN - 1].join(", "))
        }
        names => names.join(", "),
    }
}

/// Such a hinge holds nothing, so the object falls.
pub fn hangs_on_itself(object: &SceneObject, component: &str) -> bool {
    let to = object.part(component).and_then(|joint| joint.field("to"));
    to.is_some_and(|to| u32::from_str_radix(to, 16) == Ok(object.id))
}

/// Whether objects can have a value for it.
fn has_field(component: &ComponentInfo, field: &str) -> bool {
    component.fields.iter().any(|known| known.name == field && known.kind != FieldKind::Hidden)
}

impl Workspace {
    /// Everything that is wrong. While something is dragged, it stays as it was.
    pub fn findings(&self) -> Vec<Finding> {
        let made = self.findings_are_made_of();
        let is_good =
            |found: &&Found| self.is_mouse_held || found.made == made && found.at.elapsed() < STALE;
        if let Some(found) = self.found.borrow().as_ref().filter(is_good) {
            return found.findings.clone();
        }
        let findings = self.look_for_findings();
        let found = Found { made, at: Instant::now(), findings: findings.clone() };
        *self.found.borrow_mut() = Some(found);
        findings
    }

    fn findings_are_made_of(&self) -> Made {
        let versions = [
            self.files_version,
            self.pictures.version(),
            self.sounds.version(),
            self.fonts.version(),
            self.code_mentions.version(),
        ];
        Made {
            document: self.document.revision(),
            staged: self.staged_from(),
            built: (self.builder.builds(), self.builder.problems.len()),
            files: versions,
            damaged: self.damaged_files().clone(),
            components: [self.components().len(), self.tables().len()],
            run: [self.run.strays_from(), self.run.broken_check().map(|broken| broken.tick)],
            sounds_missing: self.sounds.missing().count(),
            modules: self.own_code.len(),
        }
    }

    fn look_for_findings(&self) -> Vec<Finding> {
        let missing = self.missing_code();
        // The compiler finds nothing that would help with these.
        let is_code_gone = !missing.is_empty();
        let mut findings = missing;
        findings.extend(self.components_of_the_engine());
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
        findings.extend(self.values_without_a_field());
        findings.extend(self.values_that_do_not_fit());
        findings.extend(self.findings_of_tables());
        findings.extend(self.loose_joints());
        let (pictures, sounds, fonts) = (&self.pictures, &self.sounds, &self.fonts);
        let scene = self.document.all();
        let (components, damaged) = (self.components(), self.damaged_files());
        let (sheets, code) = (&scene.sheets, &self.code_mentions);
        let tables = self.tables();
        let checked =
            Checked { pictures, sounds, fonts, scene, sheets, components, tables, code, damaged };
        findings.extend(checked.findings());
        findings.extend(beyond_the_screen(scene, self.document.name(), &self.stage));
        findings.extend(self.sounds_not_there(&findings));
        findings.extend(self.scenes_damaged_just_now(&findings));
        let does_not_repeat =
            |tick| warning("This run does not repeat".into(), why_it_strays(tick));
        findings.extend(self.run.strays_from().map(does_not_repeat));
        findings.extend(self.run.broken_check().map(|broken| {
            let text = format!("The check {} does not hold in tick {}", broken.check, broken.tick);
            Finding { goal: Goal::Tick(broken.tick), ..warning(text, broken.message.clone()) }
        }));
        findings
    }

    /// Code can put the name of a sound together, so only a run shows that it is not
    /// there. `known` is what was found already.
    fn sounds_not_there(&self, known: &[Finding]) -> Vec<Finding> {
        let text = |name: &String| format!("There is no sound {name}");
        let missing = self.sounds.missing().map(text);
        // A check names the scene behind the same sound: "There is no sound x (in y)".
        let missing = missing.filter(|text| {
            let in_scene = format!("{text} (");
            !known.iter().any(|known| known.text == *text || known.text.starts_with(&in_scene))
        });
        missing.map(|text| warning(text, "The game wanted to play it.".to_owned())).collect()
    }

    /// Another program damaged these while the project was open, so the editor did not
    /// take them over. `known` is what was found already.
    fn scenes_damaged_just_now(&self, known: &[Finding]) -> Vec<Finding> {
        let found = self.unreadable_scenes.iter().map(|(path, problem)| {
            let details =
                format!("In {problem}. Until it is repaired, the editor keeps what it had.");
            Finding { is_error: true, ..warning(format!("{path} is damaged"), details) }
        });
        let found = found.filter(|new| !known.iter().any(|old| old.text == new.text));
        found.collect()
    }

    /// A newer engine can bring a component that the game already has.
    fn components_of_the_engine(&self) -> Vec<Finding> {
        let own = self.own_code.iter().filter(|own| own.exists);
        let own = own.filter(|own| own.components.iter().any(|name| self.is_block(name)));
        own.map(|own| {
            let text = format!("The engine has a component called {} as well", title(&own.module));
            let details = format!(
                "Give the one in src/{} another name. The code and all objects follow.",
                own.file
            );
            Finding {
                is_error: true,
                goal: Goal::Code(own.file.clone(), 1, 1),
                repair: Some(("Rename it", Repair::RenameFile(format!("src/{}", own.file)))),
                ..warning(text, details)
            }
        })
        .collect()
    }

    fn missing_code(&self) -> Vec<Finding> {
        let missing = self.own_code.iter().filter(|own| !own.exists);
        let finding = missing.map(|own| {
            let text = format!("The code of {} is gone", title(&own.module));
            let details = format!(
                "There is no src/{} any more, but main.rs still lists it. Bring the file back, \
                 or take it out of the game.",
                own.file
            );
            Finding {
                is_error: true,
                repair: Some(("Take it out", Repair::ForgetCode(own.module.clone()))),
                ..warning(text, details)
            }
        });
        finding.collect()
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
                let text = format!("The game has no component {}{place}", title(name));
                let details = format!("It does nothing on {}.", names_of(scene, &objects));
                findings.push(Finding {
                    goal: Goal::Objects(scene_name.to_owned(), objects),
                    repair: Some(("Remove it", repair)),
                    ..warning(text, details)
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
            || field.is_some_and(|field| is_checked_here(&field.kind))
    }

    fn values_that_do_not_fit(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        // A scene that others have a copy of is checked once with each of them.
        let mut seen = HashSet::new();
        // The objects of each scene by their ids, once one of them is asked for.
        let mut known: HashMap<&str, HashMap<u32, &SceneObject>> = HashMap::new();
        for issue in &self.run.issues {
            if issue.row.is_some()
                || !seen.insert(issue)
                || self.is_checked_already(issue)
                || self.is_field_gone(issue)
            {
                continue;
            }
            let scene_name = if issue.scene.is_empty() { MAIN } else { &issue.scene };
            // The scene may have changed since the game was started.
            let objects = known.entry(scene_name).or_insert_with(|| {
                let objects = self.document.get(scene_name).map(|scene| scene.objects.iter());
                objects.into_iter().flatten().map(|object| (object.id, object)).collect()
            });
            let Some(&object) = objects.get(&issue.object) else { continue };
            let part = object.part(&issue.component);
            if part.and_then(|part| part.field(&issue.field)).is_none() {
                continue;
            }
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

    /// Whether the game has the component, but without such a field.
    fn is_field_gone(&self, issue: &IssueInfo) -> bool {
        let component = self.component(&issue.component).filter(|_| !issue.field.is_empty());
        component.is_some_and(|component| !has_field(component, &issue.field))
    }

    /// Usually the field has another name now. Everything that still has the old one is a
    /// single problem.
    fn values_without_a_field(&self) -> Vec<Finding> {
        if !self.run.is_ready() {
            return Vec::new();
        }
        let mut gone: Vec<(&str, &str)> = Vec::new();
        let objects = self.document.scenes().flat_map(|(_, scene)| &scene.objects);
        for part in objects.flat_map(|object| &object.parts) {
            let Some(component) = self.component(&part.component) else { continue };
            for (field, _) in part.fields.iter().filter(|(field, _)| !has_field(component, field)) {
                let found = (part.component.as_str(), field.as_str());
                if !gone.contains(&found) {
                    gone.push(found);
                }
            }
        }
        gone.into_iter()
            .filter_map(|(component, field)| self.field_gone(component, field))
            .collect()
    }

    fn field_gone(&self, component: &str, field: &str) -> Option<Finding> {
        let values = self.values_of(component, field);
        let (first, ..) = *values.first()?;
        let here = values.iter().filter(|(scene, ..)| *scene == first);
        let here: Vec<u32> = here.map(|(_, object, _)| *object).collect();
        let mut scenes: Vec<&str> = values.iter().map(|(scene, ..)| *scene).collect();
        scenes.dedup();
        let names = names_of(self.document.get(first)?, &here);
        let (place, others) = match scenes.len() - 1 {
            0 => (in_scene(self.document.all(), first), String::new()),
            1 => (String::new(), format!(" in {first}, and in {}", scenes[1])),
            more => (String::new(), format!(" in {first}, and in {more} more scenes")),
        };

        let named = |field: &str| (component.to_owned(), field.to_owned());
        let fields = self.component(component).into_iter().flat_map(|component| &component.fields);
        let fields =
            fields.filter(|to| values.iter().any(|value| self.can_move(value, component, to)));
        let mut ways: Vec<(String, Repair)> = fields
            .map(|to| {
                let ((component, field), to) = (named(field), to.name.clone());
                (format!("Move to {}", title(&to)), Repair::MoveValues { component, field, to })
            })
            .collect();
        let (component_name, field_name) = named(field);
        let forget = Repair::ForgetValues { component: component_name, field: field_name };
        let repair = if ways.is_empty() {
            ("Remove the values", forget)
        } else {
            ways.push(("Remove them".to_owned(), forget));
            ("Move the values", Repair::Choose(ways))
        };
        let text =
            format!("{} has no field {}{place}", title(component), title(field).to_lowercase());
        let details = format!("The game leaves out the values of {names}{others}.");
        Some(Finding {
            goal: Goal::Objects(first.to_owned(), here),
            repair: Some(repair),
            ..warning(text, details)
        })
    }

    /// Every value of a field: the scene, the object and the text.
    fn values_of(&self, component: &str, field: &str) -> Vec<(&str, u32, &str)> {
        let mut values = Vec::new();
        for (name, scene) in self.document.scenes() {
            for object in &scene.objects {
                let part = object.part(component);
                let value = part.and_then(|part| part.field(field));
                values.extend(value.map(|value| (name, object.id, value)));
            }
        }
        values
    }

    /// Whether a value fits to a field that its object has not set yet.
    fn can_move(&self, value: &(&str, u32, &str), component: &str, to: &FieldInfo) -> bool {
        let (scene, object, text) = *value;
        let object = self.document.get(scene).and_then(|scene| scene.get(object));
        let is_set = object
            .and_then(|object| object.part(component))
            .is_some_and(|part| part.field(&to.name).is_some());
        !is_set
            && match &to.kind {
                FieldKind::Hidden => false,
                FieldKind::Choice(names) => names.iter().any(|name| name == text),
                FieldKind::Picture => Asset::Picture.is(text),
                FieldKind::Sound => Asset::Sound.is(text),
                FieldKind::Scene => self.document.get(text).is_some(),
                FieldKind::Object => text.len() == 8 && u32::from_str_radix(text, 16).is_ok(),
                kind => check(kind, text).is_some(),
            }
    }

    /// Returns what to say about it, if anything changed.
    fn move_values(&mut self, component: &str, field: &str, to: &str) -> Option<String> {
        let info = self.component(component)?.fields.iter().find(|field| field.name == to)?;
        let values = self.values_of(component, field);
        let all = values.len();
        let values: Vec<_> =
            values.into_iter().filter(|value| self.can_move(value, component, info)).collect();
        let changes = values.iter().map(|(scene, object, value)| {
            let (component_name, to) = (component.to_owned(), to.to_owned());
            let value = Some((*value).to_owned());
            let set =
                Change::SetField { object: *object, component: component_name, field: to, value };
            Change::In {
                scene: (*scene).to_owned(),
                changes: vec![forget(*object, component, field), set],
            }
        });
        let (changes, moved): (Vec<Change>, usize) = (changes.collect(), values.len());
        let step = format!("Move {} to {}", title(field), title(to));
        let is_done = self.document.apply(&step, changes);
        let stay = match all - moved {
            0 => String::new(),
            1 => ". One does not fit there".to_owned(),
            stay => format!(". {stay} do not fit there"),
        };
        let moved = if moved == 1 { "The value".to_owned() } else { format!("{moved} values") };
        is_done.then(|| format!("{moved} moved to {}{stay}", title(to)))
    }

    fn forget_values(&mut self, component: &str, field: &str) -> bool {
        let changes = self.values_of(component, field).into_iter().map(|(scene, object, _)| {
            Change::In { scene: scene.to_owned(), changes: vec![forget(object, component, field)] }
        });
        let changes: Vec<Change> = changes.collect();
        self.document.apply(&format!("Remove {}", title(field)), changes)
    }

    /// Hinges and rails that hang on their own object.
    fn loose_joints(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, scene) in self.document.scenes() {
            for component in ["hinge", "rail"] {
                let loose = scene.objects.iter();
                let loose = loose.filter(|object| hangs_on_itself(object, component));
                let loose: Vec<u32> = loose.map(|object| object.id).collect();
                if loose.is_empty() {
                    continue;
                }
                let place = in_scene(self.document.all(), name);
                let repair = Repair::HangOnBackground {
                    scene: name.to_owned(),
                    component: component.to_owned(),
                    objects: loose.clone(),
                };
                let text = format!(
                    "The {component} of {} hangs on itself{place}",
                    names_of(scene, &loose)
                );
                findings.push(Finding {
                    goal: Goal::Objects(name.to_owned(), loose),
                    repair: Some(("Hang it on the background", repair)),
                    ..warning(text, "It holds nothing that way.".to_owned())
                });
            }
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
                let step = format!("Reset {}", title(field));
                let is_done = self.apply_in(scene, &step, vec![forget(*object, component, field)]);
                is_done.then(|| format!("{} uses the default", title(field)))
            }
            Repair::HangOnBackground { scene, component, objects } => {
                let changes = objects.iter().map(|object| forget(*object, component, "to"));
                let is_done = self.apply_in(scene, "Hang on the background", changes.collect());
                let found = self.document.get(scene).filter(|_| is_done);
                found.map(|found| format!("{} hangs on the background", names_of(found, objects)))
            }
            Repair::ForgetSheet(picture) => {
                let change = Change::SetSheet { picture: picture.clone(), sheet: None };
                let is_done = self.document.apply("Remove the animations", [change]);
                is_done.then(|| format!("The animations of {picture} are removed"))
            }
            Repair::MoveValues { component, field, to } => self.move_values(component, field, to),
            Repair::ForgetValues { component, field } => {
                let is_done = self.forget_values(component, field);
                is_done.then(|| format!("The values of {} are removed", title(field)))
            }
            // The panel shows them.
            Repair::Choose(_) => None,
            Repair::RemoveTable(_)
            | Repair::ForgetCell { .. }
            | Repair::ForgetBase { .. }
            | Repair::MoveColumn { .. }
            | Repair::ForgetColumn { .. } => self.repair_table(repair),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::part;
    use crate::trial::Bench;

    /// What a game knows whose mobs have these fields.
    fn components(fields: &[(&str, FieldKind)]) -> Vec<ComponentInfo> {
        let field = |(name, kind): &(&str, FieldKind)| FieldInfo {
            name: (*name).to_owned(),
            doc: String::new(),
            kind: kind.clone(),
            range: None,
            default: String::new(),
        };
        let mob = fields.iter().map(field).collect();
        let place = vec![field(&("position", FieldKind::Vector))];
        let components = [("place", place), ("mob", mob)].into_iter();
        let info = |(name, fields): (&str, _)| ComponentInfo {
            name: name.to_owned(),
            doc: String::new(),
            fields,
        };
        components.map(info).collect()
    }

    fn about_speed(scene: &str, object: u32) -> IssueInfo {
        IssueInfo {
            row: None,
            scene: scene.to_owned(),
            object,
            component: "mob".to_owned(),
            field: "speed".to_owned(),
            problem: "there is no field called `speed`".to_owned(),
        }
    }

    /// The finding, with what its menu says.
    fn found(workspace: &Workspace) -> (Finding, Vec<(String, Repair)>) {
        let mut findings = workspace.findings();
        assert_eq!(findings.len(), 1, "one for all objects");
        let finding = findings.remove(0);
        let ways = match &finding.repair {
            Some((_, Repair::Choose(ways))) => ways.clone(),
            _ => Vec::new(),
        };
        (finding, ways)
    }

    #[test]
    fn the_values_of_a_renamed_field_move_in_one_step() {
        let mut bench = Bench::empty("renamed-field", "Renamed");
        let workspace = &mut bench.workspace;
        for number in 0..18 {
            let mob = part("mob", &[("speed", &format!("2.{number}"))]);
            workspace.add_object(&format!("Mob {number}"), None, [0.0; 2], vec![mob]);
        }
        let cave = Change::AddScene { name: "cave".to_owned(), scene: Box::default() };
        workspace.document.apply("Add", [cave]);
        workspace.document.open("cave");
        // One has the new field already, and the value of the other fits nowhere.
        let set = part("mob", &[("speed", "3"), ("pace", "4")]);
        let odd = part("mob", &[("speed", "fast")]);
        for part in [set, odd] {
            workspace.add_object("Bat", None, [0.0; 2], vec![part]);
        }
        let kinds =
            [("pace", FieldKind::Number), ("angry", FieldKind::Switch), ("way", FieldKind::Vector)];
        workspace.run.know_components(components(&kinds));
        // The game says the same once it runs, which must not be listed again.
        let issues = workspace.values_of("mob", "speed").into_iter();
        workspace.run.issues = issues.map(|(scene, id, _)| about_speed(scene, id)).collect();

        let (finding, ways) = found(workspace);
        assert_eq!(finding.text, "Mob has no field speed");
        let details =
            "The game leaves out the values of Mob 0, Mob 1 and 16 more in main, and in cave.";
        assert_eq!(finding.details, [details]);
        let names: Vec<&str> = ways.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["Move to Pace", "Remove them"]);

        let before = workspace.document.all().write();
        let cave = |workspace: &Workspace| workspace.document.get("cave").unwrap().write();
        let before_in_cave = cave(workspace);
        workspace.repair(&ways[0].1);
        let after = workspace.document.all().write();
        assert_eq!(after, before.replace("speed 2.", "pace 2."));
        assert_eq!(cave(workspace), before_in_cave, "nothing there can move");
        let left = workspace.values_of("mob", "speed");
        assert_eq!(left.iter().map(|(.., text)| *text).collect::<Vec<_>>(), ["3", "fast"]);

        workspace.undo().unwrap();
        assert_eq!(workspace.document.all().write(), before);

        let (.., ways) = found(workspace);
        workspace.repair(&ways[1].1);
        assert!(workspace.values_of("mob", "speed").is_empty());
        assert_eq!(workspace.findings().len(), 0);
    }

    #[test]
    fn values_that_fit_to_no_field_can_only_be_removed() {
        let mut bench = Bench::empty("lost-field", "Lost");
        let workspace = &mut bench.workspace;
        workspace.add_object("Mob", None, [0.0; 2], vec![part("mob", &[("speed", "2")])]);
        let kinds = [("cry", FieldKind::Sound), ("seen", FieldKind::Hidden)];
        workspace.run.know_components(components(&kinds));
        let (finding, _) = found(workspace);
        let (name, repair) = finding.repair.unwrap();
        assert_eq!(name, "Remove the values");
        workspace.repair(&repair);
        assert_eq!(workspace.findings().len(), 0);
    }
}
