//! Finds out whether points go around something, and splits that into parts without
//! dents, which is what the physics can work with.
//!
//! Everything is worked out with whole numbers and without rounding.

#![expect(clippy::disallowed_types, reason = "places in a list of points")]

use alloc::vec::Vec;

/// A point in the smallest steps that a [`Fx`](lindworm_sim::Fx) has.
pub type At = [i64; 2];

/// Twice the area of a triangle. It is above zero if `c` is on the left of the way from
/// `a` to `b`.
fn area(a: At, b: At, c: At) -> i64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Whether a point is on the line between two others, which can also be its ends.
fn is_on(a: At, b: At, point: At) -> bool {
    area(a, b, point) == 0
        && (0..2).all(|axis| (a[axis].min(b[axis])..=a[axis].max(b[axis])).contains(&point[axis]))
}

/// Whether two lines have a point in common.
fn do_meet([a, b]: [At; 2], [c, d]: [At; 2]) -> bool {
    let are_apart = |a, b, c, d| area(a, b, c).signum() * area(a, b, d).signum() < 0;
    are_apart(a, b, c, d) && are_apart(c, d, a, b)
        || is_on(a, b, c)
        || is_on(a, b, d)
        || is_on(c, d, a)
        || is_on(c, d, b)
}

/// The first two lines that cross or touch, by the places of the points where they
/// start. Lines that follow each other may only have the point between them in common.
pub fn crossing(points: &[At]) -> Option<[usize; 2]> {
    let count = points.len();
    let line = |place: usize| [points[place], points[(place + 1) % count]];
    for first in 0..count {
        for second in first + 1..count {
            let ([a, b], [c, d]) = (line(first), line(second));
            let is_wrong = if second == first + 1 {
                is_on(a, b, d) || is_on(c, d, a)
            } else if (second + 1) % count == first {
                is_on(a, b, c) || is_on(c, d, b)
            } else {
                do_meet([a, b], [c, d])
            };
            if is_wrong {
                return Some([first, second]);
            }
        }
    }
    None
}

/// Twice the area inside of the points. Below zero, they go around it clockwise.
pub fn area_inside(points: &[At]) -> i64 {
    // Seen from the first point, so that the numbers stay small.
    points.windows(2).map(|pair| area(points[0], pair[0], pair[1])).sum()
}

/// Leaves out what lies in the middle of a straight line.
pub fn without_flat(points: &[At]) -> Vec<At> {
    let count = points.len();
    let is_corner = |place: &usize| {
        area(points[(place + count - 1) % count], points[*place], points[(place + 1) % count]) != 0
    };
    (0..count).filter(is_corner).map(|place| points[place]).collect()
}

/// The parts without dents of what is inside of these points, each as the places of its
/// corners. The points go around counterclockwise, do not cross, and none of them is
/// flat. So it is with all of the parts.
pub fn split(points: &[At]) -> Vec<Vec<u8>> {
    let mut rest: Vec<usize> = (0..points.len()).collect();
    let mut parts = Vec::new();
    while rest.len() > 3 {
        // Short cuts first, which makes fewer thin parts.
        let ears = (0..rest.len()).filter(|place| is_ear(points, &rest, *place));
        let Some(ear) = ears.min_by_key(|place| cut_length(points, &rest, *place)) else { break };
        let [before, after] = around(&rest, ear);
        join(points, &mut parts, Vec::from([before, rest[ear], after]));
        rest.remove(ear);
    }
    join(points, &mut parts, rest);
    parts.iter().map(|part| part.iter().map(|place| *place as u8).collect()).collect()
}

/// The points before and after one of those that are left.
fn around(rest: &[usize], place: usize) -> [usize; 2] {
    let count = rest.len();
    [rest[(place + count - 1) % count], rest[(place + 1) % count]]
}

fn cut_length(points: &[At], rest: &[usize], place: usize) -> i64 {
    let [before, after] = around(rest, place).map(|place| points[place]);
    let [x, y] = [after[0] - before[0], after[1] - before[1]];
    x * x + y * y
}

/// Whether a corner can be cut off, with nothing else in the way.
fn is_ear(points: &[At], rest: &[usize], place: usize) -> bool {
    let [before, after] = around(rest, place);
    let [a, b, c] = [before, rest[place], after].map(|place| points[place]);
    let is_inside =
        |point: At| area(a, b, point) >= 0 && area(b, c, point) >= 0 && area(c, a, point) >= 0;
    let mut others = rest.iter().filter(|other| ![before, rest[place], after].contains(other));
    area(a, b, c) > 0 && !others.any(|other| is_inside(points[*other]))
}

/// Adds a part, or makes the parts next to it larger, as long as none gets a dent.
fn join(points: &[At], parts: &mut Vec<Vec<usize>>, mut new: Vec<usize>) {
    while let Some((place, joined)) = parts
        .iter()
        .enumerate()
        .find_map(|(place, part)| Some((place, joined(points, part, &new)?)))
    {
        parts.remove(place);
        new = joined;
    }
    parts.push(new);
}

/// Two parts as one, if they have a side in common and it has no dent.
fn joined(points: &[At], one: &[usize], other: &[usize]) -> Option<Vec<usize>> {
    let sides = (0..one.len()).map(|place| [one[place], one[(place + 1) % one.len()]]);
    for [start, end] in sides {
        // The other one goes along the same side the other way.
        let Some(at) = other.iter().position(|corner| *corner == end) else { continue };
        if other[(at + 1) % other.len()] != start {
            continue;
        }
        let from_end = one.iter().position(|corner| *corner == end)?;
        // From the end of the side around the first part, and then around the second.
        let own = (0..one.len()).map(|step| one[(from_end + step) % one.len()]);
        let others = (2..other.len()).map(|step| other[(at + step) % other.len()]);
        let whole: Vec<usize> = own.chain(others).collect();
        return has_no_dent(points, &whole).then_some(whole);
    }
    None
}

fn has_no_dent(points: &[At], part: &[usize]) -> bool {
    (0..part.len()).all(|place| {
        let [before, after] = around(part, place);
        area(points[before], points[part[place]], points[after]) > 0
    })
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Fx, Rng};

    use super::*;

    fn sum_of_parts(points: &[At], parts: &[Vec<u8>]) -> i64 {
        let part = |part: &Vec<u8>| -> Vec<At> {
            part.iter().map(|place| points[usize::from(*place)]).collect()
        };
        parts.iter().map(|corners| area_inside(&part(corners))).sum()
    }

    #[test]
    fn a_form_without_dents_stays_in_one_piece() {
        let hexagon = [[0, 0], [2, 0], [3, 2], [2, 4], [0, 4], [-1, 2]];
        assert_eq!(split(&hexagon).len(), 1);
        assert_eq!(split(&hexagon)[0].len(), 6);
    }

    #[test]
    fn a_dent_splits_a_form() {
        let corner = [[0, 0], [4, 0], [4, 1], [1, 1], [1, 4], [0, 4]];
        let parts = split(&corner);
        assert_eq!(parts.len(), 2);
        assert_eq!(sum_of_parts(&corner, &parts), area_inside(&corner));
    }

    #[test]
    fn lines_that_cross_are_found() {
        assert_eq!(crossing(&[[0, 0], [2, 0], [2, 2], [0, 2]]), None);
        assert_eq!(crossing(&[[0, 0], [2, 2], [2, 0], [0, 2]]), Some([0, 2]));
        assert_eq!(crossing(&[[0, 0], [4, 0], [2, 0], [2, 2]]), Some([0, 1]), "it goes back");
        assert_eq!(crossing(&[[0, 0], [4, 0], [4, 4], [2, 0], [0, 4]]), Some([0, 2]), "a point");
        assert_eq!(crossing(&[[0, 0], [2, 0], [4, 0], [0, 4]]), None, "a flat point");
    }

    /// Points around the middle at any distance never cross, and have many dents.
    fn star(random: &mut Rng, count: i32) -> Vec<At> {
        let mut points: Vec<At> = Vec::new();
        for place in 0..count {
            let far = random.between(Fx::int(1), Fx::int(100));
            let angle = lindworm_sim::Angle::degrees(360 * place / count);
            let point = angle.direction() * far;
            points.push([i64::from(point.x.raw()), i64::from(point.y.raw())]);
        }
        points
    }

    #[test]
    fn the_parts_of_any_form_are_all_of_it_and_have_no_dents() {
        let mut random = Rng::new(7, 0);
        for round in 0..2000 {
            let points = without_flat(&star(&mut random, 4 + round % 61));
            // Leaving out flat points can only leave a form that still is one.
            if points.len() < 3 || crossing(&points).is_some() || area_inside(&points) <= 0 {
                continue;
            }
            let parts = split(&points);
            assert_eq!(sum_of_parts(&points, &parts), area_inside(&points), "{points:?}");
            for part in &parts {
                let part: Vec<usize> = part.iter().map(|place| usize::from(*place)).collect();
                assert!(has_no_dent(&points, &part), "{part:?} of {points:?}");
            }
            // Never more than one for each dent and one more, times two.
            assert!(parts.len() <= points.len(), "{} of {}", parts.len(), points.len());
        }
    }
}
