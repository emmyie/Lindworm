//! Finds the pushes that keep solid things apart and hinges together.
//!
//! Every tick is split into small steps. In each of them, all pushes are worked
//! out one after the other, starting from those of the step before. The pushes
//! are a little soft, which keeps piles calm. This is the "soft step" method
//! from <https://box2d.org/posts/2024/02/solver2d/>.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, hash_fields};

use super::block::Block;
use super::convex::Convex;
use super::fine::{Fine, Fine2};
use super::list::List;
use super::one_way::UPWARD;
use super::solid::{Meeting, Solid};
use crate::TICKS_PER_SECOND;
use crate::layers::Meets;

/// Small steps per tick.
pub const STEPS: u32 = 4;
const STEPS_PER_SECOND: Fine = Fine::ratio(TICKS_PER_SECOND as i64 * STEPS as i64, 1);
const STEP: Fine = Fine::ONE.over(STEPS_PER_SECOND);
const TICK: Fine = Fine::ratio(1, TICKS_PER_SECOND as i64);

/// How often all pushes are gone through in each step.
const ROUNDS: u32 = 2;

/// Solid things that are this close count as touching.
const TOUCHING: Fine = Fine::ratio(1, 200);

/// Things that are further apart than they can move in a step, and than this,
/// are not looked at.
pub const NEAR: Fine = Fine::ratio(1, 50);

/// The fastest way out of something, in units per second.
const FASTEST_WAY_OUT: Fine = Fine::ratio(4, 1);

/// Slower hits do not bounce, so that things come to rest.
const SLOWEST_BOUNCE: Fine = Fine::ratio(1, 2);

const FASTEST: Fine = Fine::ratio(2000, 1);

/// Stands for a part that no pair asks for.
const NOWHERE: Solid =
    Solid { center: Fine2::ZERO, along: Fine2::RIGHT, half: Fine2::ZERO, is_round: false };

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
    pub meets: Meets,
    /// The root of its friction. Two of them make the friction of a contact.
    pub grip: Fine,
    /// For a tile, which part of its box is solid. It is always the second of a pair.
    pub block: Option<Block>,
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
}

struct Contact {
    pair: u32,
    key: u32,
    movers: [u32; 2],
    /// From the middle of each mover to the contact.
    arms: [Fine2; 2],
    away: Fine2,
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

pub struct Solver {
    pub movers: List<Mover>,
    pub parts: List<Part>,
    pub pairs: List<Pair>,
    pub pins: Vec<Pin>,
}

impl Mover {
    /// What everything belongs to that does not move.
    pub fn still() -> Mover {
        Mover { along: Fine2::RIGHT, ..Mover::default() }
    }

    pub fn point(&self, inner: Fine2) -> Fine2 {
        self.position + inner.turned(self.along)
    }

    /// The reverse of [`Mover::point`].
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

    fn speed_at(&self, arm: Fine2) -> Fine2 {
        self.velocity + arm.left() * self.spin
    }

    fn nudge(&mut self, arm: Fine2, push: Fine2) {
        self.velocity += push * self.lightness;
        self.spin += arm.cross(push) * self.turn_lightness;
    }

    /// How much its speed along `way` changes, for each unit of push.
    fn give(&self, arm: Fine2, way: Fine2) -> Fine {
        let turn = arm.cross(way);
        self.lightness + turn * turn * self.turn_lightness
    }

    fn speed_up(&mut self) {
        self.velocity.y -= self.gravity * STEP;
        let kept = (Fine::ONE - self.drag * STEP).max(Fine::ZERO);
        let limit = |speed: Fine| (speed * kept).clamp(-FASTEST, FASTEST);
        self.velocity = Fine2::new(limit(self.velocity.x), limit(self.velocity.y));
        self.spin = limit(self.spin);
    }

    fn advance(&mut self) {
        self.position += self.velocity * STEP;
        self.turn = self.turn.wrapping_add((self.spin * STEP).to_turn());
        self.along = Fine2::from_turn(self.turn);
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
        let (half, is_round) = (self.half, self.is_round);
        let along = Fine2::from_turn(mover.turn.wrapping_add(self.turn));
        Solid { center: mover.point(self.offset), along, half, is_round }
    }

    /// The same box, circle or tile as a list of corners.
    pub fn as_convex(&self) -> Convex {
        match &self.block {
            Some(block) => block.convex(),
            None if self.is_round => Convex::circle(self.half.x),
            None => Convex::rect(self.half),
        }
    }

    /// Its corners, whatever form it has.
    pub fn outline(&self) -> Convex {
        self.convex.clone().unwrap_or_else(|| self.as_convex())
    }
}

/// How fast the first of two movers leaves the second at a point.
fn speed_between(movers: &List<Mover>, [a, b]: [u32; 2], arms: [Fine2; 2]) -> Fine2 {
    movers[a].speed_at(arms[0]) - movers[b].speed_at(arms[1])
}

fn push_apart(movers: &mut List<Mover>, [a, b]: [u32; 2], arms: [Fine2; 2], push: Fine2) {
    movers[a].nudge(arms[0], push);
    movers[b].nudge(arms[1], -push);
}

impl Solver {
    /// Moves everything by one tick. `grips` are those of the tick before, and
    /// this returns the ones for the next.
    pub fn run(&mut self, grips: &[Grip]) -> Vec<Grip> {
        let mut grips = grips.to_vec();
        let mut placed = Placed::new(self, true);
        for _ in 0..STEPS {
            for mover in self.movers.iter_mut() {
                mover.speed_up();
            }
            for pin in &self.pins {
                pin.swing_back(&mut self.movers);
            }
            let mut contacts = self.find_contacts(&grips, &mut placed);
            let Solver { movers, pairs, pins, .. } = self;

            for contact in &contacts {
                let push = contact.away * contact.push + contact.away.left() * contact.rub;
                push_apart(movers, contact.movers, contact.arms, push);
            }
            for pin in pins.iter() {
                push_apart(movers, pin.movers, pin.arms(movers), pin.push);
            }
            for _ in 0..ROUNDS {
                pins.iter_mut().for_each(|pin| pin.push(movers, true));
                contacts.iter_mut().for_each(|contact| contact.push(movers, true));
            }

            for contact in &mut contacts {
                contact.gap += contact.speed(movers) * STEP;
            }
            movers.iter_mut().for_each(Mover::advance);

            // Getting back into place must not leave any speed behind.
            pins.iter_mut().for_each(|pin| pin.push(movers, false));
            contacts.iter_mut().for_each(|contact| contact.push(movers, false));
            contacts.iter_mut().for_each(|contact| contact.bounce(movers));

            grips.clear();
            for contact in &contacts {
                let pair = &mut pairs[contact.pair];
                pair.is_held = true;
                if contact.push > Fine::ZERO || contact.gap <= TOUCHING {
                    pair.touch.get_or_insert(contact.away);
                }
                let objects = pair.parts.map(|part| self.parts[part].object);
                let Contact { key, push, rub, .. } = *contact;
                grips.push(Grip { objects, key, push, rub });
            }
        }
        grips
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
        let mut placed = Placed::new(self, false);
        self.find_contacts(&[], &mut placed);
    }

    /// Finds out where solid parts meet, and notices the other touches. It looks at the pairs
    /// that can move or at all others, and `placed` has the parts of those.
    fn find_contacts(&mut self, grips: &[Grip], placed: &mut Placed) -> Vec<Contact> {
        placed.update(&self.movers, &self.parts);
        let Placed { solids, forms, can_move, .. } = placed;
        let Solver { movers, parts, pairs, .. } = self;
        let mut contacts = Vec::new();
        let mut meetings = Vec::new();
        let mut last = None;
        // Where the first of the contacts of these two objects is.
        let mut first = 0;
        for (index, pair) in (0..).zip(pairs.iter_mut()) {
            if pair.can_move != *can_move {
                continue;
            }
            let [a, b] = pair.parts;
            let near = if pair.is_solid {
                let haste = |part: &Part| movers[part.mover].haste(part.reach);
                NEAR + haste(&parts[a]) + haste(&parts[b])
            } else {
                Fine::ZERO
            };
            meetings.clear();
            match (&forms[a], &forms[b], &parts[b].block) {
                (Some(first), Some(second), _) if pair.is_convex => {
                    first.meet(second, near, false, &mut meetings);
                    if !pair.is_solid && meetings.is_empty() {
                        first.meet(second, near, true, &mut meetings);
                    }
                }
                (_, _, Some(block)) => block.meet(&solids[b], &solids[a], near, &mut meetings),
                _ => solids[a].meet(&solids[b], near, &mut meetings),
            }
            if !pair.is_solid {
                if let Some(meeting) = meetings.iter().find(|meeting| meeting.gap < Fine::ZERO) {
                    pair.touch.get_or_insert(meeting.away);
                }
                continue;
            }
            if let Some(up) = pair.up {
                meetings.retain(|meeting| meeting.away.dot(up) > UPWARD);
            }
            let ends = [&parts[a], &parts[b]];
            let objects = Some(ends.map(|part| part.object));
            if last != objects {
                (last, first) = (objects, contacts.len());
            }
            for meeting in &meetings {
                let contact = Contact::new(index, ends, meeting, movers, grips);
                // Two tiles or two parts of a form can have the same corner.
                if !contacts.iter().skip(first).any(|other| contact.is_same(other)) {
                    contacts.push(contact);
                }
            }
        }
        contacts
    }
}

/// Where the parts are that could meet another one.
struct Placed {
    /// Whether this is about the pairs that can move, or about all others.
    can_move: bool,
    /// Most of the scenery of a level is in no pair, and placing it in every step would be for
    /// nothing.
    needed: Vec<u32>,
    solids: List<Solid>,
    forms: List<Option<Convex>>,
}

impl Placed {
    fn new(solver: &Solver, can_move: bool) -> Placed {
        let mut is_needed = List::new();
        let (mut solids, mut forms) = (List::new(), List::new());
        for _ in solver.parts.iter() {
            is_needed.push(false);
            solids.push(NOWHERE);
            forms.push(None);
        }
        for pair in solver.pairs.iter().filter(|pair| pair.can_move == can_move) {
            for part in pair.parts {
                is_needed[part] = true;
            }
        }
        let needed = (0..).zip(is_needed.iter()).filter(|(_, is)| **is).map(|(part, _)| part);
        Placed { can_move, needed: needed.collect(), solids, forms }
    }

    /// Follows the movers.
    fn update(&mut self, movers: &List<Mover>, parts: &List<Part>) {
        for index in self.needed.iter().copied() {
            let part = &parts[index];
            let solid = part.solid(movers);
            self.solids[index] = solid;
            self.forms[index] = part.convex.as_ref().map(|convex| convex.placed(&solid));
        }
    }
}

impl Contact {
    fn new(
        pair: u32,
        parts: [&Part; 2],
        meeting: &Meeting,
        movers: &List<Mover>,
        grips: &[Grip],
    ) -> Contact {
        let indices = parts.map(|part| part.mover);
        let [a, b] = indices.map(|mover| &movers[mover]);
        let Meeting { point, away, gap, key } = *meeting;
        let arms = [point - a.position, point - b.position];
        let weight = |way| Fine::ONE.over(a.give(arms[0], way) + b.give(arms[1], way));
        // The grips are sorted by their objects, though not by key within a pair.
        let objects = parts.map(|part| part.object);
        let start = grips.partition_point(|grip| grip.objects < objects);
        let before = grips
            .iter()
            .skip(start)
            .take_while(|grip| grip.objects == objects)
            .find(|grip| grip.key == key);
        Contact {
            pair,
            key,
            movers: indices,
            arms,
            away,
            gap,
            friction: parts[0].grip * parts[1].grip,
            bounce: a.bounce.max(b.bounce),
            speed_before: speed_between(movers, indices, arms).dot(away),
            weights: [weight(away), weight(away.left())],
            push: before.map_or(Fine::ZERO, |grip| grip.push),
            rub: before.map_or(Fine::ZERO, |grip| grip.rub),
        }
    }

    /// Whether it was found twice, for the same two objects.
    fn is_same(&self, other: &Contact) -> bool {
        self.key == other.key && (self.arms[0] - other.arms[0]).length() < SAME_PLACE
    }

    /// How fast the two move apart here.
    fn speed(&self, movers: &List<Mover>) -> Fine {
        speed_between(movers, self.movers, self.arms).dot(self.away)
    }

    fn push(&mut self, movers: &mut List<Mover>, moves_out: bool) {
        let (wanted, share, leak) = if self.gap > Fine::ZERO {
            // They may come as close as they like, but not closer.
            (-self.gap * STEPS_PER_SECOND, Fine::ONE, Fine::ZERO)
        } else if moves_out {
            ((-self.gap * CONTACT.rate).min(FASTEST_WAY_OUT), CONTACT.share, CONTACT.leak)
        } else {
            (Fine::ZERO, Fine::ONE, Fine::ZERO)
        };
        let missing = (wanted - self.speed(movers)) * self.weights[0];
        let push = (self.push + missing * share - self.push * leak).max(Fine::ZERO);
        let change = push - self.push;
        self.push = push;
        push_apart(movers, self.movers, self.arms, self.away * change);

        let sideways = self.away.left();
        let slip = speed_between(movers, self.movers, self.arms).dot(sideways);
        let limit = self.friction * self.push;
        let rub = (self.rub - slip * self.weights[1]).clamp(-limit, limit);
        let change = rub - self.rub;
        self.rub = rub;
        push_apart(movers, self.movers, self.arms, sideways * change);
    }

    fn bounce(&mut self, movers: &mut List<Mover>) {
        if self.push == Fine::ZERO || self.speed_before > -SLOWEST_BOUNCE {
            return;
        }
        let missing = -self.speed_before * self.bounce - self.speed(movers);
        let change = (missing * self.weights[0]).max(Fine::ZERO);
        self.push += change;
        push_apart(movers, self.movers, self.arms, self.away * change);
    }
}

impl Pin {
    fn arms(&self, movers: &List<Mover>) -> [Fine2; 2] {
        let [a, b] = self.movers;
        let [point_a, point_b] = self.points;
        [point_a.turned(movers[a].along), point_b.turned(movers[b].along)]
    }

    fn swing_back(&self, movers: &mut List<Mover>) {
        let [a, b] = self.movers;
        let (own, other) = (movers[a].turn_lightness, movers[b].turn_lightness);
        let turn = movers[a].turn.wrapping_sub(movers[b].turn).wrapping_sub(self.rest);
        let speed = Fine::TURN * self.spring;
        let push = (-Fine::from_turn(turn) * speed * speed * STEP).over(own + other);
        movers[a].spin += push * own;
        movers[b].spin -= push * other;
    }

    fn push(&mut self, movers: &mut List<Mover>, moves_back: bool) {
        let arms = self.arms(movers);
        let [a, b] = self.movers.map(|mover| &movers[mover]);
        let distance = a.position + arms[0] - b.position - arms[1];
        let speed = speed_between(movers, self.movers, arms);
        let (missing, share, leak) = if moves_back {
            (-(speed + distance * PIN.rate), PIN.share, PIN.leak)
        } else {
            (-speed, Fine::ONE, Fine::ZERO)
        };
        // How the speed changes for a push to the right and for one upward.
        let give = |way: Fine2| {
            let change = |mover: &Mover, arm: Fine2| {
                way * mover.lightness + arm.left() * (arm.cross(way) * mover.turn_lightness)
            };
            change(a, arms[0]) + change(b, arms[1])
        };
        let change = solve(give(Fine2::RIGHT), give(Fine2::UP), missing) * share - self.push * leak;
        self.push += change;
        push_apart(movers, self.movers, arms, change);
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
