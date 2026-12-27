//! Finds the pairs of parts that could touch in this tick.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use lindworm_crew::{each, each_block};
use lindworm_sim::EntityId;

use super::area::Area;
use super::convex::Convex;
use super::fine::{Fine, Fine2};
use super::hung::Hung;
use super::list::{List, sorted_by_number};
use super::one_way::lies_on;
use super::sleep;
use super::solver::{Grip, NEAR, Pair, Part, STEPS};
use super::surface::Maps;
use super::sweep::Sweep;
use super::tick::Tick;
use super::touches::Hold;

/// So many pairs are worth a thread of their own when they are looked at more closely.
const PAIRS: u32 = 256;

/// What a block of the sweep found.
#[derive(Default)]
struct Overlaps {
    pairs: Vec<[u32; 2]>,
    /// Those of them with a sleeping body that the other one could get to.
    near_sleepers: Vec<([u32; 2], EntityId)>,
}

impl Tick {
    /// The pairs of parts that overlap, without most of the tiles, and the sleeping bodies that
    /// something gets to.
    pub fn find_overlaps(self, holds: &[Hold]) -> (Tick, Vec<[u32; 2]>, BTreeSet<EntityId>) {
        let sweep = Sweep::new(&self.areas);
        let blocks = sweep.blocks();
        let ((tick, _), overlaps) = each((self, sweep), blocks, blocks, |(tick, sweep), block| {
            let mut found = Overlaps::default();
            sweep.look_in(block, &tick.areas, |one, other| {
                tick.look_at_pair(one, other, &mut found)
            });
            found
        });
        let mut found = Vec::new();
        let mut near_sleepers = Vec::new();
        for overlaps in overlaps {
            found.extend(overlaps.pairs);
            near_sleepers.extend(overlaps.near_sleepers);
        }
        let before = found.len();
        let tick = tick.find_tiles(Maps::Asleep, &mut found);
        let of_tiles = found.iter().skip(before).copied();
        near_sleepers.extend(of_tiles.filter_map(|pair| Some((pair, tick.gets_to_sleeper(pair)?))));
        let mut hit = tick.hit_of(&near_sleepers, holds);
        let tick = tick.hit_by_maps(holds, &mut hit);
        (tick, found, hit)
    }

    /// The sleeping bodies of these pairs that are hit.
    fn hit_of(&self, near: &[([u32; 2], EntityId)], holds: &[Hold]) -> BTreeSet<EntityId> {
        if near.is_empty() {
            return BTreeSet::new();
        }
        let hung = self.hung(holds);
        let is_hit = |pair: [u32; 2]| self.is_solid(pair, &hung) && self.is_stopped(pair);
        near.iter().filter(|(pair, _)| is_hit(*pair)).map(|(_, id)| *id).collect()
    }

    /// Adds the sleeping bodies that a map which moves gets to. Its tiles are only borrowed
    /// for this, and are made again with all others.
    fn hit_by_maps(self, holds: &[Hold], hit: &mut BTreeSet<EntityId>) -> Tick {
        let count = self.solver.parts.count();
        let mut found = Vec::new();
        let mut tick = self.find_tiles(Maps::Moving, &mut found);
        let near = found.into_iter().filter_map(|pair| Some((pair, tick.gets_to_sleeper(pair)?)));
        let near: Vec<_> = near.collect();
        hit.extend(tick.hit_of(&near, holds));
        while tick.solver.parts.count() > count {
            tick.solver.parts.pop();
        }
        tick
    }

    fn look_at_pair(&self, one: u32, other: u32, found: &mut Overlaps) {
        let pair = [one.min(other), one.max(other)];
        let [a, b] = pair.map(|part| &self.solver.parts[part]);
        let is_same = a.object == b.object || a.mover == b.mover && a.mover != 0;
        if is_same || self.known.is_known([a, b]) || self.goes_through([a, b]) {
            return;
        }
        let is_plain = a.is_plain && b.is_plain;
        if is_plain || self.world.agree([a.object, b.object]) {
            found.pairs.push(pair);
            found.near_sleepers.extend(self.gets_to_sleeper(pair).map(|sleeper| (pair, sleeper)));
        }
    }

    /// A rope goes through other ropes, and through what its far end is tied to.
    fn goes_through(&self, [a, b]: [&Part; 2]) -> bool {
        let tied = |link: &Part, other: &Part| {
            let rope = || self.world.rope.get(link.object);
            link.link > 0 && rope().is_some_and(|rope| rope.to == Some(other.object))
        };
        a.link > 0 && b.link > 0 || tied(a, b) || tied(b, a)
    }

    /// Takes a closer look at all that overlaps, and at the tiles close to it.
    pub fn find_pairs(self, holds: &[Hold], mut found: Vec<[u32; 2]>) -> Tick {
        let mut tick = self.find_tiles(Maps::Awake, &mut found);
        let found = in_order(&found, &tick.solver.parts);
        // Whatever meets a form with corners of its own has to be one as well.
        let parts = &tick.solver.parts;
        let is_convex = |pair: &[u32; 2]| pair.iter().any(|part| parts[*part].convex.is_some());
        let convex: List<bool> = found.iter().map(is_convex).collect();
        for (pair, _) in found.iter().zip(convex.iter()).filter(|(_, is_convex)| **is_convex) {
            for part in pair {
                let part = &mut tick.solver.parts[*part];
                if part.convex.is_none() {
                    part.convex = Some(part.as_convex(&tick.solver.shapes));
                }
            }
        }
        let count = found.count();
        let hung = tick.hung(holds);
        let data = (tick, found, convex, hung);
        let ((mut tick, ..), pairs) =
            each_block(data, count, PAIRS, |(tick, found, convex, hung), some| {
                let pair = |number: u32| tick.pair(found[number], convex[number], hung);
                some.filter_map(pair).collect::<Vec<Pair>>()
            });
        tick.solver.pairs.extend(pairs.into_iter().flatten());
        tick
    }

    /// Nothing for two parts that would stop each other, but do not because of a platform.
    fn pair(&self, parts: [u32; 2], is_convex: bool, hung: &Hung) -> Option<Pair> {
        let objects = parts.map(|part| self.solver.parts[part].object);
        let is_solid = self.is_solid(parts, hung) && !self.world.pass(objects);
        if is_solid && !self.is_stopped(parts) {
            return None;
        }
        let up = if is_solid { self.up_of(parts) } else { None };
        let (can_move, touch, is_held) = (self.can_move(parts), None, false);
        Some(Pair { parts, is_solid, is_convex, can_move, up, touch, is_held })
    }

    fn hung(&self, holds: &[Hold]) -> Hung {
        let apart = holds.iter().filter(|hold| !self.world.collide(hold.object, hold.kind));
        Hung::new(apart, &self.movers, &self.solver.movers)
    }

    /// Whether anything can push one of two parts.
    fn can_move(&self, parts: [u32; 2]) -> bool {
        let movers = parts.map(|part| self.solver.parts[part].mover);
        movers.iter().any(|mover| self.solver.movers[*mover].is_loose())
    }

    /// Whether two parts stop each other, apart from platforms.
    fn is_solid(&self, parts: [u32; 2], hung: &Hung) -> bool {
        let [a, b] = parts.map(|part| &self.solver.parts[part]);
        let hangs = |a: &Part, b: &Part| hung.on(a.mover, b.object, b.mover);
        a.is_solid && b.is_solid && self.can_move(parts) && !hangs(a, b) && !hangs(b, a)
    }

    /// The sleeping body in a pair, if the other one is quick enough to get there in this tick.
    /// What is calm wakes nothing before it touches it, or two neighbors would keep each other
    /// awake forever.
    fn gets_to_sleeper(&self, parts: [u32; 2]) -> Option<EntityId> {
        let [a, b] = parts.map(|part| &self.solver.parts[part]);
        let (sleeper, own, other) = match (a.sleeper, b.sleeper) {
            (Some(sleeper), None) => (sleeper, b, a),
            (None, Some(sleeper)) => (sleeper, a, b),
            _ => return None,
        };
        let movers = &self.solver.movers;
        let mover = &movers[own.mover];
        if own.mover == 0 || mover.is_slower(sleep::CALM, own.reach) {
            return None;
        }
        let area = |part: &Part, room: Fine| {
            let solid = part.solid(movers);
            let reach = solid.reach() + Fine2::new(room, room);
            Area::between(solid.center - reach, solid.center + reach)
        };
        let way = mover.haste(own.reach) * Fine::ratio(i64::from(STEPS) + 1, 1);
        area(own, way + NEAR).meets(&area(other, Fine::ZERO)).then_some(sleeper)
    }

    /// Where the first of two parts has to be pushed if they meet, or nothing if that can be
    /// anywhere.
    fn up_of(&self, parts: [u32; 2]) -> Option<Fine2> {
        let [a, b] = parts.map(|part| &self.solver.parts[part]);
        let up = |part: &Part| part.solid(&self.solver.movers).along.left();
        match (a.is_platform, b.is_platform) {
            (_, true) => Some(up(b)),
            (true, false) => Some(-up(a)),
            (false, false) => None,
        }
    }

    /// Whether two solid parts stop each other, which a platform only does with what is above
    /// it. Tiles have been asked before.
    fn is_stopped(&self, parts: [u32; 2]) -> bool {
        let [a, b] = parts.map(|part| &self.solver.parts[part]);
        let is_open = |part: &Part| !part.is_platform || part.tile.is_some();
        if is_open(a) && is_open(b) {
            return true;
        }
        let is_held = Grip::is_any(&self.touches.grips, [a.object, b.object]);
        let is_over = |platform: &Part, other: &Part| {
            let form = || platform.outline(&self.solver.shapes);
            is_open(platform) || self.lies_on(platform, &form(), other, is_held)
        };
        is_over(a, b) && is_over(b, a)
    }

    /// `form` is that of the platform, seen from its middle.
    pub fn lies_on(&self, platform: &Part, form: &Convex, other: &Part, is_held: bool) -> bool {
        let movers = &self.solver.movers;
        let (own, its) = (&movers[platform.mover], &movers[other.mover]);
        if its.falls_through {
            return false;
        }
        let solid = platform.solid(movers);
        let other = other.outline(&self.solver.shapes).placed(&other.solid(movers));
        lies_on((&form.placed(&solid), own), solid.along.left(), (&other, its), is_held)
    }
}

/// Puts pairs in the order of their objects, which is the one that grips have to be in. Those of
/// the same two objects are in the order of their parts.
///
/// Parts are in the order of their objects already, apart from tiles, which are always the second
/// of a pair. So each pair gets to its first object by counting, and then has very few others to
/// be compared with.
fn in_order(found: &[[u32; 2]], parts: &List<Part>) -> List<[u32; 2]> {
    // The first part of the same object, for each part.
    let (mut firsts, mut last): (List<u32>, Option<EntityId>) = (List::new(), None);
    for (number, part) in (0..).zip(parts.iter()) {
        let is_next = last != Some(part.object);
        firsts.push(if is_next { number } else { firsts[number - 1] });
        last = Some(part.object);
    }
    let number = |pair: &[u32; 2]| firsts[pair[0]];
    let key = |pair: &[u32; 2]| (parts[pair[1]].object, *pair);
    sorted_by_number(found, parts.count(), number, key).into_iter().collect()
}
