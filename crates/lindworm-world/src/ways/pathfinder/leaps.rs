//! Pathfinders in a game that is seen from the side: with gravity on their body, they walk,
//! fall, drop through platforms and jump.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_crew::each_block;
use lindworm_sim::{Fx, StateHash, StateHasher, Vec2};

use super::{AGAIN, AT_ONCE, Mover, PATIENCE, Pathfinder, Phase, SHARE, SHARED_AT_ONCE, Walk};
use crate::Path;
use crate::ways::arcs::{steer, toward};
use crate::ways::lattice::Node;
use crate::ways::links::Links;
use crate::ways::search::End;
use crate::ways::side::{Hop, How, Side, push};
use crate::ways::{Lattice, Ways};

/// The parts of a way in a game seen from the side. Copies share them.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Hops(Arc<Vec<Hop>>);

impl Hops {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl StateHash for Hops {
    fn hash_into(&self, hasher: &mut StateHasher) {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX).hash_into(hasher);
        for hop in self.0.iter() {
            hop.hash_into(hasher);
        }
    }
}

/// What a jumper does in a tick: how fast it goes to the side, how fast it jumps off, whether
/// it falls through platforms, and how far it is put to the side before it jumps.
pub struct Motion {
    pub nudge: Fx,
    pub across: Fx,
    pub jump: Option<Fx>,
    /// Whether the body drops through platforms now. `None` leaves that as it is.
    pub drops: Option<bool>,
}

/// Where the feet of a walker are, and whether they are on the ground.
struct Feet {
    at: Vec2,
    node: Node,
    is_grounded: bool,
}

fn feet(side: Side, lattice: &Lattice, mover: &Mover) -> Feet {
    let at = mover.at - Vec2::new(Fx::ZERO, side.profile.tall * Fx::ratio(1, 2));
    let node = lattice.node(at + Vec2::new(Fx::ZERO, side.cell.y * Fx::ratio(1, 8)));
    let floor = lattice.middle(node).y - side.cell.y * Fx::ratio(1, 2);
    let is_low = at.y - floor <= side.cell.y * Fx::ratio(1, 8);
    let is_grounded = mover.velocity.y.abs() <= Fx::ONE && is_low && side.is_standable(node);
    Feet { at, node, is_grounded }
}

/// Where its middle is when it stands in a cell.
fn middle_in(side: Side, lattice: &Lattice, node: Node) -> Vec2 {
    let lift = (side.profile.tall - side.cell.y) * Fx::ratio(1, 2);
    lattice.middle(node) + Vec2::new(Fx::ZERO, lift)
}

/// Where a walker that is sent to a place goes: there, or to the middle of the cell beside it
/// if it does not fit there, and whether that is the place itself.
fn aim_for(side: Side, lattice: &Lattice, goal: Vec2, cell: Node) -> (Vec2, End) {
    if lattice.node(goal)[0] == cell[0] {
        (goal, End::Goal)
    } else {
        (middle_in(side, lattice, cell), End::NearGoal)
    }
}

/// The way for one that stands somewhere to a place, as rules ask for it: where its middle is
/// after each of its parts.
pub fn route(
    side: Side,
    links: &Links,
    lattice: &Lattice,
    mover: &Mover,
    to: Vec2,
) -> (Vec<Vec2>, End) {
    // One that is in the air starts where it lands.
    let ends = (side.ground(feet(side, lattice, mover).node), side.goal_of(lattice.node(to)));
    let (Some(start), Some(goal)) = ends else { return (Vec::new(), End::NoWay) };
    let (hops, end) = side.way(links, start, goal, 0, &mut 0);
    let points = hops.iter().map(|hop| middle_in(side, lattice, hop.to));
    let end = match end {
        End::Goal => aim_for(side, lattice, to, goal).1,
        end => end,
    };
    (points.collect(), end)
}

/// Who needs a way, and searches as many as the tick has time for.
pub fn ask(ways: &Ways, movers: &mut [Mover], tick: u32, steps: &mut u32, most: u32) {
    let mut waiting = Vec::new();
    for (number, mover) in movers.iter_mut().enumerate() {
        if mover.jumper.is_none() {
            continue;
        }
        note(ways, mover, tick);
        if mover.walker.walk.asks && mover.goal.is_some() {
            waiting.push((mover.walker.walk.asked, mover.id, number));
        }
    }
    waiting.sort();
    // Who waits for a way to one goal, in the order of who has waited longest.
    let mut groups: BTreeMap<(u32, Node), Vec<(usize, Node)>> = BTreeMap::new();
    let mut order = Vec::new();
    let mut alone = Vec::new();
    for (_, _, number) in waiting {
        let mover = &movers[number];
        let Some((kind, side, _, lattice)) = ways.jumper(mover.jumper) else { continue };
        let Some(goal) = mover.goal else { continue };
        let start = feet(side, lattice, mover).node;
        match side.goal_of(lattice.node(goal)) {
            Some(goal) if mover.walker.walk.is_alone => alone.push(((kind, goal), (number, start))),
            Some(goal) => {
                let group = groups.entry((kind, goal)).or_default();
                if group.is_empty() {
                    order.push((kind, goal));
                }
                group.push((number, start));
            }
            None => {
                let none = Way { start, goal: start, hops: Vec::new(), end: End::NoWay };
                take(side, lattice, &mut movers[number], none);
            }
        }
    }
    // Where many wait for one goal, it is searched from there once for all of them.
    let (shared, few): (Vec<_>, Vec<_>) =
        order.into_iter().partition(|key| groups[key].len() >= SHARE);
    for batch in shared.chunks(SHARED_AT_ONCE) {
        if *steps >= most {
            break;
        }
        alone.extend(search_shared(ways, movers, batch, &groups, steps));
    }
    let few = few.iter().flat_map(|key| groups[key].iter().map(|one| (*key, *one)));
    search_floors(ways, movers, alone.into_iter().chain(few), steps, most);
}

/// A walker that waits for a way: which kind it is and where it goes, its place in the list of
/// walkers, and the cell that it stands in.
type Waiting = ((u32, Node), (usize, Node));

/// Searches from some goals that many wait for, side by side, and returns those that nothing
/// leads to their goal from.
fn search_shared(
    ways: &Ways,
    movers: &mut [Mover],
    goals: &[(u32, Node)],
    groups: &BTreeMap<(u32, Node), Vec<(usize, Node)>>,
    steps: &mut u32,
) -> Vec<Waiting> {
    let requests: Vec<(u32, Node, Vec<Node>)> = goals
        .iter()
        .map(|key| (key.0, key.1, groups[key].iter().map(|one| one.1).collect()))
        .collect();
    let count = requests.len() as u32;
    let (_, found) = each_block((ways.clone(), requests), count, 1, move |(ways, all), some| {
        some.map(|at| {
            let (kind, goal, froms) = &all[at as usize];
            let mut steps = 0;
            let found = ways
                .jumper(Some(*kind))
                .map(|(_, side, links, _)| side.shared(links, *goal, froms, &mut steps));
            (found.unwrap_or_default(), steps)
        })
        .collect::<Vec<_>>()
    });
    let mut alone = Vec::new();
    for (key, (found, taken)) in goals.iter().zip(found.into_iter().flatten()) {
        *steps = steps.saturating_add(taken);
        for (&(number, start), hops) in groups[key].iter().zip(found) {
            let Some((_, side, _, lattice)) = ways.jumper(movers[number].jumper) else { continue };
            match hops {
                Some(hops) => {
                    let way = Way { start, goal: key.1, hops, end: End::Goal };
                    take(side, lattice, &mut movers[number], way);
                }
                None => {
                    movers[number].walker.walk.is_alone = true;
                    alone.push((*key, (number, start)));
                }
            }
        }
    }
    alone
}

/// One search from a floor: the kind, the goal, the cell it starts at, and who waits for it.
type FromFloor = (u32, Node, Node, Vec<(usize, Node)>);

/// Searches from where walkers stand. Those on one floor can get to the same places, so they
/// are searched for once, from one of them.
fn search_floors(
    ways: &Ways,
    movers: &mut [Mover],
    waiting: impl Iterator<Item = Waiting>,
    steps: &mut u32,
    most: u32,
) {
    // For each floor and goal: the cell that is searched from, and who waits for it.
    let mut floors: BTreeMap<(u32, Node, Node), usize> = BTreeMap::new();
    let mut requests: Vec<FromFloor> = Vec::new();
    for ((kind, goal), (number, start)) in waiting {
        let Some((_, _, links, _)) = ways.jumper(Some(kind)) else { continue };
        let floor = links.nearest_on_floor(start, i32::MIN);
        let place = *floors.entry((kind, goal, floor)).or_insert_with(|| {
            requests.push((kind, goal, start, Vec::new()));
            requests.len() - 1
        });
        requests[place].3.push((number, start));
    }
    for (batch, number) in requests.chunks(AT_ONCE).zip(0..) {
        // Some are answered in every tick, so that none wait for ever behind searches that
        // take all of the tick's steps.
        if number > 0 && *steps >= most {
            break;
        }
        let searches: Vec<(u32, Node, Node)> =
            batch.iter().map(|one| (one.0, one.1, one.2)).collect();
        let count = searches.len() as u32;
        let (_, found) =
            each_block((ways.clone(), searches), count, 1, move |(ways, all), some| {
                some.map(|at| {
                    let (kind, goal, from) = all[at as usize];
                    let mut steps = 0;
                    let found = ways
                        .jumper(Some(kind))
                        .map(|(_, side, links, _)| side.way(links, from, goal, most, &mut steps));
                    (found, steps)
                })
                .collect::<Vec<_>>()
            });
        for ((_, goal, from, walkers), (found, taken)) in
            batch.iter().zip(found.into_iter().flatten())
        {
            *steps = steps.saturating_add(taken);
            let Some((hops, end)) = found else { continue };
            for &(number, start) in walkers {
                let Some((_, side, _, lattice)) = ways.jumper(movers[number].jumper) else {
                    continue;
                };
                let way = Way { start, goal: *goal, hops: via(start, *from, &hops), end };
                take(side, lattice, &mut movers[number], way);
            }
        }
    }
}

/// The way from a cell on the same floor as the one that was searched from: to there, and on.
fn via(start: Node, searched: Node, hops: &[Hop]) -> Vec<Hop> {
    let mut all = Vec::with_capacity(hops.len() + 1);
    if start != searched {
        all.push(Hop { to: searched, how: How::Walk });
    }
    hops.iter().for_each(|hop| push(&mut all, *hop));
    all
}

/// Whether a jumper needs a new way. Only one that stands gets one, never one in the air.
fn note(ways: &Ways, mover: &mut Mover, tick: u32) {
    let Some((_, side, _, lattice)) = ways.jumper(mover.jumper) else { return };
    let grounded = feet(side, lattice, mover).is_grounded;
    let walk = &mut mover.walker.walk;
    let Some(goal) = mover.goal else {
        if mover.walker.to.is_some() {
            *walk = Walk { pace: walk.pace, ..Walk::default() };
        }
        return;
    };
    if walk.phase == Phase::Resting {
        walk.phase = Phase::Walking;
        walk.end = End::NoWay;
    }
    if !grounded || walk.air > 0 || walk.asks {
        return;
    }
    let goal_cell = |at| side.goal_of(lattice.node(at));
    // A goal that moves within its cell is walked to where it is now.
    let is_there = walk.is_answered && walk.end == End::Goal;
    let column = |at: Vec2| lattice.node(at)[0];
    if is_there && goal_cell(goal) == walk.sought && column(goal) == column(walk.aim) {
        walk.aim = goal;
    }
    let is_new = !walk.is_answered && walk.phase == Phase::Walking;
    let waited = tick.saturating_sub(walk.asked);
    let has_moved = waited >= AGAIN && goal_cell(goal) != walk.sought;
    let tries_again = walk.phase == Phase::Stuck && waited >= 8 * AGAIN;
    if is_new || has_moved || tries_again {
        walk.asks = true;
        walk.asked = tick;
        if tries_again {
            walk.tries = 0;
        }
    }
}

/// A way that was found, from a cell to the cell of the goal.
struct Way {
    start: Node,
    goal: Node,
    hops: Vec<Hop>,
    end: End,
}

/// Gives a walker the way that was found for it.
fn take(side: Side, lattice: &Lattice, mover: &mut Mover, way: Way) {
    let Some(goal) = mover.goal else { return };
    let Way { start, goal: cell, hops, mut end } = way;
    let mut aim = goal;
    if end == End::Goal {
        (aim, end) = aim_for(side, lattice, goal, cell);
    }
    let points: Vec<Vec2> = hops.iter().map(|hop| middle_in(side, lattice, hop.to)).collect();
    let sought = side.goal_of(lattice.node(goal));
    let walk = &mut mover.walker.walk;
    (walk.sought, walk.is_alone) = (sought, false);
    walk.near = Path::new(points);
    walk.hops = Hops(Arc::new(hops));
    walk.asks = false;
    walk.is_answered = true;
    walk.aim = aim;
    walk.end = end;
    walk.from = start;
    walk.phase =
        if walk.hops.0.is_empty() && end == End::NoWay { Phase::Stuck } else { Phase::Walking };
    (walk.corner, walk.air) = (0, 0);
    (walk.best, walk.stalled) = (Fx::MAX, 0);
}

/// A jumper that does not walk: a push to it wears off as its grip says, and it no longer
/// drops through a platform for its way. What rules do to it stays.
pub fn at_rest(mover: &Mover, walker: &mut Pathfinder) -> Motion {
    let grip = walker.grip.clamp(Fx::ZERO, Fx::ONE);
    let left = mover.velocity.x - mover.velocity.x * grip;
    // Too slow to be seen, and it would never quite stop.
    let across = if left.max(-left) < Fx::ratio(1, 64) { Fx::ZERO } else { left };
    let drops = core::mem::take(&mut walker.walk.is_dropping).then_some(false);
    Motion { nudge: Fx::ZERO, across, jump: None, drops }
}

/// One tick of one jumper.
pub fn step(
    side: Side,
    lattice: &Lattice,
    mover: &Mover,
    walker: &mut Pathfinder,
    tick: u32,
) -> Motion {
    if walker.walk.phase != Phase::Walking {
        return at_rest(mover, walker);
    }
    let speed = walker.speed.max(Fx::ZERO);
    let reach = (speed * crate::STEP * Fx::ratio(3, 2)).max(Fx::ratio(1, 20));
    let stops_at = walker.stops_at.max(reach);
    let mut motion = Motion { nudge: Fx::ZERO, across: Fx::ZERO, jump: None, drops: Some(false) };
    let walk = &mut walker.walk;
    walk.is_dropping = false;
    let feet = feet(side, lattice, mover);
    let Some(&hop) = walk.hops.0.get(walk.corner as usize) else {
        finish(side, lattice, &feet, walk, (stops_at, reach, speed, tick), &mut motion);
        return motion;
    };
    // Walls come and go, so the next step is looked at again before it is taken.
    if walk.air == 0 && feet.is_grounded && !is_still_open(side, &feet, walk.from, hop) {
        replan(walk, tick);
        return motion;
    }
    let is_last = walk.corner as usize + 1 == walk.hops.0.len();
    let mut target = lattice.middle(hop.to).x;
    if is_last && walk.end != End::NoWay && hop.how == How::Walk {
        target = walk.aim.x;
    }
    let done = match hop.how {
        How::Jump(number) => {
            let body = (&feet, mover.velocity.y);
            jump(side, lattice, body, walk, (number, hop), (reach, tick), &mut motion)
        }
        How::Walk => {
            motion.across = toward(target - feet.at.x, speed);
            let is_there = (target - feet.at.x).abs() <= reach;
            // Another row than planned: it was pushed or the land changed.
            if feet.is_grounded && feet.node[1] != hop.to[1] {
                replan(walk, tick);
            }
            feet.is_grounded && is_there
        }
        How::Fall | How::Drop => {
            motion.across = toward(target - feet.at.x, speed);
            if hop.how == How::Drop {
                let floor = lattice.middle(walk.from).y - side.cell.y * Fx::ratio(1, 2);
                walk.is_dropping = feet.at.y > floor - side.cell.y;
                motion.drops = Some(walk.is_dropping);
            }
            if feet.is_grounded && feet.node[1] < walk.from[1] && feet.node != hop.to {
                replan(walk, tick);
            }
            feet.is_grounded && feet.node == hop.to
        }
    };
    if done {
        walk.corner += 1;
        walk.from = hop.to;
        walk.air = 0;
        (walk.best, walk.stalled) = (Fx::MAX, 0);
    } else if walk.air == 0 && !matches!(hop.how, How::Jump(_)) {
        stall(walk, (target - feet.at.x).abs(), reach, tick);
    }
    motion
}

/// Whether the next part of a way can still be taken.
fn is_still_open(side: Side, feet: &Feet, from: Node, hop: Hop) -> bool {
    match hop.how {
        How::Walk => {
            let next = feet.node[0] + (hop.to[0] - feet.node[0]).signum();
            next == feet.node[0] || side.can_walk(feet.node, [next, feet.node[1]])
        }
        How::Jump(number) => {
            let flight = side.flights.get(number as usize);
            flight.is_some_and(|flight| side.can_fly(from, flight))
        }
        How::Fall | How::Drop => true,
    }
}

/// A jump: first to where it starts from, then through the air as the jump was planned.
/// Returns whether it has landed where it should.
fn jump(
    side: Side,
    lattice: &Lattice,
    (feet, rise): (&Feet, Fx),
    walk: &mut Walk,
    (number, hop): (u32, Hop),
    (reach, tick): (Fx, u32),
    motion: &mut Motion,
) -> bool {
    let Some(flight) = side.flights.get(number as usize) else {
        replan(walk, tick);
        return false;
    };
    let start = lattice.middle(walk.from);
    let floor = start.y - side.cell.y * Fx::ratio(1, 2);
    let target = lattice.middle(hop.to).x;
    let way = target - feet.at.x;
    if walk.air == 0 {
        let off = start.x - feet.at.x;
        if !feet.is_grounded || off.abs() > side.cell.x * Fx::ratio(1, 32) {
            motion.across = toward(off, side.profile.speed);
            stall(walk, off.abs(), reach, tick);
            return false;
        }
        // The jump was planned from the middle of the cell, exactly. A little to the side of
        // it, the walker would catch on what it only just gets past.
        motion.nudge = off;
        let way = target - start.x;
        motion.across = steer(side.profile, flight.lift, way, (Fx::ZERO, side.profile.jump));
        motion.jump = Some(side.profile.jump);
        walk.air = 1;
        return false;
    }
    motion.across = steer(side.profile, flight.lift, way, (feet.at.y - floor, rise));
    walk.air += 1;
    let has_landed = feet.is_grounded && walk.air > 2;
    if has_landed && feet.node == hop.to {
        return true;
    }
    if has_landed || walk.air > 2 * flight.ticks + 60 {
        walk.air = 0;
        replan(walk, tick);
    }
    false
}

/// At the end of its way: the last steps to the goal, and then it is there, or stuck.
fn finish(
    side: Side,
    lattice: &Lattice,
    feet: &Feet,
    walk: &mut Walk,
    (stops_at, reach, speed, tick): (Fx, Fx, Fx, u32),
    motion: &mut Motion,
) {
    // It waits for a way, such as while it is still in the air.
    if walk.asks || !walk.is_answered {
        return;
    }
    let goal_row = side.goal_of(lattice.node(walk.aim)).map(|cell| cell[1]);
    let way = walk.aim.x - feet.at.x;
    if walk.end == End::NoWay {
        walk.phase = Phase::Stuck;
    } else if way.abs() > stops_at && goal_row == Some(feet.node[1]) {
        motion.across = toward(way, speed);
        stall(walk, way.abs(), reach, tick);
    } else if feet.is_grounded {
        walk.phase = Phase::There;
    }
}

fn replan(walk: &mut Walk, tick: u32) {
    walk.asks = true;
    walk.asked = tick;
    walk.hops = Hops::default();
    walk.near = Path::default();
    (walk.corner, walk.air) = (0, 0);
    walk.is_answered = false;
}

/// One that gets no closer to where it walks for long looks for another way, and in the end
/// gives up.
fn stall(walk: &mut Walk, far: Fx, reach: Fx, tick: u32) {
    if far < walk.best.saturating_sub(reach * Fx::ratio(1, 4)) {
        (walk.best, walk.stalled) = (far, 0);
        return;
    }
    walk.stalled += 1;
    if walk.stalled > PATIENCE {
        walk.stalled = 0;
        walk.tries += 1;
        replan(walk, tick);
        if walk.tries >= 3 {
            walk.asks = false;
            walk.phase = Phase::Stuck;
        }
    }
}
