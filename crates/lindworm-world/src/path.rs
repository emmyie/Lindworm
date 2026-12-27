use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2};

use crate::{FieldValue, Kind, Objects};

/// Points that something goes through one after the other, seen from the place of its object.
/// Unlike [`Points`](crate::Points), they go around nothing, and may cross themselves.
///
/// ```
/// use lindworm_world::{Path, vec2};
///
/// let steps = Path::new([vec2!(0, 0), vec2!(2, 0), vec2!(2, 1.5)]);
/// assert_eq!(steps.iter().count(), 3);
/// ```
///
/// Copies share the points, so that a snapshot of a long one costs almost nothing.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Path(Arc<[Vec2]>);

impl Path {
    pub fn new(points: impl IntoIterator<Item = Vec2>) -> Path {
        Path(points.into_iter().collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = Vec2> {
        self.0.iter().copied()
    }

    /// How many points it has.
    pub fn len(&self) -> u32 {
        self.0.len() as u32
    }

    /// The point with this number, from 0 on.
    #[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
    pub fn get(&self, number: u32) -> Option<Vec2> {
        self.0.get(number as usize).copied()
    }

    /// Reads what [`Path::to_text`](FieldValue::to_text) wrote.
    ///
    /// # Errors
    ///
    /// If one of the points is not two numbers.
    pub fn parse(text: &str) -> Result<Path, String> {
        read_points(text).map(Path::new)
    }
}

/// Reads points such as `0 0, 4 0, 4 2.5`, or tells which one is wrong.
pub(crate) fn read_points(text: &str) -> Result<Vec<Vec2>, String> {
    let mut points = Vec::new();
    for (point, place) in text.split(',').zip(1..) {
        let mut numbers = point.split_whitespace().map(Fx::parse);
        match (numbers.next(), numbers.next(), numbers.next()) {
            (Some(Some(x)), Some(Some(y)), None) => points.push(Vec2::new(x, y)),
            (None, ..) if text.trim().is_empty() => {}
            _ => {
                return Err(format!(
                    "point {place} is `{}`, and not two numbers such as `1.5 -2`",
                    point.trim()
                ));
            }
        }
    }
    Ok(points)
}

pub(crate) fn write_points(points: impl Iterator<Item = Vec2>, objects: &Objects) -> String {
    let points: Vec<String> = points.map(|point| point.to_text(objects)).collect();
    points.join(", ")
}

impl StateHash for Path {
    fn hash_into(&self, hasher: &mut StateHasher) {
        (self.0.len() as u32).hash_into(hasher);
        self.iter().for_each(|point| point.hash_into(hasher));
    }
}

impl FieldValue for Path {
    const KIND: Kind = Kind::Path;

    fn to_text(&self, objects: &Objects) -> String {
        write_points(self.iter(), objects)
    }

    fn from_text(text: &str, _: &Objects) -> Option<Path> {
        Path::parse(text).ok()
    }
}
