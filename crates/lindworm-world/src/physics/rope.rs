//! A rope while physics moves it: points with weight from one end to the other, held no further
//! apart than its length by [`Chain`].
//!
//! An end is on a mover, or on what stands still, or hangs free. An end on a body pulls it, and
//! is pulled by it.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher};

use super::chain::{Chain, Change, Node, Piece};
use super::fine::{Fine, Fine2};
use super::list::List;
use super::live::Live;
use super::matrix::Matrix;
use super::sleep::CALM;
use super::solver::{FASTEST, STEP, STEPS_PER_SECOND};

/// Pieces are never longer than this. Shorter ones bend more smoothly and cost more time.
const PIECE: Fx = Fx::ratio(1, 4);

/// How often the pulls are worked out in one go, if a piece is still off by more than
/// [`ENOUGH`]. A rope with a usual load needs one.
const REPEATS: u32 = 12;

/// A piece that is off by less than this part of its length needs no more work.
const ENOUGH: Fine = Fine::ratio(1, 1000);

/// How much longer a piece gets, as a part of its length, for each unit of pull.
const GIVE: Fine = Fine::ratio(1, 256);

/// What a rope is between two ticks.
#[derive(Clone)]
pub struct Cord {
    /// Where the object was at the start. A far end that is tied to the background is there.
    pub start: Fine2,
    /// How long it is if the component says nothing about that.
    pub long: Fx,
    /// From the end on the object to the far one, and how fast each point is.
    pub points: List<Fine2>,
    pub speeds: List<Fine2>,
    /// How hard each piece was pulled in the last small step.
    pub tensions: List<Fine>,
    /// The pieces that are torn, in order. It is one, or all that no end is left to hold.
    pub torn: Vec<u32>,
    /// Whether the far end hangs free.
    pub loose: bool,
    /// For how many ticks it has hardly moved.
    pub calm: u8,
    /// Sums up what it hung on when it came to rest.
    pub seal: u64,
}

impl StateHash for Cord {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Cord { start, long, points, speeds, tensions, torn, loose, calm, seal } = self;
        start.hash_into(hasher);
        long.hash_into(hasher);
        points.hash_into(hasher);
        speeds.hash_into(hasher);
        tensions.hash_into(hasher);
        torn.hash_into(hasher);
        loose.hash_into(hasher);
        calm.hash_into(hasher);
        seal.hash_into(hasher);
    }
}

/// How many pieces a rope of this length has.
fn pieces(long: Fx) -> u32 {
    let pieces = long.raw().max(0).unsigned_abs().div_ceil(PIECE.raw().unsigned_abs());
    u32::try_from(pieces).unwrap_or(u32::MAX).max(2)
}

impl Cord {
    /// A rope that lies straight from one end to the other. One with a loose end lies from
    /// `from` toward `toward`, as long as it is.
    pub fn new(start: Fine2, from: Fine2, toward: Fine2, long: Fx, is_loose: bool) -> Cord {
        let apart = toward - from;
        let far = apart.length();
        let count = pieces(long);
        let step = if is_loose {
            let way = if far == Fine::ZERO { Fine2::UP } else { apart * Fine::ONE.over(far) };
            way * Fine::from(long)
        } else {
            apart
        };
        let part = |at: u32| Fine::ratio(at.into(), count.into());
        let points = (0..=count).map(|at| from + step * part(at));
        Cord {
            start,
            long,
            points: points.collect(),
            speeds: (0..=count).map(|_| Fine2::ZERO).collect(),
            tensions: (0..count).map(|_| Fine::ZERO).collect(),
            torn: Vec::new(),
            loose: is_loose,
            calm: 0,
            seal: 0,
        }
    }

    pub fn count(&self) -> u32 {
        self.tensions.count()
    }

    /// Tears the piece that is closest to a place. Nothing happens if that one is torn.
    pub fn cut(&mut self, near: Fine2) -> bool {
        let middle = |piece: u32| (self.points[piece] + self.points[piece + 1]) * Fine::ratio(1, 2);
        let closest = (0..self.count()).min_by_key(|piece| (middle(*piece) - near).length());
        closest.is_some_and(|piece| self.tear(piece))
    }

    /// A rope tears once. What is then on neither end is gone.
    pub fn tear(&mut self, piece: u32) -> bool {
        if !self.torn.is_empty() {
            return false;
        }
        let end = if self.loose { self.count() } else { piece + 1 };
        self.torn = (piece..end).collect();
        self.calm = 0;
        true
    }

    /// Adds or takes away pieces next to the end on the object, as a winch does, until there
    /// are as many as this length needs.
    pub fn resize(&mut self, long: Fx) {
        let wanted = pieces(long);
        while self.count() < wanted {
            let between = (self.points[0] + self.points[1]) * Fine::ratio(1, 2);
            self.points.insert(1, between);
            self.speeds.insert(1, self.speeds[1]);
            self.tensions.insert(1, self.tensions[0]);
            self.torn.iter_mut().filter(|torn| **torn > 0).for_each(|torn| *torn += 1);
        }
        while self.count() > wanted {
            self.points.remove(1);
            self.speeds.remove(1);
            self.tensions.remove(0);
            self.torn.iter_mut().for_each(|torn| *torn = torn.saturating_sub(1));
            self.torn.dedup();
        }
    }
}

/// What a tick knows about one end of a rope.
#[derive(Clone, Copy)]
pub enum End {
    /// On this mover, at this point of it. A mover that nothing can push stands still or is
    /// driven.
    On {
        mover: u32,
        arm: Fine2,
    },
    Free,
}

impl End {
    pub fn mover(self) -> u32 {
        match self {
            End::On { mover, .. } => mover,
            End::Free => 0,
        }
    }
}

/// A rope during a tick.
pub struct Line {
    pub object: EntityId,
    pub cord: Cord,
    pub ends: [End; 2],
    /// The mass of each point between the ends, and the length of each piece.
    heft: Fine,
    length: Fine,
    gravity: Fine,
    drag: Fine,
    /// Where each point goes in this small step, and where it would go without the rope.
    next: List<Fine2>,
    free: List<Fine2>,
    pulls: List<Fine>,
    /// The pushes that each piece needed in the small steps of this tick.
    pub loads: List<Fine>,
    /// What the ends on bodies were given in this small step, as weight times how far.
    given: [Fine2; 2],
    chain: Chain,
    change: Change,
    nodes: List<Node>,
    pieces: List<Piece>,
}

/// What a line needs to know of the component.
pub struct Of {
    pub long: Fx,
    pub weight: Fx,
    pub gravity: Fx,
    pub drag: Fx,
}

impl Line {
    pub fn new(object: EntityId, cord: Cord, ends: [End; 2], of: &Of) -> Line {
        let count = cord.count();
        let count_of = Fine::ratio(count.into(), 1);
        let loads = (0..count).map(|_| Fine::ZERO).collect();
        Line {
            object,
            ends,
            heft: Fine::from(of.weight.max(Fx::ratio(1, 100))).over(count_of),
            length: Fine::from(of.long).over(count_of),
            gravity: of.gravity.into(),
            drag: of.drag.into(),
            next: cord.points.clone(),
            free: cord.points.clone(),
            pulls: (0..count).map(|_| Fine::ZERO).collect(),
            loads,
            given: [Fine2::ZERO; 2],
            chain: Chain::default(),
            change: Change::default(),
            nodes: List::new(),
            pieces: List::new(),
            cord,
        }
    }

    /// The movers that it pushes.
    pub fn movers(&self) -> [u32; 2] {
        self.ends.map(End::mover)
    }

    /// The number of the point at an end.
    fn at_end(&self, end: u32) -> u32 {
        if end == 0 { 0 } else { self.cord.count() }
    }

    /// Which end a point is, if it is one.
    fn end_at(&self, point: u32) -> Option<u32> {
        [0, 1].into_iter().find(|end| self.at_end(*end) == point)
    }

    /// Where an end that is on something is, and how fast, and the way to it from the middle.
    fn anchor(&self, end: u32, live: &List<Live>) -> Option<(Fine2, Fine2, Fine2)> {
        let End::On { mover, arm } = self.end(end) else { return None };
        let arm = arm.turned(live[mover].along());
        Some((live[mover].position() + arm, live[mover].speed_at(arm), arm))
    }

    fn end(&self, end: u32) -> End {
        let [near, far] = self.ends;
        if end == 0 { near } else { far }
    }

    /// Both ends on one mover would only push it against itself.
    fn is_on_one(&self) -> bool {
        let [a, b] = self.movers();
        a == b
    }

    /// Lets the points fall for one small step, as far as nothing holds them.
    pub fn start(&mut self, live: &List<Live>) {
        let kept = (Fine::ONE - self.drag * STEP).max(Fine::ZERO);
        let limit = |speed: Fine| speed.clamp(-FASTEST, FASTEST);
        for (at, speed) in (0..).zip(self.cord.speeds.iter_mut()) {
            speed.y -= self.gravity * STEP;
            *speed = Fine2::new(limit(speed.x * kept), limit(speed.y * kept));
            self.free[at] = self.cord.points[at] + *speed * STEP;
            self.next[at] = self.free[at];
        }
        for end in 0..2 {
            if let Some((at, speed, _)) = self.anchor(end, live) {
                let point = self.at_end(end);
                self.next[point] = at + speed * STEP;
            }
        }
        self.pulls.iter_mut().for_each(|pull| *pull = Fine::ZERO);
        self.given = [Fine2::ZERO; 2];
    }

    fn is_torn(&self, piece: u32) -> bool {
        self.cord.torn.binary_search(&piece).is_ok()
    }

    /// Looks at all pieces, and returns how far the worst of them is off.
    fn measure(&mut self) -> Fine {
        self.pieces.clear();
        let mut worst = Fine::ZERO;
        for piece in 0..self.pulls.count() {
            let apart = self.next[piece + 1] - self.next[piece];
            let now = apart.length();
            let one_over = Fine::ONE.over(now);
            let way = if now == Fine::ZERO { Fine2::UP } else { apart * one_over };
            let is_torn = self.is_torn(piece);
            let stretch = if is_torn { -self.length } else { now - self.length };
            let pull = if is_torn { Fine::ZERO } else { self.pulls[piece] };
            let tension = if is_torn { Fine::ZERO } else { self.cord.tensions[piece] };
            worst = worst.max(if pull > Fine::ZERO { stretch.abs() } else { stretch });
            // A very short piece would be far too stiff sideways.
            let shortest = self.length * Fine::ratio(1, 8);
            let per_length = if now < shortest { Fine::ONE.over(shortest) } else { one_over };
            let give = self.length * GIVE;
            self.pieces.push(Piece { way, per_length, stretch, pull, tension, give });
        }
        worst
    }

    /// Says for each point how heavy it is, and what it still needs to be pushed by.
    fn weigh_points(&mut self, live: &List<Live>) {
        self.nodes.clear();
        let inner = Matrix::even(self.heft);
        let last = self.next.count() - 1;
        for at in 0..=last {
            let toward = |piece: u32| self.pieces[piece].way * self.pulls[piece];
            let after = if at < last { toward(at) } else { Fine2::ZERO };
            let before = at.checked_sub(1).map_or(Fine2::ZERO, toward);
            let pulled = after - before;
            let end = self.end_at(at);
            let held = end.and_then(|end| Some((end, self.anchor(end, live)?)));
            let node = match held {
                Some((end, (_, _, arm))) => {
                    let End::On { mover, .. } = self.end(end) else { continue };
                    let mover = &live[mover];
                    let is_pushed = mover.lightness() > Fine::ZERO && !self.is_on_one();
                    let gives = is_pushed.then(|| {
                        let across = arm.left();
                        let turned = Matrix::outer(across, across).times(mover.turn_lightness());
                        (Matrix::even(mover.lightness()) + turned).inverse()
                    });
                    Node { heft: gives, owed: pulled - *self.given_to(end) }
                }
                None => {
                    let owed = pulled - (self.next[at] - self.free[at]) * self.heft;
                    Node { heft: Some(inner), owed }
                }
            };
            self.nodes.push(node);
        }
    }

    fn given_to(&mut self, end: u32) -> &mut Fine2 {
        let [near, far] = &mut self.given;
        if end == 0 { near } else { far }
    }

    /// Pulls the points and what the ends are on, until no piece is longer than it should be.
    pub fn pull(&mut self, live: &List<Live>) {
        for repeat in 0..REPEATS {
            for end in 0..2 {
                if let Some((at, speed, _)) = self.anchor(end, live) {
                    let point = self.at_end(end);
                    self.next[point] = at + speed * STEP;
                }
            }
            let worst = self.measure();
            if repeat > 0 && worst < self.length * ENOUGH {
                break;
            }
            self.weigh_points(live);
            self.chain.solve(&self.nodes, &self.pieces, &mut self.change);
            self.apply(live);
        }
    }

    fn apply(&mut self, live: &List<Live>) {
        // A wild guess is cut short, so that it cannot run away.
        let far = self.change.moved.iter().map(|moved| moved.x.abs().max(moved.y.abs())).max();
        let part = far.filter(|far| *far > self.length).map(|far| self.length.over(far));
        for at in 0..self.change.moved.count() {
            let moved = self.change.moved[at];
            let moved = part.map_or(moved, |part| moved * part);
            match self.end_at(at).map(|end| (end, self.end(end))) {
                Some((end, End::On { mover, arm })) => {
                    if let Some(heft) = self.nodes[at].heft {
                        let push = heft.of(moved);
                        *self.given_to(end) += push;
                        let arm = arm.turned(live[mover].along());
                        live[mover].nudge(arm, push * STEPS_PER_SECOND);
                    }
                }
                _ => self.next[at] += moved,
            }
        }
        for (pull, pulled) in self.pulls.iter_mut().zip(self.change.pulled.iter()) {
            let pulled = part.map_or(*pulled, |part| *pulled * part);
            *pull = (*pull + pulled).max(Fine::ZERO);
        }
    }

    /// Moves the points to where they are after the small step.
    pub fn finish(&mut self, live: &List<Live>) {
        for (at, point) in (0..).zip(self.cord.points.iter_mut()) {
            self.cord.speeds[at] = (self.next[at] - *point) * STEPS_PER_SECOND;
            *point = self.next[at];
        }
        for end in 0..2 {
            if let Some((at, speed, _)) = self.anchor(end, live) {
                let point = self.at_end(end);
                (self.cord.points[point], self.cord.speeds[point]) = (at, speed);
            }
        }
        self.gather_the_gone();
        let tensions = self.cord.tensions.iter_mut().zip(self.loads.iter_mut());
        for ((tension, load), pull) in tensions.zip(self.pulls.iter()) {
            *tension = *pull;
            *load += *pull * STEPS_PER_SECOND;
        }
    }

    /// Puts every point that no piece holds where the one before it is, so that it does not
    /// fall for ever.
    fn gather_the_gone(&mut self) {
        let last = self.cord.count();
        for at in 1..=last {
            let is_anchored = at == last && matches!(self.ends[1], End::On { .. });
            let is_gone = self.is_torn(at - 1) && (at == last || self.is_torn(at));
            if is_gone && !is_anchored {
                self.cord.points[at] = self.cord.points[at - 1];
                self.cord.speeds[at] = Fine2::ZERO;
            }
        }
    }

    /// Whether nothing of it moves in a way that anybody would see.
    pub fn is_still(&self) -> bool {
        self.cord.speeds.iter().all(|speed| speed.x.abs().max(speed.y.abs()) < CALM)
    }
}
