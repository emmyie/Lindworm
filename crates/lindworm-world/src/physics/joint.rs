//! What holds two movers together: a hinge at one point, or a rail along a line.
//!
//! Both can have a spring, a motor and limits. These act along one way, which is the angle
//! between the two for a hinge and the line for a rail, so they are the same for both.

use lindworm_sim::Fx;

use super::fine::{Fine, Fine2};
use super::list::List;
use super::live::Live;
use super::solver::{PIN, STEP, STEPS_PER_SECOND, push_apart, solve, speed_between};
use crate::TICKS_PER_SECOND;

/// The usual gravity of a body. Strengths are told as the weight that they can hold under it.
const USUAL_GRAVITY: Fx = Fx::int(20);

/// Keeps a point of one mover at a point of another, or on a line through it.
#[derive(Clone)]
pub struct Pin {
    pub movers: [u32; 2],
    /// Seen from the middle of each mover.
    pub points: [Fine2; 2],
    /// The difference of their angles that the spring turns back to.
    pub rest: u32,
    /// Swings per second.
    pub spring: Fine,
    /// For a rail, which way the line goes, seen from the second mover.
    pub line: Option<Fine2>,
    pub motor: Option<Motor>,
    pub limit: Option<Limit>,
    /// What kept the two together in the last step: the push at the point of a hinge. For a
    /// rail, the push toward the line and then the twist that keeps them from turning.
    pub push: Fine2,
    /// All that was needed to hold them in the small steps of this tick, without turning.
    pub load: Fine,
}

#[derive(Clone)]
pub struct Motor {
    /// Radians or units per second.
    pub speed: Fine,
    /// The most that it pushes in one small step.
    pub most: Fine,
    /// What it pushed in the last step.
    pub push: Fine,
}

#[derive(Clone)]
pub struct Limit {
    /// Radians from the angle at the start, or units along the line from where it started.
    pub low: Fine,
    pub high: Fine,
    /// What held it in the last step, at the low end and at the high one.
    pub pushes: [Fine; 2],
}

/// The push that a motor of this force can give in one small step, on a hinge one unit
/// away from its point.
pub fn most_of(force: Fx) -> Fine {
    Fine::from(force.saturating_mul(USUAL_GRAVITY)) * STEP
}

/// Whether what was needed to hold them in this tick is more than this weight.
pub fn is_too_much(load: Fine, weight: Fx) -> bool {
    let most = Fine::from(weight.saturating_mul(USUAL_GRAVITY));
    weight > Fx::ZERO && load * Fine::ratio(TICKS_PER_SECOND.into(), 1) > most
}

/// What a push along a [`Way`] does while the rest of the joint stays together.
struct Held {
    /// How much the speed along the way changes for each unit of push.
    give: Fine,
    /// What the rest of the joint pushes at the same time, for each unit of push.
    back: Fine2,
}

/// The way that a spring, a motor and limits act along.
#[derive(Clone, Copy)]
enum Way {
    /// The angle of the first mover, seen from the second.
    Turn {
        movers: [u32; 2],
        angle: Fine,
    },
    Slide {
        movers: [u32; 2],
        arms: [Fine2; 2],
        axis: Fine2,
        at: Fine,
    },
}

impl Way {
    /// How far along it they are.
    fn at(self) -> Fine {
        match self {
            Way::Turn { angle, .. } => angle,
            Way::Slide { at, .. } => at,
        }
    }

    fn speed(self, live: &List<Live>) -> Fine {
        match self {
            Way::Turn { movers: [a, b], .. } => live[a].spin() - live[b].spin(),
            Way::Slide { movers, arms, axis, .. } => speed_between(live, movers, arms).dot(axis),
        }
    }

    /// How much the speed changes, for each unit of push.
    fn give(self, live: &List<Live>) -> Fine {
        match self {
            Way::Turn { movers: [a, b], .. } => live[a].turn_lightness() + live[b].turn_lightness(),
            Way::Slide { movers: [a, b], arms, axis, .. } => {
                live[a].give(arms[0], axis) + live[b].give(arms[1], axis)
            }
        }
    }

    fn push(self, live: &List<Live>, push: Fine) {
        match self {
            Way::Turn { movers: [a, b], .. } => {
                let [a, b] = [&live[a], &live[b]];
                a.turn_faster(push * a.turn_lightness());
                b.turn_faster(-push * b.turn_lightness());
            }
            Way::Slide { movers, arms, axis, .. } => push_apart(live, movers, arms, axis * push),
        }
    }
}

impl Pin {
    /// Where the two points are, seen from the middles.
    fn arms(&self, live: &List<Live>) -> [Fine2; 2] {
        let [a, b] = self.movers;
        let [point_a, point_b] = self.points;
        [point_a.turned(live[a].along()), point_b.turned(live[b].along())]
    }

    fn angle(&self, live: &List<Live>) -> Fine {
        let [a, b] = self.movers;
        Fine::from_turn(live[a].turn().wrapping_sub(live[b].turn()).wrapping_sub(self.rest))
    }

    /// The angle from half a turn below `middle` to half a turn above it.
    fn angle_around(&self, live: &List<Live>, middle: Fine) -> Fine {
        let angle = self.angle(live);
        let half = Fine::TURN * Fine::ratio(1, 2);
        if angle < middle - half {
            angle + Fine::TURN
        } else if angle >= middle + half {
            angle - Fine::TURN
        } else {
            angle
        }
    }

    /// For a rail: the line now, the arms to the point of the first mover, and how far that
    /// point is from where it started, along the line and beside it.
    fn line_now(&self, live: &List<Live>, line: Fine2) -> (Fine2, [Fine2; 2], Fine2) {
        let [a, b] = self.movers;
        let [arm, start] = self.arms(live);
        let point = live[a].position() + arm;
        let axis = line.turned(live[b].along());
        let off = point - live[b].position() - start;
        let off = Fine2::new(off.dot(axis), off.dot(axis.left()));
        (axis, [arm, point - live[b].position()], off)
    }

    /// What a push along the way does while the rest of the joint stays together.
    fn held(&self, live: &List<Live>, way: Way) -> Held {
        let [a, b] = self.movers.map(|mover| &live[mover]);
        let [inertia_a, inertia_b] = [a.turn_lightness(), b.turn_lightness()];
        // What a push along the way does to what the rest of the joint holds still, and the
        // push of the rest that takes that back.
        let (lever, back) = match way {
            Way::Turn { .. } => {
                let arms = self.arms(live);
                let give = |side: Fine2| a.given(arms[0], side) + b.given(arms[1], side);
                let lever = arms[0].left() * inertia_a + arms[1].left() * inertia_b;
                (lever, solve(give(Fine2::RIGHT), give(Fine2::UP), lever))
            }
            Way::Slide { arms, axis, .. } => {
                let side = axis.left();
                let beside = a.given(arms[0], axis) + b.given(arms[1], axis);
                let turned = arms[0].cross(axis) * inertia_a + arms[1].cross(axis) * inertia_b;
                let lever = Fine2::new(beside.dot(side), turned);
                let straight = a.give(arms[0], side) + b.give(arms[1], side);
                let mixed = arms[0].cross(side) * inertia_a + arms[1].cross(side) * inertia_b;
                let twist = inertia_a + inertia_b;
                let back = if twist == Fine::ZERO {
                    Fine2::new(lever.x.over(straight), Fine::ZERO)
                } else {
                    solve(Fine2::new(straight, mixed), Fine2::new(mixed, twist), lever)
                };
                (lever, back)
            }
        };
        Held { give: way.give(live) - lever.dot(back), back: -back }
    }

    /// Pushes along the way, and lets the rest of the joint push back at once. One after the
    /// other, something small that is far from its point would hardly get anywhere. What the
    /// rest pushes here always follows from the push along the way, and is not kept: `push`
    /// is only what holds the joint when nothing pushes along it.
    fn push_held(&self, live: &List<Live>, way: Way, held: &Held, push: Fine) {
        way.push(live, push);
        let back = held.back * push;
        match way {
            Way::Turn { .. } => push_apart(live, self.movers, self.arms(live), back),
            Way::Slide { arms, axis, .. } => self.push_line(live, axis, arms, back),
        }
    }

    /// What the motor and the limits push along the way, all together.
    fn along(&self) -> Fine {
        let motor = self.motor.as_ref().map_or(Fine::ZERO, |motor| motor.push);
        let [low, high] = self.limit.as_ref().map_or([Fine::ZERO; 2], |limit| limit.pushes);
        motor + low - high
    }

    fn way(&self, live: &List<Live>) -> Way {
        let movers = self.movers;
        match self.line {
            None => {
                // Read around the middle of the limits, both ends are far from where the angle
                // goes over from one side to the other.
                let limit = self.limit.as_ref();
                let middle = limit.map_or(Fine::ZERO, |it| (it.low + it.high) * Fine::ratio(1, 2));
                Way::Turn { movers, angle: self.angle_around(live, middle) }
            }
            Some(line) => {
                let (axis, arms, off) = self.line_now(live, line);
                Way::Slide { movers, arms, axis, at: off.x }
            }
        }
    }

    /// The spring pulls toward where it was at the start.
    pub fn swing_back(&self, live: &List<Live>) {
        if self.spring == Fine::ZERO {
            return;
        }
        let way = self.way(live);
        let speed = Fine::TURN * self.spring;
        match self.line {
            // Hinges have always pushed like this, and games count on how they swing.
            None => way.push(live, (-way.at() * speed * speed * STEP).over(way.give(live))),
            Some(_) => {
                let held = self.held(live, way);
                let push = (-way.at() * speed * speed * STEP).over(held.give);
                self.push_held(live, way, &held, push);
            }
        }
    }

    /// Pushes as in the step before, which is a good first guess.
    pub fn push_again(&self, live: &List<Live>) {
        if self.motor.is_some() || self.limit.is_some() {
            let way = self.way(live);
            self.push_held(live, way, &self.held(live, way), self.along());
        }
        match self.line {
            None => push_apart(live, self.movers, self.arms(live), self.push),
            Some(line) => {
                let (axis, arms, _) = self.line_now(live, line);
                self.push_line(live, axis, arms, self.push);
            }
        }
    }

    pub fn push(&mut self, live: &List<Live>, moves_back: bool) {
        self.drive(live);
        self.limit(live, moves_back);
        match self.line {
            None => self.hold_point(live, moves_back),
            Some(line) => self.hold_line(live, line, moves_back),
        }
    }

    fn drive(&mut self, live: &List<Live>) {
        if self.motor.is_none() {
            return;
        }
        let way = self.way(live);
        let held = self.held(live, way);
        let Some(motor) = &mut self.motor else { return };
        if held.give <= Fine::ZERO {
            return;
        }
        let change = (motor.speed - way.speed(live)).over(held.give);
        let push = (motor.push + change).clamp(-motor.most, motor.most);
        let change = push - motor.push;
        motor.push = push;
        self.push_held(live, way, &held, change);
    }

    fn limit(&mut self, live: &List<Live>, moves_back: bool) {
        for (end, side) in [(0, Fine::ONE), (1, -Fine::ONE)] {
            let way = self.way(live);
            let held = self.held(live, way);
            let Some(limit) = &mut self.limit else { return };
            if held.give <= Fine::ZERO {
                return;
            }
            let room = [way.at() - limit.low, limit.high - way.at()][end];
            let pushed = &mut limit.pushes[end];
            let change = keep_off(way.speed(live) * side, (room, held.give), *pushed, moves_back);
            *pushed += change;
            self.push_held(live, way, &held, change * side);
        }
    }

    fn hold_point(&mut self, live: &List<Live>, moves_back: bool) {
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

    /// Pushes toward the line with `push.x`, and twists with `push.y`.
    fn push_line(&self, live: &List<Live>, axis: Fine2, arms: [Fine2; 2], push: Fine2) {
        push_apart(live, self.movers, arms, axis.left() * push.x);
        let [a, b] = self.movers.map(|mover| &live[mover]);
        a.turn_faster(push.y * a.turn_lightness());
        b.turn_faster(-push.y * b.turn_lightness());
    }

    /// Keeps the point on the line, and the two from turning against each other.
    fn hold_line(&mut self, live: &List<Live>, line: Fine2, moves_back: bool) {
        let (axis, arms, off) = self.line_now(live, line);
        let side = axis.left();
        let [a, b] = self.movers.map(|mover| &live[mover]);
        let turns = [arms[0].cross(side), arms[1].cross(side)];
        let inertia = [a.turn_lightness(), b.turn_lightness()];
        let speed =
            Fine2::new(speed_between(live, self.movers, arms).dot(side), a.spin() - b.spin());
        let (missing, share, leak) = if moves_back {
            let error = Fine2::new(off.y, self.angle(live));
            (-(speed + error * PIN.rate), PIN.share, PIN.leak)
        } else {
            (-speed, Fine::ONE, Fine::ZERO)
        };
        // How the two speeds change for a push toward the line and for a twist.
        let straight = a.give(arms[0], side) + b.give(arms[1], side);
        let mixed = turns[0] * inertia[0] + turns[1] * inertia[1];
        let twist = inertia[0] + inertia[1];
        let change = if twist == Fine::ZERO {
            Fine2::new(missing.x.over(straight), Fine::ZERO)
        } else {
            solve(Fine2::new(straight, mixed), Fine2::new(mixed, twist), missing)
        };
        let change = change * share - self.push * leak;
        self.push += change;
        self.push_line(live, axis, arms, change);
    }

    /// Notes what it took to hold them in this small step.
    pub fn weigh(&mut self, live: &List<Live>) {
        let mut push = self.push;
        if self.motor.is_some() || self.limit.is_some() {
            let way = self.way(live);
            push += self.held(live, way).back * self.along();
        }
        let straight = match self.line {
            None => push.length(),
            Some(_) => {
                let [low, high] = self.limit.as_ref().map_or([Fine::ZERO; 2], |it| it.pushes);
                push.x.abs() + low + high
            }
        };
        self.load += straight;
    }

    /// Whether its motor wants to move something, so that neither may fall asleep.
    pub fn is_driving(&self) -> bool {
        self.motor.as_ref().is_some_and(|motor| motor.speed != Fine::ZERO)
    }
}

/// The change of the push that keeps one end of a way from being passed. `speed` is toward the
/// inside, `room` is how far it is from the end, and `pushed` what the end pushed before.
fn keep_off(speed: Fine, (room, give): (Fine, Fine), pushed: Fine, moves_back: bool) -> Fine {
    let (back, share, leak) = if room > Fine::ZERO {
        // It may come as close as it likes, but not past.
        (room * STEPS_PER_SECOND, Fine::ONE, Fine::ZERO)
    } else if moves_back {
        (room * PIN.rate, PIN.share, PIN.leak)
    } else {
        (Fine::ZERO, Fine::ONE, Fine::ZERO)
    };
    let change = -(speed + back).over(give) * share - pushed * leak;
    (pushed + change).max(Fine::ZERO) - pushed
}
