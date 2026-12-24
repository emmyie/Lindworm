use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::{Color, Objects};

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
    Text,
    /// The name of a file in the folder `pictures`.
    Picture,
    /// The name of an animation that the picture of the object has.
    Frames,
    /// The name of a scene, or empty.
    Scene,
    /// Another object, or none.
    Object,
    /// One of these.
    Choice(&'static [&'static str]),
    /// Only for rules. It can be read, but not written.
    Hidden,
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
        Kind::Number => "a number from -32768 to 32767",
        Kind::Whole => "a whole number that fits",
        Kind::Switch => "`true` or `false`",
        Kind::Vector => "two numbers",
        Kind::Angle => "an angle in degrees",
        Kind::Color => "a color such as `ffdf9a`",
        Kind::Text => "a text",
        Kind::Picture => "the name of a picture",
        Kind::Frames => "the name of an animation",
        Kind::Scene => "the name of a scene",
        Kind::Object => "an object in this scene",
        Kind::Choice(_) => "one of its choices",
        Kind::Hidden => "nothing",
    };
    *field = T::from_text(text, objects).ok_or_else(|| format!("`{text}` is not {expected}"))?;
    Ok(())
}

/// Leaves out zeros at the end, which nobody would write.
pub(crate) fn short(number: &str) -> &str {
    match number.split_once('.') {
        Some(_) => number.trim_end_matches('0').trim_end_matches('.'),
        None => number,
    }
}

impl FieldValue for Fx {
    const KIND: Kind = Kind::Number;

    fn to_text(&self, _: &Objects) -> String {
        short(&self.to_string()).to_owned()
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
        short(&self.to_string()).to_owned()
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
