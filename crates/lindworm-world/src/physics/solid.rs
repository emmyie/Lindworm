use alloc::vec::Vec;

use super::fine::{Fine, Fine2};

/// How much closer a side of the second box has to be before it is used instead
/// of one of the first. Without it, two sides could take turns.
pub const CLEARLY_CLOSER: Fine = Fine::ratio(1, 1000);

/// How far a side reaches over its end if another tile goes on with it there. Without
/// it, something round exactly between the two could be next to both of them because of
/// how places are rounded, and fall through.
pub const SEAM: Fine = Fine::ratio(1, 1000);

/// A collider at its place in the world.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub center: Fine2,
    /// Where its right side points.
    pub along: Fine2,
    /// Half the width and height. Both are the radius if it is round.
    pub half: Fine2,
    pub is_round: bool,
}

/// A point where two solids touch, or almost do.
#[derive(Clone, Copy, Debug)]
pub struct Meeting {
    pub point: Fine2,
    /// From the second solid toward the first, with length 1.
    pub away: Fine2,
    /// The distance between them. Below zero, they overlap.
    pub gap: Fine,
    /// Which sides and corners meet. It stays the same while they do. It is zero
    /// for circles. For two boxes, these bits are set:
    ///
    /// - 1: the side that the contact is measured from belongs to the second box.
    /// - 2: that side is a top or bottom, and not a left or right.
    /// - 4: it faces down or left, as its own box sees it.
    /// - 8: the side of the other box that lies against it is a top or bottom.
    /// - 16: the point is at the second end of that side.
    ///
    /// Tiles and other forms have numbers of their own.
    pub key: u32,
}

/// The side of a box that is closest to another box.
struct Side {
    gap: Fine,
    /// Away from the box.
    outward: Fine2,
    /// From the middle of the box to this side, and from there to its ends.
    distance: Fine,
    half: Fine,
    key: u32,
}

/// A side that something can lie against.
pub struct Ruler {
    /// Where its middle is, once it is moved outward by `distance`.
    pub middle: Fine2,
    pub outward: Fine2,
    pub distance: Fine,
    /// Half of its length.
    pub half: Fine,
    /// Whether the side of another tile goes on with it, at the right end and at the left
    /// one. What sticks out there belongs to that tile.
    pub goes_on: [bool; 2],
}

impl Ruler {
    /// Finds where the side of a box lies against this one, if its two ends are here.
    /// Both ends that are close enough are given to `found`, with their gaps. An end
    /// that sticks out is cut off, or left out if another tile goes on there. So a floor
    /// holds a box at its two ends, like one large box would. The first number is 0 or 16,
    /// for the end, and the second one tells whether it was cut off.
    pub fn measure(
        &self,
        ends: [Fine2; 2],
        near: Fine,
        mut found: impl FnMut(u32, bool, Fine2, Fine),
    ) {
        let across = self.outward.left();
        let at = ends.map(|end| (end - self.middle).dot(across));
        let [low, high] =
            [-self.half - further(self.goes_on[0]), self.half + further(self.goes_on[1])];
        if at.iter().all(|at| *at > high) || at.iter().all(|at| *at < low) {
            return;
        }
        // Sides that only meet end to end do not hold each other. That is a corner, and what
        // goes past it must not catch there.
        let [first, last] = [at[0].min(at[1]), at[0].max(at[1])];
        let overlap = last.min(high) - first.max(low);
        if overlap <= SEAM && overlap < last - first {
            return;
        }
        for (end, own, start, stop) in [(0, at[0], ends[0], ends[1]), (16, at[1], ends[1], ends[0])]
        {
            let cut = own.clamp(low, high) - own;
            let point = if cut == Fine::ZERO {
                start
            } else {
                // It sticks out over the end of the side.
                start + (stop - start) * cut.over((stop - start).dot(across))
            };
            let gap = (point - self.middle).dot(self.outward) - self.distance;
            let (is_cut, goes_on) = match cut {
                Fine::ZERO => (false, false),
                cut if cut > Fine::ZERO => (true, self.goes_on[0]),
                _ => (true, self.goes_on[1]),
            };
            if gap <= near && !goes_on {
                found(end, is_cut, point - self.outward * half(gap), gap);
            }
        }
    }
}

impl Solid {
    /// How far a box reaches from its middle in this direction.
    pub fn reach_along(&self, way: Fine2) -> Fine {
        self.half.x * self.along.dot(way).abs() + self.half.y * self.along.left().dot(way).abs()
    }

    /// The two ends of the side of a box that lies against another side, which points
    /// `outward`. The number is 8 for a top or bottom.
    pub fn facing(&self, outward: Fine2) -> ([Fine2; 2], u32) {
        let turned = outward.turned_back(self.along);
        let (facing, to_side, to_end, key) = if turned.x.abs() > turned.y.abs() {
            (self.along * -sign(turned.x), self.half.x, self.half.y, 0)
        } else {
            (self.along.left() * -sign(turned.y), self.half.y, self.half.x, 8)
        };
        let middle = self.center + facing * to_side;
        ([1, -1].map(|end| middle + facing.left() * (to_end * Fine::ratio(end, 1))), key)
    }

    /// Half the width and height of an upright box around it.
    pub fn reach(&self) -> Fine2 {
        if self.is_round {
            return self.half;
        }
        let (x, y) = (self.along.x.abs(), self.along.y.abs());
        Fine2::new(self.half.x * x + self.half.y * y, self.half.x * y + self.half.y * x)
    }

    /// Every point where they are at most `near` apart, which are two at most.
    pub fn meet(&self, other: &Solid, near: Fine, found: &mut Vec<Meeting>) {
        let single = match (self.is_round, other.is_round) {
            (true, true) => self.circle_and_circle(other),
            (true, false) => self.circle_and_box(other),
            (false, true) => {
                let meeting = other.circle_and_box(self);
                Meeting { away: -meeting.away, ..meeting }
            }
            (false, false) => return self.box_and_box(other, near, found),
        };
        if single.gap <= near {
            found.push(single);
        }
    }

    /// How far a point is away from it. Zero inside of it.
    pub fn distance_to(&self, point: Fine2) -> Fine {
        let point = Solid { center: point, along: Fine2::RIGHT, half: Fine2::ZERO, is_round: true };
        let meeting =
            if self.is_round { point.circle_and_circle(self) } else { point.circle_and_box(self) };
        meeting.gap.max(Fine::ZERO)
    }

    fn circle_and_circle(&self, other: &Solid) -> Meeting {
        let offset = self.center - other.center;
        let distance = offset.length();
        let away = unit(offset, distance);
        let gap = distance - self.half.x - other.half.x;
        let point = other.center + away * (other.half.x + half(gap));
        Meeting { point, away, gap, key: 0 }
    }

    fn circle_and_box(&self, other: &Solid) -> Meeting {
        let radius = self.half.x;
        let inner = (self.center - other.center).turned_back(other.along);
        let closest = Fine2::new(
            inner.x.clamp(-other.half.x, other.half.x),
            inner.y.clamp(-other.half.y, other.half.y),
        );
        let offset = inner - closest;
        let distance = offset.length();
        let (closest, away, gap) = if distance > Fine::ZERO {
            (closest, unit(offset, distance), distance - radius)
        } else {
            // The middle of the circle is inside the box: leave by the nearest side.
            let (x, y) = (other.half.x - inner.x.abs(), other.half.y - inner.y.abs());
            if x < y {
                let away = Fine2::RIGHT * sign(inner.x);
                (Fine2::new(other.half.x * away.x, inner.y), away, -x - radius)
            } else {
                let away = Fine2::UP * sign(inner.y);
                (Fine2::new(inner.x, other.half.y * away.y), away, -y - radius)
            }
        };
        let point = other.center + closest.turned(other.along);
        Meeting { point, away: away.turned(other.along), gap, key: 0 }
    }

    fn box_and_box(&self, other: &Solid, near: Fine, found: &mut Vec<Meeting>) {
        let (own, others) = (self.closest_side(other), other.closest_side(self));
        if own.gap > near || others.gap > near {
            return;
        }
        if others.gap > own.gap + CLEARLY_CLOSER {
            other.meet_at_side(self, &others, near, |meeting| {
                found.push(Meeting { key: meeting.key | 1, ..meeting });
            });
        } else {
            self.meet_at_side(other, &own, near, |meeting| {
                found.push(Meeting { away: -meeting.away, ..meeting });
            });
        }
    }

    fn closest_side(&self, other: &Solid) -> Side {
        let offset = other.center - self.center;
        let side = |axis: Fine2, distance: Fine, half: Fine, key: u32| {
            let toward = offset.dot(axis);
            let reach = other.reach_along(axis);
            let outward = axis * sign(toward);
            let gap = toward.abs() - distance - reach;
            Side { gap, outward, distance, half, key: key | u32::from(toward < Fine::ZERO) << 2 }
        };
        let right = side(self.along, self.half.x, self.half.y, 0);
        let top = side(self.along.left(), self.half.y, self.half.x, 2);
        if right.gap > top.gap { right } else { top }
    }

    /// Finds where the side of another box lies against `side` of this one.
    /// `away` points to the other box.
    fn meet_at_side(&self, other: &Solid, side: &Side, near: Fine, mut found: impl FnMut(Meeting)) {
        let (ends, key) = other.facing(side.outward);
        let Side { outward, distance, half, .. } = *side;
        let goes_on = [false; 2];
        let ruler = Ruler { middle: self.center, outward, distance, half, goes_on };
        ruler.measure(ends, near, |end, _, point, gap| {
            found(Meeting { point, away: side.outward, gap, key: side.key | key | end });
        });
    }
}

/// Whether a point is over a side and not over its ends. `along` is how far it is from the
/// start, `half` is half of the length, and `goes_on` is that of a [`Corner`].
///
/// [`Corner`]: super::convex::Corner
pub fn is_over(along: Fine, half: Fine, goes_on: [bool; 2]) -> bool {
    let [before, after] = goes_on.map(further);
    along > -before && along < half + half + after
}

/// Whether what goes this way out of a tile leaves it over the same side of the floor or
/// wall, which points `outward`. It may also go along the side, and even a little inward,
/// if another tile goes on with it there.
pub fn leads_out(way: Fine2, outward: Fine2, goes_on: [bool; 2]) -> bool {
    let [before, after] = goes_on;
    let is_forward = way.dot(outward.left()) > Fine::ZERO;
    let goes_on = if is_forward { after } else { before };
    way.dot(outward) > if goes_on { -Fine::ratio(1, 2) } else { Fine::ZERO }
}

/// How far a side reaches over its end.
fn further(goes_on: bool) -> Fine {
    if goes_on { SEAM } else { Fine::ZERO }
}

fn half(value: Fine) -> Fine {
    value * Fine::ratio(1, 2)
}

/// Zero counts as positive.
fn sign(value: Fine) -> Fine {
    if value < Fine::ZERO { -Fine::ONE } else { Fine::ONE }
}

/// Two circles with the same middle leave each other upward and downward.
pub fn unit(offset: Fine2, length: Fine) -> Fine2 {
    if length == Fine::ZERO {
        return Fine2::UP;
    }
    Fine2::new(offset.x.over(length), offset.y.over(length))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lindworm_sim::{Angle, Vec2, fx, vec2};

    fn solid(center: Vec2, half: Vec2, degrees: i32, is_round: bool) -> Solid {
        let along = Angle::degrees(degrees).direction().into();
        Solid { center: center.into(), along, half: half.into(), is_round }
    }

    /// The gaps, and the direction away from the second.
    fn meet(a: &Solid, b: &Solid) -> (Vec<Fine>, Vec2) {
        let mut found = Vec::new();
        a.meet(b, Fine::ZERO, &mut found);
        let away = found.first().map_or(Vec2::ZERO, |meeting| meeting.away.to_vec());
        (found.iter().map(|meeting| meeting.gap).collect(), away)
    }

    #[test]
    fn boxes_meet_at_the_closest_side() {
        let wall = solid(vec2!(0, 0), vec2!(4, 1), 0, false);
        let on_top = solid(vec2!(3, 1.75), vec2!(1, 1), 0, false);
        let quarter = -Fine::ratio(1, 4);
        assert_eq!(meet(&on_top, &wall), (Vec::from([quarter; 2]), vec2!(0, 1)));
        assert_eq!(meet(&wall, &on_top), (Vec::from([quarter; 2]), vec2!(0, -1)));
        let beside = solid(vec2!(-4.5, 0), vec2!(1, 1), 0, false);
        assert_eq!(meet(&beside, &wall), (Vec::from([-Fine::ratio(1, 2); 2]), vec2!(-1, 0)));
        let above = solid(vec2!(0, 2.1), vec2!(1, 1), 0, false);
        assert_eq!(meet(&above, &wall).0, []);
    }

    #[test]
    fn a_turned_box_only_reaches_its_corners() {
        let turned = solid(vec2!(0, 0), vec2!(1, 1), 45, false);
        let near_corner = solid(vec2!(1.5, 1.5), vec2!(0.5, 0.5), 0, false);
        assert_eq!(meet(&near_corner, &turned).0, []);
        let at_tip = solid(vec2!(1.75, 0), vec2!(0.5, 0.5), 0, false);
        let (gaps, away) = meet(&at_tip, &turned);
        assert_eq!((gaps.len(), away), (1, vec2!(1, 0)));
    }

    #[test]
    fn circles_leave_boxes_straight_away_from_the_side() {
        let ramp = solid(vec2!(0, 0), vec2!(4, 0.5), 45, false);
        let ball = solid(vec2!(0, 1), vec2!(0.5, 0.5), 0, true);
        let (_, away) = meet(&ball, &ramp);
        assert!((away.x + away.y).abs() < fx!(0.001) && away.y > fx!(0.7), "{away:?}");
        let (_, back) = meet(&ramp, &ball);
        assert_eq!(back, -away);
        let inside = solid(vec2!(0.5, 0), vec2!(0.1, 0.1), 0, true);
        let block = solid(vec2!(0, 0), vec2!(1, 3), 0, false);
        assert_eq!(
            meet(&inside, &block),
            (Vec::from([-Fine::ratio(1, 2) - inside.half.x]), vec2!(1, 0))
        );
    }
}
