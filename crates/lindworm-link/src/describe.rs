use lindworm_world::{Angle, Field, Fx, Kind, Look, Picture, Project, Scene, Vec2, Wish};

use crate::{ComponentInfo, Drawn, DrawnLook, FieldInfo, FieldKind, FrameInfo, Scenery, WishInfo};

/// The components of a game, with the default value of every field.
pub fn describe<W: Project>() -> Vec<ComponentInfo> {
    let mut world = W::new(0, &Scene::default());
    let (objects, tables) = world.tables_mut();
    let example = objects.add("");
    let mut components = Vec::new();
    for (name, table) in tables {
        table.add(example);
        let info = |field: &Field| FieldInfo {
            name: field.name.to_owned(),
            doc: field.doc.to_owned(),
            kind: kind(field.kind),
            range: field.range.map(|ends| ends.map(number)),
            default: table.read(example, field.name, objects).unwrap_or_default(),
        };
        components.push(ComponentInfo {
            name: name.to_owned(),
            doc: table.doc().to_owned(),
            fields: table.fields().iter().map(info).collect(),
        });
    }
    components
}

fn kind(kind: Kind) -> FieldKind {
    match kind {
        Kind::Number => FieldKind::Number,
        Kind::Whole => FieldKind::Whole,
        Kind::Switch => FieldKind::Switch,
        Kind::Vector => FieldKind::Vector,
        Kind::Angle => FieldKind::Angle,
        Kind::Color => FieldKind::Color,
        Kind::Text => FieldKind::Text,
        Kind::Picture => FieldKind::Picture,
        Kind::Scene => FieldKind::Scene,
        Kind::Frames => FieldKind::Frames,
        Kind::Object => FieldKind::Object,
        Kind::Choice(names) => FieldKind::Choice(names.iter().map(|&name| name.into()).collect()),
        Kind::Hidden => FieldKind::Hidden,
    }
}

pub fn wish(wish: &Wish) -> WishInfo {
    match wish {
        Wish::NewKey(action) => WishInfo::NewKey(action.clone()),
        Wish::FirstKeys => WishInfo::FirstKeys,
    }
}

/// Turns the picture of a world into plain numbers for drawing.
pub fn picture(picture: &Picture) -> Scenery {
    let items = picture.items.iter().map(|item| Drawn {
        object: item.object.to_bits(),
        center: point(item.center),
        angle: radians(item.angle),
        half: point(item.half),
        color: item.color.0,
        look: match &item.look {
            Look::Shape { form, corner, border, border_color } => DrawnLook::Shape {
                round: *form == lindworm_world::Form::Round,
                corner: number(*corner),
                border: number(*border),
                border_color: border_color.0,
            },
            Look::Sprite(frame) => DrawnLook::Sprite(FrameInfo {
                picture: frame.picture.clone(),
                columns: frame.columns,
                rows: frame.rows,
                number: frame.number,
                flip: frame.flip,
                smooth: frame.smooth,
            }),
            Look::Text(text) => DrawnLook::Text(text.clone()),
        },
    });
    Scenery {
        center: point(picture.center),
        height: number(picture.height),
        background: picture.background.0,
        items: items.collect(),
    }
}

/// A value of the rules as a float, for drawing. Rules never see a float.
pub fn number(value: Fx) -> f32 {
    value.raw() as f32 / 65_536.0
}

pub fn point(value: Vec2) -> [f32; 2] {
    [number(value.x), number(value.y)]
}

/// Counterclockwise.
pub fn radians(angle: Angle) -> f32 {
    f32::from(angle.raw()) / 65_536.0 * std::f32::consts::TAU
}
