//! How boxes and circles meet the solid part of a tile.

use alloc::vec::Vec;

use super::convex::{Convex, Corner, is_between};
use super::fine::{Fine, Fine2};
use super::solid::{CLEARLY_CLOSER, Meeting, Ruler, Solid, is_over, leads_out, unit};
use crate::{Cell, Edge, Grid};

/// The solid part of all tiles that look the same and have the same tiles around them. Only what
/// those leave open can be touched.
#[derive(PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct Shape {
    sides: Vec<BlockSide>,
    /// What is further inside than this is stuck in the tile, and did not get there
    /// from one next to it.
    deep: Fine,
}

/// The solid part of one tile.
#[derive(Clone, Copy)]
pub struct Block<'a> {
    pub cell: Cell,
    pub shape: &'a Shape,
}

/// A side, seen from the middle of the tile.
#[derive(PartialEq)]
#[cfg_attr(test, derive(Debug))]
struct BlockSide {
    start: Fine2,
    end: Fine2,
    outward: Fine2,
    /// Half of its length.
    half: Fine,
    /// One of 16 directions. It is the same for the whole floor, so that contacts go
    /// on from one tile to the next.
    way: u32,
    is_open: bool,
    goes_on: [bool; 2],
    /// If the start sticks out, everything can be pushed away from there in the
    /// directions between these two, counterclockwise.
    corner: Option<[Fine2; 2]>,
}

/// For the key of a [`Meeting`]: the contact is measured from a side of the box and
/// not of the tile. The other keys use the bits below.
const AT_CORNER: u32 = 128;
/// The box sticks out over the end of the side.
const IS_CUT: u32 = 4;

impl Shape {
    /// `size` is the width and height of the tile.
    pub fn new(edges: &[Edge], size: Fine2, grid: Grid) -> Shape {
        let halves = size * Fine::ratio(1, 2);
        // From quarters of the tile.
        let scaled = |[x, y]: [i8; 2]| {
            Fine2::new(halves.x * Fine::ratio(x.into(), 2), halves.y * Fine::ratio(y.into(), 2))
        };
        let sides = edges.iter().map(|edge| {
            let [start, end] = [edge.start, edge.end].map(scaled);
            let along = end - start;
            let length = along.length();
            let direction = |way: [i8; 2]| {
                let way = scaled(way);
                unit(way, way.length())
            };
            // The solid part lies on the left of its first side, and on the right of
            // its last.
            let corner =
                edge.corner.map(|[first, last]| [direction(last).left(), -direction(first).left()]);
            BlockSide {
                start,
                end,
                outward: -unit(along, length).left(),
                half: length * Fine::ratio(1, 2),
                way: edge.way.into(),
                is_open: edge.is_open,
                goes_on: edge.goes_on,
                corner,
            }
        });
        // How far the sides of the whole cell are from its middle.
        let ends = grid.sides().iter().zip(grid.sides().iter().cycle().skip(1));
        let far = ends.map(|((start, _), (end, _))| {
            let (start, along) = (scaled(*start), scaled(*end) - scaled(*start));
            -start.dot(unit(along, along.length()).left())
        });
        let far = if grid == Grid::Square { Some(halves.x.min(halves.y)) } else { far.min() };
        let deep = far.unwrap_or(Fine::ZERO) * Fine::ratio(1, 2);
        Shape { sides: sides.collect(), deep }
    }
}

impl Block<'_> {
    /// Like [`Solid::meet`], where `own` is the box around the tile, and `other` is
    /// what comes close to it. `away` points toward `other`.
    pub fn meet(&self, own: &Solid, other: &Solid, near: Fine, found: &mut Vec<Meeting>) {
        // As the tile sees it.
        let inner = Solid {
            center: (other.center - own.center).turned_back(own.along),
            along: other.along.turned_back(own.along),
            ..*other
        };
        let first = found.len();
        if inner.is_round {
            found.extend(self.meet_circle(&inner).filter(|meeting| meeting.gap <= near));
        } else {
            self.meet_box(&inner, near, found);
        }
        for meeting in found.iter_mut().skip(first) {
            meeting.point = own.center + meeting.point.turned(own.along);
            meeting.away = meeting.away.turned(own.along);
        }
    }

    fn meet_circle(&self, circle: &Solid) -> Option<Meeting> {
        let (center, radius) = (circle.center, circle.half.x);
        let height = |side: &&BlockSide| (center - side.start).dot(side.outward);
        if self.shape.sides.iter().all(|side| height(&side) <= Fine::ZERO) {
            // The middle of the circle is inside. It leaves by the nearest open side.
            let open = self.shape.sides.iter().filter(|side| side.is_open);
            let side = open.max_by_key(height)?;
            let depth = height(&side);
            let point = center - side.outward * depth;
            return Some(Meeting {
                point,
                away: side.outward,
                gap: depth - radius,
                key: side.way << 3,
            });
        }
        let nearest =
            self.shape.sides.iter().filter(|side| height(side) > Fine::ZERO).map(|side| {
                let along = side.outward.left();
                let way = (center - side.start).dot(along);
                let is_beside = !is_over(way, side.half, side.goes_on);
                let way = way.clamp(Fine::ZERO, side.half + side.half);
                let point = side.start + along * way;
                ((center - point).length(), is_beside, way, point, side)
            });
        // Two sides can be equally far away at the corner between them.
        let (distance, is_beside, way, point, side) =
            nearest.min_by_key(|(distance, is_beside, ..)| (*distance, *is_beside))?;
        let gap = distance - radius;
        if !is_beside {
            // A side that is covered belongs to the tile that covers it.
            let meeting = Meeting { point, away: side.outward, gap, key: side.way << 3 };
            return side.is_open.then_some(meeting);
        }
        let away = unit(center - point, distance);
        let corner = if way == Fine::ZERO { side.start } else { side.end };
        self.sticks_out(corner, away).then_some(Meeting { point, away, gap, key: AT_CORNER })
    }

    /// The parts of the cell that tell the corners of neighbors apart.
    fn place(&self) -> u32 {
        (self.cell.x & 3) as u32 | ((self.cell.y & 3) as u32) << 2
    }

    /// The same tile for what is neither a box nor a circle.
    pub fn convex(&self) -> Convex {
        let corners = self.shape.sides.iter().zip(0..).map(|(side, place)| Corner {
            at: side.start,
            outward: side.outward,
            half: side.half,
            is_open: side.is_open,
            goes_on: side.goes_on,
            leaves: side.corner,
            key: self.place() << 3 | place,
            side_key: side.way,
        });
        Convex { corners: corners.collect(), radius: Fine::ZERO, deep: self.shape.deep }
    }

    /// Whether something can be pushed away from a corner in this direction.
    fn sticks_out(&self, corner: Fine2, away: Fine2) -> bool {
        let side = self.shape.sides.iter().find(|side| side.start == corner);
        side.and_then(|side| side.corner).is_some_and(|ways| is_between(ways, away))
    }

    fn meet_box(&self, other: &Solid, near: Fine, found: &mut Vec<Meeting>) {
        // Along each side of the tile and of the box. If they are apart along any of
        // them, they do not touch.
        let gap_to = |side: &BlockSide| {
            (other.center - side.start).dot(side.outward) - other.reach_along(side.outward)
        };
        let mut own: Option<(Fine, &BlockSide)> = None;
        for side in self.shape.sides.iter() {
            let gap = gap_to(side);
            if gap > near {
                return;
            }
            // Only the open ones can hold it back.
            if side.is_open && own.is_none_or(|(most, _)| gap > most) {
                own = Some((gap, side));
            }
        }
        let own_side = own.map(|(_, side)| side);
        // The largest gap along a side that cannot hold it, because something is there.
        let covered = self.shape.sides.iter().filter(|side| !side.is_open);
        let covered = covered.filter(|side| own_side.is_none_or(|own| !own.goes_on_over(side)));
        let mut covered = covered.map(gap_to).max();
        let mut theirs: Option<(Fine, Fine2, u32)> = None;
        let up = other.along.left();
        for (outward, half, across, key) in [
            (other.along, other.half.x, other.half.y, 0),
            (up, other.half.y, other.half.x, 1),
            (-other.along, other.half.x, other.half.y, 2),
            (-up, other.half.y, other.half.x, 3),
        ] {
            let height = |corner: Fine2| (corner - other.center).dot(outward) - half;
            let corners = self.shape.sides.iter().map(|side| (height(side.start), side.start));
            let Some((gap, corner)) = corners.min_by_key(|(height, _)| *height) else { return };
            if gap > near {
                return;
            }
            let is_beside = (corner - other.center).dot(outward.left()).abs() > across;
            if !is_beside && self.sticks_out(corner, -outward) {
                if theirs.is_none_or(|(most, ..)| gap > most) {
                    theirs = Some((gap, corner, key));
                }
            } else if own_side.is_none_or(|own| !leads_out(-outward, own.outward, own.goes_on)) {
                covered = covered.max(Some(gap));
            }
        }
        let most = own.map(|(gap, _)| gap).max(theirs.map(|(gap, ..)| gap));
        let is_covered = |covered: Fine| {
            covered > -self.shape.deep && most.is_none_or(|most| covered > most + CLEARLY_CLOSER)
        };
        if covered.is_some_and(is_covered) {
            // It only touches where another tile covers this one, and that one holds it.
            return;
        }
        let is_closer = |(gap, ..): &(Fine, Fine2, u32)| {
            own.is_none_or(|(most, _)| *gap > most + CLEARLY_CLOSER)
        };
        if let Some((gap, corner, key)) = theirs.filter(is_closer) {
            let outward = [other.along, up, -other.along, -up];
            let outward = outward.into_iter().zip(0..).find(|(_, place)| *place == key);
            let away = -outward.map_or(other.along, |(outward, _)| outward);
            let key = AT_CORNER | self.place() << 2 | key;
            let point = corner + away * (gap * Fine::ratio(1, 2));
            found.push(Meeting { point, away, gap, key });
        } else if let Some((_, side)) = own {
            side.meet_box(other, near, found);
        }
    }
}

impl BlockSide {
    /// Whether the tile that covers another side goes on with this one. Then what is in both
    /// tiles came in over this side, however little of it is in this tile.
    fn goes_on_over(&self, covered: &BlockSide) -> bool {
        let [before, after] = self.goes_on;
        before && covered.end == self.start || after && covered.start == self.end
    }

    /// Finds where the closest side of a box lies against this one.
    fn meet_box(&self, other: &Solid, near: Fine, found: &mut Vec<Meeting>) {
        let (ends, key) = other.facing(self.outward);
        let ruler = Ruler {
            middle: (self.start + self.end) * Fine::ratio(1, 2),
            outward: self.outward,
            distance: Fine::ZERO,
            half: self.half,
            goes_on: self.goes_on,
        };
        ruler.measure(ends, near, |end, is_cut, point, gap| {
            let is_cut = if is_cut { IS_CUT } else { 0 };
            let key = self.way << 3 | is_cut | key >> 2 | end >> 4;
            found.push(Meeting { point, away: self.outward, gap, key });
        });
    }
}
