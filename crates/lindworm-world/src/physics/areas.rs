//! Many boxes, in an order that quickly tells which of them meet another one.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2};

use super::fine::{Fine, Fine2};

/// An upright box, from its lower left corner to its upper right one.
#[derive(Clone, Copy)]
pub struct Area {
    low: Fine2,
    high: Fine2,
}

impl Area {
    /// A square that goes this far to each side.
    pub fn around(center: Fine2, reach: Fine) -> Area {
        let reach = Fine2::new(reach, reach);
        Area { low: center - reach, high: center + reach }
    }

    /// The smallest one with two points inside.
    pub fn between(one: Fine2, other: Fine2) -> Area {
        Area { low: one, high: one }.with(Area { low: other, high: other })
    }

    /// Whether they have at least a point in common, be it on their edges.
    fn meets(&self, other: &Area) -> bool {
        self.low.x <= other.high.x
            && other.low.x <= self.high.x
            && self.low.y <= other.high.y
            && other.low.y <= self.high.y
    }

    /// An area with both inside.
    fn with(self, other: Area) -> Area {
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
        objects.sort_by_cached_key(|(place, ..)| on_line(*place));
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

/// How far along a line a place is that winds through the whole world, and fills each square
/// before it goes on to the next one. This is a Z-order curve: the bits of x and y in turns.
fn on_line(place: Vec2) -> u64 {
    with_gaps(place.x) | with_gaps(place.y) << 1
}

/// The bits of a number with a 0 before each of them.
fn with_gaps(value: Fx) -> u64 {
    // Counted from the edge of the world, because nothing is below zero then.
    let mut bits = u64::from(value.raw().cast_unsigned() ^ 1 << 31);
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
    use lindworm_sim::{Rng, vec2};

    use super::*;

    #[test]
    fn the_line_fills_a_square_before_the_next_one() {
        let raw = |x, y| Vec2::new(Fx::from_raw(x), Fx::from_raw(y));
        let first = on_line(raw(0, 0));
        let places = [raw(1, 0), raw(0, 1), raw(1, 1), raw(2, 0), raw(3, 0), raw(2, 1)];
        assert_eq!(places.map(|place| on_line(place) - first), [1, 2, 3, 4, 5, 6]);
        assert_eq!(on_line(Vec2::new(Fx::MIN, Fx::MIN)), 0);
        assert_eq!(on_line(Vec2::new(Fx::MAX, Fx::MAX)), u64::MAX);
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
