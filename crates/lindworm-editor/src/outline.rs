//! Turns what was drawn by hand, or what a picture shows, into a few corners.

use lindworm_player::Seen;
use lindworm_world::Points;

use crate::stage::points_text;

pub type At = [f64; 2];

/// A traced picture has no more corners than this, unless somebody asks for it. Few
/// corners are quick to touch, and easy to move by hand.
pub const MOST_TRACED: usize = 24;

/// Whether the lines between these points make a form that the game can use.
pub fn is_form(points: &[At]) -> bool {
    points.len() >= 3 && Points::parse(&points_text(points)).is_ok()
}

/// Goes around the same thing with as few of the points as possible. The new lines are
/// at most `closeness` away from what they leave out. If that leaves more points than
/// wanted, those go that matter least.
pub fn few(points: &[At], closeness: f64, most: usize) -> Option<Vec<At>> {
    // What has no dents never crosses itself, however few points are left.
    few_of(points, closeness, most).or_else(|| few_of(&hull(points), closeness, most))
}

fn few_of(points: &[At], closeness: f64, most: usize) -> Option<Vec<At>> {
    let mut found = simplified(points, closeness);
    // All of it can be smaller than that.
    if found.len() < 3 {
        found = points.to_vec();
    }
    while found.len() >= 3 {
        if found.len() <= most && is_form(&found) {
            return Some(found);
        }
        let place = least_corner(&found);
        found.remove(place);
    }
    None
}

/// The corner without which a form changes least.
fn least_corner(points: &[At]) -> usize {
    let count = points.len();
    let cut_off = |place: usize| {
        let (before, after) = (points[(place + count - 1) % count], points[(place + 1) % count]);
        cross(way(before, points[place]), way(before, after)).abs()
    };
    let least = (0..count).min_by(|a, b| cut_off(*a).total_cmp(&cut_off(*b)));
    least.expect("a form has at least three corners")
}

/// Makes sides exactly level or upright that are so but for one `pixel`, outward. What
/// was traced would stand crooked otherwise.
pub fn straightened(points: &[At], pixel: At) -> Vec<At> {
    let count = points.len();
    let mut found = points.to_vec();
    let is_left_around = area(points) > 0.0;
    let long = |side: &usize| length(way(points[*side], points[(side + 1) % count]));
    let mut sides: Vec<usize> = (0..count).collect();
    // Two sides share a corner. The longer one has the last word.
    sides.sort_by(|a, b| long(a).total_cmp(&long(b)));
    for start in sides {
        let end = (start + 1) % count;
        let side = way(points[start], points[end]);
        for (axis, along) in [(0, side[1]), (1, -side[0])] {
            let off = side[axis].abs();
            if off > pixel[axis] * 1.01 || along.abs() < off * 4.0 {
                continue;
            }
            let (a, b) = (points[start][axis], points[end][axis]);
            let outer = if (along > 0.0) == is_left_around { a.max(b) } else { a.min(b) };
            (found[start][axis], found[end][axis]) = (outer, outer);
        }
    }
    if is_form(&found) { found } else { points.to_vec() }
}

/// Leaves out the points of a closed line that matter least, by the method of Douglas and
/// Peucker.
fn simplified(points: &[At], closeness: f64) -> Vec<At> {
    let furthest = |from: At| {
        let away = |place: &usize| length(way(from, points[*place]));
        (0..points.len()).max_by(|a, b| away(a).total_cmp(&away(b)))
    };
    // Two points that are far from each other are corners for sure.
    let Some(first) = points.first().and_then(|start| furthest(*start)) else { return Vec::new() };
    let Some(second) = furthest(points[first]) else { return Vec::new() };
    let mut around: Vec<At> = points[first..].iter().chain(&points[..=first]).copied().collect();
    let middle = (second + points.len() - first) % points.len();
    let rest = around.split_off(middle);
    around.push(rest[0]);
    let mut kept = open_simplified(&around, closeness);
    kept.pop();
    kept.extend(open_simplified(&rest, closeness));
    kept.pop();
    kept
}

/// The same for a line with two ends, which stay.
pub fn open_simplified(line: &[At], closeness: f64) -> Vec<At> {
    let (Some(first), Some(last)) = (line.first(), line.last()) else { return Vec::new() };
    let away = |at: &At| distance_to_line(*at, *first, *last);
    let inner = 1..line.len().saturating_sub(1);
    let furthest = inner.max_by(|a, b| away(&line[*a]).total_cmp(&away(&line[*b])));
    match furthest.filter(|place| away(&line[*place]) > closeness) {
        Some(place) => {
            let mut kept = open_simplified(&line[..=place], closeness);
            kept.pop();
            kept.extend(open_simplified(&line[place..], closeness));
            kept
        }
        None if line.len() > 1 => vec![*first, *last],
        None => vec![*first],
    }
}

/// The largest part that a line drawn by hand goes around. Its ends hardly ever meet: they
/// cross, and leave tails that nobody meant.
pub fn largest_loop(line: &[At]) -> Vec<At> {
    let mut rest = line.to_vec();
    while let Some((first, second, at)) = first_crossing(&rest) {
        let mut inner = vec![at];
        inner.extend_from_slice(&rest[first + 1..=second]);
        let mut outer = rest[..=first].to_vec();
        outer.push(at);
        outer.extend_from_slice(&rest[second + 1..]);
        rest = if area(&inner).abs() > area(&outer).abs() { inner } else { outer };
    }
    rest
}

/// The first two sides that cross, by the points they start at, and where they do.
fn first_crossing(points: &[At]) -> Option<(usize, usize, At)> {
    let count = points.len();
    let end = |side: usize| points[(side + 1) % count];
    for first in 0..count {
        // Neighbors always share a point.
        let last = if first == 0 { count.saturating_sub(1) } else { count };
        for second in first + 2..last {
            let sides = ([points[first], end(first)], [points[second], end(second)]);
            if let Some(at) = where_they_cross(sides.0, sides.1) {
                return Some((first, second, at));
            }
        }
    }
    None
}

fn where_they_cross([a, b]: [At; 2], [c, d]: [At; 2]) -> Option<At> {
    let (along, other) = (way(a, b), way(c, d));
    let turn = cross(along, other);
    if turn == 0.0 {
        return None;
    }
    let part = cross(way(a, c), other) / turn;
    let other_part = cross(way(a, c), along) / turn;
    let is_on = |part: f64| (0.0..=1.0).contains(&part);
    (is_on(part) && is_on(other_part)).then(|| [a[0] + along[0] * part, a[1] + along[1] * part])
}

/// A line around all points without any dents.
fn hull(points: &[At]) -> Vec<At> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    sorted.dedup();
    let half = |points: &mut dyn Iterator<Item = &At>| {
        let mut line: Vec<At> = Vec::new();
        for at in points {
            while let [.., before, last] = line.as_slice()
                && cross(way(*before, *last), way(*last, *at)) <= 0.0
            {
                line.pop();
            }
            line.push(*at);
        }
        line.pop();
        line
    };
    let mut around = half(&mut sorted.iter());
    around.extend(half(&mut sorted.iter().rev()));
    around
}

/// Goes around the largest thing that a picture shows, along the edges of its pixels.
/// Seen from the upper left corner of the picture, with `y` down.
pub fn trace(seen: &Seen) -> Option<Vec<At>> {
    let mut thing = largest_thing(seen)?;
    fill_diagonals(&mut thing);
    let width = thing.width;
    let first = thing.pixels.iter().position(|is_in| *is_in)?;
    let start = [(first % width) as i32, (first / width) as i32];
    let (mut at, mut ahead) = (start, [1, 0]);
    let mut corners = vec![start];
    loop {
        at = [at[0] + ahead[0], at[1] + ahead[1]];
        if at == start {
            break;
        }
        // The thing is always on the right hand.
        let right = [-ahead[1], ahead[0]];
        let pixel = |side: i32| {
            let [x, y] = [0, 1].map(|axis| at[axis] + (ahead[axis] + side * right[axis] - 1) / 2);
            thing.is_in(x, y)
        };
        let new = match (pixel(-1), pixel(1)) {
            (true, _) => right.map(|part| -part),
            (false, true) => ahead,
            (false, false) => right,
        };
        if new != ahead {
            corners.push(at);
            ahead = new;
        }
    }
    Some(corners.into_iter().map(|at| at.map(|part| part as f64)).collect())
}

/// Only the pixels that hang together with most others.
fn largest_thing(seen: &Seen) -> Option<Seen> {
    let mut left = seen.pixels.clone();
    let mut largest: Vec<usize> = Vec::new();
    for start in 0..left.len() {
        if !std::mem::take(&mut left[start]) {
            continue;
        }
        let mut found = Vec::new();
        let mut open = vec![start];
        while let Some(place) = open.pop() {
            found.push(place);
            let (x, y) = (place % seen.width, place / seen.width);
            for near_y in y.saturating_sub(1)..(y + 2).min(seen.height) {
                for near_x in x.saturating_sub(1)..(x + 2).min(seen.width) {
                    let near = near_y * seen.width + near_x;
                    if std::mem::take(&mut left[near]) {
                        open.push(near);
                    }
                }
            }
        }
        if found.len() > largest.len() {
            largest = found;
        }
    }
    if largest.is_empty() {
        return None;
    }
    left.fill(false);
    for place in largest {
        left[place] = true;
    }
    Some(Seen { pixels: left, ..*seen })
}

/// Where only the corners of two pixels touch, the outline would touch itself.
fn fill_diagonals(thing: &mut Seen) {
    let width = thing.width;
    let mut has_changed = true;
    while std::mem::take(&mut has_changed) {
        for upper in 0..width * thing.height.saturating_sub(1) {
            if upper % width == width - 1 {
                continue;
            }
            let square = [upper, upper + 1, upper + width, upper + width + 1];
            match square.map(|place| thing.pixels[place]) {
                [true, false, false, true] => thing.pixels[upper + 1] = true,
                [false, true, true, false] => thing.pixels[upper] = true,
                _ => continue,
            }
            has_changed = true;
        }
    }
}

/// What the points go around. Negative if they go clockwise.
fn area(points: &[At]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| cross(*a, *b)).sum::<f64>() / 2.0
}

/// The point on which a sheet of this form would be in balance.
pub fn middle(points: &[At]) -> At {
    let whole = area(points);
    let Some(first) = points.first().copied().filter(|_| whole != 0.0) else {
        return points.first().copied().unwrap_or_default();
    };
    // Seen from one of the points, so that a place far away costs no digits.
    let mut sum = [0.0; 2];
    for pair in points.windows(2) {
        let (a, b) = (way(first, pair[0]), way(first, pair[1]));
        let part = cross(a, b) / (whole * 6.0);
        sum = [0, 1].map(|axis| sum[axis] + (a[axis] + b[axis]) * part);
    }
    [first[0] + sum[0], first[1] + sum[1]]
}

/// Whether a point is inside of the form that goes around these points.
pub fn contains(points: &[At], at: At) -> bool {
    let before = points.iter().cycle().skip(points.len().saturating_sub(1));
    let crossed = points.iter().zip(before).filter(|(a, b)| {
        let is_level = (a[1] > at[1]) != (b[1] > at[1]);
        is_level && at[0] < a[0] + (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1])
    });
    crossed.count() % 2 == 1
}

fn way(from: At, to: At) -> At {
    [to[0] - from[0], to[1] - from[1]]
}

fn cross(a: At, b: At) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn length([x, y]: At) -> f64 {
    x.hypot(y)
}

fn distance_to_line(at: At, from: At, to: At) -> f64 {
    let (line, off) = (way(from, to), way(from, at));
    let long = line[0] * line[0] + line[1] * line[1];
    let along = off[0] * line[0] + off[1] * line[1];
    let part = if long > 0.0 { (along / long).clamp(0.0, 1.0) } else { 0.0 };
    length([off[0] - line[0] * part, off[1] - line[1] * part])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Such as `["##", "#."]`, from top to bottom.
    fn seen(rows: &[&str]) -> Seen {
        let pixels = rows.iter().flat_map(|row| row.chars().map(|sign| sign == '#')).collect();
        Seen { width: rows[0].len(), height: rows.len(), pixels }
    }

    /// Points on a circle around a place.
    fn circle(count: usize, radius: f64) -> Vec<At> {
        let angle = |place| place as f64 / count as f64 * std::f64::consts::TAU;
        (0..count).map(|place| [angle(place).cos() * radius, angle(place).sin() * radius]).collect()
    }

    #[test]
    fn the_outline_of_a_picture_goes_along_its_pixels() {
        let corner = seen(&["....", ".##.", ".#..", "...."]);
        let expected = [[1, 1], [3, 1], [3, 2], [2, 2], [2, 3], [1, 3]];
        assert_eq!(trace(&corner).unwrap(), expected.map(|at| at.map(|part: i32| part as f64)));
        assert_eq!(trace(&seen(&["..", ".."])), None);
        assert_eq!(trace(&seen(&["##", "##"])).unwrap().len(), 4, "up to the edge");
    }

    #[test]
    fn only_the_largest_thing_is_traced_and_without_its_holes() {
        let ring = seen(&["#......", "..####.", "..#..#.", "..####."]);
        assert_eq!(trace(&ring).unwrap(), [[2.0, 1.0], [6.0, 1.0], [6.0, 4.0], [2.0, 4.0]]);
    }

    #[test]
    fn pixels_that_only_touch_with_corners_make_one_form() {
        let steps = seen(&["#...", ".#..", "..#.", "...#"]);
        let found = trace(&steps).unwrap();
        assert!(is_form(&found), "{found:?}");
        assert!(is_form(&trace(&seen(&["#.#", ".#.", "#.#"])).unwrap()));
    }

    #[test]
    fn a_line_keeps_only_the_points_that_matter() {
        let mut square = Vec::new();
        for (from, to) in [([0, 0], [9, 0]), ([9, 0], [9, 9]), ([9, 9], [0, 9]), ([0, 9], [0, 0])] {
            for step in 0..9 {
                square.push([0, 1].map(|axis: usize| {
                    let [from, to]: [i32; 2] = [from[axis], to[axis]];
                    (from + (to - from) * step / 9) as f64
                }));
            }
        }
        // It may start anywhere.
        square.rotate_left(4);
        let mut found = few(&square, 0.1, 64).unwrap();
        found.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(found, [[0.0, 0.0], [0.0, 9.0], [9.0, 0.0], [9.0, 9.0]]);
    }

    #[test]
    fn a_side_that_is_nearly_level_becomes_level() {
        // Two feet, one of which ends a pixel higher.
        let crooked = [[0.0, 0.0], [10.0, 1.0], [12.0, 9.0], [3.0, 9.0]];
        let expected = [[0.0, 0.0], [10.0, 0.0], [12.0, 9.0], [3.0, 9.0]];
        assert_eq!(straightened(&crooked, [1.0, 1.0]), expected);
        let mut clockwise = crooked;
        clockwise.reverse();
        let mut expected = expected;
        expected.reverse();
        assert_eq!(straightened(&clockwise, [1.0, 1.0]), expected);
        assert_eq!(straightened(&crooked, [0.5, 0.5]), crooked, "more than a pixel");
    }

    #[test]
    fn there_are_never_more_corners_than_wanted() {
        for most in [3, 5, 8, 64] {
            let found = few(&circle(300, 5.0), 0.001, most).unwrap();
            assert!((3..=most).contains(&found.len()) && is_form(&found), "{found:?}");
        }
        assert_eq!(few(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]], 0.01, 8), None, "a flat line");
        assert_eq!(few(&[], 0.01, 8), None);
    }

    #[test]
    fn the_tails_of_a_line_drawn_by_hand_are_cut_off() {
        // A bit more than once around, so that the ends cross.
        let mut line = circle(40, 5.0);
        line.insert(0, [5.5, -1.0]);
        line.extend([[5.4, 0.4], [6.0, 3.0]]);
        let found = largest_loop(&line);
        assert!(is_form(&few(&found, 0.05, 64).unwrap()));
        assert!((area(&found).abs() - 78.0).abs() < 3.0, "{}", area(&found));
    }

    #[test]
    fn a_form_is_in_balance_at_its_middle() {
        let ramp = [[10.0, 0.0], [13.0, 0.0], [13.0, 3.0]];
        let found = middle(&ramp);
        assert!((found[0] - 12.0).abs() < 0.001 && (found[1] - 1.0).abs() < 0.001, "{found:?}");
        assert!(contains(&ramp, found) && !contains(&ramp, [10.5, 2.0]));
    }
}
