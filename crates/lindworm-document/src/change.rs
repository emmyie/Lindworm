use lindworm_world::{Part, Scene, SceneObject, Sheet};

/// One edit of a scene. Objects are named by their lasting ids.
///
/// A change that no longer fits the scene, such as one for a missing object,
/// does nothing.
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
    /// Says how a picture is cut into frames. Without a sheet, it is one frame.
    SetSheet {
        picture: String,
        sheet: Option<Sheet>,
    },
}

impl Change {
    /// Changes the scene, and returns what undoes it. Returns nothing if there
    /// was nothing to do.
    pub(crate) fn apply(self, scene: &mut Scene) -> Option<Change> {
        match self {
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
            Change::SetSheet { picture, sheet } => {
                let sheet = sheet.filter(|sheet| !sheet.is_plain());
                let sheet = set_sheet(&mut scene.sheets, &picture, sheet)?;
                Some(Change::SetSheet { picture, sheet })
            }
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
            _ => false,
        }
    }
}

fn find(scene: &mut Scene, id: u32) -> Option<&mut SceneObject> {
    scene.objects.iter_mut().find(|object| object.id == id)
}

/// Returns the old one, or nothing if the new one is the same.
fn set_sheet(
    sheets: &mut Vec<Sheet>,
    picture: &str,
    sheet: Option<Sheet>,
) -> Option<Option<Sheet>> {
    let place = sheets.iter().position(|sheet| sheet.picture == picture);
    let old = place.map(|place| sheets.remove(place));
    let is_same = old == sheet;
    if let Some(sheet) = sheet {
        sheets.push(Sheet { picture: picture.to_owned(), ..sheet });
    }
    sheets.sort_by(|one, other| one.picture.cmp(&other.picture));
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
