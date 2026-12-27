//! How two forms meet if at least one of them is neither a box nor a circle. Boxes and
//! circles have shorter ways to do this in `solid.rs`.
//!
//! Every form is a list of corners without dents, and a radius that everything around
//! them is rounded by. A circle is one corner, and a capsule has two. A form with dents
//! comes in several parts that cover some of each other's sides.

use alloc::vec::Vec;

use super::fine::{Fine, Fine2};
use super::solid::{CLEARLY_CLOSER, Meeting, Ruler, SEAM, Solid, is_over, leads_out, unit};

/// How far a direction may be out of what a corner allows. Two sides that lie flat on
/// each other never have exactly the same direction.
const NEARLY: Fine = Fine::ratio(1, 1000);

/// Further than anything can be inside of something else.
const FAR_INSIDE: Fine = Fine::ratio(-1 << 30, 1);

#[derive(Clone, PartialEq, Debug)]
pub struct Convex {
    /// Counterclockwise.
    pub corners: Vec<Corner>,
    pub radius: Fine,
    /// If some sides are covered: what is further inside than this is stuck, and did not
    /// get there from the part next to it.
    pub deep: Fine,
}

/// A corner, and the side from there to the next one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Corner {
    pub at: Fine2,
    pub outward: Fine2,
    /// Half of the length of the side.
    pub half: Fine,
    /// Whether something can touch the side. If not, another part of the form is there.
    pub is_open: bool,
    /// Whether another tile goes on with the same side, before its start and after its end.
    pub goes_on: [bool; 2],
    /// Everything can be pushed away from this corner in the directions between these two,
    /// counterclockwise. Nothing can if there is none.
    pub leaves: Option<[Fine2; 2]>,
    /// Tell the corner and the side from all others of the same object. Up to 255.
    pub key: u32,
    pub side_key: u32,
}

/// The side of a form that is closest to another one.
#[derive(Clone, Copy)]
struct Side<'a> {
    gap: Fine,
    start: &'a Corner,
    end: &'a Corner,
}

/// What the sides of a form say about another one.
struct Sides<'a> {
    /// The largest gap along any side. Above zero, the two are apart.
    largest: Fine,
    /// The same for those that something can touch.
    open: Option<Side<'a>>,
}

/// The parts of two forms that are closest to each other, while they are apart.
enum Closest<'a> {
    OwnSide(&'a Corner),
    OtherSide(&'a Corner),
    Corners(&'a Corner, &'a Corner),
}

impl Convex {
    pub fn circle(radius: Fine) -> Convex {
        let corner = Corner::new(Fine2::ZERO, 0);
        Convex { corners: Vec::from([corner]), radius, deep: Fine::ZERO }
    }

    pub fn rect(half: Fine2) -> Convex {
        let Fine2 { x, y } = half;
        let corners = [(-x, -y), (x, -y), (x, y), (-x, y)].map(|(x, y)| Fine2::new(x, y));
        Convex::new(corners.into_iter().zip(0..), Fine::ZERO)
    }

    /// It goes along the longer side.
    pub fn capsule(half: Fine2) -> Convex {
        let radius = half.x.min(half.y);
        let end = Fine2::new(half.x - radius, half.y - radius);
        if end == Fine2::ZERO {
            return Convex::circle(radius);
        }
        Convex::new([(-end, 0), (end, 1)], radius)
    }

    /// The corners go around counterclockwise. The numbers tell them apart.
    pub fn new(corners: impl IntoIterator<Item = (Fine2, u32)>, radius: Fine) -> Convex {
        let corners = corners.into_iter().map(|(at, key)| Corner::new(at, key)).collect();
        let mut convex = Convex { corners, radius, deep: Fine::ZERO };
        convex.find_sides();
        convex
    }

    /// Works out the sides, and lets everything leave the corners between them.
    fn find_sides(&mut self) {
        let next = self.corners.iter().skip(1).chain(self.corners.first());
        let ends: Vec<Fine2> = next.map(|corner| corner.at).collect();
        for (corner, end) in self.corners.iter_mut().zip(ends) {
            let along = end - corner.at;
            let length = along.length();
            corner.outward = -unit(along, length).left();
            corner.half = length * Fine::ratio(1, 2);
        }
        let Some(mut before) = self.corners.last().map(|corner| corner.outward) else { return };
        for corner in &mut self.corners {
            corner.leaves = Some([before, corner.outward]);
            before = corner.outward;
        }
    }

    /// Where it is in the world.
    pub fn placed(&self, solid: &Solid) -> Convex {
        let mut placed = Convex { corners: Vec::new(), ..*self };
        self.place(solid, &mut placed);
        placed
    }

    /// Puts it into `placed`, which then needs no new memory.
    pub fn place(&self, solid: &Solid, placed: &mut Convex) {
        let turned = |way: Fine2| way.turned(solid.along);
        let corners = self.corners.iter().map(|corner| Corner {
            at: solid.center + turned(corner.at),
            outward: turned(corner.outward),
            leaves: corner.leaves.map(|ways| ways.map(turned)),
            ..*corner
        });
        placed.corners.clear();
        placed.corners.extend(corners);
        (placed.radius, placed.deep) = (self.radius, self.deep);
    }

    /// Every point where they are at most `near` apart, as with [`Solid::meet`]. `other` is
    /// the second one. Both are where they are in the world.
    ///
    /// With `is_whole`, it does not matter what is covered. This is for noticing things
    /// that are inside of a form with several parts, and not for holding them back.
    pub fn meet(&self, other: &Convex, near: Fine, is_whole: bool, found: &mut Vec<Meeting>) {
        let radius = self.radius + other.radius;
        // With one side that all of the other is further out than this, nothing can be found.
        let far = near + radius;
        let Some(own) = self.sides_toward(other, is_whole, None, far) else { return };
        // A side of the other one only matters if it is further out than this.
        let floor = own.open.map(|side| side.gap);
        let Some(others) = other.sides_toward(self, is_whole, floor, far) else { return };
        let largest = own.largest.max(others.largest);
        // Two lines along each other are apart, though neither of them has a side that
        // would tell. So they only count as crossed if they clearly are.
        let are_lines = self.corners.len() <= 2 && other.corners.len() <= 2;
        // Two circles have no sides at all, so none of them can say that they are apart.
        let are_circles = self.is_circle() && other.is_circle();
        let is_inside = !are_circles && largest <= if are_lines { -NEARLY } else { Fine::ZERO };
        if radius > Fine::ZERO && !is_inside {
            return self.meet_rounded(other, near, is_whole, found);
        }
        let gap_of = |side: &Option<Side>| side.map(|side| side.gap);
        let Some(most) = gap_of(&own.open).max(gap_of(&others.open)) else { return };
        let is_second = own.open.is_none_or(|own| most > own.gap + CLEARLY_CLOSER);
        let (holding, held) = if is_second { (other, self) } else { (self, other) };
        let Some(side) = (if is_second { others.open } else { own.open }) else { return };
        // The middle of a circle is only ever inside of one part.
        let is_point = self.is_circle() || other.is_circle();
        // What covers is one of the sides, so there is nothing to look for if none of
        // them is further out than what holds.
        if !is_point && !is_whole && largest > most + CLEARLY_CLOSER {
            let covered = holding.largest_covered(held, &side);
            if covered > most + CLEARLY_CLOSER && covered > -self.deep.max(other.deep) {
                // It only touches where another part covers this one, and that one holds it.
                return;
            }
        }
        holding.meet_at_side(held, side.start, near, is_second, found);
    }

    /// The largest gap along a side of one of the two that cannot hold anything, because
    /// something is there. Leaves out those that lead out the same way as `side` of this one.
    fn largest_covered(&self, other: &Convex, side: &Side) -> Fine {
        let [before, after] = side.start.goes_on;
        // What is in this tile and in the next one came in over the side that both have,
        // however little of it is in this tile.
        let is_apart = |start: &Corner, end: &Corner| {
            !(before && end.key == side.start.key || after && start.key == side.end.key)
        };
        let own = self.blocked_sides(other).filter(|side| is_apart(side.start, side.end));
        let others = other.blocked_sides(self).filter(|blocked| {
            !leads_out(-blocked.start.outward, side.start.outward, side.start.goes_on)
        });
        own.chain(others).map(|side| side.gap).max().unwrap_or(FAR_INSIDE)
    }

    fn is_circle(&self) -> bool {
        self.corners.len() <= 1
    }

    /// Every corner with the one after it. A circle has no sides.
    fn sides(&self) -> impl Iterator<Item = (&Corner, &Corner)> {
        let next = self.corners.iter().skip(1).chain(self.corners.first());
        self.corners.iter().zip(next).filter(|_| !self.is_circle())
    }

    /// Nothing, if all of the other one is more than `far` out along one of the sides.
    ///
    /// Sides that are not further out than `floor`, or than the open side found so far,
    /// are passed over. They can change neither the largest gap nor the open side.
    fn sides_toward(
        &self,
        other: &Convex,
        is_whole: bool,
        floor: Option<Fine>,
        far: Fine,
    ) -> Option<Sides<'_>> {
        let mut sides = Sides { largest: FAR_INSIDE, open: None };
        for (start, end) in self.sides() {
            let floor = floor.max(sides.open.map(|open| open.gap));
            let Some((gap, corner)) = other.lowest_corner(start, floor) else { continue };
            if gap > far {
                return None;
            }
            sides.largest = sides.largest.max(gap);
            if is_whole || other.can_touch(corner, start) {
                sides.open = Some(Side { gap, start, end });
            }
        }
        Some(sides)
    }

    /// The corner that is the least far out along a side, the first of equal ones, and how
    /// far it is. Nothing, as soon as one is not further out than `floor`.
    fn lowest_corner(&self, side: &Corner, floor: Option<Fine>) -> Option<(Fine, &Corner)> {
        let mut lowest: Option<(Fine, &Corner)> = None;
        for corner in &self.corners {
            let gap = side.gap_to(corner.at);
            if floor.is_some_and(|floor| gap <= floor) {
                return None;
            }
            if lowest.is_none_or(|(least, _)| gap < least) {
                lowest = Some((gap, corner));
            }
        }
        lowest
    }

    /// Whether one of the corners can touch a side of another form.
    fn can_touch(&self, corner: &Corner, side: &Corner) -> bool {
        side.is_open && self.sticks_out(corner, -side.outward)
    }

    fn blocked_sides<'a>(&'a self, other: &Convex) -> impl Iterator<Item = Side<'a>> {
        self.sides().filter_map(|(start, end)| {
            let (gap, corner) = other.lowest_corner(start, None)?;
            (!other.can_touch(corner, start)).then_some(Side { gap, start, end })
        })
    }

    /// Whether something can be pushed away from one of the corners in this direction.
    fn sticks_out(&self, corner: &Corner, way: Fine2) -> bool {
        self.is_circle() || corner.leaves.is_some_and(|ways| is_between(ways, way))
    }

    /// Two forms that are apart without what rounds them.
    fn meet_rounded(&self, other: &Convex, near: Fine, is_whole: bool, found: &mut Vec<Meeting>) {
        let Some((distance, closest)) = self.closest(other) else { return };
        let gap = distance - self.radius - other.radius;
        if gap > near {
            return;
        }
        match closest {
            Closest::OwnSide(start) if start.is_open || is_whole => {
                self.meet_at_side(other, start, near, false, found);
            }
            Closest::OtherSide(start) if start.is_open || is_whole => {
                other.meet_at_side(self, start, near, true, found);
            }
            Closest::OwnSide(_) | Closest::OtherSide(_) => {}
            Closest::Corners(own, others) => {
                let away = unit(own.at - others.at, distance);
                let can_leave = self.sticks_out(own, -away) && other.sticks_out(others, away);
                if can_leave || is_whole {
                    let point = others.at + away * (other.radius + gap * Fine::ratio(1, 2));
                    let key = AT_CORNERS | own.key << 8 | others.key;
                    found.push(Meeting { point, away, gap, key });
                }
            }
        }
    }

    /// Compares every corner of one with all sides and corners of the other.
    fn closest<'a>(&'a self, other: &'a Convex) -> Option<(Fine, Closest<'a>)> {
        let own_sides = self.sides().flat_map(|(start, _)| {
            let heights = other.corners.iter().filter_map(|corner| start.height_of(corner.at));
            heights.map(move |height| (height, Closest::OwnSide(start)))
        });
        let other_sides = other.sides().flat_map(|(start, _)| {
            let heights = self.corners.iter().filter_map(|corner| start.height_of(corner.at));
            heights.map(move |height| (height, Closest::OtherSide(start)))
        });
        let corners = self.corners.iter().flat_map(|own| {
            let others = other.corners.iter();
            others.map(move |others| ((own.at - others.at).length(), Closest::Corners(own, others)))
        });
        own_sides.chain(other_sides).chain(corners).min_by_key(|(distance, closest)| {
            // What is over the end of a side is as far away from the corner there. The side
            // has to win, also if the corner seems closer because of how places are rounded.
            let is_corner = matches!(closest, Closest::Corners(..));
            if is_corner { *distance + SEAM } else { *distance }
        })
    }

    /// Finds where another form lies against the side of this one that begins at `start`.
    fn meet_at_side(
        &self,
        other: &Convex,
        start: &Corner,
        near: Fine,
        is_second: bool,
        found: &mut Vec<Meeting>,
    ) {
        let outward = start.outward;
        let away = if is_second { outward } else { -outward };
        let radius = self.radius + other.radius;
        let key = start.side_key << 16 | u32::from(is_second);
        if let Some(corner) = other.corners.first().filter(|_| other.is_circle()) {
            let gap = start.gap_to(corner.at) - radius;
            let point = corner.at - outward * (other.radius + gap * Fine::ratio(1, 2));
            found.push(Meeting { point, away, gap, key });
            return;
        }
        let facing = other.sides().min_by_key(|(start, _)| start.outward.dot(outward));
        let Some((first, last)) = facing else { return };
        let ruler = Ruler {
            middle: start.at + outward.left() * start.half,
            outward,
            distance: Fine::ZERO,
            half: start.half,
            goes_on: start.goes_on,
        };
        // The middle between what rounds the two, and not between their sides.
        let shift = outward * ((self.radius - other.radius) * Fine::ratio(1, 2));
        ruler.measure([last.at, first.at], near + radius, |end, is_cut, point, gap| {
            // The other part has a contact of its own there.
            if is_cut && !first.is_open {
                return;
            }
            let corner = if end == 0 { last } else { first };
            let key = key | corner.key << 8 | u32::from(is_cut) << 1;
            found.push(Meeting { point: point + shift, away, gap: gap - radius, key });
        });
    }

    /// How far a point is away from it. Zero inside of it.
    pub fn distance_to(&self, point: Fine2) -> Fine {
        let has_inside = self.corners.len() > 2;
        if has_inside && self.sides().all(|(start, _)| start.gap_to(point) <= Fine::ZERO) {
            return Fine::ZERO;
        }
        let side = self.sides().filter_map(|(start, _)| start.height_of(point)).min();
        let corner = self.corners.iter().map(|corner| point - corner.at);
        // The closest one is found without the length of all, which takes longer.
        let corner = corner.min_by_key(|way| way.square()).map(Fine2::length);
        let edge = side.into_iter().chain(corner).min().unwrap_or(Fine::ZERO);
        (edge - self.radius).max(Fine::ZERO)
    }

    /// Where a line first gets into it: how far that is from its start, and where the surface
    /// points there. `way` has length 1. The second one has no length if the line begins
    /// inside.
    pub fn first_on(&self, start: Fine2, way: Fine2, length: Fine) -> Option<(Fine, Fine2)> {
        if self.distance_to(start) == Fine::ZERO {
            return Some((Fine::ZERO, Fine2::ZERO));
        }
        let found = if self.radius == Fine::ZERO && self.corners.len() > 2 {
            self.enters(start, way)
        } else {
            self.first_on_round(start, way)
        };
        found.filter(|(distance, _)| *distance <= length)
    }

    /// For straight sides: the line is inside once it has crossed all of them, and outside
    /// again after the first that it leaves by.
    fn enters(&self, start: Fine2, way: Fine2) -> Option<(Fine, Fine2)> {
        let mut enters: Option<(Fine, Fine2)> = None;
        let mut leaves: Option<Fine> = None;
        for (side, _) in self.sides() {
            let (gap, speed) = (side.gap_to(start), way.dot(side.outward));
            let distance = (-gap).over(speed);
            if speed == Fine::ZERO {
                if gap > Fine::ZERO {
                    return None;
                }
            } else if speed < Fine::ZERO {
                if enters.is_none_or(|(most, _)| distance > most) {
                    enters = Some((distance, side.outward));
                }
            } else {
                leaves = Some(leaves.map_or(distance, |least| least.min(distance)));
            }
        }
        let (distance, _) = enters?;
        let is_through = distance >= Fine::ZERO && leaves.is_none_or(|leaves| distance <= leaves);
        enters.filter(|_| is_through)
    }

    /// For circles and capsules: their straight sides, and the circles around their corners.
    fn first_on_round(&self, start: Fine2, way: Fine2) -> Option<(Fine, Fine2)> {
        let sides = self.sides().filter_map(|(side, _)| {
            let speed = way.dot(side.outward);
            let distance = (self.radius - side.gap_to(start)).over(speed);
            let along = (start + way * distance - side.at).dot(side.outward.left());
            let is_there = speed < Fine::ZERO && is_over(along, side.half, [false; 2]);
            is_there.then_some((distance, side.outward))
        });
        let rounds = self.corners.iter().filter_map(|corner| {
            let offset = start - corner.at;
            let toward = -offset.dot(way);
            // How far the line passes by the middle.
            let aside = offset.cross(way);
            let inside = self.radius * self.radius - aside * aside;
            if inside < Fine::ZERO {
                return None;
            }
            let distance = toward - inside.root();
            Some((distance, unit(offset + way * distance, self.radius)))
        });
        let ahead = sides.chain(rounds).filter(|(distance, _)| *distance >= Fine::ZERO);
        ahead.min_by_key(|(distance, _)| *distance)
    }

    /// Lower left and upper right corner of a box around it.
    pub fn bounds(&self) -> [Fine2; 2] {
        let mut corners = self.corners.iter().map(|corner| corner.at);
        let first = corners.next().unwrap_or(Fine2::ZERO);
        let [low, high] = corners.fold([first; 2], |[low, high], at| {
            [
                Fine2::new(low.x.min(at.x), low.y.min(at.y)),
                Fine2::new(high.x.max(at.x), high.y.max(at.y)),
            ]
        });
        let round = Fine2::new(self.radius, self.radius);
        [low - round, high + round]
    }

    /// Whether the two overlap, by more than only touching.
    pub fn overlaps(&self, other: &Convex) -> bool {
        // A side of one of them that all of the other one is beyond keeps them apart.
        let apart = |of: &Convex, from: &Convex| {
            of.sides().any(|(side, _)| {
                from.corners.iter().all(|corner| side.gap_to(corner.at) > Fine::ZERO)
            })
        };
        let have_sides = !self.is_circle() && !other.is_circle();
        if have_sides && !apart(self, other) && !apart(other, self) {
            return true;
        }
        let near = |of: &Convex, from: &Convex| {
            from.corners.iter().any(|corner| of.distance_to(corner.at) < from.radius)
        };
        near(self, other) || near(other, self)
    }

    pub fn moved(mut self, way: Fine2) -> Convex {
        for corner in &mut self.corners {
            corner.at += way;
        }
        self
    }

    pub fn weight(&self) -> Weight {
        let mut weight = Weight::default();
        for (start, end) in self.sides() {
            // The triangle between the side and the point that everything is seen from.
            let (a, b) = (start.at, end.at);
            let area = a.cross(b) * Fine::ratio(1, 2);
            weight.area += area;
            weight.lean += (a + b) * (area * Fine::ratio(1, 3));
            weight.spread += (a.dot(a) + a.dot(b) + b.dot(b)) * (area * Fine::ratio(1, 6));
        }
        if self.radius > Fine::ZERO {
            weight.add_round(self);
        }
        weight
    }
}

/// How much there is of a form, and how far from the point that it is seen from.
#[derive(Clone, Copy, Default, Debug)]
pub struct Weight {
    pub area: Fine,
    /// The area times the way to its middle.
    pub lean: Fine2,
    /// The area times the square of how far away it is.
    pub spread: Fine,
}

impl Weight {
    /// What rounds a circle or a capsule: two half circles at the ends, and a box between
    /// them. Both are the same on all sides of the middle.
    fn add_round(&mut self, convex: &Convex) {
        let radius = convex.radius;
        let square = radius * radius;
        let far = convex.corners.first().map_or(Fine::ZERO, |corner| corner.at.length());
        let circle = square * Fine::TURN * Fine::ratio(1, 2);
        let rect = far * radius * Fine::ratio(4, 1);
        self.area += circle + rect;
        self.spread += circle * (square * Fine::ratio(1, 2) + far * far)
            + far * square * radius * Fine::ratio(8, 3)
            + rect * (far * far + square) * Fine::ratio(1, 3);
    }
}

/// Whether a direction is one of those in which a corner lets things leave.
pub fn is_between([first, last]: [Fine2; 2], way: Fine2) -> bool {
    first.cross(way) >= -NEARLY && way.cross(last) >= -NEARLY
}

/// Two corners meet, and no side does.
const AT_CORNERS: u32 = 1 << 24;

impl Corner {
    pub fn new(at: Fine2, key: u32) -> Corner {
        Corner {
            at,
            outward: Fine2::ZERO,
            half: Fine::ZERO,
            is_open: true,
            goes_on: [false; 2],
            leaves: None,
            key,
            side_key: key,
        }
    }

    /// How far a point is on the outside of the side, or of the line that goes on with it.
    fn gap_to(&self, point: Fine2) -> Fine {
        (point - self.at).dot(self.outward)
    }

    /// The same for a point that the side itself is the closest to.
    fn height_of(&self, point: Fine2) -> Option<Fine> {
        let along = (point - self.at).dot(self.outward.left());
        let height = self.gap_to(point);
        let is_over = is_over(along, self.half, self.goes_on);
        (is_over && height >= Fine::ZERO).then_some(height)
    }
}

/// The parts of a form with straight sides. `corners` go around all of it, and `parts` are
/// places in there. Without any parts, all of it is one.
///
/// If something was flipped, everything goes around clockwise.
pub fn split(corners: &[Fine2], parts: &[Vec<u8>], is_flipped: bool) -> Vec<Convex> {
    let mut whole: Vec<(Fine2, u32)> = corners.iter().copied().zip(0..).collect();
    if is_flipped {
        whole.reverse();
    }
    let mut outline = Convex::new(whole, Fine::ZERO);
    for corner in &mut outline.corners {
        // Nothing gets out of a dent by leaving its corner.
        corner.leaves = corner.leaves.filter(|[before, after]| before.cross(*after) > Fine::ZERO);
    }
    if parts.is_empty() {
        return Vec::from([outline]);
    }
    parts.iter().map(|part| outline.part(part, is_flipped)).collect()
}

impl Convex {
    fn part(&self, keys: &[u8], is_flipped: bool) -> Convex {
        let mut keys: Vec<u32> = keys.iter().map(|key| u32::from(*key)).collect();
        if is_flipped {
            keys.reverse();
        }
        let found = |key: &u32| {
            let corner = self.corners.iter().find(|corner| corner.key == *key)?;
            Some((corner.at, *key))
        };
        let mut part = Convex::new(keys.iter().filter_map(found), Fine::ZERO);
        let ends = keys.iter().skip(1).chain(keys.first());
        for (corner, end) in part.corners.iter_mut().zip(ends) {
            let mut same = self.sides().filter(|(start, _)| start.key == corner.key);
            let Some((start, next)) = same.next() else { continue };
            corner.leaves = start.leaves;
            corner.is_open = next.key == *end;
        }
        if part.corners.iter().any(|corner| !corner.is_open) {
            let [low, high] = part.bounds();
            part.deep = (high.x - low.x).min(high.y - low.y) * Fine::ratio(1, 4);
        }
        part
    }
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Angle, Fx, Rng, Vec2, fx};

    use super::*;
    use crate::physics::block::{Block, Shape};
    use crate::tiles::{Grid, Tile, TileForm, edges};
    use crate::{Cell, Points};

    /// What [`Convex::sides_toward`] gives if it compares every side with every corner.
    fn all_sides<'a>(one: &'a Convex, other: &Convex, is_whole: bool) -> Sides<'a> {
        let mut sides = Sides { largest: FAR_INSIDE, open: None };
        for (start, end) in one.sides() {
            let gaps = other.corners.iter().map(|corner| (start.gap_to(corner.at), corner));
            let Some((gap, corner)) = gaps.min_by_key(|(gap, _)| *gap) else { continue };
            sides.largest = sides.largest.max(gap);
            let can_touch = start.is_open && other.sticks_out(corner, -start.outward);
            if (can_touch || is_whole) && sides.open.is_none_or(|open| gap > open.gap) {
                sides.open = Some(Side { gap, start, end });
            }
        }
        sides
    }

    /// What [`Convex::meet`] finds if it leaves nothing out: every side is compared with
    /// every corner, and what covers is always looked for.
    fn meet_plainly(a: &Convex, b: &Convex, near: Fine, is_whole: bool) -> (Vec<Meeting>, bool) {
        let mut found = Vec::new();
        let radius = a.radius + b.radius;
        let (own, others) = (all_sides(a, b, is_whole), all_sides(b, a, is_whole));
        let largest = own.largest.max(others.largest);
        if largest > near + radius {
            return (found, false);
        }
        let are_lines = a.corners.len() <= 2 && b.corners.len() <= 2;
        let are_circles = a.is_circle() && b.is_circle();
        let is_inside = !are_circles && largest <= if are_lines { -NEARLY } else { Fine::ZERO };
        if radius > Fine::ZERO && !is_inside {
            a.meet_rounded(b, near, is_whole, &mut found);
            return (found, false);
        }
        let gap_of = |side: &Option<Side>| side.map(|side| side.gap);
        let Some(most) = gap_of(&own.open).max(gap_of(&others.open)) else { return (found, false) };
        let is_second = own.open.is_none_or(|own| most > own.gap + CLEARLY_CLOSER);
        let (holding, held) = if is_second { (b, a) } else { (a, b) };
        let chosen = if is_second { others.open } else { own.open };
        let Some(side) = chosen else { return (found, false) };
        let covered = holding.largest_covered(held, &side);
        let is_covered = covered > most + CLEARLY_CLOSER && covered > -a.deep.max(b.deep);
        if is_covered && !a.is_circle() && !b.is_circle() && !is_whole {
            return (found, true);
        }
        holding.meet_at_side(held, side.start, near, is_second, &mut found);
        (found, false)
    }

    /// Numbers from `-most` to `most`, often on a grid of quarters, so that sides touch
    /// and several of them are equally far away.
    fn number(rng: &mut Rng, most: i32) -> Fx {
        let quarters = rng.below(8 * most as u32 + 1) as i32 - 4 * most;
        let fine = if rng.below(2) == 0 { rng.below(16384) as i32 } else { 0 };
        Fx::from_raw(i64::from(quarters * (1 << 14) + fine))
    }

    fn polygon(rng: &mut Rng, dents: bool) -> Points {
        loop {
            let count = 3 + rng.below(10) as i32;
            let size = fx!(0.25) * Fx::int(1 + rng.below(8) as i32);
            let points: Vec<Vec2> = (0..count)
                .map(|i| {
                    let jitter = rng.below(65536 / count as u32 / 2) as i32;
                    let angle = Angle::from_raw((i * 65536 / count + jitter) as u16);
                    let out = if dents && i % 2 == 1 { fx!(0.4) } else { Fx::ONE };
                    angle.direction() * (size * out)
                })
                .collect();
            if let Ok(points) = Points::try_new(points) {
                return points;
            }
        }
    }

    /// The solid part of a tile among others, as something with corners meets it.
    fn tile(rng: &mut Rng) -> Option<Convex> {
        let middle = Cell::new(1, 1);
        // The tile in the middle, and some of the eight around it. Many are full ones.
        let near: Vec<(Cell, TileForm)> = (0..9)
            .filter_map(|place| {
                let cell = Cell::new(place % 3, place / 3);
                let one = rng.below(TileForm::all().count() as u32);
                let picked = TileForm::all().zip(0..).find(|(_, number)| *number == one);
                let form = picked.filter(|_| rng.below(2) == 0);
                let form = form.map_or(TileForm::FULL, |(form, _)| form);
                (cell == middle || rng.below(3) != 0).then_some((cell, form))
            })
            .collect();
        let sides = edges(Grid::Square, middle, |cell| {
            let found = near.iter().find(|(at, _)| *at == cell);
            found.map(|(_, form)| (*form, Tile::new(0)))
        });
        let size = Fine2::new(Fine::ONE, Fine::ONE);
        let shape = Shape::new(&sides, size, Grid::Square);
        (!sides.is_empty()).then(|| Block { cell: middle, shape: &shape }.convex())
    }

    /// The parts of a random form, around the middle.
    fn forms(rng: &mut Rng) -> Vec<Convex> {
        let half = |rng: &mut Rng| Fine::from(fx!(0.25) * Fx::int(1 + rng.below(8) as i32));
        match rng.below(8) {
            0 => Vec::from([Convex::circle(half(rng))]),
            1 => Vec::from([Convex::capsule(Fine2::new(half(rng), half(rng)))]),
            2 => Vec::from([Convex::rect(Fine2::new(half(rng), half(rng)))]),
            3 => tile(rng).into_iter().collect(),
            kind => {
                let points = polygon(rng, kind >= 6);
                let corners: Vec<Fine2> = points.corners().iter().map(|at| (*at).into()).collect();
                let mut parts = split(&corners, points.parts(), false);
                if rng.below(8) == 0 {
                    parts.iter_mut().for_each(|part| part.radius = Fine::ratio(1, 4));
                }
                parts
            }
        }
    }

    fn place(rng: &mut Rng, form: &Convex, most: i32) -> Convex {
        let center = Vec2::new(number(rng, most), number(rng, most)).into();
        let turn = match rng.below(3) {
            0 => 0,
            1 => rng.below(4) << 30,
            _ => rng.next_u32(),
        };
        let along = Fine2::from_turn(turn);
        form.placed(&Solid { center, along, half: Fine2::ZERO, is_round: false })
    }

    #[test]
    fn what_is_left_out_changes_nothing() {
        let mut rng = Rng::new(17, 1);
        let all = |found: &[Meeting]| -> Vec<_> {
            found.iter().map(|it| (it.point, it.away, it.gap, it.key)).collect()
        };
        let (mut met, mut apart, mut covered) = (0, 0, 0);
        for _ in 0..20_000 {
            let (one, other) = (forms(&mut rng), forms(&mut rng));
            let most = 1 + rng.below(4) as i32;
            let other: Vec<Convex> = other.iter().map(|part| place(&mut rng, part, most)).collect();
            for part in &one {
                let part = place(&mut rng, part, 1);
                for other in &other {
                    for near in [Fine::ZERO, Fine::ratio(1, 50), Fine::ONE] {
                        for is_whole in [false, true] {
                            let (plain, is_covered) = meet_plainly(&part, other, near, is_whole);
                            let mut found = Vec::new();
                            part.meet(other, near, is_whole, &mut found);
                            assert_eq!(all(&found), all(&plain), "{part:?} {other:?} {near:?}");
                            met += u32::from(!plain.is_empty());
                            apart += u32::from(plain.is_empty() && !is_covered);
                            covered += u32::from(is_covered);
                        }
                    }
                }
            }
        }
        // All ways through it were taken.
        assert!(met > 10_000 && apart > 10_000 && covered > 1000, "{met} {apart} {covered}");
    }

    /// The distance to a point with the lengths of the ways to all corners.
    fn distance_plainly(form: &Convex, point: Fine2) -> Fine {
        let has_inside = form.corners.len() > 2;
        if has_inside && form.sides().all(|(start, _)| start.gap_to(point) <= Fine::ZERO) {
            return Fine::ZERO;
        }
        let sides = form.sides().filter_map(|(start, _)| start.height_of(point));
        let corners = form.corners.iter().map(|corner| (point - corner.at).length());
        let edge = sides.chain(corners).min().unwrap_or(Fine::ZERO);
        (edge - form.radius).max(Fine::ZERO)
    }

    #[test]
    fn one_length_is_enough_for_the_distance() {
        let mut rng = Rng::new(18, 1);
        let mut outside = 0;
        for _ in 0..20_000 {
            for part in forms(&mut rng) {
                let part = place(&mut rng, &part, 2);
                let most = if rng.below(10) == 0 { 8000 } else { 4 };
                let point = Vec2::new(number(&mut rng, most), number(&mut rng, most)).into();
                let distance = part.distance_to(point);
                assert_eq!(distance, distance_plainly(&part, point), "{part:?} {point:?}");
                outside += u32::from(distance > Fine::ZERO);
            }
        }
        assert!(outside > 10_000, "{outside}");
    }
}
