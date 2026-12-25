use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, Vec2};

use super::split::{At, area_inside, crossing, split, without_flat};
use crate::{FieldValue, Kind, Objects};

/// The points that a free form goes around, seen from the place of its object. Together
/// they are one outline that does not cross itself.
///
/// ```
/// use lindworm_world::{Points, vec2};
///
/// let roof = Points::new([vec2!(-2, 0), vec2!(2, 0), vec2!(0, 1.5)]);
/// assert_eq!(roof.iter().count(), 3);
/// ```
///
/// Copies share the points, so that a snapshot of a large form costs almost nothing.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Points(Arc<Known>);

#[derive(PartialEq, Eq, Default, Debug)]
struct Known {
    /// The way they were given.
    points: Vec<Vec2>,
    /// Counterclockwise, and without points in the middle of a straight line.
    corners: Vec<Vec2>,
    /// What is inside, in parts without dents. The numbers are places in `corners`.
    parts: Vec<Vec<u8>>,
    /// How far the corners are from the object at most, to the sides and up or down.
    furthest: Vec2,
}

impl Points {
    /// The most points that a form can have.
    pub const MOST: u32 = 64;
    /// How far from its object a point can be.
    pub const FURTHEST: Fx = Fx::int(1000);

    /// # Panics
    ///
    /// If these points do not make a form, for one of the reasons of
    /// [`Points::try_new`].
    #[track_caller]
    pub fn new(points: impl IntoIterator<Item = Vec2>) -> Points {
        match Points::try_new(points) {
            Ok(points) => points,
            Err(reason) => panic!("these points make no form: {reason}"),
        }
    }

    /// Goes around these points, in one direction or the other. The last one is connected
    /// with the first. No points at all are fine as well.
    ///
    /// # Errors
    ///
    /// If there are too few or too many of them, if one is too far away, or if two of the
    /// lines between them cross or touch.
    pub fn try_new(points: impl IntoIterator<Item = Vec2>) -> Result<Points, String> {
        let mut points: Vec<Vec2> = points.into_iter().collect();
        points.dedup();
        // Some write the first one again at the end.
        while points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.is_empty() {
            return Ok(Points::default());
        }
        let count = points.len() as u32;
        if count < 3 {
            return Err(format!("it needs at least 3 points, and has {count}"));
        }
        if count > Points::MOST {
            return Err(format!("it can have {} points, and has {count}", Points::MOST));
        }
        let is_far = |value: Fx| value > Points::FURTHEST || value < -Points::FURTHEST;
        if let Some((_, place)) =
            points.iter().zip(1..).find(|(at, _)| is_far(at.x) || is_far(at.y))
        {
            return Err(format!("point {place} is more than {} away", Points::FURTHEST.floor()));
        }
        let mut exact: Vec<At> =
            points.iter().map(|at| [i64::from(at.x.raw()), i64::from(at.y.raw())]).collect();
        if let Some(lines) = crossing(&exact) {
            let [first, second] = lines.map(|start| start as u32 + 1);
            let [first_end, second_end] = [first, second].map(|start| start % count + 1);
            return Err(format!(
                "the line from point {first} to {first_end} crosses or touches the one from \
                 {second} to {second_end}"
            ));
        }
        if area_inside(&exact) < 0 {
            exact.reverse();
        }
        let exact = without_flat(&exact);
        let corners = exact.iter().map(|at| at.map(|part| Fx::from_raw(part as i32)));
        let corners: Vec<Vec2> = corners.map(|[x, y]| Vec2::new(x, y)).collect();
        let furthest = corners
            .iter()
            .fold(Vec2::ZERO, |most, at| Vec2::new(most.x.max(at.x.abs()), most.y.max(at.y.abs())));
        Ok(Points(Arc::new(Known { points, corners, parts: split(&exact), furthest })))
    }

    pub fn is_empty(&self) -> bool {
        self.0.points.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = Vec2> {
        self.0.points.iter().copied()
    }

    /// Two corners of an upright box around all points, the lower left one first.
    pub fn bounds(&self) -> Option<[Vec2; 2]> {
        let around = |[low, high]: [Vec2; 2], at: Vec2| {
            [
                Vec2::new(low.x.min(at.x), low.y.min(at.y)),
                Vec2::new(high.x.max(at.x), high.y.max(at.y)),
            ]
        };
        let first = self.iter().next()?;
        Some(self.iter().fold([first; 2], around))
    }

    /// The corners counterclockwise.
    pub(crate) fn corners(&self) -> &[Vec2] {
        &self.0.corners
    }

    /// No corner is further away from the object than this, along x and along y.
    pub(crate) fn furthest(&self) -> Vec2 {
        self.0.furthest
    }

    /// The parts without dents. The numbers are places in the list of all corners,
    /// counterclockwise.
    pub fn parts(&self) -> &[Vec<u8>] {
        &self.0.parts
    }

    /// Such as `0 0, 4 0, 4 2.5`.
    fn write(&self, objects: &Objects) -> String {
        let points: Vec<String> = self.iter().map(|point| point.to_text(objects)).collect();
        points.join(", ")
    }

    /// Reads what [`Points::to_text`](FieldValue::to_text) wrote, or tells why it makes no
    /// form.
    pub fn parse(text: &str) -> Result<Points, String> {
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
        Points::try_new(points)
    }
}

impl StateHash for Points {
    fn hash_into(&self, hasher: &mut StateHasher) {
        // Everything else follows from the points.
        self.0.points.hash_into(hasher);
    }
}

impl FieldValue for Points {
    const KIND: Kind = Kind::Points;

    fn to_text(&self, objects: &Objects) -> String {
        self.write(objects)
    }

    fn from_text(text: &str, _: &Objects) -> Option<Points> {
        Points::parse(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use lindworm_sim::vec2;

    use super::*;

    #[test]
    fn points_are_written_as_someone_would_write_them() {
        let text = "0 0, 4 0, 4 2.5, 1 1";
        let points = Points::parse(text).unwrap();
        assert_eq!(points.write(&Objects::new()), text);
        assert_eq!(points.bounds(), Some([vec2!(0, 0), vec2!(4, 2.5)]));
        assert_eq!(Points::parse(" 0 0,4 0 ,  4 2.5,1 1,0 0"), Ok(points), "closed by hand");
        assert_eq!(Points::parse(""), Ok(Points::default()));
    }

    #[test]
    fn a_reason_names_the_points() {
        let reason = |text: &str| Points::parse(text).unwrap_err();
        assert!(reason("0 0, 1").contains("point 2 is `1`"));
        assert!(reason("0 0, 1 1 1, 2 2").contains("point 2 is `1 1 1`"));
        assert!(reason("0 0, 1 1").contains("at least 3 points, and has 2"));
        assert!(reason("0 0, 1001 0, 0 1").contains("point 2 is more than 1000 away"));
        let crossing = reason("0 0, 2 2, 2 0, 0 2");
        assert!(crossing.contains("from point 1 to 2") && crossing.contains("from 3 to 4"));
        let many: Vec<String> = (0..65).map(|x| format!("{x} {}", x * x % 97)).collect();
        assert!(reason(&many.join(", ")).contains("can have 64 points, and has 65"));
    }

    #[test]
    fn it_does_not_matter_which_way_the_points_go() {
        let one = Points::parse("0 0, 4 0, 4 1, 1 1, 1 4, 0 4").unwrap();
        let mut other: Vec<Vec2> = one.iter().collect();
        other.reverse();
        let other = Points::new(other);
        assert_eq!((one.parts().len(), other.parts().len()), (2, 2));
        assert_eq!(other.iter().next(), Some(vec2!(0, 4)), "they stay as they were given");
    }
}
