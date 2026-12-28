//! The pulls in the pieces of a rope, all worked out at once.
//!
//! Each piece pulls its two ends together, and no piece can push. Rounds, as they are used for
//! contacts, would need hundreds of them for a long rope with a heavy load, so this goes along
//! the rope once and back once.
//!
//! A rope that is pulled tight also resists being bent sideways, the more the harder it is
//! pulled. That is part of what is solved here. Without it a heavy load on a light rope swings
//! sideways faster than a small step can follow.
//!
//! All numbers are about one small step: positions are where the points will be after it, and a
//! pull is the weight that it moves times how far.

use super::fine::{Fine, Fine2};
use super::list::List;
use super::matrix::Matrix;

/// How often the pieces that would have to push are taken out, before the rest is good enough.
const PASSES: u32 = 8;

/// A point of the rope, or one of its ends.
#[derive(Clone, Copy)]
pub struct Node {
    /// How heavy it is, in each direction. Nothing for what does not move.
    pub heft: Option<Matrix>,
    /// What it has to be pushed by, on top of the pieces, to be where it says it is.
    pub owed: Fine2,
}

/// The piece between a point and the next one.
#[derive(Clone, Copy)]
pub struct Piece {
    /// Which way it goes, toward the next point.
    pub way: Fine2,
    /// One part of its length.
    pub per_length: Fine,
    /// How much longer than it should be.
    pub stretch: Fine,
    /// All that it has pulled so far, which is never less than nothing.
    pub pull: Fine,
    /// How hard it is pulled, as far as known, such as in the step before. It only says how
    /// hard the piece is to bend, so it does not have to be exact.
    pub tension: Fine,
    /// How much longer it gets for each unit of pull, as real rope does. It is very little, but
    /// without it a rope that is too short for where its ends are would pull without limit.
    pub give: Fine,
}

/// What changes, to make the pieces as long as they should be.
#[derive(Default)]
pub struct Change {
    /// How far each point moves.
    pub moved: List<Fine2>,
    /// How much more each piece pulls.
    pub pulled: List<Fine>,
}

/// What is known of a point and the piece before it while going along the rope.
#[derive(Clone, Copy, Default)]
struct Step {
    /// How far the point moves without the piece after it, and how far for each push of it.
    moved: Fine2,
    gives: Matrix,
    /// The pull of the piece before, and what it loses for each push of the piece after.
    pulled: Fine,
    less: Fine2,
}

/// Kept from one solve to the next, so that nothing has to be made anew.
#[derive(Default)]
pub struct Chain {
    steps: List<Step>,
    held: List<bool>,
}

/// The part of a piece's pull that holds its ends where they are sideways.
fn sideways(piece: &Piece) -> Matrix {
    let across = piece.way.left();
    let tension = piece.pull.max(piece.tension);
    Matrix::outer(across, across).times(tension * piece.per_length)
}

impl Chain {
    pub fn solve(&mut self, nodes: &List<Node>, pieces: &List<Piece>, change: &mut Change) {
        self.held.clear();
        // A slack piece that does not pull is left out from the start.
        self.held.extend(
            pieces.iter().map(|piece| piece.pull <= Fine::ZERO && piece.stretch < Fine::ZERO),
        );
        for _ in 0..PASSES {
            self.forward(nodes, pieces);
            self.backward(pieces, change);
            let mut is_done = true;
            for (at, piece) in (0..).zip(pieces.iter()) {
                if !self.held[at] && piece.pull + change.pulled[at] < Fine::ZERO {
                    self.held[at] = true;
                    is_done = false;
                }
            }
            if is_done {
                return;
            }
        }
    }

    /// The sideways hold of a piece that is in use.
    fn holding(&self, pieces: &List<Piece>, at: u32) -> Matrix {
        pieces.get(at).filter(|_| !self.held[at]).map_or(Matrix::ZERO, sideways)
    }

    /// What a point gets from the pieces next to it that are left out, which only take back
    /// what they have pulled.
    fn taken_back(&self, pieces: &List<Piece>, point: u32) -> Fine2 {
        let of = |at: u32| {
            pieces.get(at).filter(|_| self.held[at]).map_or(Fine2::ZERO, |p| p.way * -p.pull)
        };
        let before = point.checked_sub(1).map_or(Fine2::ZERO, of);
        of(point) - before
    }

    fn forward(&mut self, nodes: &List<Node>, pieces: &List<Piece>) {
        self.steps.clear();
        let mut last = Step::default();
        if let Some(heft) = nodes[0].heft {
            last.gives = (heft + self.holding(pieces, 0)).inverse();
            last.moved = last.gives.of(nodes[0].owed + self.taken_back(pieces, 0));
        }
        self.steps.push(last);
        for (at, piece) in (0..).zip(pieces.iter()) {
            let node = &nodes[at + 1];
            let is_held = self.held[at];
            let held = self.holding(pieces, at);
            let through = held * last.gives;
            let stiff =
                node.heft.map(|heft| heft + held + self.holding(pieces, at + 1) - through * held);
            let room = stiff.map_or(Matrix::ZERO, Matrix::inverse);
            let owed = node.owed + self.taken_back(pieces, at + 1) + held.of(last.moved);
            let mut next = Step { moved: room.of(owed), gives: room, ..Step::default() };
            if !is_held {
                // What the piece does to the point, seen with all that hangs behind it.
                let reach = piece.way - through.of(piece.way);
                let spread = room.of(reach);
                let part =
                    -last.gives.of(piece.way).dot(piece.way) - spread.dot(reach) - piece.give;
                if part != Fine::ZERO {
                    let wanted =
                        piece.way.dot(last.moved) - piece.stretch + piece.give * piece.pull;
                    next.pulled = (wanted - spread.dot(owed)).over(part);
                    next.less = Fine2::new(spread.x.over(part), spread.y.over(part));
                    next.moved = next.moved - spread * next.pulled;
                    next.gives = room + Matrix::outer(spread, next.less);
                }
            }
            last = next;
            self.steps.push(last);
        }
    }

    fn backward(&self, pieces: &List<Piece>, change: &mut Change) {
        let count = self.steps.count();
        change.moved.fill(count, Fine2::ZERO);
        change.pulled.fill(pieces.count(), Fine::ZERO);
        // What the piece after a point does to it, with the move of the point behind it.
        let mut push = Fine2::ZERO;
        for at in (0..count).rev() {
            let step = &self.steps[at];
            change.moved[at] = step.moved + step.gives.of(push);
            let Some(before) = at.checked_sub(1) else { break };
            let piece = &pieces[before];
            if self.held[before] {
                change.pulled[before] = -piece.pull;
                push = Fine2::ZERO;
            } else {
                change.pulled[before] = step.pulled - step.less.dot(push);
                push = piece.way * change.pulled[before] + sideways(piece).of(change.moved[at]);
            }
        }
    }
}
