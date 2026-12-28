//! Finds everything that uses a file of the project.

use lindworm_link::FieldKind;
use lindworm_world::Scene;

use crate::assets::Asset;
use crate::checks::{uses_of_assets, uses_of_scenes};
use crate::code::mentions::{Mention, Named};
use crate::workspace::Workspace;

/// What a file is to the rest of the project.
#[derive(Clone, Copy)]
pub enum Used<'a> {
    Asset(Asset, &'a str),
    Scene(&'a str),
    /// A file with components, relative to `src`.
    Code(&'a str),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// The name of a scene, and an object in it.
    Object(String, u32),
    /// A table of data, and a row in it.
    Row(String, String),
    /// A file of the code, the line and the column.
    Code(String, u32, u32),
}

impl Workspace {
    /// Every object that uses it, and every place where the code has its name. Code can
    /// also put a name together, which nothing can find.
    pub fn places_that_use(&self, used: Used) -> Vec<Place> {
        let mut places = Vec::new();
        for (name, scene) in self.document.scenes() {
            let mut objects = self.objects_that_use(scene, used);
            objects.dedup();
            places.extend(objects.into_iter().map(|id| Place::Object(name.to_owned(), id)));
        }
        let rows = match used {
            Used::Asset(asset, name) => self.rows_that_use(&asset.field(), name),
            Used::Scene(name) => self.rows_that_use(&FieldKind::Scene, name),
            Used::Code(_) => Vec::new(),
        };
        places.extend(rows.into_iter().map(|(table, row)| Place::Row(table, row)));
        let mentions = self.code_mentions.iter().filter(|(_, mention)| is_named(used, mention));
        places.extend(
            mentions
                .map(|(file, mention)| Place::Code(file.to_owned(), mention.line, mention.column)),
        );
        places
    }

    fn objects_that_use(&self, scene: &Scene, used: Used) -> Vec<u32> {
        match used {
            Used::Asset(asset, name) => {
                let uses = uses_of_assets(asset, scene, self.components());
                uses.filter(|found| found.name == name).map(|found| found.object.id).collect()
            }
            Used::Scene(name) => {
                let leading: Vec<u32> = uses_of_scenes(scene, self.components())
                    .filter(|found| found.name == name)
                    .map(|found| found.object.id)
                    .collect();
                let uses = scene.objects.iter().filter(|object| {
                    object.from.as_deref() == Some(name) || leading.contains(&object.id)
                });
                uses.map(|object| object.id).collect()
            }
            Used::Code(file) => {
                let own = self.own_code.iter().filter(|own| own.file == file);
                let components: Vec<&String> = own.flat_map(|own| &own.components).collect();
                let has_one = scene.objects.iter().filter(|object| {
                    object.parts.iter().any(|part| components.contains(&&part.component))
                });
                has_one.map(|object| object.id).collect()
            }
        }
    }
}

fn is_named(used: Used, mention: &Mention) -> bool {
    match (used, mention.what) {
        (Used::Asset(Asset::Picture, name), Named::Picture)
        | (Used::Asset(Asset::Sound, name), Named::Sound)
        | (Used::Asset(Asset::Font, name), Named::Font)
        | (Used::Scene(name), Named::Scene) => mention.name == name,
        _ => false,
    }
}
