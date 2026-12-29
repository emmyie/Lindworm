use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::{Color, Objects, Path, Points};

/// Describes one field of a component to the editor.
#[derive(Clone, PartialEq, Debug)]
pub struct Field {
    pub name: &'static str,
    pub doc: &'static str,
    pub kind: Kind,
    /// The ends of a slider. Rules may still leave the range.
    pub range: Option<[Fx; 2]>,
}

/// What kind of value a field holds. It decides how the editor shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Number,
    /// A number without a fraction.
    Whole,
    Switch,
    Vector,
    /// In degrees.
    Angle,
    Color,
    /// Words that the player sees, and that can be translated.
    Text,
    /// A text for the rules, which nobody sees.
    Name,
    /// The name of a file in the folder `pictures`.
    Picture,
    /// The name of a file in the folder `sounds`.
    Sound,
    /// The name of a file in the folder `fonts`, or of a font that every game has.
    Font,
    /// The name of an animation that the picture of the object has.
    Frames,
    /// The name of a scene, or empty.
    Scene,
    /// The tiles of a map.
    Tiles,
    /// The outline of a free form.
    Points,
    /// Points that something goes through.
    Path,
    /// Names of layers with commas between them.
    Layers,
    /// Another object, or none.
    Object,
    /// One of these.
    Choice(&'static [&'static str]),
    /// The name of a row in this table, or empty.
    Row(&'static str),
    /// Several of these, with commas between them.
    List(&'static Kind),
    /// Only for rules. It can be read, but not written.
    Hidden,
}

impl Kind {
    /// What the kind of a text is with `#[name]`.
    #[doc(hidden)]
    pub const fn as_name(self) -> Kind {
        match self {
            Kind::Text => Kind::Name,
            Kind::List(Kind::Text) => Kind::List(&Kind::Name),
            other => other,
        }
    }
}

/// A type that a component can use for its fields.
///
/// The text form is what scenes store. `objects` is needed by fields that point
/// to an object.
pub trait FieldValue: Sized {
    const KIND: Kind;

    fn to_text(&self, objects: &Objects) -> String;

    /// The reverse of [`FieldValue::to_text`], or nothing if the text makes no
    /// sense.
    fn from_text(text: &str, objects: &Objects) -> Option<Self>;
}

pub fn unknown_field(field: &str) -> String {
    format!("there is no field called `{field}`")
}

pub fn write_field<T: FieldValue>(
    field: &mut T,
    text: &str,
    objects: &Objects,
) -> Result<(), String> {
    let expected = match T::KIND {
        Kind::List(_) => "a list with commas between its values",
        Kind::Row(_) => "the name of a row",
        Kind::Number => "a number from -2147483648 to 2147483647",
        Kind::Whole => "a whole number that fits",
        Kind::Switch => "`true` or `false`",
        Kind::Vector => "two numbers from -2147483648 to 2147483647",
        Kind::Angle => "an angle in degrees",
        Kind::Color => "a color such as `ffdf9a`",
        Kind::Text | Kind::Name => "a text",
        Kind::Picture => "the name of a picture",
        Kind::Sound => "the name of a sound",
        Kind::Font => "the name of a font",
        Kind::Frames => "the name of an animation",
        Kind::Scene => "the name of a scene",
        // All of them would be a long message.
        Kind::Tiles => {
            let tiles = T::from_text(text, objects);
            *field = tiles.ok_or("a row starts with its first cell, and then come its tiles")?;
            return Ok(());
        }
        Kind::Points => {
            let points = T::from_text(text, objects);
            *field = points.ok_or_else(|| {
                let reason = Points::parse(text).err().unwrap_or_default();
                format!("these points make no form: {reason}")
            })?;
            return Ok(());
        }
        Kind::Path => {
            let path = T::from_text(text, objects);
            *field = path.ok_or_else(|| Path::parse(text).err().unwrap_or_default())?;
            return Ok(());
        }
        Kind::Layers => "names with commas between them",
        Kind::Object => "an object in this scene",
        Kind::Choice(_) => "one of its choices",
        Kind::Hidden => "nothing",
    };
    *field = T::from_text(text, objects).ok_or_else(|| format!("`{text}` is not {expected}"))?;
    Ok(())
}

/// Leaves out the digits at the end that make no difference, so that 0.2 is not
/// written as 0.20001.
pub(crate) fn short<T: PartialEq + ToString>(
    value: &T,
    parse: impl Fn(&str) -> Option<T>,
) -> String {
    let mut text = value.to_string();
    let is_same = |text: &str| parse(text.trim_end_matches('.')).as_ref() == Some(value);
    // There are only ASCII letters in it.
    while is_same(&text[..text.len() - 1]) {
        text.pop();
    }
    text
}

impl FieldValue for Fx {
    const KIND: Kind = Kind::Number;

    fn to_text(&self, _: &Objects) -> String {
        short(self, Fx::parse)
    }

    fn from_text(text: &str, _: &Objects) -> Option<Fx> {
        Fx::parse(text)
    }
}

impl FieldValue for Vec2 {
    const KIND: Kind = Kind::Vector;

    fn to_text(&self, objects: &Objects) -> String {
        format!("{} {}", self.x.to_text(objects), self.y.to_text(objects))
    }

    fn from_text(text: &str, _: &Objects) -> Option<Vec2> {
        let (x, y) = text.split_once(' ')?;
        Some(Vec2::new(Fx::parse(x)?, Fx::parse(y)?))
    }
}

impl FieldValue for Angle {
    const KIND: Kind = Kind::Angle;

    fn to_text(&self, _: &Objects) -> String {
        short(self, Angle::parse)
    }

    fn from_text(text: &str, _: &Objects) -> Option<Angle> {
        Angle::parse(text)
    }
}

impl FieldValue for bool {
    const KIND: Kind = Kind::Switch;

    fn to_text(&self, _: &Objects) -> String {
        self.to_string()
    }

    fn from_text(text: &str, _: &Objects) -> Option<bool> {
        text.parse().ok()
    }
}

impl FieldValue for Color {
    const KIND: Kind = Kind::Color;

    fn to_text(&self, _: &Objects) -> String {
        self.to_string()
    }

    fn from_text(text: &str, _: &Objects) -> Option<Color> {
        Color::parse(text)
    }
}

impl FieldValue for String {
    const KIND: Kind = Kind::Text;

    fn to_text(&self, _: &Objects) -> String {
        self.clone()
    }

    fn from_text(text: &str, _: &Objects) -> Option<String> {
        Some(text.to_owned())
    }
}

impl FieldValue for Option<EntityId> {
    const KIND: Kind = Kind::Object;

    /// The object's id in the scene, or nothing. An object that the rules added
    /// has no such id, so its name is given in quotes.
    fn to_text(&self, objects: &Objects) -> String {
        let Some(object) = self.and_then(|id| objects.get(id)) else { return String::new() };
        match object.scene_id {
            Some(id) => format!("{id:08x}"),
            None => format!("\"{}\"", object.name),
        }
    }

    fn from_text(text: &str, objects: &Objects) -> Option<Option<EntityId>> {
        if text.is_empty() {
            return Some(None);
        }
        // As `to_text` writes it: the id in the scene as hex, or the name of an object that
        // the rules added, in quotes. Only objects without an id in the scene are written
        // as a name, so only those are counted, away ones included as `to_text` sees them;
        // and only when exactly one has the name, because the text cannot say which one it
        // means and reading it back must not silently point at another one.
        if let Some(name) = text.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
            let mut found = objects
                .iter_all()
                .filter(|(_, object)| object.scene_id.is_none() && object.name == name);
            return match (found.next(), found.next()) {
                (Some((id, _)), None) => Some(Some(id)),
                _ => None,
            };
        }
        let id = u32::from_str_radix(text, 16).ok()?;
        objects.known(id).map(Some)
    }
}

macro_rules! whole_numbers {
    ($($type:ty),+) => {
        $(impl FieldValue for $type {
            const KIND: Kind = Kind::Whole;

            fn to_text(&self, _: &Objects) -> String {
                self.to_string()
            }

            fn from_text(text: &str, _: &Objects) -> Option<$type> {
                text.parse().ok()
            }
        })+
    };
}

whole_numbers!(u8, i8, u16, i16, u32, i32, u64, i64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_as_short_as_someone_would_write_them() {
        let objects = Objects::new();
        for text in
            ["0", "0.2", "0.35", "-1.05", "10", "120.7", "32767.5", "0.00001", "2000000000.3"]
        {
            let number = Fx::from_text(text, &objects).unwrap();
            assert_eq!(number.to_text(&objects), text);
        }
        for text in ["0", "20", "90.5", "-45"] {
            let angle = Angle::from_text(text, &objects).unwrap();
            assert_eq!(angle.to_text(&objects), text);
        }
    }

    #[test]
    fn no_number_is_lost_as_text() {
        let objects = Objects::new();
        for raw in (-70_000..70_000).chain([Fx::MIN.raw(), Fx::MAX.raw()]) {
            let number = Fx::from_raw(raw);
            assert_eq!(Fx::from_text(&number.to_text(&objects), &objects), Some(number));
        }
        for raw in 0..=u16::MAX {
            let angle = Angle::from_raw(raw);
            assert_eq!(Angle::from_text(&angle.to_text(&objects), &objects), Some(angle));
        }
    }

    /// An object that the rules added has no id in the scene, so its name is written in
    /// quotes, and read back the same way.
    #[test]
    fn an_object_without_an_id_in_the_scene_is_its_name_in_quotes() {
        let mut objects = Objects::new();
        let id = objects.add("hero");
        let some = Some(id);
        let text = some.to_text(&objects);
        assert_eq!(text, "\"hero\"");
        assert_eq!(Option::<EntityId>::from_text(&text, &objects), Some(some));
        assert_eq!(Option::<EntityId>::from_text("", &objects), Some(None));
        assert_eq!(Option::<EntityId>::from_text("\"nobody\"", &objects), None);
        // An object of a scene is written as its id, not as a name, so a scene object of
        // the same name is not counted.
        let of_scene = objects.add("hero");
        objects.get_mut(of_scene).unwrap().scene_id = Some(7);
        assert_eq!(Option::<EntityId>::from_text("\"hero\"", &objects), Some(some));
        // An away object is seen, as `to_text` sees it.
        objects.set_away(id, true);
        assert_eq!(some.to_text(&objects), "\"hero\"");
        assert_eq!(Option::<EntityId>::from_text("\"hero\"", &objects), Some(some));
        objects.set_away(id, false);
        // Two objects without an id in the scene of one name: the text cannot say which
        // one it means, so it is refused rather than silently pointing at another one.
        objects.add("hero");
        assert_eq!(Option::<EntityId>::from_text("\"hero\"", &objects), None);
    }
}
