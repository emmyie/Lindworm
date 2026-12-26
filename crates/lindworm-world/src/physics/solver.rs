//! Finds the pushes that keep solid things apart and hinges together.
//!
//! Every tick is split into small steps. In each of them, all pushes are worked
//! out one after the other, starting from those of the step before. The pushes
//! are a little soft, which keeps piles calm. This is the "soft step" method
//! from <https://box2d.org/posts/2024/02/solver2d/>.
//!
//! This is about single pushes. [`steps`](super::steps) has the order in which they are worked
//! out, on several threads.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, hash_fields};

use super::block::Block;
use super::convex::Convex;
use super::fine::{Fine, Fine2};
use super::list::List;
use super::live::Live;
use super::one_way::UPWARD;
use super::shapes::{InCell, Shapes};
use super::solid::{Meeting, Solid};
use super::steps::Room;
use crate::TICKS_PER_SECOND;

/// Small steps per tick.
pub const STEPS: u32 = 4;
const STEPS_PER_SECOND: Fine = Fine::ratio(TICKS_PER_SECOND as i64 * STEPS as i64, 1);
pub const STEP: Fine = Fine::ONE.over(STEPS_PER_SECOND);
const TICK: Fine = Fine::ratio(1, TICKS_PER_SECOND as i64);

/// Solid things that are this close count as touching.
pub const TOUCHING: Fine = Fine::ratio(1, 200);

/// Things that are further apart than they can move in a step, and than this,
/// are not looked at.
pub const NEAR: Fine = Fine::ratio(1, 50);

/// The fastest way out of something, in units per second.
const FASTEST_WAY_OUT: Fine = Fine::ratio(4, 1);

/// Slower hits do not bounce, so that things come to rest.
const SLOWEST_BOUNCE: Fine = Fine::ratio(1, 2);

pub const FASTEST: Fine = Fine::ratio(2000, 1);

/// Contacts of the same sides and corners are one if they are this close. Those of a map
/// can also be far apart, because all of its tiles have the same sides.
const SAME_PLACE: Fine = Fine::ratio(1, 500);

/// How strongly pushes correct something that is out of place.
struct Softness {
    /// The part of a distance that is made up for in a second.
    rate: Fine,
    /// How much of the push that is still needed gets added.
    share: Fine,
    /// How much of the push that is there already is let go.
    leak: Fine,
}

impl Softness {
    /// Acts like a spring with this many swings per second. `calm` is how
    /// strongly it is held back, where 1 is just enough to not swing over.
    const fn new(swings: i64, calm: i64) -> Softness {
        let speed = Fine::TURN.times(Fine::ratio(swings, 1));
        let step = STEP.times(speed);
        let a = Fine::ratio(2 * calm, 1).plus(step);
        let b = step.times(a);
        let leak = Fine::ONE.over(Fine::ONE.plus(b));
        Softness { rate: speed.over(a), share: b.times(leak), leak }
    }
}

// 60 swings per second are a quarter of the small steps in a second, which they can
// still follow. The calm of 10 for contacts and 2 for pins is what Box2D starts with.
const CONTACT: Softness = Softness::new(60, 10);
const PIN: Softness = Softness::new(60, 2);

/// Something with a body. The first one in a list stands for everything that has
/// none, and never moves.
#[derive(Clone, Default)]
pub struct Mover {
    /// The middle, which it turns around.
    pub position: Fine2,
    /// Its angle, where 2^32 is a full turn.
    pub turn: u32,
    pub velocity: Fine2,
    /// Radians per second.
    pub spin: Fine,
    /// How easily it is pushed and turned. Zero, if not at all.
    pub lightness: Fine,
    pub turn_lightness: Fine,
    pub gravity: Fine,
    pub drag: Fine,
    pub bounce: Fine,
    /// Where its right side points.
    pub along: Fine2,
    /// Whether it has no body, and a tween or a rule moves it.
    pub is_driven: bool,
    /// Whether it gets down through platforms.
    pub falls_through: bool,
    /// For how many ticks it has hardly moved.
    pub calm: u8,
}

/// A collider that belongs to a mover.
#[derive(Clone, PartialEq)]
pub struct Part {
    pub object: EntityId,
    pub mover: u32,
    /// Seen from the middle of the mover.
    pub offset: Fine2,
    /// How far it reaches out from there.
    pub reach: Fine,
    pub turn: u32,
    pub half: Fine2,
    pub is_round: bool,
    pub is_solid: bool,
    /// Whether it only stops what comes from above.
    pub is_platform: bool,
    /// Whether its collider or map says nothing about layers.
    pub is_plain: bool,
    /// The root of its friction. Two of them make the friction of a contact.
    pub grip: Fine,
    /// For a tile, which one it is. It is always the second of a pair.
    pub tile: Option<InCell>,
    /// For everything that is neither a box nor a circle nor a tile: its form inside of
    /// that box. Whatever meets one of these also has it.
    pub convex: Option<Convex>,
    /// The body that it belongs to, if that sleeps.
    pub sleeper: Option<EntityId>,
}

/// Two parts that could meet during the tick.
pub struct Pair {
    pub parts: [u32; 2],
    /// Whether they stop each other. If not, touches are only noticed.
    pub is_solid: bool,
    /// Whether one of them is neither a box nor a circle nor a tile.
    pub is_convex: bool,
    /// Whether one of them has a body. If not, they are only looked at once in a tick.
    pub can_move: bool,
    /// If one of them only stops what is above it: where the first has to be pushed.
    pub up: Option<Fine2>,
    /// Set once they touched: from the second toward the first.
    pub touch: Option<Fine2>,
    /// Whether they stopped each other or were about to.
    pub is_held: bool,
}

/// Keeps a point of one mover at a point of another.
#[derive(Clone)]
pub struct Pin {
    pub movers: [u32; 2],
    /// Seen from the middle of each mover.
    pub points: [Fine2; 2],
    /// The difference of their angles that the spring turns back to.
    pub rest: u32,
    /// Swings per second.
    pub spring: Fine,
    /// The push that kept it in place in the last step.
    pub push: Fine2,
}

/// The push in a contact, which is a good first guess for the next tick.
#[derive(Clone)]
pub struct Grip {
    objects: [EntityId; 2],
    key: u32,
    push: Fine,
    rub: Fine,
}
hash_fields!(Grip { objects, key, push, rub });

impl Grip {
    pub fn objects(&self) -> [EntityId; 2] {
        self.objects
    }

    /// Whether these two objects held each other in the last tick. The grips are sorted.
    pub fn is_any(grips: &[Grip], objects: [EntityId; 2]) -> bool {
        grips.binary_search_by_key(&objects, |grip| grip.objects).is_ok()
    }

    /// Those of these two objects. They are sorted by their objects, though not by their keys.
    pub fn between(grips: &[Grip], objects: [EntityId; 2]) -> &[Grip] {
        let start = grips.partition_point(|grip| grip.objects < objects);
        let own = &grips[start..];
        let count = own.iter().take_while(|grip| grip.objects == objects).count();
        &own[..count]
    }
}

/// Where two movers meet in one of the small steps.
pub struct Contact {
    key: u32,
    movers: [u32; 2],
    /// From the middle of each mover to the contact.
    arms: [Fine2; 2],
    pub away: Fine2,
    gap: Fine,
    friction: Fine,
    bounce: Fine,
    /// How fast they moved apart before the contact pushed.
    speed_before: Fine,
    /// How much push a change of speed takes, straight and sideways.
    weights: [Fine; 2],
    push: Fine,
    rub: Fine,
}

#[derive(Default)]
pub struct Solver {
    pub movers: List<Mover>,
    pub parts: List<Part>,
    pub pairs: List<Pair>,
    pub pins: List<Pin>,
    /// Which parts of tiles are solid.
    pub shapes: Shapes,
    /// Only memory for the next tick.
    pub room: Room,
}

impl Mover {
    /// What everything belongs to that does not move.
    pub fn still() -> Mover {
        Mover { along: Fine2::RIGHT, ..Mover::default() }
    }

    /// Where a point is, seen from its middle and turned with it.
    pub fn inner(&self, point: Fine2) -> Fine2 {
        (point - self.position).turned_back(self.along)
    }

    /// How far it comes in this tick, if that is known before.
    pub fn way(&self) -> Fine2 {
        if self.is_driven { self.velocity * TICK } else { Fine2::ZERO }
    }

    /// Whether anything can push it.
    pub fn is_loose(&self) -> bool {
        self.lightness > Fine::ZERO
    }

    /// Whether nothing that belongs to it moves as fast as this. `reach` is how far out that is.
    pub fn is_slower(&self, slow: Fine, reach: Fine) -> bool {
        let fastest = self.velocity.x.abs().max(self.velocity.y.abs());
        fastest < slow && self.spin.abs() * reach < slow
    }

    /// How far it can get in one step, for a part that reaches this far out.
    pub fn haste(&self, reach: Fine) -> Fine {
        (self.velocity.x.abs() + self.velocity.y.abs() + self.spin.abs() * reach) * STEP
    }
}

impl Part {
    /// Whether it stops bodies and has none of its own.
    pub fn is_wall(&self) -> bool {
        self.is_solid && self.sleeper.is_none()
    }

    pub fn solid(&self, movers: &List<Mover>) -> Solid {
        self.solid_of(&movers[self.mover])
    }

    /// The same, if it belongs to this mover.
    pub fn solid_of(&self, mover: &Mover) -> Solid {
        self.solid_at(mover.position, mover.along, mover.turn)
    }

    /// The same, if its mover is there and turned like this. `along` belongs to `turn`.
    pub fn solid_at(&self, position: Fine2, along: Fine2, turn: u32) -> Solid {
        let (half, is_round) = (self.half, self.is_round);
        let center = position + self.offset.turned(along);
        let along = Fine2::from_turn(turn.wrapping_add(self.turn));
        Solid { center, along, half, is_round }
    }

    /// The same box, circle or tile as a list of corners.
    pub fn as_convex(&self, shapes: &Shapes) -> Convex {
        match self.tile {
            Some(tile) => shapes.block(tile).convex(),
            None if self.is_round => Convex::circle(self.half.x),
            None => Convex::rect(self.half),
        }
    }

    /// Its corners, whatever form it has.
    pub fn outline(&self, shapes: &Shapes) -> Convex {
        self.convex.clone().unwrap_or_else(|| self.as_convex(shapes))
    }
}

/// How fast the first of two movers leaves the second at a point.
fn speed_between(live: &List<Live>, [a, b]: [u32; 2], arms: [Fine2; 2]) -> Fine2 {
    live[a].speed_at(arms[0]) - live[b].speed_at(arms[1])
}

fn push_apart(live: &List<Live>, [a, b]: [u32; 2], arms: [Fine2; 2], push: Fine2) {
    live[a].nudge(arms[0], push);
    live[b].nudge(arms[1], -push);
}

impl Solver {
    /// Gives back memory that was only needed for an earlier tick.
    pub fn trimmed(self) -> Solver {
        let Solver { movers, parts, pairs, pins, shapes, room } = self;
        Solver {
            movers: movers.trimmed(),
            parts: parts.trimmed(),
            pairs: pairs.trimmed(),
            pins: pins.trimmed(),
            shapes,
            room: room.trimmed(),
        }
    }

    /// Begins with only the mover that stands still.
    pub fn clear(&mut self) {
        let Solver { movers, parts, pairs, pins, shapes: _, room: _ } = self;
        movers.clear();
        parts.clear();
        pairs.clear();
        pins.clear();
        movers.push(Mover::still());
    }

    /// The sleeping body in a pair, if something that is awake touched it.
    pub fn wakes(&self, pair: &Pair) -> Option<EntityId> {
        let parts = pair.parts.map(|part| &self.parts[part]);
        let is_hit = pair.is_solid && pair.touch.is_some() && parts.iter().any(|it| it.mover != 0);
        parts.iter().find_map(|part| part.sleeper).filter(|_| is_hit)
    }

    /// Notices the touches of what no push can move. Call it when everything is where it ends
    /// up, before [`Drive::go_back`](super::driven::Drive::go_back).
    pub fn notice_still(&mut self) {
        let Solver { movers, parts, pairs, shapes, .. } = self;
        let mut meetings = Vec::new();
        for pair in pairs.iter_mut().filter(|pair| !pair.can_move && !pair.is_solid) {
            let own = pair.parts.map(|part| &parts[part]);
            let solids = own.map(|part| part.solid(movers));
            if pair.is_convex {
                let [a, b] = [(own[0], solids[0]), (own[1], solids[1])]
                    .map(|(part, solid)| part.outline(shapes).placed(&solid));
                meet_forms(pair, [&a, &b], Fine::ZERO, &mut meetings);
            } else {
                let block = own[1].tile.map(|tile| shapes.block(tile));
                meet(pair, block, solids, Fine::ZERO, &mut meetings);
            }
            pair.touch = overlap(&meetings);
        }
    }
}

/// Finds out where the two parts of a pair meet, if they are there. `block` is that of the second
/// one, if it is a tile.
pub fn meet(
    pair: &Pair,
    block: Option<Block>,
    [a, b]: [Solid; 2],
    near: Fine,
    meetings: &mut Vec<Meeting>,
) {
    meetings.clear();
    match block {
        Some(block) => block.meet(&b, &a, near, meetings),
        None => a.meet(&b, near, meetings),
    }
    keep_upward(pair, meetings);
}

/// The same for a pair with corners of its own, from the forms of both where they are.
pub fn meet_forms(pair: &Pair, [a, b]: [&Convex; 2], near: Fine, meetings: &mut Vec<Meeting>) {
    meetings.clear();
    a.meet(b, near, false, meetings);
    if !pair.is_solid && meetings.is_empty() {
        a.meet(b, near, true, meetings);
    }
    keep_upward(pair, meetings);
}

/// A platform only stops what is above it.
fn keep_upward(pair: &Pair, meetings: &mut Vec<Meeting>) {
    if let Some(up) = pair.up {
        meetings.retain(|meeting| meeting.away.dot(up) > UPWARD);
    }
}

/// From the second of two parts toward the first, if they are inside of each other.
pub fn overlap(meetings: &[Meeting]) -> Option<Fine2> {
    let mut inside = meetings.iter().filter(|meeting| meeting.gap < Fine::ZERO);
    inside.next().map(|meeting| meeting.away)
}

impl Contact {
    /// `bounces` is how much each of the two movers bounces, and `grips` are those that the same
    /// two objects had in the step before.
    pub fn new(
        parts: [&Part; 2],
        bounces: [Fine; 2],
        meeting: &Meeting,
        live: &List<Live>,
        grips: &[Grip],
    ) -> Contact {
        let movers = parts.map(|part| part.mover);
        let [a, b] = movers.map(|mover| &live[mover]);
        let Meeting { point, away, gap, key } = *meeting;
        let arms = [point - a.position(), point - b.position()];
        let weight = |way| Fine::ONE.over(a.give(arms[0], way) + b.give(arms[1], way));
        let before = grips.iter().find(|grip| grip.key == key);
        Contact {
            key,
            movers,
            arms,
            away,
            gap,
            friction: parts[0].grip * parts[1].grip,
            bounce: bounces[0].max(bounces[1]),
            speed_before: speed_between(live, movers, arms).dot(away),
            weights: [weight(away), weight(away.left())],
            push: before.map_or(Fine::ZERO, |grip| grip.push),
            rub: before.map_or(Fine::ZERO, |grip| grip.rub),
        }
    }

    /// Whether it was found twice, for the same two objects.
    pub fn is_same(&self, other: &Contact) -> bool {
        self.key == other.key && (self.arms[0] - other.arms[0]).length() < SAME_PLACE
    }

    /// Whether the two objects touch here at the end of the step.
    pub fn is_touch(&self) -> bool {
        self.push > Fine::ZERO || self.gap <= TOUCHING
    }

    pub fn grip(&self, objects: [EntityId; 2]) -> Grip {
        Grip { objects, key: self.key, push: self.push, rub: self.rub }
    }

    /// How fast the two move apart here.
    fn speed(&self, live: &List<Live>) -> Fine {
        speed_between(live, self.movers, self.arms).dot(self.away)
    }

    /// Pushes as in the step before, which is a good first guess.
    pub fn push_again(&self, live: &List<Live>) {
        let push = self.away * self.push + self.away.left() * self.rub;
        push_apart(live, self.movers, self.arms, push);
    }

    pub fn push(&mut self, live: &List<Live>, moves_out: bool) {
        let (wanted, share, leak) = if self.gap > Fine::ZERO {
            // They may come as close as they like, but not closer.
            (-self.gap * STEPS_PER_SECOND, Fine::ONE, Fine::ZERO)
        } else if moves_out {
            ((-self.gap * CONTACT.rate).min(FASTEST_WAY_OUT), CONTACT.share, CONTACT.leak)
        } else {
            (Fine::ZERO, Fine::ONE, Fine::ZERO)
        };
        let missing = (wanted - self.speed(live)) * self.weights[0];
        let push = (self.push + missing * share - self.push * leak).max(Fine::ZERO);
        let change = push - self.push;
        self.push = push;
        push_apart(live, self.movers, self.arms, self.away * change);

        let sideways = self.away.left();
        let slip = speed_between(live, self.movers, self.arms).dot(sideways);
        let limit = self.friction * self.push;
        let rub = (self.rub - slip * self.weights[1]).clamp(-limit, limit);
        let change = rub - self.rub;
        self.rub = rub;
        push_apart(live, self.movers, self.arms, sideways * change);
    }

    /// Call it before the movers move. The gap is then what it will be.
    pub fn look_ahead(&mut self, live: &List<Live>) {
        self.gap += self.speed(live) * STEP;
    }

    pub fn bounce(&mut self, live: &List<Live>) {
        if self.push == Fine::ZERO || self.speed_before > -SLOWEST_BOUNCE {
            return;
        }
        let missing = -self.speed_before * self.bounce - self.speed(live);
        let change = (missing * self.weights[0]).max(Fine::ZERO);
        self.push += change;
        push_apart(live, self.movers, self.arms, self.away * change);
    }
}

impl Pin {
    fn arms(&self, live: &List<Live>) -> [Fine2; 2] {
        let [a, b] = self.movers;
        let [point_a, point_b] = self.points;
        [point_a.turned(live[a].along()), point_b.turned(live[b].along())]
    }

    pub fn swing_back(&self, live: &List<Live>) {
        let [a, b] = self.movers.map(|mover| &live[mover]);
        let (own, other) = (a.turn_lightness(), b.turn_lightness());
        let turn = a.turn().wrapping_sub(b.turn()).wrapping_sub(self.rest);
        let speed = Fine::TURN * self.spring;
        let push = (-Fine::from_turn(turn) * speed * speed * STEP).over(own + other);
        a.turn_faster(push * own);
        b.turn_faster(-push * other);
    }

    /// Pushes as in the step before, which is a good first guess.
    pub fn push_again(&self, live: &List<Live>) {
        push_apart(live, self.movers, self.arms(live), self.push);
    }

    pub fn push(&mut self, live: &List<Live>, moves_back: bool) {
        let arms = self.arms(live);
        let [a, b] = self.movers.map(|mover| &live[mover]);
        let distance = a.position() + arms[0] - b.position() - arms[1];
        let speed = speed_between(live, self.movers, arms);
        let (missing, share, leak) = if moves_back {
            (-(speed + distance * PIN.rate), PIN.share, PIN.leak)
        } else {
            (-speed, Fine::ONE, Fine::ZERO)
        };
        // How the speed changes for a push to the right and for one upward.
        let give = |way: Fine2| a.given(arms[0], way) + b.given(arms[1], way);
        let change = solve(give(Fine2::RIGHT), give(Fine2::UP), missing) * share - self.push * leak;
        self.push += change;
        push_apart(live, self.movers, arms, change);
    }
}

/// Finds `x` and `y` for which `right * x + up * y` is `wanted`.
fn solve(right: Fine2, up: Fine2, wanted: Fine2) -> Fine2 {
    // Heavy things give so little that the products need more digits.
    let largest = right.x.max(up.y);
    let scaled = |way: Fine2| Fine2::new(way.x.over(largest), way.y.over(largest));
    let (right, up, wanted) = (scaled(right), scaled(up), scaled(wanted));
    let area = right.cross(up);
    Fine2::new(wanted.cross(up).over(area), right.cross(wanted).over(area))
}
