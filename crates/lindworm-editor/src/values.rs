//! What the values of fields name: files, scenes and rows, also several in a list.

use lindworm_link::{ComponentInfo, FieldKind};
use lindworm_world::{MAIN, Scene, SoundFile, list_item, split_list};

/// All names of one kind that a value has in it.
pub fn names_in(kind: &FieldKind, value: &str, wanted: &FieldKind) -> Vec<String> {
    match kind {
        FieldKind::List(inner) => {
            let items = split_list(value).unwrap_or_default();
            items.iter().flat_map(|item| names_in(inner, item, wanted)).collect()
        }
        // A sound can be one of several files.
        FieldKind::Sound if kind == wanted => {
            SoundFile::names_in(value).map(str::to_owned).collect()
        }
        _ if kind == wanted && !value.is_empty() => vec![value.to_owned()],
        _ => Vec::new(),
    }
}

/// A value whose names of one kind are changed. `names` has the old and the new ones. Returns
/// nothing if the value stays as it is.
pub fn renamed(
    kind: &FieldKind,
    value: &str,
    wanted: &FieldKind,
    names: &[(String, String)],
) -> Option<String> {
    let new = |name: &str| names.iter().find(|(old, _)| old == name).map(|(_, new)| new.clone());
    match kind {
        FieldKind::List(inner) => {
            let items = split_list(value)?;
            let changed: Vec<_> =
                items.iter().map(|item| renamed(inner, item, wanted, names)).collect();
            if changed.iter().all(Option::is_none) {
                return None;
            }
            let items = items.into_iter().zip(changed);
            let items = items.map(|(old, new)| list_item(&new.unwrap_or(old)));
            Some(items.collect::<Vec<_>>().join(", "))
        }
        FieldKind::Sound if kind == wanted => {
            let old: Vec<&str> = SoundFile::names_in(value).collect();
            let all = old.iter().map(|name| new(name).unwrap_or_else(|| (*name).to_owned()));
            let all: Vec<String> = all.collect();
            (all != old).then(|| all.join(", "))
        }
        _ if kind == wanted => new(value),
        _ => None,
    }
}

/// Where a value is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner<'a> {
    /// The name of a scene, an object in it and one of its components.
    Object {
        scene: &'a str,
        object: u32,
        component: &'a str,
    },
    Row {
        table: &'a str,
        row: &'a str,
    },
}

/// A value of an object or of a row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Value<'a> {
    pub owner: Owner<'a>,
    pub field: &'a str,
    pub kind: &'a FieldKind,
    pub text: &'a str,
}

/// Everything that is written in the scenes and the tables, and that the game knows a field
/// for.
pub fn values<'a>(
    all: &'a Scene,
    components: &'a [ComponentInfo],
    tables: &'a [ComponentInfo],
) -> impl Iterator<Item = Value<'a>> {
    values_of_objects(all, components).chain(values_of_rows(all, tables))
}

fn values_of_objects<'a>(
    all: &'a Scene,
    components: &'a [ComponentInfo],
) -> impl Iterator<Item = Value<'a>> {
    let others = all.others.iter().map(|(name, scene)| (name.as_str(), scene));
    let objects = std::iter::once((MAIN, all))
        .chain(others)
        .flat_map(|(name, scene)| scene.objects.iter().map(move |object| (name, object)));
    let parts = objects
        .flat_map(|(scene, object)| object.parts.iter().map(move |part| (scene, object.id, part)));
    parts.flat_map(|(scene, object, part)| {
        let component = part.component.as_str();
        let owner = Owner::Object { scene, object, component };
        known_fields(components, component, &part.fields, owner)
    })
}

pub fn values_of_rows<'a>(
    all: &'a Scene,
    tables: &'a [ComponentInfo],
) -> impl Iterator<Item = Value<'a>> {
    let rows = all.tables.iter().flat_map(|table| table.rows.iter().map(move |row| (table, row)));
    rows.flat_map(|(table, row)| {
        let owner = Owner::Row { table: &table.name, row: &row.name };
        known_fields(tables, &table.name, &row.fields, owner)
    })
}

fn known_fields<'a>(
    known: &'a [ComponentInfo],
    name: &str,
    fields: &'a [(String, String)],
    owner: Owner<'a>,
) -> impl Iterator<Item = Value<'a>> {
    let info = known.iter().find(|info| info.name == name);
    fields.iter().filter_map(move |(field, text)| {
        let kind = &info?.fields.iter().find(|known| known.name == *field)?.kind;
        Some(Value { owner, field, kind, text })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_and_changed_in_every_kind_of_value() {
        let bow = FieldKind::Row("weapons".to_owned());
        let list = |kind: &FieldKind| FieldKind::List(Box::new(kind.clone()));
        let (sound, sounds) = (FieldKind::Sound, list(&FieldKind::Sound));
        let names = [("a.wav".to_owned(), "b, c.wav".to_owned()), ("bow".into(), "harp".into())];
        for (kind, wanted, value, found, new) in [
            (&bow, &bow, "bow", &["bow"][..], Some("harp")),
            (&bow, &bow, "", &[], None),
            (&bow, &sound, "bow", &[], None),
            (&list(&bow), &bow, "axe, bow, bow", &["axe", "bow", "bow"], Some("axe, harp, harp")),
            (&list(&bow), &bow, "axe", &["axe"], None),
            (&sound, &sound, "x.wav, a.wav", &["x.wav", "a.wav"], Some("x.wav, b, c.wav")),
            (
                &sounds,
                &sound,
                "\"a.wav, x.wav\", y.wav",
                &["a.wav", "x.wav", "y.wav"],
                Some("\"b, c.wav, x.wav\", y.wav"),
            ),
        ] {
            assert_eq!(names_in(kind, value, wanted), found, "{value}");
            assert_eq!(renamed(kind, value, wanted, &names).as_deref(), new, "{value}");
        }
    }
}
