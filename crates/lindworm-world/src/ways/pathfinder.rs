//! Objects that walk their way to a place or to another object, around the walls.
//!
//! In every tick, those who need a new way get one, and then all of them take a step. Both are
//! done on all cores, from a world that nobody changes meanwhile.

#![expect(clippy::disallowed_types, reason = "turns places in a list into usize")]

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use lindworm_crew::each_block;
use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Vec2, hash_fields};

mod leaps;

use self::leaps::{Hops, Motion};
use super::arcs::Profile;
use super::lattice::Node;
use super::search::{End, Found};
use super::{Routing, Shape, View, Ways, ground_at};
use crate::blocks::{distance, moved};
use crate::physics::fine::Fine;
use crate::{AnyTable, Choice, Component, Path, STEP};

/// So many who want to the same place share one search from there.
const SHARE: usize = 16;
/// So many ways are searched at once, before it is seen whether the tick has time for more.
const AT_ONCE: usize = 32;
/// The same for searches that many share.
const SHARED_AT_ONCE: usize = 8;
/// Walkers that one thread moves at a time.
const BLOCK: u32 = 64;
/// How often a walker looks for another way while its goal moves, in ticks.
const AGAIN: u32 = 15;
/// So many ticks without getting closer make a walker look for another way.
const PATIENCE: u32 = 90;
/// After this many ticks without coming closer, it sorts out with those it touches who goes
/// first.
const HELD_UP: u32 = 30;

/// What a walker does about the others who walk.
#[derive(Choice, Default, Debug)]
pub enum Others {
    /// Steers around them.
    #[default]
    Avoids,
    /// Walks through them.
    Passes,
    /// Does not step aside, so that bodies push each other.
    Shoves,
}

/// Walks an object to a place, or to another object, around the solid tiles and the colliders
/// that stand still. With a body, physics moves it, and what it runs into stops or pushes it.
/// Set the gravity of the body to 0 in a game that is seen from above.
///
/// Rules send it with `go_to` and ask `is_there`.
#[derive(Component, Debug)]
pub struct Pathfinder {
    /// The object to go to, wherever it goes. Without one, it goes where `go_to` sends it.
    pub to: Option<EntityId>,
    /// In units per second.
    #[default(3)]
    #[range(0..=20)]
    pub speed: Fx,
    /// How near it has to come to be there.
    #[default(0.1)]
    #[range(0..=5)]
    pub stops_at: Fx,
    /// How quickly it gets up to speed. At 1 at once. Below 1, a push to its body shows,
    /// and wears off.
    #[default(1)]
    #[range(0..=1)]
    pub grip: Fx,
    /// How wide it is, to find ways and to keep away from others. 0 takes the width of its
    /// collider.
    #[range(0..=5)]
    pub width: Fx,
    /// What it does about others who walk.
    pub others: Others,
    /// Turns toward where it walks.
    pub turns: bool,
    /// How high it can jump, in a game that is seen from the side, where its body has
    /// gravity. There it also walks over ledges and drops through platforms. 0 does not jump.
    #[range(0..=10)]
    pub jump: Fx,
    #[hidden]
    pub walk: Walk,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Phase {
    #[default]
    Resting,
    Walking,
    There,
    Stuck,
}

/// Where a walker is on its way.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Walk {
    /// Where `go_to` sent it.
    sent: Option<Vec2>,
    phase: Phase,
    /// Whether it waits for a way, and since which tick.
    asks: bool,
    asked: u32,
    /// Where the way leads to, and whether it gets there.
    aim: Vec2,
    end: End,
    /// Points of the way, of which those from `next` on are still ahead.
    route: Path,
    next: u32,
    /// The corners on the way to the next of them, from `corner` on.
    near: Path,
    corner: u32,
    /// How fast it walks.
    pace: Vec2,
    /// The closest it has come to the next corner, for how many ticks it came no closer,
    /// and how often that was too long.
    best: Fx,
    stalled: u32,
    tries: u32,
    /// The parts of a way seen from the side, the cell that the current one starts in, and
    /// for how many ticks it has been in the air of a jump.
    hops: Hops,
    from: Node,
    air: u32,
    /// Whether that way is the answer to where it wants to go now.
    is_answered: bool,
    /// Whether it has its body drop through a platform that is on its way.
    is_dropping: bool,
    /// The cell that it was found to, or nothing if none is where it wants to go.
    sought: Option<Node>,
    /// The search that many share did not reach it, so it is searched for from where it is.
    is_alone: bool,
}

impl StateHash for Phase {
    fn hash_into(&self, hasher: &mut StateHasher) {
        (*self as u32).hash_into(hasher);
    }
}

impl StateHash for End {
    fn hash_into(&self, hasher: &mut StateHasher) {
        (*self as u32).hash_into(hasher);
    }
}

hash_fields!(Walk {
    sent,
    phase,
    asks,
    asked,
    aim,
    end,
    route,
    next,
    near,
    corner,
    pace,
    best,
    stalled,
    tries,
    hops,
    from,
    air,
    is_answered,
    is_dropping,
    sought,
    is_alone
});

impl Walk {
    /// A corner of the way ahead. The very last one is where the goal is now.
    fn corner_at(&self, number: u32) -> Option<Vec2> {
        let is_last = self.next >= self.route.len() && number + 1 == self.near.len();
        match is_last && self.end == End::Goal {
            true => Some(self.aim),
            false => self.near.get(number),
        }
    }
}

impl Pathfinder {
    /// Sends it to a place. Asking for the same place again changes nothing.
    pub fn go_to(&mut self, place: Vec2) {
        if self.to.is_none() && self.walk.sent == Some(place) && self.walk.phase != Phase::Resting {
            return;
        }
        self.to = None;
        self.walk.sent = Some(place);
        // A jumper can only change its way on the ground, and may be in the air now. So it
        // keeps to the way it is on until it has the next one.
        let keeps_way = self.walk.phase == Phase::Walking && !self.walk.hops.is_empty();
        self.walk.phase = Phase::Walking;
        if keeps_way {
            self.walk.tries = 0;
            return;
        }
        self.walk.asks = false;
        self.walk.tries = 0;
        self.walk.aim = Vec2::ZERO;
        self.walk.route = Path::default();
        self.walk.near = Path::default();
        (self.walk.next, self.walk.corner) = (0, 0);
        self.walk.hops = Hops::default();
        (self.walk.air, self.walk.is_answered) = (0, false);
        self.walk.is_alone = false;
    }

    /// Stays where it is until it is sent somewhere again.
    pub fn rest(&mut self) {
        self.to = None;
        let Walk { pace, is_dropping, .. } = self.walk;
        self.walk = Walk { pace, is_dropping, ..Walk::default() };
    }

    /// Whether it has arrived, or come as near as a wall lets it.
    pub fn is_there(&self) -> bool {
        self.walk.phase == Phase::There
    }

    /// Whether it cannot get there, because nothing leads there or something is in its way.
    pub fn is_stuck(&self) -> bool {
        self.walk.phase == Phase::Stuck
    }

    /// Whether it is on its way.
    pub fn is_walking(&self) -> bool {
        self.walk.phase == Phase::Walking
    }

    /// The corners of the way that are ahead, such as to draw them.
    pub fn route(&self) -> impl Iterator<Item = Vec2> {
        let near = self.walk.near.iter().skip(self.walk.corner as usize);
        near.chain(self.walk.route.iter().skip(self.walk.next as usize))
    }
}

/// One walker, with all that its step is worked out from.
#[derive(Clone)]
struct Mover {
    id: EntityId,
    at: Vec2,
    radius: Fx,
    walker: Pathfinder,
    goal: Option<Vec2>,
    /// Half the width of the object that it runs after, or 0.
    goal_radius: Fx,
    shape: Shape,
    kind: u32,
    velocity: Vec2,
    has_body: bool,
    /// What it can jump with, if it is in a game that is seen from the side: half its width,
    /// its height and the gravity on it.
    leaping: Option<[Fx; 3]>,
    /// The number of the ways of its kind of jumper.
    jumper: Option<u32>,
}

/// Where the others are, so that nobody has to look at all of them.
#[derive(Default)]
struct Around {
    /// The width of one bucket.
    side: Fx,
    buckets: BTreeMap<[i32; 2], Vec<u32>>,
}

impl Around {
    fn new(movers: &[Mover]) -> Around {
        let widest = movers.iter().map(|mover| mover.radius).max().unwrap_or(Fx::ONE);
        let side = widest.saturating_add(widest).saturating_add(Fx::ratio(1, 4)).max(Fx::ONE);
        let mut buckets: BTreeMap<[i32; 2], Vec<u32>> = BTreeMap::new();
        for (mover, number) in movers.iter().zip(0..) {
            buckets.entry(bucket(mover.at, side)).or_default().push(number);
        }
        Around { side, buckets }
    }

    /// The numbers of the walkers that may be near a place.
    fn near(&self, at: Vec2) -> impl Iterator<Item = u32> {
        let [x, y] = bucket(at, self.side);
        (y.saturating_sub(1)..=y.saturating_add(1))
            .flat_map(move |row| {
                (x.saturating_sub(1)..=x.saturating_add(1)).map(move |column| [column, row])
            })
            .filter_map(|key| self.buckets.get(&key))
            .flatten()
            .copied()
    }
}

fn bucket(at: Vec2, side: Fx) -> [i32; 2] {
    [at.x.saturating_div(side).floor(), at.y.saturating_div(side).floor()]
}

/// Lets every walker find its way and take a step.
pub fn walk(routing: &mut Routing) {
    if routing.pathfinder.is_empty() {
        return;
    }
    let mut movers = gather(routing);
    let rests = |mover: &Mover| mover.walker.walk.phase == Phase::Resting && mover.goal.is_none();
    // With the first of them the land is looked at, such as when a level starts, and not only
    // with the first that is sent somewhere.
    if movers.iter().all(rests) && routing.ways.is_ready() {
        stop(routing, &movers);
        return;
    }
    routing.sync();
    for mover in &mut movers {
        let ground = routing.ground(mover.at, mover.jumps());
        mover.kind = routing.kind(&mover.shape, ground);
        mover.jumper = jumper_of(routing, mover, ground);
    }
    ask(routing, &mut movers);
    let moved = step_all(routing.ways, movers, routing.tick);
    routing.ways.forget(routing.tick);
    apply(routing, moved);
}

/// A way for rules for a walker in a game that is seen from the side, if it is one.
pub fn leap_route(routing: &mut Routing, id: EntityId, to: Vec2) -> Option<(Vec<Vec2>, End)> {
    routing.sync();
    let mut mover = gather(routing).into_iter().find(|mover| mover.id == id)?;
    let ground = routing.ground(mover.at, mover.jumps());
    mover.kind = routing.kind(&mover.shape, ground);
    let jumper = jumper_of(routing, &mover, ground);
    let (_, side, links, lattice) = routing.ways.jumper(jumper)?;
    Some(leaps::route(side, links, lattice, &mover, to))
}

/// The ways of jumpers that a walker takes, if gravity pulls on it.
fn jumper_of(routing: &mut Routing, mover: &Mover, ground: u32) -> Option<u32> {
    let [half, tall, gravity] = mover.leaping?;
    let cell = ground_at(&routing.ways.made.grounds, ground)?.lattice.upright()?;
    let height = mover.walker.jump;
    // Fast enough to get over an edge of that height, with a little to spare.
    let jump = match height > Fx::ZERO {
        true => Fine::from(gravity.saturating_mul(Fx::int(2)))
            .times(Fine::from(height.saturating_add(cell.y.saturating_mul(Fx::ratio(1, 4)))))
            .root()
            .to_fx(),
        false => Fx::ZERO,
    };
    let speed = mover.walker.speed.max(Fx::ZERO);
    let profile = Profile { half, tall, speed, jump, gravity };
    routing.jumpers(&mover.shape, &profile, ground)
}

fn gather(routing: &Routing) -> Vec<Mover> {
    let walkers = routing.pathfinder.iter();
    walkers
        .filter(|(id, _)| routing.place.has(*id))
        .map(|(id, walker)| {
            let place = routing.objects.place(routing.place, id);
            let shape = Shape::of(walker.width, routing.collider.get(id), &place);
            let radius = match shape.width {
                width if width > Fx::ZERO => width * Fx::ratio(1, 2),
                _ => Fx::ratio(2, 5),
            };
            let goal = match walker.to {
                Some(to) => routing.objects.get(to).map(|_| middle_of(routing, to)),
                None => walker.walk.sent,
            };
            let goal_radius = walker.to.map_or(Fx::ZERO, |to| radius_of_goal(routing, to));
            let at = middle_of(routing, id);
            let body = routing.body.get(id);
            let velocity = body.map_or(Vec2::ZERO, |body| body.velocity);
            let gravity = body.map_or(Fx::ZERO, |body| body.gravity);
            let size = routing.collider.get(id).map(|collider| {
                [
                    collider.size.x.saturating_mul(place.scale.x),
                    collider.size.y.saturating_mul(place.scale.y),
                ]
                .map(|side| side.max(side.saturating_mul(-Fx::ONE)))
            });
            let [wide, tall] = size.unwrap_or([radius.saturating_add(radius); 2]);
            let leaping = (gravity > Fx::ZERO).then(|| [wide * Fx::ratio(1, 2), tall, gravity]);
            let walker = walker.clone();
            Mover {
                id,
                at,
                radius,
                walker,
                goal,
                goal_radius,
                shape,
                kind: 0,
                velocity,
                has_body: body.is_some(),
                leaping,
                jumper: None,
            }
        })
        .collect()
}

impl Mover {
    /// How far up one that gravity pulls on reaches: as high as it jumps, and as tall as it is.
    fn jumps(&self) -> Option<Fx> {
        let height = self.walker.jump.max(Fx::ZERO);
        self.leaping.map(|[_, tall, _]| height.saturating_add(tall))
    }

    /// Whether it walks and has not come closer for a while.
    fn is_held_up(&self) -> bool {
        let walk = &self.walker.walk;
        walk.phase == Phase::Walking && (walk.tries > 0 || walk.stalled > HELD_UP)
    }

    /// Whether it gets out of the way of one that goes first: by stepping aside, or, if it
    /// shoves, by no longer pressing against it.
    fn makes_way(&self) -> bool {
        match self.walker.others {
            Others::Avoids => self.walker.speed > Fx::ZERO,
            Others::Shoves => self.walker.walk.phase == Phase::Walking,
            Others::Passes => false,
        }
    }

    /// Against the object that it runs after, it is as near as it gets. It goes on pushing
    /// then, and does not give up.
    fn is_against_goal(&self) -> bool {
        let touches = self.radius + self.goal_radius + Fx::ratio(1, 4);
        let is_near = |goal| self.at.is_within(touches, goal);
        self.goal_radius > Fx::ZERO && self.goal.is_some_and(is_near)
    }
}

/// Where the middle of what collides is, which is what has to get through and arrive. Without
/// a collider, it is the place of the object.
pub(super) fn middle_of(routing: &Routing, id: EntityId) -> Vec2 {
    let place = routing.objects.place(routing.place, id);
    let collider = routing.collider.get(id);
    collider.map_or(place.position, |collider| collider.placed(&place).position)
}

fn radius_of_goal(routing: &Routing, to: EntityId) -> Fx {
    if routing.objects.get(to).is_none() {
        return Fx::ZERO;
    }
    let place = routing.objects.place(routing.place, to);
    Shape::of(Fx::ZERO, routing.collider.get(to), &place).width * Fx::ratio(1, 2)
}

/// Those who rest lose what they had of speed once, and not again, so that rules can push
/// them.
fn stop(routing: &mut Routing, movers: &[Mover]) {
    for mover in movers {
        let mut walker = mover.walker.clone();
        if mover.jumps().is_some_and(|reach| routing.ways.jumps_at(mover.at, reach)) {
            let motion = leaps::at_rest(mover, &mut walker);
            leap(routing, mover.id, &motion);
        } else if let Some(speed) = stand(mover, &mut walker, Vec2::ZERO) {
            set_speed(routing, mover.id, speed);
        } else {
            continue;
        }
        if walker.walk != mover.walker.walk
            && let Some(known) = routing.pathfinder.get_mut(mover.id)
        {
            *known = walker;
        }
    }
}

/// Notes who needs a way, and searches as many as the tick has time for.
fn ask(routing: &mut Routing, movers: &mut [Mover]) {
    let tick = routing.tick;
    let mut waiting = Vec::new();
    for (mover, number) in movers.iter_mut().zip(0_usize..) {
        if mover.jumper.is_some() {
            continue;
        }
        note(routing.ways, mover, tick);
        if mover.walker.walk.asks && mover.goal.is_some() {
            waiting.push((mover.walker.walk.asked, mover.id, number));
        }
    }
    waiting.sort();
    let waiting: Vec<usize> = waiting.into_iter().map(|one| one.2).collect();
    let most = if routing.steps == 0 { u32::MAX } else { routing.steps };
    let mut steps = 0;
    leaps::ask(routing.ways, movers, tick, &mut steps, most);
    let alone = shared(routing.ways, movers, &waiting, &mut steps, most);
    for batch in alone.chunks(AT_ONCE) {
        if steps >= most {
            break;
        }
        let requests: Vec<(u32, Vec2, Vec2)> = batch
            .iter()
            .map(|number| {
                let mover = &movers[*number];
                (mover.kind, mover.at, mover.goal.unwrap_or(mover.at))
            })
            .collect();
        let count = requests.len() as u32;
        let data = (routing.ways.clone(), requests);
        let (_, found) = each_block(data, count, 1, |(ways, requests), some| {
            some.map(|at| {
                let (kind, from, to) = requests[at as usize];
                let mut steps = 0;
                let found = ways
                    .view(kind)
                    .map(|view| view.search().way(view.node(from), view.node(to), &mut steps));
                (found.unwrap_or_default(), steps)
            })
            .collect::<Vec<_>>()
        });
        for (number, (found, taken)) in batch.iter().zip(found.into_iter().flatten()) {
            steps = steps.saturating_add(taken);
            take(routing.ways, &mut movers[*number], &found);
        }
    }
}

/// Searches once for all who want to the same place, and returns those who are alone.
fn shared(
    ways: &Ways,
    movers: &mut [Mover],
    waiting: &[usize],
    steps: &mut u32,
    most: u32,
) -> Vec<usize> {
    let mut groups: BTreeMap<(u32, Node), Vec<usize>> = BTreeMap::new();
    for number in waiting {
        let mover = &movers[*number];
        let Some((view, goal)) = ways.view(mover.kind).zip(mover.goal) else { continue };
        groups.entry((mover.kind, view.node(goal))).or_default().push(*number);
    }
    let (big, small): (Vec<_>, Vec<_>) =
        groups.into_iter().partition(|(_, group)| group.len() >= SHARE);
    let mut alone: Vec<usize> = small.into_iter().flat_map(|(_, group)| group).collect();
    for batch in big.chunks(SHARED_AT_ONCE) {
        if *steps >= most {
            alone.extend(batch.iter().flat_map(|(_, group)| group));
            continue;
        }
        let requests: Vec<(u32, Node, Vec<Node>)> = batch
            .iter()
            .map(|((kind, goal), group)| {
                let view = ways.view(*kind);
                let froms = group
                    .iter()
                    .filter_map(|number| view.as_ref().map(|view| view.node(movers[*number].at)));
                (*kind, *goal, froms.collect())
            })
            .collect();
        let count = requests.len() as u32;
        let (_, found) = each_block((ways.clone(), requests), count, 1, |(ways, all), some| {
            some.map(|at| {
                let (kind, goal, froms) = &all[at as usize];
                let mut steps = 0;
                let found = ways.view(*kind);
                let found = found.map(|view| view.search().shared(*goal, froms, &mut steps));
                (found.unwrap_or_default(), steps)
            })
            .collect::<Vec<_>>()
        });
        for ((_, group), (found, taken)) in batch.iter().zip(found.into_iter().flatten()) {
            *steps = steps.saturating_add(taken);
            for (number, found) in group.iter().zip(found) {
                take(ways, &mut movers[*number], &found);
            }
        }
    }
    // Those who waited longest come first.
    let order: BTreeMap<usize, usize> = waiting.iter().copied().zip(0..).collect();
    alone.sort_by_key(|number| order[number]);
    alone
}

/// Whether a walker needs a new way.
fn note(ways: &Ways, mover: &mut Mover, tick: u32) {
    let Some(view) = ways.view(mover.kind) else { return };
    let walk = &mut mover.walker.walk;
    let Some(goal) = mover.goal else {
        if mover.walker.to.is_some() {
            let Walk { pace, is_dropping, .. } = *walk;
            *walk = Walk { pace, is_dropping, ..Walk::default() };
        }
        return;
    };
    if walk.phase == Phase::Resting {
        walk.phase = Phase::Walking;
    }
    // A goal that moves within its cell is walked to where it is now.
    let moves_a_little = goal != walk.aim && view.node(goal) == view.node(walk.aim);
    if walk.end == End::Goal && moves_a_little {
        walk.aim = goal;
        let stops_at = mover.walker.stops_at.max(Fx::ratio(1, 20));
        if walk.phase == Phase::There && !mover.at.is_within(stops_at, goal) {
            walk.phase = Phase::Walking;
            walk.near = Path::new([goal]);
            (walk.next, walk.corner) = (walk.route.len(), 0);
        }
    }
    let is_new = walk.route.is_empty() && walk.phase == Phase::Walking;
    let has_moved = view.node(goal) != view.node(walk.aim)
        && tick.saturating_sub(walk.asked) >= AGAIN
        && !goal.is_within(mover.walker.stops_at.max(Fx::ratio(1, 2)), mover.at);
    let tries_again = walk.phase == Phase::Stuck && tick.saturating_sub(walk.asked) >= 8 * AGAIN;
    if (is_new || has_moved || tries_again) && !walk.asks {
        walk.asks = true;
        walk.asked = tick;
        if tries_again {
            walk.tries = 0;
        }
    }
}

/// Gives a walker the way that was found for it.
fn take(ways: &Ways, mover: &mut Mover, found: &Found) {
    let Some((view, goal)) = ways.view(mover.kind).zip(mover.goal) else { return };
    let mut points: Vec<Vec2> = found.points.iter().map(|node| view.point(*node)).collect();
    if found.end == End::Goal {
        // The goal itself, and not the middle of its cell.
        match points.last_mut() {
            Some(last) => *last = goal,
            None => points.push(goal),
        }
    }
    let walk = &mut mover.walker.walk;
    walk.asks = false;
    walk.aim = goal;
    walk.end = found.end;
    walk.phase = if points.is_empty() { Phase::Stuck } else { Phase::Walking };
    walk.route = Path::new(points);
    walk.near = Path::default();
    (walk.next, walk.corner) = (0, 0);
    (walk.best, walk.stalled) = (Fx::MAX, 0);
}

/// What a walker does with its body in a tick.
enum Order {
    Nothing,
    /// Move this fast.
    Speed(Vec2),
    /// In a game seen from the side, where gravity does the rest.
    Leap(Motion),
}

/// What the walkers make of a tick: each with its new state and what to do.
fn step_all(ways: &Ways, movers: Vec<Mover>, tick: u32) -> Vec<(EntityId, Pathfinder, Order)> {
    let around = Around::new(&movers);
    let count = movers.len() as u32;
    let data = (ways.clone(), movers, around);
    let (_, moved) = each_block(data, count, BLOCK, move |(ways, movers, around), some| {
        some.map(|number| {
            let mover = &movers[number as usize];
            let mut walker = mover.walker.clone();
            let order = match ways.jumper(mover.jumper) {
                Some((_, side, _, lattice)) => {
                    Order::Leap(leaps::step(side, lattice, mover, &mut walker, tick))
                }
                None => ways
                    .view(mover.kind)
                    .and_then(|view| step(view, mover, &mut walker, movers, around, tick))
                    .map_or(Order::Nothing, Order::Speed),
            };
            if mover.is_against_goal() {
                walker.walk.stalled = 0;
            }
            (mover.id, walker, order)
        })
        .collect::<Vec<_>>()
    });
    moved.into_iter().flatten().collect()
}

/// Whether a walker of this radius at one place can walk straight to another, from where it
/// really is.
fn sees(view: View, from: Vec2, to: Vec2, radius: Fx) -> bool {
    let search = view.search();
    let node = view.node(from);
    let Some(free) = search.free_near(node, 1) else { return false };
    let narrowest = view.lattice.narrowest();
    // Never quite half a cell, so that one as wide as a cell fits through a gap of one.
    let wide = (radius - view.spare).clamp(Fx::ZERO, narrowest * Fx::ratio(15, 32));
    let [from, to] = [from, to].map(|at| at - view.anchor);
    let aside = view.lattice.aside(to - from, wide);
    let start = if free == node { from } else { view.lattice.middle(free) };
    search.is_clear_between(view.lattice.between(start), view.lattice.between(to), aside)
}

/// The corners from a walker to a place that it can not walk straight to, if a way is near.
fn around_to(view: View, at: Vec2, to: Vec2, radius: Fx) -> Option<Vec<Vec2>> {
    let search = view.search();
    let start = search.free_near(view.node(at), 2)?;
    let found = search.cells(start, view.node(to), &mut 0)?;
    let inner = found.len().saturating_sub(1);
    let points = found.into_iter().take(inner).map(|node| view.point(node));
    let mut points: Vec<Vec2> = points.chain([to]).collect();
    // The way starts in the middle of its cell. Beside that, it may have to go there first.
    if !sees(view, at, points[0], radius) {
        points.insert(0, view.point(start));
    }
    Some(points)
}

/// It can not see its next corner: a crowd pushed it, or something was built in the way. It
/// takes the way around if that is short, and asks for another way if not.
fn lose_sight(view: View, at: Vec2, radius: Fx, walk: &mut Walk, tick: u32) {
    let target = walk.corner_at(walk.corner).unwrap_or(at);
    let corners = around_to(view, at, target, radius);
    let mut last = at;
    let mut length = Fx::ZERO;
    for point in corners.iter().flatten() {
        length = length.saturating_add((*point - last).length());
        last = *point;
    }
    let straight = (target - at).length();
    let is_long = length > straight.saturating_mul(Fx::int(2)).saturating_add(Fx::int(4));
    if corners.is_none() || is_long {
        walk.asks = true;
        walk.asked = tick;
    }
    if let Some(mut corners) = corners {
        corners.extend(walk.near.iter().skip(walk.corner as usize + 1));
        // How close it came only counts anew if it walks toward another place now.
        if corners.first() != Some(&target) {
            walk.best = Fx::MAX;
        }
        walk.near = Path::new(corners);
        walk.corner = 0;
    }
}

/// Works out the corners to the next points of the way.
fn look_ahead(view: View, at: Vec2, radius: Fx, walk: &mut Walk) {
    let points = &walk.route;
    let count = points.len();
    if walk.next >= count {
        return;
    }
    let get = |number: u32| points.get(number).unwrap_or(at);
    let mut far = walk.next;
    while far + 1 < count && far < walk.next + 8 && sees(view, at, get(far + 1), radius) {
        far += 1;
    }
    let target = get(far);
    let corners = match sees(view, at, target, radius) {
        true => None,
        false => around_to(view, at, target, radius),
    };
    walk.near = Path::new(corners.unwrap_or_else(|| Vec::from([target])));
    walk.corner = 0;
    walk.next = far + 1;
    // Another stretch of the way is behind it, however short.
    (walk.best, walk.stalled) = (Fx::MAX, 0);
}

/// One tick of one who stands, and who steps `aside` this fast. A push to its body wears off
/// as when it walks. Returns the speed to give it, if it is to be set.
fn stand(mover: &Mover, walker: &mut Pathfinder, aside: Vec2) -> Option<Vec2> {
    let was = walker.walk.pace;
    walker.walk.pace = aside;
    let grip = walker.grip.clamp(Fx::ZERO, Fx::ONE);
    // One that gravity pulls falls as it likes.
    let is_on_the_ground = mover.has_body && mover.leaping.is_none();
    let velocity = if is_on_the_ground { mover.velocity } else { Vec2::ZERO };
    let mut left = velocity - Vec2::new(velocity.x * grip, velocity.y * grip);
    // Too slow to be seen, and it would never quite stop.
    if left.length() < Fx::ratio(1, 64) {
        left = Vec2::ZERO;
    }
    // Also once after it walked, and nothing is told to one that is still.
    let is_still = velocity == Vec2::ZERO && was == Vec2::ZERO && aside == Vec2::ZERO;
    (!is_still).then_some(left + aside)
}

/// One tick of one walker. Returns the speed to give it, if it is to be set.
fn step(
    view: View,
    mover: &Mover,
    walker: &mut Pathfinder,
    movers: &[Mover],
    around: &Around,
    tick: u32,
) -> Option<Vec2> {
    let (at, radius) = (mover.at, mover.radius);
    let speed = walker.speed.max(Fx::ZERO);
    let reach = (speed * STEP * Fx::ratio(3, 2)).max(Fx::ratio(1, 20));
    let stops_at = walker.stops_at.max(reach);
    let is_sure = walker.grip >= Fx::ONE;
    if walker.walk.phase != Phase::Walking {
        // It makes way for one who is held up by it.
        let push = keep_away(mover, walker.others, speed, movers, around).push;
        return stand(mover, walker, limited(push, speed));
    }
    let walk = &mut walker.walk;
    let has_arrived = walk.end != End::NoWay && at.is_within(stops_at, walk.aim);
    let near_count = walk.near.len();
    let get = |walk: &Walk, number: u32| walk.corner_at(number).unwrap_or(at);
    // It walks right up to a corner that it can not see past, or it would rub against the wall
    // behind it. Unless it slides, or something keeps it from getting there, such as a crowd.
    let is_exact = is_sure && walk.stalled < 8 && walk.corner + 1 < near_count;
    let near = if is_exact { reach.min(Fx::ratio(1, 64)) } else { reach };
    if walk.corner < near_count && at.is_within(near, get(walk, walk.corner)) {
        walk.corner += 1;
        walk.best = Fx::MAX;
    }
    if walk.corner + 1 < near_count && sees(view, at, get(walk, walk.corner + 1), radius) {
        walk.corner += 1;
        walk.best = Fx::MAX;
    }
    if walk.corner >= walk.near.len() {
        look_ahead(view, at, radius, walk);
    }
    let is_over = walk.corner >= walk.near.len();
    if has_arrived || is_over {
        if walk.asks {
            walk.pace = Vec2::ZERO;
            return Some(Vec2::ZERO);
        }
        walk.phase = if walk.end == End::NoWay { Phase::Stuck } else { Phase::There };
        walk.pace = Vec2::ZERO;
        return Some(Vec2::ZERO);
    }
    let looks = tick.wrapping_add(mover.id.index()) % 8 == 0;
    if looks && !walk.asks && !sees(view, at, get(walk, walk.corner), radius) {
        lose_sight(view, at, radius, walk, tick);
    }
    let target = get(walk, walk.corner);
    let way = distance(at, target);
    let far = way.length();
    let most = speed * STEP;
    let mut wanted = if far <= most {
        Vec2::new(way.x.saturating_div(STEP), way.y.saturating_div(STEP))
    } else {
        let direction = way.normalized_or(Vec2::ZERO);
        Vec2::new(direction.x * speed, direction.y * speed)
    };
    let others = keep_away(mover, walker.others, speed, movers, around);
    if others.waits_for.is_some_and(|ahead| ahead.dot(wanted) > Fx::ZERO) {
        // It stops pressing against the one that goes first.
        wanted = Vec2::ZERO;
    }
    wanted = moved(wanted, others.push);
    let walk = &mut walker.walk;
    // In a crowd that stands where it wants to go, it is as near as it gets.
    let aim_is_near = at.is_within(
        stops_at.saturating_add(mover.radius.saturating_mul(Fx::int(8))),
        walk.aim,
    );
    if aim_is_near && others.is_beside_arrived {
        walk.phase = Phase::There;
        walk.pace = Vec2::ZERO;
        return Some(Vec2::ZERO);
    }
    let wanted = limited(wanted, speed);
    let grip = walker.grip.clamp(Fx::ZERO, Fx::ONE);
    // A body goes on from how fast it really is, so that a push by a rule or by what it
    // ran into shows, and wears off.
    let from = if mover.has_body { mover.velocity } else { walk.pace };
    let change = distance(from, wanted);
    walk.pace = moved(from, Vec2::new(change.x * grip, change.y * grip));
    // One that is pressed against another one jiggles and finds new places to walk to all
    // the time. Neither is progress: it has to come closer to the same place by a few ticks
    // of walking.
    let gain = (speed * STEP * Fx::int(4)).min(mover.radius * Fx::ratio(1, 2));
    if walk.best == Fx::MAX {
        // The first tick after the way was planned anew only sets what to come closer than,
        // so it is not a tick without progress.
        walk.best = far;
    } else if far < walk.best.saturating_sub(gain) {
        (walk.best, walk.stalled) = (far, 0);
    } else {
        walk.stalled += 1;
    }
    if walk.stalled > PATIENCE {
        walk.stalled = 0;
        walk.tries += 1;
        walk.asks = true;
        walk.asked = tick;
        // One who waits in a crowd, such as before a door, does not give up.
        if walk.tries >= 3 && !others.is_crowded {
            walk.asks = false;
            walk.phase = Phase::Stuck;
            walk.pace = Vec2::ZERO;
        }
    }
    Some(walk.pace)
}

struct Kept {
    push: Vec2,
    is_crowded: bool,
    is_beside_arrived: bool,
    /// The way to one that goes first and that it touches.
    waits_for: Option<Vec2>,
}

/// Away from those who are too near, and a little to the side of them, so that two who walk
/// into each other get past.
///
/// Where one of two is held up, they are not pushed alike, or both could be wedged in a gap
/// for good: the one that [goes first](goes_first) walks on, and the other one makes way.
fn keep_away(mover: &Mover, own: Others, speed: Fx, movers: &[Mover], around: &Around) -> Kept {
    let mut kept =
        Kept { push: Vec2::ZERO, is_crowded: false, is_beside_arrived: false, waits_for: None };
    if own == Others::Passes {
        return kept;
    }
    let aim = mover.walker.walk.aim;
    for number in around.near(mover.at) {
        let other = &movers[number as usize];
        if other.id == mover.id || other.walker.others == Others::Passes {
            continue;
        }
        let room = mover.radius.saturating_add(other.radius).saturating_add(Fx::ratio(1, 10));
        if !mover.at.is_within(room, other.at) {
            continue;
        }
        let is_contest = mover.is_held_up() || other.is_held_up();
        if is_contest && goes_first(mover, other) && other.makes_way() {
            continue;
        }
        if is_contest && !goes_first(mover, other) {
            kept.waits_for = Some(distance(mover.at, other.at));
            // One who waits does not give up.
            kept.is_crowded = true;
        }
        // One who shoves does not step aside, and one who stands only for one who is held up.
        let stands = mover.walker.walk.phase != Phase::Walking;
        if own == Others::Shoves || stands && !other.is_held_up() {
            continue;
        }
        let walk = &other.walker.walk;
        kept.is_crowded = true;
        kept.is_beside_arrived |= walk.phase == Phase::There && walk.aim.is_within(Fx::ONE, aim);
        let away = distance(other.at, mover.at);
        let far = away.length();
        // Two on the same spot go their own ways, by their numbers.
        let fallback = if mover.id.index() < other.id.index() {
            Vec2::new(-Fx::ONE, Fx::ZERO)
        } else {
            Vec2::new(Fx::ONE, Fx::ZERO)
        };
        let direction = away.normalized_or(fallback);
        let taken = room.saturating_sub(far).saturating_div(room);
        let strength = taken.saturating_mul(speed).saturating_mul(Fx::int(2));
        kept.push = moved(kept.push, Vec2::new(direction.x * strength, direction.y * strength));
        // To its own right.
        let side = strength * Fx::ratio(1, 2);
        kept.push = moved(kept.push, Vec2::new(-direction.y * side, direction.x * side));
    }
    kept
}

/// Who goes first where two get in each other's way: one who walks before one who stands, of
/// two who walk the one nearer to where it goes, and of two as near, the one with the lower
/// number. As there is one order of all of them, somebody can always go on.
fn goes_first(one: &Mover, other: &Mover) -> bool {
    let place = |mover: &Mover| {
        let walk = &mover.walker.walk;
        let far = (walk.aim - mover.at).length_squared();
        (walk.phase != Phase::Walking, far, mover.id.index())
    };
    place(one) < place(other)
}

/// No longer than `most`.
fn limited(way: Vec2, most: Fx) -> Vec2 {
    if way.length() <= most {
        return way;
    }
    let direction = way.normalized_or(Vec2::ZERO);
    Vec2::new(direction.x * most, direction.y * most)
}

fn set_speed(routing: &mut Routing, id: EntityId, speed: Vec2) {
    if let Some(body) = routing.body.get_mut(id) {
        body.velocity = speed;
    }
}

/// Sets how a jumper moves, and leaves its fall to gravity.
fn leap(routing: &mut Routing, id: EntityId, motion: &Motion) {
    if motion.nudge != Fx::ZERO {
        shift(routing, id, Vec2::new(motion.nudge, Fx::ZERO));
    }
    let Some(body) = routing.body.get(id) else { return };
    let up = motion.jump.unwrap_or(body.velocity.y);
    let velocity = Vec2::new(motion.across, up);
    let drops = motion.drops.unwrap_or(body.falls_through);
    if velocity != body.velocity || drops != body.falls_through {
        let body = &mut routing.body[id];
        (body.velocity, body.falls_through) = (velocity, drops);
    }
}

/// Moves an object by a distance in the world.
fn shift(routing: &mut Routing, id: EntityId, by: Vec2) {
    // A place is seen from the object around it.
    let parent = routing.objects.get(id).and_then(|object| object.parent);
    let by =
        parent.map_or(by, |parent| routing.objects.place(routing.place, parent).inner_distance(by));
    if let Some(place) = routing.place.get_mut(id) {
        place.position += by;
    }
}

fn apply(routing: &mut Routing, moved: Vec<(EntityId, Pathfinder, Order)>) {
    for (id, walker, order) in moved {
        let turns = walker.turns;
        if let Some(own) = routing.pathfinder.get_mut(id)
            && own.walk != walker.walk
        {
            own.walk = walker.walk;
        }
        let speed = match order {
            Order::Nothing => continue,
            Order::Leap(motion) => {
                leap(routing, id, &motion);
                continue;
            }
            Order::Speed(speed) => speed,
        };
        if routing.body.has(id) {
            set_speed(routing, id, speed);
        } else {
            shift(routing, id, Vec2::new(speed.x * STEP, speed.y * STEP));
        }
        if turns
            && speed != Vec2::ZERO
            && let Some(place) = routing.place.get_mut(id)
        {
            place.angle = speed.angle();
        }
    }
}
