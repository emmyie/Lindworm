//! Says in words where two states of a world differ, for a check that failed.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::EntityId;

use crate::{AnyTable, Objects, Project};

/// The first object, and field, that is another one in `world` than in `expected`, which
/// is that of the plain run of a check, if `part` is the table of a component, or the list
/// of objects.
pub fn describe_difference<W: Project>(world: &W, expected: &W, part: &str) -> Option<String> {
    let [objects, expected_objects] = [world, expected].map(|world| world.blocks().objects);
    if part == "objects" {
        return Some(describe_objects(objects, expected_objects));
    }
    let table = find(world, part)?;
    let expected_table = find(expected, part)?;
    let ids = objects.iter().chain(expected_objects.iter()).map(|(id, _)| id);
    let mut ids: Vec<EntityId> = ids.collect();
    ids.sort();
    ids.dedup();
    let found = ids.iter().find_map(|&id| {
        let object = || name_of(objects, expected_objects, id);
        match (table.has(id), expected_table.has(id)) {
            (true, false) => Some(format!("{} has a {part}, and none in the plain run.", object())),
            (false, true) => Some(format!("{} has no {part}, and one in the plain run.", object())),
            (false, false) => None,
            (true, true) => table.fields().iter().find_map(|field| {
                let value = table.read(id, field.name, objects)?;
                let right = expected_table.read(id, field.name, expected_objects)?;
                (value != right).then(|| {
                    format!(
                        "The {part} of {} has the {} `{value}`, and `{right}` in the plain run.",
                        object(),
                        field.name
                    )
                })
            }),
        }
    });
    Some(found.unwrap_or_else(|| {
        format!(
            "All values of {part} read the same. The table differs in something else, such as \
             how long it has been."
        )
    }))
}

fn find<'a>(world: &'a impl Project, name: &str) -> Option<&'a dyn AnyTable> {
    let tables = world.tables().into_iter();
    tables.filter(|(table, _)| *table == name).map(|(_, table)| table).next()
}

/// Such as `Chaser #5.0`.
fn name_of(objects: &Objects, expected: &Objects, id: EntityId) -> String {
    let object = objects.get(id).or_else(|| expected.get(id));
    format!("`{}` {id:?}", object.map_or("", |object| &object.name))
}

fn describe_objects(objects: &Objects, expected: &Objects) -> String {
    let mut pairs = objects.iter().zip(expected.iter());
    if let Some(((id, object), (other_id, other))) =
        pairs.find(|((id, object), (other_id, other))| (id, object) != (other_id, other))
    {
        if id != other_id {
            let first = name_of(objects, expected, id.min(other_id));
            return format!("The first object that only one of them has is {first}.");
        }
        return format!("The object {id:?} is {object:?}, and {other:?} in the plain run.");
    }
    let [count, right] = [objects, expected].map(|objects| objects.iter().count());
    if count != right {
        return format!("There are {count} objects, and {right} in the plain run.");
    }
    "The objects are the same, but not which places are free or used next, what is about to be \
     removed, or which object is the level."
        .into()
}
