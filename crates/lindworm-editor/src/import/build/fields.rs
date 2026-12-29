//! Fills the fields of components with the properties of objects. A property is named
//! like a field, or like its component and the field: `collider.solid`.

use lindworm_link::{ComponentInfo, FieldKind};
use lindworm_world::{Scene, SceneObject};

use super::{Build, put, written};
use crate::actions::part;
use crate::import::model::{Field, Object, Outline};
use crate::mcp::overview::components_of;
use crate::stage::{decimal, vector};

impl Build<'_> {
    /// Makes an object a copy of a scene, with the size and the properties of the map.
    pub(super) fn copy(&mut self, made: &mut SceneObject, object: &Object, scene: String) {
        let prefab = self.all.other(&scene);
        let top = prefab.and_then(Scene::top);
        let components: Vec<String> = match top {
            Some(top) => components_of(self.all, top).into_iter().map(str::to_owned).collect(),
            None => Vec::new(),
        };
        made.from = Some(scene.clone());
        // Objects that can be of any size are as large as they are in the map.
        let size = match object.form {
            Outline::Box(size) | Outline::Ellipse(size) | Outline::Capsule(size) => Some(size),
            _ => None,
        };
        if let Some(size) = size.filter(|_| object.resizable) {
            for component in ["collider", "shape"] {
                if components.iter().any(|name| name == component) {
                    set(made, component, "size", vector(size));
                }
            }
        }
        // A way to follow, such as a patrol.
        if let Outline::Line(points) = &object.form {
            set(made, "track", "points", written(points));
        }
        for (name, value) in &object.fields {
            let taken = self.find(name, &components);
            let text = taken.as_ref().and_then(|(_, _, kind)| self.text(value, kind, object));
            match (taken, text) {
                (Some((component, field, _)), Some(text)) => set(made, &component, &field, text),
                _ => {
                    self.unused.insert(format!("{scene}: {name}"));
                }
            }
        }
    }

    /// Properties that name their component, for an object without a scene.
    pub(super) fn add_named_fields(&mut self, made: &mut SceneObject, object: &Object) {
        for (name, value) in &object.fields {
            // Whether it is solid is already said by its collider.
            if name == "solid" {
                continue;
            }
            let taken = self.find(name, &[]);
            let text = taken.as_ref().and_then(|(_, _, kind)| self.text(value, kind, object));
            match (taken, text) {
                (Some((component, field, _)), Some(text)) => set(made, &component, &field, text),
                _ => {
                    let class = if object.class.is_empty() { &made.name } else { &object.class };
                    self.unused.insert(format!("{class}: {name}"));
                }
            }
        }
    }

    /// The component and field that a property is for. Without the name of a component,
    /// it has to be a field of just one of those that the object has.
    fn find(&self, name: &str, own: &[String]) -> Option<(String, String, FieldKind)> {
        let is = |one: &str, other: &str| simple(one) == simple(other);
        let found = |component: &ComponentInfo, field: &str| {
            let field = component.fields.iter().find(|known| is(&known.name, field))?;
            let is_set = !matches!(field.kind, FieldKind::Hidden | FieldKind::Tiles);
            is_set.then(|| (component.name.clone(), field.name.clone(), field.kind.clone()))
        };
        if let Some((component, field)) = name.split_once('.') {
            let component = self.components.iter().find(|known| is(&known.name, component))?;
            return found(component, field);
        }
        let own = self.components.iter().filter(|known| own.contains(&known.name));
        let mut of_these = own.filter_map(|component| found(component, name));
        let first = of_these.next()?;
        of_these.next().is_none().then_some(first)
    }

    /// The value of a property as a field of this kind reads it.
    fn text(&mut self, value: &Field, kind: &FieldKind, object: &Object) -> Option<String> {
        Some(match (kind, value) {
            (FieldKind::Number | FieldKind::Angle, Field::Number(number)) => decimal(*number, 4),
            (FieldKind::Number | FieldKind::Angle | FieldKind::Whole, Field::Whole(number)) => {
                number.to_string()
            }
            (FieldKind::Number | FieldKind::Angle, Field::Text(text)) => {
                text.trim().parse::<f64>().ok()?;
                text.trim().to_owned()
            }
            (FieldKind::Whole, Field::Number(number)) if number.fract() == 0.0 => {
                decimal(*number, 0)
            }
            (FieldKind::Switch, Field::Flag(flag)) => flag.to_string(),
            (FieldKind::Switch, Field::Whole(number @ (0 | 1))) => (*number == 1).to_string(),
            (FieldKind::Vector, Field::Point(point)) => vector(*point),
            (FieldKind::Vector, Field::Text(text)) => text.clone(),
            (FieldKind::Color, Field::Color(color)) => super::color(*color),
            (FieldKind::Color, Field::Text(text)) => text.trim_start_matches('#').to_owned(),
            // Points are counted from the object.
            (FieldKind::Points | FieldKind::Path, Field::Points(points)) => {
                let from = |[x, y]: &[f64; 2]| [x - object.place[0], y - object.place[1]];
                written(&points.iter().map(from).collect::<Vec<_>>())
            }
            (FieldKind::Points | FieldKind::Path, Field::Text(text)) => text.clone(),
            (FieldKind::Object, Field::Object(key)) => format!("{:08x}", self.ids.get(key)?),
            (FieldKind::Choice(choices), Field::Text(text)) => {
                choices.iter().find(|choice| simple(choice) == simple(text))?.clone()
            }
            (
                FieldKind::Text
                | FieldKind::Name
                | FieldKind::Picture
                | FieldKind::Sound
                | FieldKind::Font
                | FieldKind::Frames
                | FieldKind::Scene
                | FieldKind::Row(_)
                | FieldKind::Layers
                | FieldKind::List(_),
                value,
            ) => match value {
                Field::Text(text) => text.clone(),
                Field::Whole(number) => number.to_string(),
                Field::Number(number) => decimal(*number, 4),
                Field::Flag(flag) => flag.to_string(),
                _ => return None,
            },
            _ => return None,
        })
    }
}

/// Names count without capitals, and `_` and `-` as a space.
fn simple(name: &str) -> String {
    name.trim().to_lowercase().replace(['_', '-'], " ")
}

/// Sets a field of the object, adding the component if it has none.
fn set(object: &mut SceneObject, component: &str, field: &str, value: String) {
    if object.part(component).is_none() {
        object.parts.push(part(component, &[]));
    }
    let found = object.parts.iter_mut().find(|part| part.component == component);
    let found = found.expect("the part was just added");
    match found.fields.iter_mut().find(|(name, _)| name == field) {
        Some((_, old)) => *old = value,
        None => put(found, field, value, "\u{0}"),
    }
}
