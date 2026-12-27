//! Reading a map again changes only what nobody changed here since the last time. For
//! that, three scenes are compared: what the map said then (`base`), what is here now
//! (`ours`) and what the map says now (`theirs`). Objects are the same if their ids are.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use lindworm_world::{Cells, Part, SceneObject, Sheet};

/// The objects that the scene should have, and what was kept although the map says
/// otherwise.
pub struct Merged {
    pub objects: Vec<SceneObject>,
    pub kept: Vec<String>,
}

pub fn objects(base: &[SceneObject], ours: &[SceneObject], theirs: &[SceneObject]) -> Merged {
    let ids = |objects: &[SceneObject]| objects.iter().map(|object| object.id).collect();
    let [in_base, in_ours, in_theirs]: [HashSet<u32>; 3] = [ids(base), ids(ours), ids(theirs)];
    let by_id = |objects: &'_ [SceneObject]| -> BTreeMap<u32, SceneObject> {
        objects.iter().map(|object| (object.id, object.clone())).collect()
    };
    let (was, there) = (by_id(base), by_id(theirs));
    let mut kept = Vec::new();
    // No longer in the map, and as the map left it.
    let unchanged = |object: &&SceneObject| {
        !in_theirs.contains(&object.id) && was.get(&object.id) == Some(*object)
    };
    let mut gone: HashSet<u32> = ours.iter().filter(unchanged).map(|object| object.id).collect();
    // What has something inside of it that stays has to stay as well.
    loop {
        let staying = ours.iter().filter(|object| !gone.contains(&object.id));
        let needed: HashSet<u32> =
            staying.filter_map(|object| object.parent).filter(|id| gone.contains(id)).collect();
        if needed.is_empty() {
            break;
        }
        for object in ours.iter().filter(|object| needed.contains(&object.id)) {
            gone.remove(&object.id);
            kept.push(format!("{}: gone from the map, but not all inside of it", object.name));
        }
    }
    let mut merged = Vec::new();
    // The order of the objects here stays.
    for object in ours.iter().filter(|object| !gone.contains(&object.id)) {
        match (was.get(&object.id), there.get(&object.id)) {
            (Some(was), Some(there)) => merged.push(one(was, object, there)),
            (was, _) => {
                if was.is_some_and(|was| was != object) {
                    kept.push(format!("{}: gone from the map, but changed here", object.name));
                }
                merged.push(object.clone());
            }
        }
    }
    // New ones of the map. What was deleted here stays deleted, with all that the map
    // adds to it.
    let mut deleted: HashSet<u32> =
        in_base.difference(&in_ours).filter(|id| in_theirs.contains(id)).copied().collect();
    for object in theirs.iter().filter(|object| !in_base.contains(&object.id)) {
        if in_ours.contains(&object.id) {
            continue;
        }
        if object.parent.is_some_and(|parent| deleted.contains(&parent)) {
            deleted.insert(object.id);
            kept.push(format!("{}: new in the map, but its layer was deleted here", object.name));
            continue;
        }
        merged.push(object.clone());
    }
    Merged { objects: merged, kept }
}

/// Of two values that come from the same one, ours if we changed it, and theirs if not.
fn pick<T: PartialEq + Clone>(base: &T, ours: &T, theirs: &T) -> T {
    if ours == base { theirs.clone() } else { ours.clone() }
}

fn one(base: &SceneObject, ours: &SceneObject, theirs: &SceneObject) -> SceneObject {
    let mut components: Vec<&str> = ours.parts.iter().map(|part| part.component.as_str()).collect();
    for part in theirs.parts.iter().chain(&base.parts) {
        if !components.contains(&part.component.as_str()) {
            components.push(&part.component);
        }
    }
    let parts = components.into_iter().filter_map(|component| {
        match (base.part(component), ours.part(component), theirs.part(component)) {
            // Removed here, or in the map and not changed here.
            (Some(_), None, _) => None,
            (Some(base), Some(ours), None) => (ours != base).then(|| ours.clone()),
            (None, Some(ours), None) => Some(ours.clone()),
            (None, None, theirs) => theirs.cloned(),
            (base, Some(ours), Some(theirs)) => Some(fields(base, ours, theirs)),
        }
    });
    SceneObject {
        id: ours.id,
        name: pick(&base.name, &ours.name, &theirs.name),
        from: pick(&base.from, &ours.from, &theirs.from),
        parent: pick(&base.parent, &ours.parent, &theirs.parent),
        parts: parts.collect(),
    }
}

/// The fields of a component, one by one. A field that is not there has its default.
fn fields(base: Option<&Part>, ours: &Part, theirs: &Part) -> Part {
    let base_of = |name: &str| base.and_then(|part| part.field(name));
    let mut names: Vec<&str> = ours.fields.iter().map(|(name, _)| name.as_str()).collect();
    for (name, _) in &theirs.fields {
        if !names.contains(&name.as_str()) {
            names.push(name);
        }
    }
    let found = names.into_iter().filter_map(|name| {
        let [was, here, there] = [base_of(name), ours.field(name), theirs.field(name)];
        let value = if ours.component == "tiles" && name == "cells" {
            Some(cells(was, here, there))
        } else {
            pick(&was, &here, &there).map(str::to_owned)
        };
        Some((name.to_owned(), value?))
    });
    Part { component: ours.component.clone(), fields: found.collect() }
}

/// The cells of a map, one by one.
fn cells(base: Option<&str>, ours: Option<&str>, theirs: Option<&str>) -> String {
    let parse = |text: Option<&str>| Cells::parse(text.unwrap_or_default());
    let (Some(base), Some(ours), Some(theirs)) = (parse(base), parse(ours), parse(theirs)) else {
        // Unreadable cells are not taken apart.
        return pick(&base, &ours, &theirs).unwrap_or_default().to_owned();
    };
    let mut merged = ours.clone();
    let changed: BTreeSet<_> =
        base.iter().chain(theirs.iter()).map(|(cell, _)| (cell.y, cell.x)).collect();
    for (y, x) in changed {
        let cell = lindworm_world::Cell::new(x, y);
        if ours.get(cell) == base.get(cell) {
            merged.set(cell, theirs.get(cell));
        }
    }
    merged.write()
}

/// How a picture is cut. The map says how it is cut into frames and which parts are
/// solid, and all else was chosen here.
pub fn sheet(base: Option<&Sheet>, ours: &Sheet, theirs: &Sheet) -> Sheet {
    let plain = Sheet::new(&ours.picture);
    let base = base.unwrap_or(&plain);
    let numbers: BTreeSet<i32> =
        base.forms.keys().chain(theirs.forms.keys()).chain(ours.forms.keys()).copied().collect();
    let forms = numbers.into_iter().filter_map(|number| {
        let [was, here, there] =
            [base, ours, theirs].map(|sheet| sheet.forms.get(&number).copied());
        Some((number, pick(&was, &here, &there)?))
    });
    Sheet {
        columns: theirs.columns,
        rows: theirs.rows,
        grid: theirs.grid,
        ground: pick(&base.ground, &ours.ground, &theirs.ground),
        forms: forms.collect(),
        motions: pick(&base.motions, &ours.motions, &theirs.motions),
        ..ours.clone()
    }
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Tile, TileForm};

    use super::*;
    use crate::actions::part;

    fn object(id: u32, parent: Option<u32>, parts: Vec<Part>) -> SceneObject {
        SceneObject { id, name: format!("o{id}"), from: None, parent, parts }
    }

    fn placed(id: u32, position: &str) -> SceneObject {
        object(id, None, vec![part("place", &[("position", position)])])
    }

    #[test]
    fn only_what_nobody_changed_here_follows_the_map() {
        let base = [placed(1, "0 0"), placed(2, "0 0"), placed(3, "0 0"), placed(4, "0 0")];
        // 1 was moved here, 3 deleted here, and 9 added here.
        let ours = [placed(1, "7 7"), placed(2, "0 0"), placed(4, "0 0"), placed(9, "1 1")];
        // The map moves 1 and 2, loses 4 and gains 5.
        let theirs = [placed(1, "1 0"), placed(2, "2 0"), placed(3, "0 0"), placed(5, "5 0")];
        let merged = objects(&base, &ours, &theirs);
        assert_eq!(
            merged.objects,
            [placed(1, "7 7"), placed(2, "2 0"), placed(9, "1 1"), placed(5, "5 0")]
        );
        assert!(merged.kept.is_empty(), "{:?}", merged.kept);
    }

    #[test]
    fn what_was_changed_or_filled_here_stays_although_the_map_lost_it() {
        let layer = object(1, None, vec![part("place", &[])]);
        let base = [layer.clone(), placed(2, "0 0")];
        let ours = [layer.clone(), placed(2, "3 0"), object(3, Some(1), Vec::new())];
        let merged = objects(&base, &ours, &[]);
        assert_eq!(merged.objects, ours);
        assert_eq!(merged.kept.len(), 2, "{:?}", merged.kept);
    }

    #[test]
    fn what_the_map_adds_to_a_deleted_layer_stays_away() {
        let layer = object(1, None, vec![part("place", &[])]);
        let theirs = [layer.clone(), object(2, Some(1), Vec::new())];
        let merged = objects(&[layer], &[], &theirs);
        assert!(merged.objects.is_empty(), "{:?}", merged.objects);
        assert_eq!(merged.kept.len(), 1);
    }

    #[test]
    fn components_and_fields_count_one_by_one() {
        let with = |parts: Vec<Part>| object(1, None, parts);
        let collider = part("collider", &[("size", "1 1"), ("solid", "false")]);
        let base = with(vec![collider.clone(), part("sprite", &[("frame", "1")])]);
        // Made solid here and given a body; the sprite is left alone.
        let ours = with(vec![
            part("collider", &[("size", "1 1")]),
            part("sprite", &[("frame", "1")]),
            part("body", &[]),
        ]);
        // The map makes it wider, and has no sprite any more.
        let theirs = with(vec![part("collider", &[("size", "4 1"), ("solid", "false")])]);
        let merged = one(&base, &ours, &theirs);
        assert_eq!(merged.parts, [part("collider", &[("size", "4 1")]), part("body", &[])]);
    }

    #[test]
    fn the_cells_of_a_map_count_one_by_one() {
        let map = |tiles: &[(i32, i32)]| {
            let mut cells = Cells::default();
            for &(x, number) in tiles {
                cells.set(lindworm_world::Cell::new(x, 0), Some(Tile::new(number)));
            }
            cells.write()
        };
        let base = map(&[(0, 1), (1, 1), (2, 1)]);
        // Painted over cell 0, erased cell 1, painted cell 5.
        let ours = map(&[(0, 9), (2, 1), (5, 9)]);
        // The map now has other tiles everywhere, and one more.
        let theirs = map(&[(0, 2), (1, 2), (2, 2), (3, 2)]);
        let merged = cells(Some(&base), Some(&ours), Some(&theirs));
        assert_eq!(merged, map(&[(0, 9), (2, 2), (3, 2), (5, 9)]));
    }

    #[test]
    fn solid_parts_chosen_here_stay() {
        fn form(name: &str) -> TileForm {
            TileForm::named(name).unwrap()
        }
        let with = |forms: &[(i32, &str)]| Sheet {
            forms: forms.iter().map(|&(number, name)| (number, form(name))).collect(),
            ..Sheet::new("a.png")
        };
        let base = with(&[(0, "full"), (1, "full"), (2, "full")]);
        let ours = Sheet { sharp_when_small: true, ..with(&[(0, "top"), (2, "full")]) };
        let theirs = Sheet { columns: 8, ..with(&[(0, "full"), (1, "full"), (2, "left")]) };
        let merged = sheet(Some(&base), &ours, &theirs);
        assert_eq!(merged.forms, with(&[(0, "top"), (2, "left")]).forms);
        assert_eq!((merged.columns, merged.sharp_when_small), (8, true));
    }
}
