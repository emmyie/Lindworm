//! Many boxes, in an order that quickly tells which of them meet another one.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Vec2};

use super::fine::{Fine, Fine2};

/// An upright box, from its lower left corner to its upper right one.
#[derive(Clone, Copy, PartialEq)]
pub struct Area {
    pub low: Fine2,
    pub high: Fine2,
}

/// Two numbers up to here can always be added.
const FAR: Fine = Fine::ratio(1 << 30, 1);

impl Area {
    /// A square that goes this far to each side. What is so large or so far away that its edges
    /// could not be told exactly may be anywhere, so nothing is ever missed.
    pub fn around(center: Fine2, reach: Fine) -> Area {
        if [center.x, center.y, reach].iter().any(|part| part.abs() > FAR) {
            let end = Fine2::new(Fine::MAX, Fine::MAX);
            return Area { low: -end, high: end };
        }
        let reach = Fine2::new(reach, reach);
        Area { low: center - reach, high: center + reach }
    }

    /// The smallest one with two points inside.
    pub fn between(one: Fine2, other: Fine2) -> Area {
        Area { low: one, high: one }.with(Area { low: other, high: other })
    }

    /// Its lower left and its upper right corner, in the smallest steps there are.
    pub fn corners(&self) -> [[i64; 2]; 2] {
        [self.low, self.high].map(|corner| [corner.x.raw(), corner.y.raw()])
    }

    /// Whether they have at least a point in common, be it on their edges.
    pub fn meets(&self, other: &Area) -> bool {
        self.low.x <= other.high.x
            && other.low.x <= self.high.x
            && self.low.y <= other.high.y
            && other.low.y <= self.high.y
    }

    /// An area with both inside.
    pub fn with(self, other: Area) -> Area {
        let (low, high) = (self.low, self.high);
        Area {
            low: Fine2::new(low.x.min(other.low.x), low.y.min(other.low.y)),
            high: Fine2::new(high.x.max(other.high.x), high.y.max(other.high.y)),
        }
    }
}

struct Group<T> {
    around: Area,
    inside: Vec<T>,
}

/// The areas of objects. What is close together is mostly in the same group, and the same
/// group of groups. If the area around a group is too far away, so is all of it.
pub struct Areas(Vec<Group<Group<(Area, EntityId)>>>);

impl Areas {
    /// Each object comes with a place that it is close to, which only decides how quickly
    /// it is found.
    pub fn new(mut objects: Vec<(Vec2, Area, EntityId)>) -> Areas {
        let places = Places::around(objects.iter().map(|(place, ..)| *place));
        objects.sort_by_cached_key(|(place, ..)| places.on_line(*place));
        let areas = objects.into_iter().map(|(_, area, id)| (area, id));
        let small = grouped(areas, |(area, _)| *area);
        Areas(grouped(small, |group| group.around))
    }

    /// Every object whose area meets this one.
    pub fn meeting(&self, area: Area) -> impl Iterator<Item = EntityId> {
        let large = self.0.iter().filter(move |group| group.around.meets(&area));
        let small = large.flat_map(|group| &group.inside);
        let small = small.filter(move |group| group.around.meets(&area));
        let objects = small.flat_map(|group| &group.inside);
        objects.filter(move |(own, _)| own.meets(&area)).map(|(_, id)| *id)
    }
}

/// Puts what follows each other into groups.
fn grouped<T>(items: impl IntoIterator<Item = T>, area: impl Fn(&T) -> Area) -> Vec<Group<T>> {
    let mut items = items.into_iter();
    let mut groups = Vec::new();
    loop {
        let inside: Vec<T> = items.by_ref().take(16).collect();
        let Some(around) = inside.iter().map(&area).reduce(Area::with) else { return groups };
        groups.push(Group { around, inside });
    }
}

/// The part of the world in which some places are.
#[derive(Default)]
struct Places {
    /// Its lower left corner.
    from: [i64; 2],
    /// How many of the lowest bits have to go, so that 32 are enough for the rest. None do if
    /// it is less than 65,536 units wide and high.
    coarse: u32,
}

impl Places {
    fn around(places: impl Iterator<Item = Vec2>) -> Places {
        let places = places.map(|place| [place.x.raw(), place.y.raw()]).map(|place| (place, place));
        let both = places.reduce(|(low, high), (place, _)| {
            let of = |pick: fn(i64, i64) -> i64, one: [i64; 2]| {
                [pick(one[0], place[0]), pick(one[1], place[1])]
            };
            (of(i64::min, low), of(i64::max, high))
        });
        let Some((from, to)) = both else { return Places::default() };
        let side = (to[0] - from[0]).max(to[1] - from[1]).unsigned_abs();
        Places { from, coarse: (u64::BITS - side.leading_zeros()).saturating_sub(32) }
    }

    /// How far along a line a place is that winds through all of it, and fills each square
    /// before it goes on to the next one. This is a Z-order curve: the bits of x and y in
    /// turns.
    fn on_line(&self, place: Vec2) -> u64 {
        let [x, y] = [place.x.raw() - self.from[0], place.y.raw() - self.from[1]];
        with_gaps(x.unsigned_abs() >> self.coarse) | with_gaps(y.unsigned_abs() >> self.coarse) << 1
    }
}

/// The lowest 32 bits of a number with a 0 before each of them.
fn with_gaps(mut bits: u64) -> u64 {
    // Halves move apart, then the halves of those, down to single bits.
    for (way, kept) in [
        (16, 0x0000_FFFF_0000_FFFF),
        (8, 0x00FF_00FF_00FF_00FF),
        (4, 0x0F0F_0F0F_0F0F_0F0F),
        (2, 0x3333_3333_3333_3333),
        (1, 0x5555_5555_5555_5555),
    ] {
        bits = (bits | bits << way) & kept;
    }
    bits
}

#[cfg(test)]
mod tests {
    use lindworm_sim::{Fx, Rng, vec2};

    use super::*;

    #[test]
    fn the_line_fills_a_square_before_the_next_one() {
        let raw = |x, y| Vec2::new(Fx::from_raw(x), Fx::from_raw(y));
        for (x, y) in [(0_i64, 0_i64), (-70_000, 3), (1 << 46, -1 << 46)] {
            let at = |right, up| raw(x + right, y + up);
            let places = [at(0, 0), at(1, 0), at(0, 1), at(1, 1), at(2, 0), at(3, 0), at(2, 1)];
            let all = Places::around(places.into_iter());
            assert_eq!(places.map(|place| all.on_line(place)), [0, 1, 2, 3, 4, 5, 6]);
        }
        let ends = [Vec2::new(Fx::MIN, Fx::MIN), Vec2::new(Fx::MAX, Fx::MAX)];
        let all = Places::around(ends.into_iter());
        assert_eq!(ends.map(|place| all.on_line(place)), [0, u64::MAX]);
    }

    #[test]
    fn it_finds_exactly_the_areas_that_meet() {
        let mut random = Rng::new(5, 0);
        for count in [0, 1, 15, 16, 17, 256, 257, 1000] {
            let mut some = |id: u32| {
                let side = |random: &mut Rng| random.between(Fx::int(-50), Fx::int(50));
                let place = Vec2::new(side(&mut random), side(&mut random));
                let most = if random.below(50) == 0 { 100 } else { 2 };
                let reach = random.between(Fx::ZERO, Fx::int(most));
                let area = Area::around(place.into(), reach.into());
                (place, area, EntityId::from_bits(id.into()))
            };
            let objects: Vec<_> = (0..count).map(&mut some).collect();
            let areas = Areas::new(objects.clone());
            for number in 0..100 {
                let (_, area, _) = some(number);
                let mut found: Vec<EntityId> = areas.meeting(area).collect();
                found.sort();
                let all = objects.iter().filter(|(_, own, _)| own.meets(&area));
                assert_eq!(found, all.map(|(_, _, id)| *id).collect::<Vec<_>>());
            }
        }
        let [first, next, last] = [vec2!(0, 0), vec2!(2, 0), vec2!(2.01, 0)]
            .map(|place| Area::around(place.into(), Fine::ONE));
        assert!(first.meets(&next) && next.meets(&first), "they share an edge");
        assert!(!first.meets(&last) && !last.meets(&first));
    }
}
