use std::collections::BTreeMap;
use std::sync::Arc;

use lindworm_world::{
    Align, Angle, AnyRows, Area, Bend, Blocks, EntityId, Field, Form, Frame, Fx, Kind, Look,
    Painted, Picture, Pointer, Project, Scene, Settings, Swap, Vec2, Vertical, Wish, Writing,
};

use crate::{
    BendInfo, ComponentInfo, Dot, Drawn, DrawnLook, Effects, FieldInfo, FieldKind, FrameInfo,
    Going, Heard, MapInfo, Mark, MarkForm, PointerInfo, Scenery, SettingsInfo, Soundscape,
    SwapInfo, Swarm, WishInfo, Words,
};

/// The components of a game, with the default value of every field.
pub fn describe<W: Project>() -> Vec<ComponentInfo> {
    let mut world = W::new(0, &Scene::default());
    let (objects, tables) = world.tables_mut();
    let example = objects.add("");
    let mut components = Vec::new();
    for (name, table) in tables {
        table.add(example);
        let fields = table.fields().iter();
        let fields = fields.map(|field| info(field, table.read(example, field.name, objects)));
        components.push(ComponentInfo {
            name: name.to_owned(),
            doc: table.doc().to_owned(),
            fields: fields.collect(),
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
        Kind::Name => FieldKind::Name,
        Kind::Picture => FieldKind::Picture,
        Kind::Sound => FieldKind::Sound,
        Kind::Font => FieldKind::Font,
        Kind::Scene => FieldKind::Scene,
        Kind::Tiles => FieldKind::Tiles,
        Kind::Points => FieldKind::Points,
        Kind::Path => FieldKind::Path,
        Kind::Layers => FieldKind::Layers,
        Kind::Frames => FieldKind::Frames,
        Kind::Object => FieldKind::Object,
        Kind::Choice(names) => FieldKind::Choice(names.iter().map(|&name| name.into()).collect()),
        Kind::Row(table) => FieldKind::Row(table.to_owned()),
        Kind::List(inner) => FieldKind::List(Box::new(self::kind(*inner))),
        Kind::Hidden => FieldKind::Hidden,
    }
}

/// The tables of data of a game. They are described as components are, with the values that
/// a new row has.
pub fn describe_tables<W: Project>() -> Vec<ComponentInfo> {
    let world = W::new(0, &Scene::default());
    let describe = |(name, rows): (&str, &dyn AnyRows)| {
        let fields = rows.fields().iter();
        let fields = fields.map(|field| info(field, rows.default_of(field.name)));
        ComponentInfo { name: name.into(), doc: rows.doc().into(), fields: fields.collect() }
    };
    world.rows().into_iter().map(describe).collect()
}

fn info(field: &Field, default: Option<String>) -> FieldInfo {
    FieldInfo {
        name: field.name.to_owned(),
        doc: field.doc.to_owned(),
        kind: kind(field.kind),
        range: field.range.map(|ends| ends.map(number)),
        default: default.unwrap_or_default(),
    }
}

pub fn wish(wish: &Wish) -> WishInfo {
    match wish {
        Wish::NewKey(action) => WishInfo::NewKey(action.clone()),
        Wish::FirstKeys => WishInfo::FirstKeys,
        Wish::Quit => WishInfo::Quit,
    }
}

fn rumble(blocks: &Blocks) -> Vec<[f32; 2]> {
    let last = blocks.keys.players().last().copied().unwrap_or(1);
    let part = |part: Fx| number(part.saturating_mul(blocks.settings.rumble));
    (0..=last).map(|player| blocks.keys.rumbling(player).map(part)).collect()
}

pub fn settings(blocks: &Blocks) -> SettingsInfo {
    let settings = blocks.settings;
    let cap = |cap: i32| cap.clamp(0, Settings::MOST_FPS) as u32;
    SettingsInfo {
        full_screen: settings.full_screen,
        resolution: settings.resolution.max(0),
        vsync: settings.vsync,
        fps_cap: cap(settings.fps_cap),
        mouse_speed: number(settings.mouse_speed).max(0.0),
        pointer: match blocks.keys.pointer() {
            Pointer::Arrow => PointerInfo::Arrow,
            Pointer::Crosshair => PointerInfo::Crosshair,
            Pointer::Hidden => PointerInfo::Hidden,
        },
        is_writing: blocks.keys.is_writing(),
        places: blocks.keys.places().cast_unsigned(),
        sent_away: blocks.keys.sent_away().to_vec(),
        rumble: rumble(blocks),
        brightness: number(settings.brightness),
        whole_pixels: settings.whole_pixels,
        low_latency: settings.low_latency,
        background_fps_cap: cap(settings.background_fps_cap),
    }
}

/// Turns the picture of a world into plain numbers for drawing. Near the middle of the world,
/// all places stay as they are.
pub fn picture(picture: &Picture) -> Scenery {
    /// So far away, an `f32` still has steps of less than a thousandth.
    const CLOSE: i32 = 2048;
    let near = |at: Fx| at.floor() / CLOSE * CLOSE;
    picture_from(picture, [near(picture.center.x), near(picture.center.y)])
}

/// The same with a [`Scenery::origin`] that somebody else chose.
pub fn picture_from(picture: &Picture, origin: [i32; 2]) -> Scenery {
    let from = Origin::new(origin);
    // Items that share their corners in the picture share them here too, whether the corners
    // belong to a shape or to a swarm of particles. The key is the data pointer of the Arc that
    // holds them: every one of those Arcs is owned by the items of the picture and alive for
    // this whole call, so no two of them can have the same address, and none is dropped while
    // the map lives. Empty corner lists all share one dangling address, which is fine, because
    // they all convert to the same empty list. Were the corners ever built lazily instead of
    // owned by the items, this would have to be keyed by content.
    let mut shared: BTreeMap<*const Vec2, Arc<[[f32; 2]]>> = BTreeMap::new();
    let items = picture.items.iter().map(|item| {
        let mut center = item.center;
        let look = match &item.look {
            Look::Shape { form, corners, corner, border, border_color } => DrawnLook::Shape {
                round: matches!(form, Form::Round | Form::Capsule),
                corners: shared
                    .entry(corners.as_ptr())
                    .or_insert_with(|| corners.iter().map(|at| point(*at)).collect())
                    .clone(),
                corner: number(*corner),
                border: number(*border),
                border_color: border_color.0,
            },
            Look::Sprite(sprite) => DrawnLook::Sprite(frame(sprite)),
            Look::Tiles(map) => {
                let start = map.start_near(from.0);
                center = start.1;
                DrawnLook::Tiles(MapInfo { start: start.0, ..painted(map) })
            }
            Look::TileRow(height) => DrawnLook::TileRow(*height),
            Look::Text(writing) => DrawnLook::Text(words(writing)),
            Look::Particles(swarm) => DrawnLook::Particles(from.swarm(swarm, &mut shared)),
            Look::Ribbon(ribbon) => DrawnLook::Ribbon {
                bends: ribbon.bends.iter().map(|bend| from.bend(bend)).collect(),
                end_color: ribbon.end_color.0,
                is_trail: ribbon.is_trail,
            },
        };
        Drawn {
            object: item.object.to_bits(),
            center: from.point(center),
            angle: radians(item.angle),
            half: point(item.half),
            color: item.color.0,
            glow: number(item.glow),
            look,
            area: item.area.as_ref().map(|area| from.edges(area)),
            repeat: point(item.repeat),
            stays: item.stays,
        }
    });
    Scenery {
        part: Origin::default().edges(&picture.part),
        is_clear: picture.is_clear,
        player: picture.player,
        origin,
        center: from.point(picture.center),
        height: number(picture.height),
        background: picture.background.0,
        bloom: number(picture.bloom),
        hard_edges: picture.hard_edges,
        items: items.collect(),
        marks: picture.marks.iter().map(|mark| from.mark(mark)).collect(),
    }
}

/// Where the places in a picture are seen from.
#[derive(Clone, Copy, Default)]
struct Origin(Vec2);

impl Origin {
    fn new(origin: [i32; 2]) -> Origin {
        Origin(Vec2::new(Fx::int(origin[0]), Fx::int(origin[1])))
    }

    /// The rest is small, so that hardly anything is lost.
    fn point(self, at: Vec2) -> [f32; 2] {
        point(Vec2::new(at.x.saturating_sub(self.0.x), at.y.saturating_sub(self.0.y)))
    }

    /// Left, bottom, right and top.
    fn edges(self, area: &Area) -> [f32; 4] {
        let ([left, bottom], [right, top]) = (self.point(area.from), self.point(area.to));
        [left, bottom, right, top]
    }

    fn bend(self, bend: &Bend) -> BendInfo {
        let Bend { number: count, at, half, part, starts } = *bend;
        let (at, half, part) = (self.point(at), number(half), number(part));
        BendInfo { number: count, at, half, part, starts }
    }

    fn swarm(
        self,
        swarm: &lindworm_world::Swarm,
        shared: &mut BTreeMap<*const Vec2, Arc<[[f32; 2]]>>,
    ) -> Swarm {
        let dots = swarm.dots.iter().map(|dot| Dot {
            number: dot.number,
            center: self.point(dot.center),
            angle: radians(dot.angle),
            half: point(dot.half),
            color: dot.color.0,
            part: number(dot.part),
        });
        Swarm {
            frame: swarm.frame.as_ref().map(frame),
            round: matches!(swarm.form, Form::Round | Form::Capsule),
            corners: shared
                .entry(swarm.corners.as_ptr())
                .or_insert_with(|| swarm.corners.iter().map(|at| point(*at)).collect())
                .clone(),
            soft: number(swarm.soft),
            dots: dots.collect(),
        }
    }

    fn mark(self, mark: &lindworm_world::Mark) -> Mark {
        use lindworm_world::MarkForm as Form;

        let form = match &mark.form {
            Form::Line { from, to } => {
                MarkForm::Line { from: self.point(*from), to: self.point(*to) }
            }
            Form::Rect { center, size } => {
                let half = point(*size).map(|side| side / 2.0);
                MarkForm::Rect { center: self.point(*center), half }
            }
            Form::Circle { center, radius } => {
                MarkForm::Circle { center: self.point(*center), radius: number(*radius) }
            }
            Form::Text { center, text } => {
                MarkForm::Text { center: self.point(*center), text: text.clone() }
            }
        };
        Mark { color: mark.color.0, form }
    }
}

/// The particles of an object, for a scenery with this [`Scenery::origin`].
pub fn swarm(swarm: &lindworm_world::Swarm, origin: [i32; 2]) -> Swarm {
    Origin::new(origin).swarm(swarm, &mut BTreeMap::new())
}

fn words(writing: &Writing) -> Words {
    let across = match writing.align {
        Align::Left => -1.0,
        Align::Center => 0.0,
        Align::Right => 1.0,
    };
    let up = match writing.vertical {
        Vertical::Top => 1.0,
        Vertical::Middle => 0.0,
        Vertical::Bottom => -1.0,
    };
    Words {
        text: writing.text.clone(),
        font: writing.font.clone(),
        anchor: [across, up],
        outline: number(writing.outline),
        outline_color: writing.outline_color.0,
        shadow: point(writing.shadow),
        shadow_color: writing.shadow_color.0,
        shown: writing.shown,
        pictures: writing.pictures.iter().map(frame).collect(),
        shrinks: writing.shrinks,
        keys: Vec::new(),
        area: None,
    }
}

fn painted(map: &Painted) -> MapInfo {
    let swap = |&Swap { first, last, by }: &Swap| SwapInfo { first, last, by };
    MapInfo {
        frame: frame(&map.frame),
        cells: map.cells.clone(),
        gone: None,
        important: map.important.clone(),
        map_colors: map.map_colors.iter().map(|(number, color)| (*number, color.0)).collect(),
        swaps: map.swaps.iter().map(swap).collect(),
        grid: map.grid,
        ground: map.ground.map(|it| [it.left, it.bottom, it.width, it.height]),
        by_row: map.by_row,
        start: [0; 2],
    }
}

fn frame(frame: &Frame) -> FrameInfo {
    FrameInfo {
        picture: frame.picture.clone(),
        columns: frame.columns,
        rows: frame.rows,
        number: frame.number,
        flip: frame.flip,
        smooth: frame.smooth,
        sharp_when_small: frame.sharp_when_small,
        edge: frame.edge,
        edge_size: number(frame.edge_size),
    }
}

/// Turns what there is to hear into plain numbers for a loudspeaker.
pub fn soundscape(sounds: &lindworm_world::Soundscape) -> Soundscape {
    let going = sounds.going.iter().map(|going| Going {
        object: going.object.map(EntityId::to_bits),
        age: going.age,
        heard: heard(&going.heard),
    });
    let effects = sounds.effects.iter().map(|(group, effects)| (group.clone(), heard_as(effects)));
    Soundscape {
        played: sounds.played.iter().map(heard).collect(),
        going: going.collect(),
        effects: effects.collect(),
    }
}

fn heard_as(effects: &lindworm_world::Effects) -> Effects {
    let lindworm_world::Effects { dull, hall, hall_size, echo, echo_after } = *effects;
    Effects {
        dull: number(dull),
        hall: number(hall),
        hall_size: number(hall_size),
        echo: number(echo),
        echo_after: number(echo_after),
    }
}

/// A sound gets quieter with its distance, and is silent where its reach ends. There
/// it is also all the way on one side.
fn heard(sound: &lindworm_world::Heard) -> Heard {
    let (nearness, pan) = match sound.place {
        None => (1.0, 0.0),
        Some((place, reach)) => {
            let [x, y] = point(place).map(|way| way / number(reach));
            ((1.0 - x.hypot(y)).max(0.0), x.clamp(-1.0, 1.0))
        }
    };
    Heard {
        file: sound.file.clone(),
        group: sound.group.clone(),
        volume: number(sound.volume) * nearness,
        pan,
        pitch: number(sound.pitch),
    }
}

/// A value of the rules as a float, for drawing. Rules never see a float.
pub fn number(value: Fx) -> f32 {
    value.raw() as f32 / 65_536.0
}

pub fn point(value: Vec2) -> [f32; 2] {
    [number(value.x), number(value.y)]
}

/// The same with enough digits for the whole world.
pub fn exact_point(value: Vec2) -> [f64; 2] {
    [value.x, value.y].map(|part| part.raw() as f64 / 65_536.0)
}

/// Counterclockwise.
pub fn radians(angle: Angle) -> f32 {
    f32::from(angle.raw()) / 65_536.0 * std::f32::consts::TAU
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Game, Scene, Shape};

    use super::*;

    lindworm_world::project! {
        components {}
        systems {}
    }

    #[test]
    fn what_a_picture_shares_is_shared_by_its_scenery() {
        let mut world = World::new(0, &Scene::default());
        for _ in 0..2 {
            let id = world.objects.add("Slope");
            world.place.set(id, lindworm_world::Place::default());
            world.shape.set(id, Shape { form: Form::Ramp, ..Shape::default() });
            world.sprite.set(
                id,
                lindworm_world::Sprite {
                    picture: "a.png".into(),
                    ..lindworm_world::Sprite::default()
                },
            );
        }
        let scenery = picture(&world.pictures_in(0).remove(0));
        let (mut names, mut corners) = (Vec::new(), Vec::new());
        for item in &scenery.items {
            match &item.look {
                DrawnLook::Sprite(frame) => names.push(&frame.picture),
                DrawnLook::Shape { corners: own, .. } => corners.push(own),
                _ => {}
            }
        }
        assert!(Arc::ptr_eq(names[0], names[1]));
        assert!(Arc::ptr_eq(corners[0], corners[1]));
    }
}
