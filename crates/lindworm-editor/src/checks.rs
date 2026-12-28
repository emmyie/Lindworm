//! Finds pictures, sounds, fonts, animations, scenes and actions that a scene or the code
//! names, but that do not exist, and the other way round.

mod interface;
mod languages;
mod tables;

pub use interface::beyond_the_screen;
pub use tables::{forget_cell, is_checked_here};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use lindworm_document::{Change, Damaged};
use lindworm_link::{ComponentInfo, FieldInfo, FieldKind};
use lindworm_world::{
    FontFile, Frames, Layers, MAIN, Piece, Scene, SceneObject, Sheet, SoundFile, TileKind, pieces,
};

use crate::assets::Asset;
use crate::code::mentions::{CodeMentions, Named};
use crate::findings::{Finding, Goal, Repair, in_scene, names_of, warning};
use crate::fonts::FontFiles;
use crate::motions::missing_frame;
use crate::names::title;
use crate::pictures::PictureFiles;
use crate::project::{ACTIONS, ANIMATIONS, GAME_SETTINGS, SCENES};
use crate::sounds::SoundFiles;
use crate::stage::decimal;

/// Fields whose range is a limit, because the engine cannot do more. All other ranges only
/// are where a slider ends, and a higher camera or a larger text is fine.
const LIMITED: [(&str, &str); 13] = [
    ("body", "weight"),
    ("body", "drag"),
    ("body", "bounce"),
    ("collider", "friction"),
    ("tiles", "friction"),
    ("hinge", "spring"),
    ("hinge", "lowest"),
    ("hinge", "highest"),
    ("rail", "spring"),
    ("rail", "direction"),
    ("rope", "weight"),
    ("rope", "drag"),
    ("text", "outline"),
];

/// The range that a value leaves, such as `from 0 to 1`, if it may not.
pub fn broken_range(component: &str, field: &FieldInfo, value: &str) -> Option<String> {
    let [low, high] = field.range?;
    let is_limit = LIMITED.contains(&(component, field.name.as_str()));
    let value: f32 = value.trim().parse().ok()?;
    // The ends are stored in steps of 1/65536, so 0.1 can be a little below 0.1.
    let step = 1.0 / 65_536.0;
    let is_outside = value < low - step || value > high + step;
    let range = || format!("from {} to {}", decimal(low, 3), decimal(high, 3));
    (is_limit && is_outside).then(range)
}

/// Everything that knows something about what has a name.
pub struct Checked<'a> {
    pub pictures: &'a PictureFiles,
    pub sounds: &'a SoundFiles,
    pub fonts: &'a FontFiles,
    /// The main scene, with the others in it.
    pub scene: &'a Scene,
    pub sheets: &'a [Sheet],
    pub components: &'a [ComponentInfo],
    pub tables: &'a [ComponentInfo],
    pub code: &'a CodeMentions,
    /// Files that cannot be read.
    pub damaged: &'a Damaged,
}

/// A field that names a picture, a sound or a font.
pub struct AssetUse<'a> {
    pub object: &'a SceneObject,
    pub component: &'a str,
    pub field: &'a str,
    pub name: &'a str,
    /// All that is in the field. For a sound, that can be several names.
    pub value: &'a str,
    /// The field is a text that has the name in a mark, such as `{coin.png}`.
    pub is_mark: bool,
}

/// A field with a text that has marks for pictures.
pub struct TextUse<'a> {
    pub object: &'a SceneObject,
    pub component: &'a str,
    pub field: &'a str,
    pub text: &'a str,
    pub pictures: Vec<&'a str>,
}

impl TextUse<'_> {
    pub fn shows(&self, picture: &str) -> bool {
        self.pictures.contains(&picture)
    }

    /// The same text with other names for its pictures.
    pub fn renamed(&self, renamed: &[(String, String)]) -> Change {
        let text = with_new_pictures(self.text, renamed);
        crate::stage::set(self.object.id, self.component, self.field, text)
    }
}

/// A text with other names for the pictures between its letters.
pub fn with_new_pictures(text: &str, renamed: &[(String, String)]) -> String {
    renamed.iter().fold(text.to_owned(), |text, (old, new)| {
        // Behind the name can be the number of a frame.
        text.replace(&format!("{{{old}}}"), &format!("{{{new}}}"))
            .replace(&format!("{{{old} "), &format!("{{{new} "))
    })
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

/// A field that names a scene.
pub struct SceneUse<'a> {
    pub object: &'a SceneObject,
    pub component: &'a str,
    pub field: &'a str,
    pub name: &'a str,
}

/// A similar file is only searched for the first problems of a list. Searching takes
/// long when a whole folder of them is gone.
const HINTS: usize = 5;

/// Every field of the scene that names a file of this kind. The components of the game
/// can have some, too. Until the game is built, nothing is known about those, so there
/// it is every text that looks like such a file.
pub fn uses_of_assets<'a>(
    asset: Asset,
    scene: &'a Scene,
    components: &'a [ComponentInfo],
) -> impl Iterator<Item = AssetUse<'a>> {
    let is_meant = move |component: &str, field: &str| {
        kind_of(components, component, field).is_some_and(|kind| *kind == asset.field())
    };
    let is_unknown = |component: &str| components.iter().all(|info| info.name != component);
    // Only values of fields that could name such a file are read, as one can be as long as a
    // whole map.
    let fields = fields(scene).filter(move |(_, component, field, _)| {
        is_meant(component, field) || is_unknown(component)
    });
    let named = fields.map(|(object, component, field, name)| AssetUse {
        object,
        component,
        field,
        name,
        value: name,
        is_mark: false,
    });
    let is_built_in = move |name: &str| asset == Asset::Font && FontFile::BUILT_IN.contains(&name);
    // A sound can be one of several files.
    let named = named.flat_map(move |found| -> Vec<AssetUse> {
        match asset {
            Asset::Sound => {
                let names = SoundFile::names_in(found.name);
                names.map(|name| AssetUse { name, ..found }).collect()
            }
            _ => vec![found],
        }
    });
    // In a component that nobody knows, a name is a file if it looks like one.
    let named = named.filter(move |found| {
        !found.name.is_empty()
            && !is_built_in(found.name)
            && (is_meant(found.component, found.field) || asset.is(found.name))
    });
    let texts = texts_with_pictures(scene, components).filter(move |_| asset == Asset::Picture);
    let marks = texts.flat_map(|TextUse { object, component, field, pictures, .. }| {
        let pictures = pictures.into_iter();
        pictures.map(move |name| AssetUse {
            object,
            component,
            field,
            name,
            value: name,
            is_mark: true,
        })
    });
    named.chain(marks)
}

/// Every text of the scene that shows pictures between its letters.
pub fn texts_with_pictures<'a>(
    scene: &'a Scene,
    components: &'a [ComponentInfo],
) -> impl Iterator<Item = TextUse<'a>> {
    let texts = fields(scene).filter(|(_, component, field, value)| {
        value.contains('{') && kind_of(components, component, field) == Some(&FieldKind::Text)
    });
    texts.filter_map(|(object, component, field, text)| {
        let picture = |piece| match piece {
            Piece::Picture(name, _) => Some(name),
            _ => None,
        };
        let pictures: Vec<&str> = pieces(text).into_iter().filter_map(picture).collect();
        let found = TextUse { object, component, field, text, pictures };
        (!found.pictures.is_empty()).then_some(found)
    })
}

/// Every field of the scene that names another one.
pub fn uses_of_scenes<'a>(
    scene: &'a Scene,
    components: &'a [ComponentInfo],
) -> impl Iterator<Item = SceneUse<'a>> {
    let fields = fields(scene).map(|(object, component, field, name)| SceneUse {
        object,
        component,
        field,
        name,
    });
    fields.filter(|found| {
        let kind = kind_of(components, found.component, found.field);
        !found.name.is_empty() && kind == Some(&FieldKind::Scene)
    })
}

/// Every field that the objects have, with its component and value.
fn fields(scene: &Scene) -> impl Iterator<Item = (&SceneObject, &str, &str, &str)> {
    let parts =
        scene.objects.iter().flat_map(|object| object.parts.iter().map(move |part| (object, part)));
    parts.flat_map(|(object, part)| {
        let fields = part.fields.iter();
        fields.map(move |(field, value)| {
            (object, part.component.as_str(), field.as_str(), value.as_str())
        })
    })
}

/// Every scene with its name, from the main scene on.
fn scenes_of(all: &Scene) -> impl Iterator<Item = (&str, &Scene)> {
    let others = all.others.iter().map(|(name, scene)| (name.as_str(), scene));
    std::iter::once((MAIN, all)).chain(others)
}

/// The objects that are inside of themselves, given what every object is inside of.
fn in_a_circle(parents: &HashMap<u32, Option<u32>>) -> HashSet<u32> {
    let mut circle = HashSet::new();
    // By the object that the walk which came upon it first began with.
    let mut seen: HashMap<u32, u32> = HashMap::new();
    for &start in parents.keys() {
        let mut way = Vec::new();
        let mut next = Some(start);
        while let Some(id) = next.filter(|id| parents.contains_key(id) && !seen.contains_key(id)) {
            seen.insert(id, start);
            way.push(id);
            next = parents[&id];
        }
        // It came back to its own way, which is a circle from there on.
        if let Some(back) = next.filter(|id| seen.get(id) == Some(&start)) {
            circle.extend(way.iter().skip_while(|id| **id != back));
        }
    }
    circle
}

/// Every layer that a field of any scene names.
pub fn names_of_layers(all: &Scene, components: &[ComponentInfo]) -> BTreeSet<String> {
    let fields = scenes_of(all).flat_map(|(_, scene)| fields(scene));
    let named = fields.filter(|(_, component, field, _)| {
        kind_of(components, component, field) == Some(&FieldKind::Layers)
    });
    named.flat_map(|(_, _, _, value)| names_in(value)).collect()
}

fn names_in(layers: &str) -> Vec<String> {
    Layers::from(layers).iter().map(str::to_owned).collect()
}

/// The picture that an object shows, which a copy may have from its scene.
fn picture_of<'a>(all: &'a Scene, object: &'a SceneObject) -> Option<&'a str> {
    let source = |object: &&SceneObject| all.other(object.from.as_deref()?)?.top();
    // A damaged file could have a scene inside of itself.
    let sources = std::iter::successors(Some(object), source).take(all.others.len() + 1);
    sources.filter_map(|object| object.part("sprite")?.field("picture")).next()
}

/// Whether a scene is another one, or has it inside of it. No more than `steps`
/// scenes can be inside of each other.
fn contains(all: &Scene, name: &str, wanted: &str, steps: usize) -> bool {
    let objects = all.other(name).map_or(&[][..], |scene| &scene.objects);
    let mut inside = objects.iter().filter_map(|object| object.from.as_deref());
    name == wanted || steps > 0 && inside.any(|name| contains(all, name, wanted, steps - 1))
}

pub fn kind_of<'a>(
    components: &'a [ComponentInfo],
    component: &str,
    field: &str,
) -> Option<&'a FieldKind> {
    let info = components.iter().find(|info| info.name == component)?;
    info.fields.iter().find(|info| info.name == field).map(|field| &field.kind)
}

/// Every field of the scene that names an animation. `all` has the scenes that
/// copies are from.
pub fn uses_of_animations<'a>(
    all: &'a Scene,
    scene: &'a Scene,
    components: &'a [ComponentInfo],
) -> Vec<AnimationUse<'a>> {
    let mut uses = Vec::new();
    for object in &scene.objects {
        let Some(picture) = picture_of(all, object) else { continue };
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
        let mut findings = self.damaged_scenes();
        findings.extend(self.damaged_sheets());
        findings.extend(self.damaged_actions());
        findings.extend(self.damaged_game());
        findings.extend(self.missing_icon());
        findings.extend(self.broken_files());
        findings.extend(self.broken_copies());
        findings.extend(self.wrong_parents());
        findings.extend(self.missing_scenes());
        findings.extend(self.missing_files(Asset::Picture));
        findings.extend(self.missing_files(Asset::Sound));
        findings.extend(self.missing_files(Asset::Font));
        findings.extend(self.unknown_animations());
        findings.extend(self.unknown_layers());
        findings.extend(self.values_out_of_range());
        findings.extend(self.wrong_names_in_code());
        findings.extend(self.mistakes_in_tables());
        findings.extend(self.mistakes_in_languages());
        findings.extend(self.interface_mistakes());
        findings.extend(self.sheets_that_do_not_fit());
        findings
    }

    fn damaged_scenes(&self) -> Vec<Finding> {
        let damaged = self.damaged.scenes.iter().map(|(name, problem)| {
            let text = format!("{SCENES}/{name}.scene is damaged");
            let details = format!("In {problem}. Until it is repaired, {name} is not in the game.");
            Finding { is_error: true, ..warning(text, details) }
        });
        damaged.collect()
    }

    fn damaged_actions(&self) -> Option<Finding> {
        let problem = self.damaged.actions.as_ref()?;
        let details = format!("In {problem}. Until it is repaired, the game has no actions.");
        Some(Finding { is_error: true, ..warning(format!("{ACTIONS} is damaged"), details) })
    }

    fn damaged_game(&self) -> Option<Finding> {
        let problem = self.damaged.game.as_ref()?;
        let details =
            format!("In {problem}. Until it is repaired, the game has the usual settings.");
        let finding = warning(format!("{GAME_SETTINGS} is damaged"), details);
        Some(Finding { is_error: true, ..finding })
    }

    fn missing_icon(&self) -> Option<Finding> {
        let icon = &self.scene.game.icon;
        if icon.is_empty() || self.pictures.exists(icon) {
            return None;
        }
        let details = "Choose another one in the settings, on the page Project.".to_owned();
        let finding = warning(format!("The icon of the game, {icon}, is missing"), details);
        Some(Finding { goal: Goal::GameSettings, ..finding })
    }

    /// Whether there is a scene that can be added or opened under this name. A
    /// damaged one is a problem of its own.
    fn is_scene(&self, name: &str) -> bool {
        self.scene.other(name).is_some() || self.damaged.scenes.contains_key(name)
    }

    /// Tells about a scene with almost the same name, if there is one.
    fn other_scene(&self, name: &str) -> String {
        let names: Vec<&str> = self.scene.others.iter().map(|(name, _)| name.as_str()).collect();
        similar(name, &names).map_or(String::new(), |other| format!(" Do you mean {other}?"))
    }

    /// Why a copy of the scene `from` shows nothing in `scene`, with what helps.
    fn placing_problem(&self, from: &str, scene: &str) -> Option<(String, String)> {
        let problem = |text: String, help: &str| Some((text, help.to_owned()));
        match self.scene.other(from) {
            _ if from == MAIN => {
                problem("The main scene cannot be inside of another one".to_owned(), "")
            }
            None if self.damaged.scenes.contains_key(from) => None,
            None => problem(format!("There is no scene called {from}"), &self.other_scene(from)),
            Some(_) if contains(self.scene, from, scene, self.scene.others.len()) => {
                problem(format!("{from} cannot be inside of itself"), "")
            }
            Some(found) if found.top().is_none() => problem(
                format!("{from} cannot be placed"),
                " It needs exactly one object that all others are inside of.",
            ),
            Some(_) => None,
        }
    }

    fn broken_copies(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, scene) in scenes_of(self.scene) {
            let mut copies: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
            for object in &scene.objects {
                if let Some(from) = &object.from {
                    copies.entry(from).or_default().push(object.id);
                }
            }
            for (from, objects) in copies {
                let Some((text, help)) = self.placing_problem(from, name) else { continue };
                let are = if objects.len() == 1 { "is a copy" } else { "are copies" };
                let details = format!("{} {are} of {from}.{help}", names_of(scene, &objects));
                findings.push(Finding {
                    goal: Goal::Objects(name.to_owned(), objects),
                    ..warning(text + &in_scene(self.scene, name), details)
                });
            }
        }
        findings
    }

    /// Objects that are inside of nothing, or of themselves. The game puts them on
    /// the outside.
    fn wrong_parents(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, scene) in scenes_of(self.scene) {
            let parents = scene.objects.iter().map(|object| (object.id, object.parent));
            let parents: HashMap<u32, Option<u32>> = parents.collect();
            let circle = in_a_circle(&parents);
            let is_wrong = |object: &&SceneObject| {
                let is_lost = object.parent.is_some_and(|parent| !parents.contains_key(&parent));
                is_lost || circle.contains(&object.id)
            };
            let wrong = scene.objects.iter().filter(is_wrong).map(|object| object.id);
            let wrong: Vec<u32> = wrong.collect();
            if wrong.is_empty() {
                continue;
            }
            let text = format!(
                "{} cannot be inside of what the file says{}",
                names_of(scene, &wrong),
                in_scene(self.scene, name)
            );
            let details = "There is no such object, or it goes around in a circle. The game \
                           puts what is concerned on the outside.";
            findings.push(Finding {
                goal: Goal::Objects(name.to_owned(), wrong),
                ..warning(text, details.to_owned())
            });
        }
        findings
    }

    /// Layers that a collider or a map wants to meet, although nothing is in them.
    fn unknown_layers(&self) -> Vec<Finding> {
        let values = |wanted: &'static str| {
            let all = scenes_of(self.scene);
            let all = all.flat_map(|(name, scene)| fields(scene).map(move |found| (name, found)));
            all.filter(move |(_, (_, component, field, _))| {
                matches!(*component, "collider" | "tiles") && *field == wanted
            })
        };
        let known: BTreeSet<String> =
            values("layers").flat_map(|(_, (.., value))| names_in(value)).collect();
        let known: Vec<&str> = known.iter().map(String::as_str).collect();
        let mut findings = Vec::new();
        for (scene, (object, component, _, value)) in values("meets") {
            for name in names_in(value) {
                // Rules can put something into a layer, too.
                if known.contains(&name.as_str()) || self.code.has_text(&name) {
                    continue;
                }
                let text = format!(
                    "{}, {}, meets: nothing is in the layer {name}{}",
                    object.name,
                    title(component),
                    in_scene(self.scene, scene)
                );
                let details = match known.as_slice() {
                    [] => "Write it into Layers of what this should meet.".to_owned(),
                    known => what_there_is(&name, known),
                };
                let goal = Goal::Objects(scene.to_owned(), vec![object.id]);
                findings.push(Finding { goal, ..warning(text, details) });
            }
        }
        findings
    }

    /// Fields that lead to a scene that is not there.
    fn missing_scenes(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, scene) in scenes_of(self.scene) {
            for found in uses_of_scenes(scene, self.components) {
                let SceneUse { object, component, field, name: wanted } = found;
                if self.is_scene(wanted) {
                    continue;
                }
                let text = format!(
                    "{}, {}, {}: there is no scene called {wanted}{}",
                    object.name,
                    title(component),
                    title(field).to_lowercase(),
                    in_scene(self.scene, name)
                );
                let details = match wanted {
                    MAIN => "Nothing can lead to the main scene, which every game starts with.",
                    _ => "The game stops if a rule follows it.",
                };
                let repair = Repair::ForgetValue {
                    scene: name.to_owned(),
                    object: object.id,
                    component: component.to_owned(),
                    field: field.to_owned(),
                };
                findings.push(Finding {
                    goal: Goal::Objects(name.to_owned(), vec![object.id]),
                    repair: Some(("Use the default", repair)),
                    ..warning(text, format!("{details}{}", self.other_scene(wanted)))
                });
            }
        }
        findings
    }

    fn broken_files(&self) -> Vec<Finding> {
        let broken = |name: &String, problem: &str, asset, what: &str| Finding {
            goal: Goal::File(asset, name.clone()),
            ..warning(format!("{name} cannot be {what}"), sentence(problem))
        };
        let pictures = self.pictures.names().filter_map(|name| {
            Some(broken(name, self.pictures.problem(name)?, Asset::Picture, "shown"))
        });
        let sounds = self.sounds.names().filter_map(|name| {
            Some(broken(name, self.sounds.problem(name)?, Asset::Sound, "played"))
        });
        let fonts = self
            .fonts
            .names()
            .filter_map(|name| Some(broken(name, self.fonts.problem(name)?, Asset::Font, "used")));
        pictures.chain(sounds).chain(fonts).collect()
    }

    fn damaged_sheets(&self) -> Vec<Finding> {
        let damaged = self.damaged.sheets.iter().map(|(picture, problem)| {
            let text = format!("{ANIMATIONS}/{picture}.frames is damaged");
            let details = format!(
                "In {problem}. Until it is repaired, {picture} has no frames and animations. \
                 If you cut the picture anew, that replaces the file."
            );
            let goal = match self.exists(picture) {
                true => Goal::File(Asset::Picture, picture.clone()),
                false => Goal::Nowhere,
            };
            Finding { is_error: true, goal, ..warning(text, details) }
        });
        damaged.collect()
    }

    fn exists(&self, picture: &str) -> bool {
        self.pictures.exists(picture)
    }

    fn has(&self, asset: Asset, name: &str) -> bool {
        match asset {
            Asset::Picture => self.pictures.exists(name),
            Asset::Sound => self.sounds.exists(name),
            Asset::Font => self.fonts.exists(name),
        }
    }

    fn missing_files(&self, asset: Asset) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (scene_name, scene) in scenes_of(self.scene) {
            let mut missing: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
            for found in uses_of_assets(asset, scene, self.components) {
                if !self.has(asset, found.name) {
                    let objects = missing.entry(found.name).or_default();
                    if objects.last() != Some(&found.object.id) {
                        objects.push(found.object.id);
                    }
                }
            }
            for (name, objects) in missing {
                let needed = format!("{} needs it.", names_of(scene, &objects));
                let details = format!("{needed}{}", self.other_file(asset, name, findings.len()));
                let place = in_scene(self.scene, scene_name);
                let text = format!("There is no {} {name}{place}", asset.word());
                findings.push(Finding {
                    goal: Goal::Objects(scene_name.to_owned(), objects),
                    ..warning(text, details)
                });
            }
        }
        findings
    }

    fn unknown_animations(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (scene_name, scene) in scenes_of(self.scene) {
            for found in uses_of_animations(self.scene, scene, self.components) {
                let AnimationUse { object, component, field, picture, name } = found;
                let sheet = self.sheets.iter().find(|sheet| sheet.picture == picture);
                let is_known = sheet.is_some_and(|sheet| sheet.clip(name).is_some());
                // They come back when the file is repaired.
                let is_damaged = self.damaged.sheets.contains_key(picture);
                if is_known || is_damaged || !self.exists(picture) {
                    continue;
                }
                let clips = sheet.into_iter().flat_map(|sheet| &sheet.clips);
                let known: Vec<&str> = clips.map(|clip| clip.name.as_str()).collect();
                let text = format!(
                    "{}: {picture} has no animation called {name}{}",
                    object.name,
                    in_scene(self.scene, scene_name)
                );
                let repair = Repair::ForgetValue {
                    scene: scene_name.to_owned(),
                    object: object.id,
                    component: component.to_owned(),
                    field: field.to_owned(),
                };
                findings.push(Finding {
                    goal: Goal::Objects(scene_name.to_owned(), vec![object.id]),
                    repair: Some(("Show all frames", repair)),
                    ..warning(text, what_there_is(name, &known))
                });
            }
        }
        findings
    }

    fn values_out_of_range(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (scene_name, scene) in scenes_of(self.scene) {
            for object in &scene.objects {
                for part in &object.parts {
                    let component = part.component.as_str();
                    let Some(info) = self.components.iter().find(|info| info.name == component)
                    else {
                        continue;
                    };
                    for (field, value) in &part.fields {
                        let found = info.fields.iter().find(|known| known.name == *field);
                        let range = found.and_then(|found| broken_range(component, found, value));
                        let Some(range) = range else { continue };
                        let text = format!(
                            "{}: {component}.{field} is {value}, and goes {range}{}",
                            object.name,
                            in_scene(self.scene, scene_name)
                        );
                        let repair = Repair::ForgetValue {
                            scene: scene_name.to_owned(),
                            object: object.id,
                            component: component.to_owned(),
                            field: field.clone(),
                        };
                        let details = "The engine is not made for values outside of this range.";
                        findings.push(Finding {
                            goal: Goal::Objects(scene_name.to_owned(), vec![object.id]),
                            repair: Some(("Use the default", repair)),
                            ..warning(text, details.to_owned())
                        });
                    }
                }
            }
        }
        findings
    }

    fn wrong_names_in_code(&self) -> Vec<Finding> {
        let clips = self.sheets.iter().flat_map(|sheet| &sheet.clips);
        let mut known: Vec<&str> = clips.map(|clip| clip.name.as_str()).collect();
        known.sort_unstable();
        known.dedup();
        let mut findings = Vec::new();
        for (file, mention) in self.code.iter() {
            let name = mention.name.as_str();
            let (text, details) = match mention.what {
                Named::Picture | Named::Sound | Named::Font => {
                    let asset = Asset::ALL.into_iter().find(|asset| asset.named() == mention.what);
                    let Some(asset) = asset else { continue };
                    // Without a name, there is nothing to hear.
                    if name.is_empty() || self.has(asset, name) {
                        continue;
                    }
                    let other = self.other_file(asset, name, findings.len());
                    let text = format!("There is no {} {name}", asset.word());
                    (text, format!("The code names it.{other}"))
                }
                Named::Animation if known.contains(&name) || !is_name(name) => continue,
                // A damaged file may define this animation.
                Named::Animation if !self.damaged.sheets.is_empty() => continue,
                Named::Animation => (
                    format!("No picture has an animation called {name}"),
                    // There is no single picture that "it" could mean here.
                    match known.as_slice() {
                        [] => "Click a picture in Files to add one.".to_owned(),
                        known => what_there_is(name, known),
                    },
                ),
                // An empty one says that there is none.
                Named::Scene if name.is_empty() || self.is_scene(name) => continue,
                Named::Scene if name == MAIN => (
                    "The code cannot add or open the main scene".to_owned(),
                    "Every game starts with it, and it stays for the whole game.".to_owned(),
                ),
                Named::Action if self.scene.actions.get(name).is_some() => continue,
                // The damaged file may have it.
                Named::Action if self.damaged.actions.is_some() => continue,
                Named::Action => {
                    let actions = self.scene.actions.0.iter();
                    let known: Vec<&str> = actions.map(|action| action.name.as_str()).collect();
                    let details = match known.as_slice() {
                        [] => "Add it on the page Input.".to_owned(),
                        known => what_there_is(name, known),
                    };
                    (format!("There is no action called {name}"), details)
                }
                Named::Scene => (
                    format!("There is no scene called {name}"),
                    format!("The code names it.{}", self.other_scene(name)),
                ),
            };
            let goal = Goal::Code(file.to_owned(), mention.line, mention.column);
            findings.push(Finding { goal, ..warning(text, details) });
        }
        findings
    }

    fn sheets_that_do_not_fit(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for sheet in self.sheets {
            let picture = &sheet.picture;
            if !self.exists(picture) {
                let text = format!("{ANIMATIONS}/{picture}.frames belongs to no picture");
                let details = format!(
                    "It says how {picture} is cut into frames. Bring the picture back, or remove \
                     it.{}",
                    self.other_file(Asset::Picture, picture, findings.len())
                );
                let repair = Some(("Remove it", Repair::ForgetSheet(picture.clone())));
                findings.push(Finding { repair, ..warning(text, details) });
                continue;
            }
            let size = self.pictures.loaded.size(picture);
            if let Some([width, height]) = size.filter(|size| is_cut_too_small(sheet, *size)) {
                let text = format!("{picture} is cut into frames smaller than a pixel");
                let details = format!(
                    "It is {width} x {height} pixels, and has {} columns and {} rows.",
                    sheet.columns, sheet.rows
                );
                let goal = Goal::File(Asset::Picture, picture.clone());
                findings.push(Finding { goal, ..warning(text, details) });
            }
            findings.extend(cut_off_tiles(sheet));
            for clip in sheet.clips.iter().filter(|clip| clip.last >= sheet.count()) {
                let text = format!("{} of {picture} has frames that do not exist", clip.name);
                let last = sheet.count() - 1;
                let details =
                    format!("It ends with frame {}, but the last one is {last}.", clip.last);
                let goal = Goal::File(Asset::Picture, picture.clone());
                findings.push(Finding { goal, ..warning(text, details) });
            }
        }
        findings
    }

    /// Tells about a file with almost the same name, if there is one. `place` is how
    /// many problems came before in the same list.
    fn other_file(&self, asset: Asset, name: &str, place: usize) -> String {
        if place >= HINTS {
            return String::new();
        }
        let names: Vec<&str> = match asset {
            Asset::Picture => self.pictures.names().map(String::as_str).collect(),
            Asset::Sound => self.sounds.names().map(String::as_str).collect(),
            Asset::Font => self.fonts.names().map(String::as_str).collect(),
        };
        similar(name, &names)
            .map_or(String::new(), |other| format!(" There is one called {other}."))
    }
}

/// Whether there are more columns or rows than the picture has pixels.
pub fn is_cut_too_small(sheet: &Sheet, [width, height]: [u32; 2]) -> bool {
    let is_more = |count: i32, pixels: u32| u32::try_from(count).is_ok_and(|count| count > pixels);
    is_more(sheet.columns, width) || is_more(sheet.rows, height)
}

/// The last tile that is solid although the picture is not cut into that many.
pub fn missing_solid_tile(sheet: &Sheet) -> Option<i32> {
    sheet.forms.keys().next_back().copied().filter(|number| *number >= sheet.count())
}

/// The kinds with tiles that the picture is not cut into.
pub fn cut_kinds(sheet: &Sheet) -> Vec<&str> {
    let is_cut = |kind: &&TileKind| kind.tiles.iter().any(|(number, _)| *number >= sheet.count());
    sheet.kinds.iter().filter(is_cut).map(|kind| kind.name.as_str()).collect()
}

/// What rules and the physics would look for in tiles that do not exist.
fn cut_off_tiles(sheet: &Sheet) -> Vec<Finding> {
    let (picture, count) = (&sheet.picture, sheet.count());
    let mut texts = Vec::new();
    if missing_solid_tile(sheet).is_some() {
        texts.push(format!("{picture} has solid tiles that do not exist"));
    }
    if missing_frame(sheet).is_some() {
        texts.push(format!("Moving tiles of {picture} have frames that do not exist"));
    }
    for kind in cut_kinds(sheet) {
        texts.push(format!("{kind} of {picture} has tiles that do not exist"));
    }
    let finding = |text| {
        let details = format!(
            "The picture is cut into {count} tiles, counted from 0. Cut it into more again, or \
             change {ANIMATIONS}/{picture}.frames."
        );
        let goal = Goal::File(Asset::Picture, picture.clone());
        Finding { goal, ..warning(text, details) }
    };
    texts.into_iter().map(finding).collect()
}

/// Such as "It is no PNG file".
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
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
    // A file with the same name that was moved is surely the one.
    if let Some(moved) = known.iter().find(|other| file(other) == file(name)) {
        return Some(moved);
    }
    let near = known.iter().map(|other| (typos(name, other), *other));
    let near = near.filter(|(typos, _)| *typos <= 2 && *typos * 2 < name.chars().count());
    near.min_by_key(|(typos, _)| *typos).map(|(_, other)| other)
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
        let uses = uses_of_animations(&scene, &scene, std::slice::from_ref(&moods));
        let found: Vec<_> = uses.iter().map(|found| (found.field, found.name)).collect();
        assert_eq!(found, [("calm", "sit"), ("odd", "3")]);
        assert!(uses.iter().all(|found| found.picture == "moth.png"));
    }

    #[test]
    fn a_text_can_name_pictures_and_a_font() {
        let scene = Scene::parse(
            "lindworm-scene 1\n\nobject 1 Price\n  text\n    font title.ttf\n    \
             text {#ff0000}5{#} {coin.png} {coin.png 3} {jump} coin.png\n\n\
             object 2 Name\n  text\n    font pixel\n    text old.png\n",
        );
        let scene = scene.unwrap();
        let known = lindworm_link::describe::<crate::stage::World>();
        let uses = |asset| -> Vec<(u32, &str, bool)> {
            let uses = uses_of_assets(asset, &scene, &known);
            uses.map(|found| (found.object.id, found.name, found.is_mark)).collect()
        };
        assert_eq!(uses(Asset::Font), [(1, "title.ttf", false)]);
        assert_eq!(uses(Asset::Picture), [(1, "coin.png", true); 2]);

        let renamed = [("coin.png".to_owned(), "money/coin.png".to_owned())];
        let text = texts_with_pictures(&scene, &known).next().unwrap();
        let Change::SetField { value: Some(new), .. } = text.renamed(&renamed) else { panic!() };
        let expected = "{#ff0000}5{#} {money/coin.png} {money/coin.png 3} {jump} coin.png";
        assert_eq!(new, expected);
    }

    #[test]
    fn code_that_asks_for_an_unknown_action_is_found() {
        let text = "lindworm-actions 1\nbutton jump\n  Space\n";
        let actions = lindworm_world::Actions::parse(text).unwrap();
        let scene = Scene { actions, ..Scene::default() };
        let mut code = CodeMentions::default();
        let rule = "world.keys.pressed(\"jump\"); world.keys.held(\"jmup\");";
        code.refresh([("hop.rs".to_owned(), rule.to_owned())].into_iter());
        let pictures = PictureFiles::default();
        let find = |damaged: &Damaged| {
            let (sheets, components) = (&scene.sheets, &[][..]);
            let (pictures, scene, code) = (&pictures, &scene, &code);
            let (sounds, fonts) = (&SoundFiles::default(), &FontFiles::default());
            let checked = Checked {
                pictures,
                sounds,
                fonts,
                scene,
                sheets,
                components,
                tables: &[],
                code,
                damaged,
            };
            let found = checked.findings().into_iter();
            found.map(|found| (found.text, found.details.join(" "))).collect::<Vec<_>>()
        };
        let expected = ("There is no action called jmup", "Do you mean jump?");
        assert_eq!(find(&Damaged::default()), [(expected.0.to_owned(), expected.1.to_owned())]);
        // A damaged file could have it.
        let damaged = Damaged { actions: Some("line 3".to_owned()), ..Damaged::default() };
        let found = find(&damaged);
        assert!(found.len() == 1 && found[0].0 == "input.actions is damaged", "{found:?}");
        let game = Some("line 3".to_owned());
        let found = find(&Damaged { game, ..damaged });
        assert!(found.len() == 2 && found[1].0 == "game.settings is damaged", "{found:?}");
    }

    #[test]
    fn objects_that_cannot_be_inside_of_what_the_file_says_are_found() {
        let scene = Scene::parse(
            "lindworm-scene 1\n\nobject 1 Box\n\nobject 2 Moth\n  in 1\n\nobject 3 Lost\n  in 9\n\n\
             object 4 Hen\n  in 5\n\nobject 5 Egg\n  in 4\n",
        );
        let checked = Checked {
            pictures: &PictureFiles::default(),
            sounds: &SoundFiles::default(),
            fonts: &FontFiles::default(),
            scene: &scene.unwrap(),
            sheets: &[],
            components: &[],
            tables: &[],
            code: &CodeMentions::default(),
            damaged: &Damaged::default(),
        };
        let goals: Vec<Goal> =
            checked.wrong_parents().into_iter().map(|finding| finding.goal).collect();
        assert_eq!(goals, [Goal::Objects("main".to_owned(), vec![3, 4, 5])]);
    }

    #[test]
    fn layers_that_nothing_is_in_are_found() {
        let scene = Scene::parse(
            "lindworm-scene 1\n\nobject 1 Shot\n  collider\n    layers shot\n    \
             meets enmy, ghost, wall\n\nobject 2 Moth\n  collider\n    layers enemy\n\n\
             object 3 Land\n  tiles\n    layers wall\n",
        );
        let scene = scene.unwrap();
        let known = lindworm_link::describe::<crate::stage::World>();
        let names: Vec<String> = names_of_layers(&scene, &known).into_iter().collect();
        assert_eq!(names, ["enemy", "enmy", "ghost", "shot", "wall"]);
        // A rule puts something into this one.
        let mut code = CodeMentions::default();
        let rule = "world.collider[id].layers = \"ghost, flying\".into();";
        code.refresh([("haunt.rs".to_owned(), rule.to_owned())].into_iter());
        let checked = Checked {
            pictures: &PictureFiles::default(),
            sounds: &SoundFiles::default(),
            fonts: &FontFiles::default(),
            scene: &scene,
            sheets: &[],
            components: &known,
            tables: &[],
            code: &code,
            damaged: &Damaged::default(),
        };
        let found =
            checked.findings().into_iter().map(|found| (found.text, found.details.join("")));
        let text = "Shot, Collider, meets: nothing is in the layer enmy".to_owned();
        assert_eq!(found.collect::<Vec<_>>(), [(text, "Do you mean enemy?".to_owned())]);
    }

    #[test]
    fn values_outside_of_their_range_are_found() {
        let scene = Scene::parse(
            "lindworm-scene 1\n\nobject 1 Ball\n  body\n    bounce 7\n    weight 0.1\n",
        );
        let known = lindworm_link::describe::<crate::stage::World>();
        let checked = Checked {
            pictures: &PictureFiles::default(),
            sounds: &SoundFiles::default(),
            fonts: &FontFiles::default(),
            scene: &scene.unwrap(),
            sheets: &[],
            components: &known,
            tables: &[],
            code: &CodeMentions::default(),
            damaged: &Damaged::default(),
        };
        let found: Vec<String> = checked.findings().into_iter().map(|found| found.text).collect();
        assert_eq!(found, ["Ball: body.bounce is 7, and goes from 0 to 1"]);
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
