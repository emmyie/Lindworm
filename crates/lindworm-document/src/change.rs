use lindworm_world::{
    Actions, DataTable, GameSettings, Language, MAIN, Part, Scene, SceneObject, Sheet,
};

/// One edit of the scene that is open. Objects are named by their lasting ids.
///
/// A change that no longer fits, such as one for a missing object, does nothing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Change {
    /// Puts objects at these places in the list, from the first to the last.
    Insert(Vec<(usize, SceneObject)>),
    /// Removes exactly these objects. What is inside of them stays, so list it
    /// as well.
    Remove(Vec<u32>),
    Rename {
        object: u32,
        name: String,
    },
    /// Puts an object inside another one, or on the outside. `place` is where it
    /// ends up in the list of all objects.
    Move {
        object: u32,
        parent: Option<u32>,
        place: usize,
    },
    AddPart {
        object: u32,
        place: usize,
        part: Part,
    },
    RemovePart {
        object: u32,
        component: String,
    },
    /// Without a value, the field gets its default.
    SetField {
        object: u32,
        component: String,
        field: String,
        value: Option<String>,
    },
    /// Makes an object a copy of another scene, or an ordinary one.
    SetSource {
        object: u32,
        from: Option<String>,
    },
    /// Says how a picture is cut into frames. Without a sheet, it is one frame.
    SetSheet {
        picture: String,
        sheet: Option<Sheet>,
    },
    /// Puts other rows into a table of data. Without a table, it goes away.
    SetTable {
        name: String,
        table: Option<DataTable>,
    },
    /// Puts other words into a language. Without a language, it goes away.
    SetLanguage {
        code: String,
        language: Option<Language>,
    },
    /// Puts other actions in place of all there are.
    SetActions(Actions),
    /// Puts other settings in place of those of the whole game.
    SetGame(GameSettings),
    /// Makes a level one that is loaded in regions with this side, or with 0 a whole one.
    SetRegions(i32),
    /// Changes another scene than the one that is open.
    In {
        scene: String,
        changes: Vec<Change>,
    },
    AddScene {
        name: String,
        scene: Box<Scene>,
    },
    /// The main scene always stays. Copies of a removed one do too, without anything
    /// to show.
    RemoveScene {
        name: String,
    },
    /// Copies of it need a change of their own.
    RenameScene {
        name: String,
        new: String,
    },
}

impl Change {
    /// Changes the scene with this name, or everything if it is about more than one.
    /// Returns what undoes it, or nothing if there was nothing to do.
    pub(crate) fn apply(self, all: &mut Scene, scene: &str) -> Option<Change> {
        match self {
            Change::SetSheet { picture, sheet } => {
                let sheet = sheet.filter(|sheet| !sheet.is_plain());
                let sheet = sheet.map(|sheet| Sheet { picture: picture.clone(), ..sheet });
                let sheet = put(&mut all.sheets, &picture, |sheet| &sheet.picture, sheet)?;
                Some(Change::SetSheet { picture, sheet })
            }
            Change::SetTable { name, table } => {
                let table = table.map(|table| DataTable { name: name.clone(), ..table });
                let table = put(&mut all.tables, &name, |table| &table.name, table)?;
                Some(Change::SetTable { name, table })
            }
            Change::SetLanguage { code, language } => {
                let language = language.map(|it| Language { code: code.clone(), ..it });
                let language = put(&mut all.languages, &code, |it| &it.code, language)?;
                Some(Change::SetLanguage { code, language })
            }
            Change::SetActions(actions) => {
                let old = std::mem::replace(&mut all.actions, actions);
                (old != all.actions).then_some(Change::SetActions(old))
            }
            Change::SetGame(game) => {
                let old = all.game.clone();
                all.set_game(game);
                (old != all.game).then_some(Change::SetGame(old))
            }
            Change::In { scene, changes } => {
                let undone = changes.into_iter().filter_map(|change| change.apply(all, &scene));
                let mut undone: Vec<Change> = undone.collect();
                undone.reverse();
                (!undone.is_empty()).then_some(Change::In { scene, changes: undone })
            }
            Change::AddScene { name, scene } => {
                if name == MAIN || all.other(&name).is_some() {
                    return None;
                }
                all.others.push((name.clone(), *scene));
                sort_scenes(all);
                Some(Change::RemoveScene { name })
            }
            Change::RemoveScene { name } => {
                let place = all.others.iter().position(|(other, _)| *other == name)?;
                let (name, scene) = all.others.remove(place);
                Some(Change::AddScene { name, scene: Box::new(scene) })
            }
            Change::RenameScene { name, new } => {
                if new == MAIN || all.other(&new).is_some() {
                    return None;
                }
                let found = all.others.iter_mut().find(|(other, _)| *other == name)?;
                found.0.clone_from(&new);
                sort_scenes(all);
                Some(Change::RenameScene { name: new, new: name })
            }
            change => change.apply_to(find_scene(all, scene)?),
        }
    }

    fn apply_to(self, scene: &mut Scene) -> Option<Change> {
        match self {
            Change::SetRegions(side) => {
                let old = std::mem::replace(&mut scene.regions, side.max(0));
                (old != scene.regions).then_some(Change::SetRegions(old))
            }
            Change::Insert(objects) => insert(scene, objects),
            Change::Remove(ids) => remove(scene, &ids),
            Change::Rename { object, name } => {
                let found = find(scene, object).filter(|found| found.name != name)?;
                let name = std::mem::replace(&mut found.name, name);
                Some(Change::Rename { object, name })
            }
            Change::Move { object, parent, place } => {
                let old_place = scene.objects.iter().position(|other| other.id == object)?;
                if scene.objects[old_place].parent == parent && old_place == place {
                    return None;
                }
                let mut moved = scene.objects.remove(old_place);
                let old_parent = std::mem::replace(&mut moved.parent, parent);
                scene.objects.insert(place.min(scene.objects.len()), moved);
                Some(Change::Move { object, parent: old_parent, place: old_place })
            }
            Change::AddPart { object, place, part } => {
                let found = find(scene, object)?;
                if found.part(&part.component).is_some() {
                    return None;
                }
                let component = part.component.clone();
                found.parts.insert(place.min(found.parts.len()), part);
                Some(Change::RemovePart { object, component })
            }
            Change::RemovePart { object, component } => {
                let parts = &mut find(scene, object)?.parts;
                let place = parts.iter().position(|part| part.component == component)?;
                let part = parts.remove(place);
                Some(Change::AddPart { object, place, part })
            }
            Change::SetField { object, component, field, value } => {
                let parts = &mut find(scene, object)?.parts;
                let part = parts.iter_mut().find(|part| part.component == component)?;
                let value = set(&mut part.fields, &field, value)?;
                Some(Change::SetField { object, component, field, value })
            }
            Change::SetSource { object, from } => {
                let found = find(scene, object).filter(|found| found.from != from)?;
                let from = std::mem::replace(&mut found.from, from);
                Some(Change::SetSource { object, from })
            }
            // They are about more than one scene.
            Change::SetSheet { .. }
            | Change::SetTable { .. }
            | Change::SetLanguage { .. }
            | Change::SetActions(_)
            | Change::SetGame(_)
            | Change::In { .. }
            | Change::AddScene { .. }
            | Change::RemoveScene { .. }
            | Change::RenameScene { .. } => None,
        }
    }

    /// Whether both changes set the same thing, so that the older of two undo
    /// steps is enough.
    pub(crate) fn sets_the_same(&self, other: &Change) -> bool {
        match (self, other) {
            (Change::Rename { object: a, .. }, Change::Rename { object: b, .. }) => a == b,
            (
                Change::SetField { object: a, component: c, field: f, .. },
                Change::SetField { object: b, component: d, field: g, .. },
            ) => (a, c, f) == (b, d, g),
            (Change::SetSheet { picture: a, .. }, Change::SetSheet { picture: b, .. }) => a == b,
            (Change::SetTable { name: a, .. }, Change::SetTable { name: b, .. }) => a == b,
            (Change::SetLanguage { code: a, .. }, Change::SetLanguage { code: b, .. }) => a == b,
            (Change::SetActions(_), Change::SetActions(_))
            | (Change::SetGame(_), Change::SetGame(_)) => true,
            _ => false,
        }
    }
}

pub(crate) fn find_scene<'a>(all: &'a mut Scene, name: &str) -> Option<&'a mut Scene> {
    if name == MAIN {
        return Some(all);
    }
    all.others.iter_mut().find(|(other, _)| other == name).map(|(_, scene)| scene)
}

/// The same scenes must always be written in the same way.
fn sort_scenes(all: &mut Scene) {
    all.others.sort_by(|(one, _), (other, _)| one.cmp(other));
}

fn find(scene: &mut Scene, id: u32) -> Option<&mut SceneObject> {
    scene.objects.iter_mut().find(|object| object.id == id)
}

/// Puts another one of these in place of the one with this name, and keeps them in the order
/// of their names. Returns the old one, or nothing if the new one is the same.
fn put<T: PartialEq>(
    all: &mut Vec<T>,
    name: &str,
    name_of: fn(&T) -> &String,
    new: Option<T>,
) -> Option<Option<T>> {
    let place = all.iter().position(|one| name_of(one) == name);
    let old = place.map(|place| all.remove(place));
    let is_same = old == new;
    all.extend(new);
    all.sort_by(|one, other| name_of(one).cmp(name_of(other)));
    (!is_same).then_some(old)
}

fn insert(scene: &mut Scene, objects: Vec<(usize, SceneObject)>) -> Option<Change> {
    let mut ids = Vec::new();
    for (place, object) in objects {
        if scene.get(object.id).is_none() {
            ids.push(object.id);
            scene.objects.insert(place.min(scene.objects.len()), object);
        }
    }
    (!ids.is_empty()).then_some(Change::Remove(ids))
}

fn remove(scene: &mut Scene, ids: &[u32]) -> Option<Change> {
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    for (place, object) in std::mem::take(&mut scene.objects).into_iter().enumerate() {
        if ids.contains(&object.id) { removed.push((place, object)) } else { kept.push(object) }
    }
    scene.objects = kept;
    (!removed.is_empty()).then_some(Change::Insert(removed))
}

/// Returns the old value, or nothing if the new one is the same.
fn set(
    fields: &mut Vec<(String, String)>,
    name: &str,
    value: Option<String>,
) -> Option<Option<String>> {
    let place = fields.iter().position(|(field, _)| field == name);
    match (place, value) {
        (None, None) => None,
        (Some(place), None) => Some(Some(fields.remove(place).1)),
        (Some(place), Some(value)) if fields[place].1 == value => None,
        (Some(place), Some(value)) => Some(Some(std::mem::replace(&mut fields[place].1, value))),
        (None, Some(value)) => {
            fields.push((name.to_owned(), value));
            // The same scene must always be written in the same way.
            fields.sort();
            Some(None)
        }
    }
}
