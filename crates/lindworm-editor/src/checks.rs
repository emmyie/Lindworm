//! Finds pictures and animations that the scene or the code names, but that do not
//! exist, and the other way round.

use std::collections::BTreeMap;

use lindworm_document::Damaged;
use lindworm_link::{ComponentInfo, FieldKind};
use lindworm_world::{Frames, Scene, SceneObject};

use crate::code::mentions::{CodeMentions, Named};
use crate::findings::{Finding, Goal, Repair, names_of};
use crate::pictures::{PictureFiles, is_picture as is_picture_file};
use crate::project::ANIMATIONS;

/// Everything that knows something about pictures.
pub struct Checked<'a> {
    pub pictures: &'a PictureFiles,
    pub scene: &'a Scene,
    pub components: &'a [ComponentInfo],
    pub code: &'a CodeMentions,
    /// Files with frames that cannot be read.
    pub damaged: &'a Damaged,
}

/// A field that names a picture.
pub struct PictureUse<'a> {
    pub object: &'a SceneObject,
    pub component: &'a str,
    pub field: &'a str,
    pub picture: &'a str,
}

/// A field that says which frames of a picture are shown.
pub struct AnimationUse<'a> {
    pub object: &'a SceneObject,
    pub component: &'a str,
    pub field: &'a str,
    /// Of the sprite of the same object.
    pub picture: &'a str,
    /// The name of an animation.
    pub name: &'a str,
}

/// For how many problems of one kind a similar name is searched. That takes long
/// when a whole folder of pictures is gone.
const HINTS: usize = 5;

/// Every field of the scene that names a picture. The components of the game can
/// have some, too. Until the game is built, nothing is known about those, so there
/// it is every text that looks like a picture.
pub fn uses_of_pictures<'a>(
    scene: &'a Scene,
    components: &'a [ComponentInfo],
) -> impl Iterator<Item = PictureUse<'a>> {
    let is_picture = |component: &str, field: &str| {
        kind_of(components, component, field).is_some_and(|kind| *kind == FieldKind::Picture)
    };
    let is_unknown = |component: &str| components.iter().all(|info| info.name != component);
    let parts =
        scene.objects.iter().flat_map(|object| object.parts.iter().map(move |part| (object, part)));
    let fields = parts.flat_map(|(object, part)| {
        part.fields.iter().map(move |(field, picture)| PictureUse {
            object,
            component: &part.component,
            field,
            picture,
        })
    });
    fields.filter(move |found| {
        !found.picture.is_empty()
            && (is_picture(found.component, found.field)
                || is_picture_file(found.picture) && is_unknown(found.component))
    })
}

fn kind_of<'a>(
    components: &'a [ComponentInfo],
    component: &str,
    field: &str,
) -> Option<&'a FieldKind> {
    let info = components.iter().find(|info| info.name == component)?;
    info.fields.iter().find(|info| info.name == field).map(|field| &field.kind)
}

/// Every field of the scene that names an animation.
pub fn uses_of_animations<'a>(
    scene: &'a Scene,
    components: &'a [ComponentInfo],
) -> Vec<AnimationUse<'a>> {
    let mut uses = Vec::new();
    for object in &scene.objects {
        let sprite = object.part("sprite");
        let Some(picture) = sprite.and_then(|sprite| sprite.field("picture")) else { continue };
        for part in &object.parts {
            let component = part.component.as_str();
            for (field, name) in &part.fields {
                let is_frames = kind_of(components, component, field) == Some(&FieldKind::Frames);
                if is_frames && is_name(name) {
                    uses.push(AnimationUse { object, component, field, picture, name });
                }
            }
        }
    }
    uses
}

/// Whether it names an animation, and does not say which frames are shown.
fn is_name(frames: &str) -> bool {
    matches!(Frames::from(frames), Frames::Named(_))
}

impl Checked<'_> {
    pub fn findings(&self) -> Vec<Finding> {
        let mut findings = self.damaged_sheets();
        findings.extend(self.broken_pictures());
        findings.extend(self.missing_pictures());
        findings.extend(self.unknown_animations());
        findings.extend(self.wrong_names_in_code());
        findings.extend(self.sheets_that_do_not_fit());
        findings
    }

    fn broken_pictures(&self) -> Vec<Finding> {
        let broken = self.pictures.names().filter_map(|name| {
            let problem = self.pictures.problem(name)?;
            Some(Finding {
                goal: Goal::Picture(name.clone()),
                ..warning(format!("{name} cannot be shown"), sentence(problem))
            })
        });
        broken.collect()
    }

    fn damaged_sheets(&self) -> Vec<Finding> {
        let damaged = self.damaged.iter().map(|(picture, problem)| {
            let text = format!("{ANIMATIONS}/{picture}.frames is damaged");
            let details = format!(
                "In {problem}. Until it is repaired, {picture} has no frames and animations. \
                 If you cut the picture anew, that replaces the file."
            );
            let goal = match self.exists(picture) {
                true => Goal::Picture(picture.clone()),
                false => Goal::Nowhere,
            };
            Finding { is_error: true, goal, ..warning(text, details) }
        });
        damaged.collect()
    }

    fn exists(&self, picture: &str) -> bool {
        self.pictures.exists(picture)
    }

    fn missing_pictures(&self) -> Vec<Finding> {
        let mut missing: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
        for found in uses_of_pictures(self.scene, self.components) {
            if !self.exists(found.picture) {
                let objects = missing.entry(found.picture).or_default();
                if objects.last() != Some(&found.object.id) {
                    objects.push(found.object.id);
                }
            }
        }
        let finding = |(place, (picture, objects)): (usize, (&str, Vec<u32>))| {
            let needed = format!("{} needs it.", names_of(self.scene, &objects));
            let details = format!("{needed}{}", self.other_picture(picture, place));
            Finding {
                goal: Goal::Objects(objects),
                ..warning(format!("There is no picture {picture}"), details)
            }
        };
        missing.into_iter().enumerate().map(finding).collect()
    }

    fn unknown_animations(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for found in uses_of_animations(self.scene, self.components) {
            let AnimationUse { object, component, field, picture, name } = found;
            let sheet = self.scene.sheet(picture);
            let is_known = sheet.is_some_and(|sheet| sheet.clip(name).is_some());
            // They come back when the file is repaired.
            let is_damaged = self.damaged.contains_key(picture);
            if is_known || is_damaged || !self.exists(picture) {
                continue;
            }
            let clips = sheet.into_iter().flat_map(|sheet| &sheet.clips);
            let known: Vec<&str> = clips.map(|clip| clip.name.as_str()).collect();
            let text = format!("{}: {picture} has no animation called {name}", object.name);
            let repair = Repair::ForgetValue {
                object: object.id,
                component: component.to_owned(),
                field: field.to_owned(),
            };
            findings.push(Finding {
                goal: Goal::Objects(vec![object.id]),
                repair: Some(("Show all frames", repair)),
                ..warning(text, what_there_is(name, &known))
            });
        }
        findings
    }

    fn wrong_names_in_code(&self) -> Vec<Finding> {
        let clips = self.scene.sheets.iter().flat_map(|sheet| &sheet.clips);
        let mut known: Vec<&str> = clips.map(|clip| clip.name.as_str()).collect();
        known.sort_unstable();
        known.dedup();
        let mut findings = Vec::new();
        for (file, mention) in self.code.iter() {
            let name = mention.name.as_str();
            let (text, details) = match mention.what {
                Named::Picture if self.exists(name) => continue,
                Named::Picture => {
                    let other = self.other_picture(name, findings.len());
                    (format!("There is no picture {name}"), format!("The code names it.{other}"))
                }
                Named::Animation if known.contains(&name) || !is_name(name) => continue,
                // It can be in there.
                Named::Animation if !self.damaged.is_empty() => continue,
                Named::Animation => (
                    format!("No picture has an animation called {name}"),
                    what_there_is(name, &known),
                ),
            };
            let goal = Goal::Code(file.to_owned(), mention.line, mention.column);
            findings.push(Finding { goal, ..warning(text, details) });
        }
        findings
    }

    fn sheets_that_do_not_fit(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for sheet in &self.scene.sheets {
            let picture = &sheet.picture;
            if !self.exists(picture) {
                let text = format!("{ANIMATIONS}/{picture}.frames belongs to no picture");
                let details = format!(
                    "It says how {picture} is cut into frames. Bring the picture back, or remove \
                     it.{}",
                    self.other_picture(picture, findings.len())
                );
                let repair = Some(("Remove it", Repair::ForgetSheet(picture.clone())));
                findings.push(Finding { repair, ..warning(text, details) });
                continue;
            }
            for clip in sheet.clips.iter().filter(|clip| clip.last >= sheet.count()) {
                let text = format!("{} of {picture} has frames that do not exist", clip.name);
                let last = sheet.count() - 1;
                let details =
                    format!("It ends with frame {}, but the last one is {last}.", clip.last);
                let goal = Goal::Picture(picture.clone());
                findings.push(Finding { goal, ..warning(text, details) });
            }
        }
        findings
    }

    /// Tells about a picture with almost the same name, if there is one. `place` is
    /// how many problems of this kind came before.
    fn other_picture(&self, name: &str, place: usize) -> String {
        if place >= HINTS {
            return String::new();
        }
        let names: Vec<&str> = self.pictures.names().map(String::as_str).collect();
        similar(name, &names)
            .map_or(String::new(), |other| format!(" There is one called {other}."))
    }
}

/// Such as "It is no PNG file".
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

fn warning(text: String, details: String) -> Finding {
    Finding {
        is_error: false,
        text,
        details: vec![details],
        full: String::new(),
        goal: Goal::Nowhere,
        repair: None,
    }
}

/// What helps somebody who used a wrong name for an animation.
fn what_there_is(name: &str, known: &[&str]) -> String {
    match similar(name, known) {
        Some(other) => format!("Do you mean {other}?"),
        None if known.is_empty() => {
            "It has none yet. Click a picture in Files to add some.".to_owned()
        }
        None => format!("There are: {}.", known.join(", ")),
    }
}

/// The name that is most like this one, if any is.
fn similar<'a>(name: &str, known: &[&'a str]) -> Option<&'a str> {
    let file = |name: &str| name.rsplit('/').next().unwrap_or(name).to_lowercase();
    let is_moved = known.iter().find(|other| file(other) == file(name));
    let near = known.iter().map(|other| (typos(name, other), other));
    let near = near.filter(|(typos, _)| *typos <= 2 && *typos * 2 < name.chars().count());
    is_moved.or(near.min_by_key(|(typos, _)| *typos).map(|(_, other)| other)).copied()
}

/// How many letters have to be added, removed or replaced. Letters in the wrong
/// order are one mistake.
fn typos(one: &str, other: &str) -> usize {
    let sorted = |name: &str| {
        let mut letters: Vec<char> = name.chars().collect();
        letters.sort_unstable();
        letters
    };
    if one != other && sorted(one) == sorted(other) {
        return 1;
    }
    let other: Vec<char> = other.chars().collect();
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (place, letter) in one.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = place + 1;
        for (column, same) in other.iter().map(|other| *other == letter).enumerate() {
            let replaced = diagonal + usize::from(!same);
            diagonal = row[column + 1];
            row[column + 1] = replaced.min(row[column] + 1).min(diagonal + 1);
        }
    }
    row[other.len()]
}

#[cfg(test)]
mod tests {
    use lindworm_link::FieldInfo;

    use super::*;

    #[test]
    fn components_of_the_game_can_name_animations() {
        let scene = Scene::parse(
            "lindworm-scene 1\n\nobject 1 Moth\n  sprite\n    picture moth.png\n  \
             moods\n    calm sit\n    wild 0-3\n    word sit\n    odd 3\n",
        );
        let field = |name: &str, kind| FieldInfo {
            name: name.to_owned(),
            doc: String::new(),
            kind,
            range: None,
            default: String::new(),
        };
        let frames = ["calm", "wild", "odd"].map(|name| field(name, FieldKind::Frames));
        let mut fields = frames.to_vec();
        fields.push(field("word", FieldKind::Text));
        let moods = ComponentInfo { name: "moods".to_owned(), doc: String::new(), fields };
        let scene = scene.unwrap();
        let uses = uses_of_animations(&scene, std::slice::from_ref(&moods));
        let found: Vec<_> = uses.iter().map(|found| (found.field, found.name)).collect();
        assert_eq!(found, [("calm", "sit"), ("odd", "3")]);
        assert!(uses.iter().all(|found| found.picture == "moth.png"));
    }

    #[test]
    fn typing_mistakes_are_recognized() {
        assert_eq!(typos("hop", "hpo"), 1);
        assert_eq!(typos("", "ab"), 2);
        assert_eq!(typos("walk", "walks"), 1);
        let known = ["hop", "hurt", "things/moth.png"];
        assert_eq!(similar("hpo", &known), Some("hop"));
        assert_eq!(similar("Moth.png", &known), Some("things/moth.png"));
        assert_eq!(similar("up", &known), None, "short names have little in common");
        assert_eq!(similar("fly", &known), None);
    }
}
