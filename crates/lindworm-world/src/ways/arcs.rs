//! The arcs of jumps: simulated once for each kind of jumper, exactly as physics moves a body
//! through free air, and then only compared with the cells of a map.

#![expect(clippy::disallowed_types, reason = "counts places in a list")]

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use lindworm_sim::{Fx, Vec2};

use super::lattice::Node;
use crate::physics::fine::Fine;
use crate::physics::{SUBSTEP, SUBSTEPS};
use crate::{STEP, TICKS_PER_SECOND};

/// What one kind of jumper can do, and how large it is. Lengths are in the world, times in
/// seconds.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Profile {
    /// Half its width, and its height.
    pub half: Fx,
    pub tall: Fx,
    /// How fast it walks, and how fast it jumps off.
    pub speed: Fx,
    pub jump: Fx,
    pub gravity: Fx,
}

/// A jump from one cell to another: what it needs to be free, and how long it takes.
#[derive(Clone, Debug)]
pub struct Flight {
    /// How many cells to the side and up it lands.
    pub to: Node,
    /// It only moves sideways once it has risen this high, such as past the lip of a ledge.
    pub lift: Fx,
    pub ticks: u32,
    /// Cells that it flies through, from where it jumps off.
    pub cells: Vec<Node>,
    /// Cells that it falls past, in which a platform would catch it.
    pub ledges: Vec<Node>,
    /// The cells under its feet where it lands, one of which has to hold it.
    pub ground: Vec<Node>,
}

/// How fast a walker goes toward a place this far away: its speed, or less, so that it comes
/// to a stop right there.
pub fn toward(far: Fx, speed: Fx) -> Fx {
    far.saturating_div(STEP).clamp(-speed, speed)
}

/// The speed in the air of a jump that goes `way` to the side, from where it is now. One that
/// is still rising waits until it has risen by `lift`.
pub fn steer(profile: &Profile, lift: Fx, way: Fx, (risen, rise): (Fx, Fx)) -> Fx {
    if risen < lift && rise > Fx::ZERO { Fx::ZERO } else { toward(way, profile.speed) }
}

/// Something that flies, with its speed, moved as physics moves a body that nothing touches.
#[derive(Clone, Copy)]
pub struct Flying {
    pub at: Vec2,
    pub velocity: Vec2,
}

impl Flying {
    /// One tick, and where it was after each of the steps in it.
    pub fn tick(&mut self, gravity: Fx) -> [Vec2; SUBSTEPS as usize] {
        let [mut x, mut y] = [Fine::from(self.at.x), Fine::from(self.at.y)];
        let [across, mut up] = [Fine::from(self.velocity.x), Fine::from(self.velocity.y)];
        let gravity = Fine::from(gravity).times(SUBSTEP);
        let mut passed = [Vec2::ZERO; SUBSTEPS as usize];
        for place in &mut passed {
            up -= gravity;
            x = x.plus(across.times(SUBSTEP));
            y = y.plus(up.times(SUBSTEP));
            *place = Vec2::new(x.to_fx(), y.to_fx());
        }
        self.at = Vec2::new(x.to_fx(), y.to_fx());
        self.velocity.y = up.to_fx();
        passed
    }
}

/// The cells that a box with its bottom middle at a place reaches into, on a map whose cell 0,
/// 0 has the middle of its bottom at 0, 0.
pub fn covered(profile: &Profile, cell: Vec2, at: Vec2) -> impl Iterator<Item = Node> {
    // What only touches a side is not in the way, as in physics.
    let edge = cell.x.min(cell.y) * Fx::ratio(1, 1024);
    let half = cell.x * Fx::ratio(1, 2);
    let column = |x: Fx| (x + half).saturating_div(cell.x).floor();
    let row = |y: Fx| y.saturating_div(cell.y).floor();
    let columns = column(at.x - profile.half + edge)..=column(at.x + profile.half - edge);
    let rows = row(at.y + edge)..=row(at.y + profile.tall - edge);
    rows.flat_map(move |y| columns.clone().map(move |x| [x, y]))
}

/// All jumps of a kind of jumper, on a map with cells of this size.
pub fn flights(profile: &Profile, cell: Vec2) -> Vec<Flight> {
    if profile.jump <= Fx::ZERO || profile.gravity <= Fx::ZERO || profile.speed <= Fx::ZERO {
        return Vec::new();
    }
    let apex = (profile.jump * profile.jump).saturating_div(profile.gravity * Fx::int(2));
    let up = apex.saturating_div(cell.y).floor().max(0);
    let down = up + 4;
    // How far to the side it can get while it falls to the lowest row.
    let falls = Fine::from(Fx::int(2) * (apex + cell.y * Fx::int(down)));
    let seconds = falls.over(Fine::from(profile.gravity)).root().to_fx()
        + profile.jump.saturating_div(profile.gravity);
    let far = (seconds * profile.speed).saturating_div(cell.x).floor() + 1;
    let mut found: Vec<Flight> = Vec::new();
    for dy in -down..=up {
        for dx in -far..=far {
            let above = cell.y * Fx::int(dy.max(0)) + Fx::ratio(1, 64);
            let first = simulate(profile, cell, [dx, dy], Fx::ZERO);
            // Past a lip it has to rise before it can move to the side.
            let second = (dx != 0).then(|| simulate(profile, cell, [dx, dy], above)).flatten();
            for flight in [first, second].into_iter().flatten() {
                let is_new = !found.iter().any(|known| {
                    known.to == flight.to
                        && known.cells == flight.cells
                        && known.ledges == flight.ledges
                        && known.ground == flight.ground
                });
                if is_new {
                    found.push(flight);
                }
            }
        }
    }
    found
}

/// A jump from the cell 0, 0 to another, if it lands there.
fn simulate(profile: &Profile, cell: Vec2, to: Node, lift: Fx) -> Option<Flight> {
    let [across, floor] = [cell.x * Fx::int(to[0]), cell.y * Fx::int(to[1])];
    let mut flying = Flying { at: Vec2::ZERO, velocity: Vec2::new(Fx::ZERO, profile.jump) };
    let mut cells = BTreeSet::new();
    let mut ledges = BTreeSet::new();
    cells.extend(covered(profile, cell, flying.at));
    for tick in 1..=20 * TICKS_PER_SECOND {
        let rising = (flying.at.y, flying.velocity.y);
        flying.velocity.x = steer(profile, lift, across - flying.at.x, rising);
        let start = flying.at;
        let before = start.y;
        let passed = flying.tick(profile.gravity);
        let is_falling = flying.velocity.y < Fx::ZERO;
        if is_falling && before >= floor && flying.at.y <= floor {
            // Anywhere in the cell, from whose middle it can walk on.
            let lands = (flying.at.x - across).abs() <= cell.x * Fx::ratio(7, 16);
            let at = Vec2::new(flying.at.x, floor);
            cells.extend(covered(profile, cell, Vec2::new(at.x, before)));
            cells.extend(covered(profile, cell, at));
            let feet = covered(profile, cell, at).filter(|[_, y]| *y == to[1]);
            return lands.then(|| Flight {
                to,
                lift,
                ticks: tick,
                cells: cells.into_iter().collect(),
                ledges: ledges.into_iter().collect(),
                ground: feet.map(|[x, y]| [x, y - 1]).collect(),
            });
        }
        // Past its highest point and below where it should have landed.
        if is_falling && flying.at.y < floor - cell.y {
            return None;
        }
        let mut last = start;
        for at in passed {
            // Physics looks for what a body runs into from where it was a moment before. So a
            // corner that is only just passed is in the way too.
            for end in [at, Vec2::new(at.x, last.y), Vec2::new(last.x, at.y)] {
                cells.extend(covered(profile, cell, end));
            }
            let row = |y: Fx| y.saturating_div(cell.y).floor();
            // It falls through the top of a row.
            if at.y < last.y && row(at.y) < row(last.y) {
                let feet = covered(profile, cell, at);
                let below = row(last.y) - 1;
                ledges.extend(feet.map(|[x, _]| [x, below]));
            }
            last = at;
        }
    }
    None
}
