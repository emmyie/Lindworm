use lindworm_world::{
    Align, Angle, AnyRows, Area, Bend, Blocks, EntityId, Field, Form, Frame, Fx, Kind, Look,
    Painted, Picture, Pointer, Project, Scene, Settings, Swap, Vec2, Vertical, Wish, Writing,
};

use crate::{
    BendInfo, ComponentInfo, Dot, Drawn, DrawnLook, FieldInfo, FieldKind, FrameInfo, Going, Heard,
    MapInfo, Mark, MarkForm, PointerInfo, Scenery, SettingsInfo, Soundscape, SwapInfo, Swarm,
    TileChunks, WishInfo, Words,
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

/// Turns the picture of a world into plain numbers for drawing.
pub fn picture(picture: &Picture) -> Scenery {
    let items = picture.items.iter().map(|item| Drawn {
        object: item.object.to_bits(),
        center: point(item.center),
        angle: radians(item.angle),
        half: point(item.half),
        color: item.color.0,
        glow: number(item.glow),
        look: match &item.look {
            Look::Shape { form, corners, corner, border, border_color } => DrawnLook::Shape {
                round: matches!(form, Form::Round | Form::Capsule),
                corners: corners.iter().map(|at| point(*at)).collect(),
                corner: number(*corner),
                border: number(*border),
                border_color: border_color.0,
            },
            Look::Sprite(sprite) => DrawnLook::Sprite(frame(sprite)),
            Look::Tiles(map) => DrawnLook::Tiles(painted(map)),
            Look::TileRow(height) => DrawnLook::TileRow(*height),
            Look::Text(writing) => DrawnLook::Text(words(writing)),
            Look::Particles(swarm) => DrawnLook::Particles(self::swarm(swarm)),
            Look::Ribbon(ribbon) => DrawnLook::Ribbon {
                bends: ribbon.bends.iter().map(bend).collect(),
                end_color: ribbon.end_color.0,
                is_trail: ribbon.is_trail,
            },
        },
        area: item.area.as_ref().map(edges),
        repeat: point(item.repeat),
    });
    Scenery {
        part: edges(&picture.part),
        is_clear: picture.is_clear,
        player: picture.player,
        center: point(picture.center),
        height: number(picture.height),
        background: picture.background.0,
        bloom: number(picture.bloom),
        hard_edges: picture.hard_edges,
        items: items.collect(),
        marks: picture.marks.iter().map(mark).collect(),
    }
}

/// Left, bottom, right and top.
fn edges(area: &Area) -> [f32; 4] {
    let ([left, bottom], [right, top]) = (point(area.from), point(area.to));
    [left, bottom, right, top]
}

fn bend(bend: &Bend) -> BendInfo {
    let Bend { number: count, at, half, part, starts } = *bend;
    BendInfo { number: count, at: point(at), half: number(half), part: number(part), starts }
}

pub fn swarm(swarm: &lindworm_world::Swarm) -> Swarm {
    let dots = swarm.dots.iter().map(|dot| Dot {
        number: dot.number,
        center: point(dot.center),
        angle: radians(dot.angle),
        half: point(dot.half),
        color: dot.color.0,
        part: number(dot.part),
    });
    Swarm {
        frame: swarm.frame.as_ref().map(frame),
        round: matches!(swarm.form, Form::Round | Form::Capsule),
        corners: swarm.corners.iter().map(|at| point(*at)).collect(),
        soft: number(swarm.soft),
        dots: dots.collect(),
    }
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
        keys: Vec::new(),
        area: None,
    }
}

fn painted(map: &Painted) -> MapInfo {
    let swap = |&Swap { first, last, by }: &Swap| SwapInfo { first, last, by };
    MapInfo {
        frame: frame(&map.frame),
        chunks: TileChunks::Shared(map.cells.clone()),
        swaps: map.swaps.iter().map(swap).collect(),
        grid: map.grid,
        ground: map.ground.map(|it| [it.left, it.bottom, it.width, it.height]),
        by_row: map.by_row,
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
        edge: frame.edge,
        edge_size: number(frame.edge_size),
    }
}

fn mark(mark: &lindworm_world::Mark) -> Mark {
    use lindworm_world::MarkForm as Form;

    let form = match &mark.form {
        Form::Line { from, to } => MarkForm::Line { from: point(*from), to: point(*to) },
        Form::Rect { center, size } => {
            MarkForm::Rect { center: point(*center), half: point(*size).map(|side| side / 2.0) }
        }
        Form::Circle { center, radius } => {
            MarkForm::Circle { center: point(*center), radius: number(*radius) }
        }
        Form::Text { center, text } => {
            MarkForm::Text { center: point(*center), text: text.clone() }
        }
    };
    Mark { color: mark.color.0, form }
}

/// Turns what there is to hear into plain numbers for a loudspeaker.
pub fn soundscape(sounds: &lindworm_world::Soundscape) -> Soundscape {
    let going = sounds.going.iter().map(|going| Going {
        object: going.object.map(EntityId::to_bits),
        age: going.age,
        heard: heard(&going.heard),
    });
    Soundscape { played: sounds.played.iter().map(heard).collect(), going: going.collect() }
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

/// Counterclockwise.
pub fn radians(angle: Angle) -> f32 {
    f32::from(angle.raw()) / 65_536.0 * std::f32::consts::TAU
}
