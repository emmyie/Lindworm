mod fine;
mod list;
mod solid;
mod solver;

use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, Table, Vec2, fx, hash_fields};

use crate::{Body, Collider, Form, Hinge, Objects, Place, Project};
use fine::{Fine, Fine2};
use list::List;
use solver::{Grip, Mover, Pair, Part, Pin, STEPS, Solver};

/// Bodies stop this far from the middle of the world. Up to here, two of their
/// positions can always be subtracted. The length of the difference can still be
/// too large for an `Fx`.
const EDGE: Fx = fx!(16000);

const LIGHTEST: Fx = fx!(0.01);

/// What [`physics`] reads and changes.
pub struct Moving<'a> {
    pub objects: &'a Objects,
    pub place: &'a mut Table<Place>,
    pub body: &'a mut Table<Body>,
    pub collider: &'a Table<Collider>,
    pub hinge: &'a Table<Hinge>,
    pub touches: &'a mut Touches,
}

/// One object touching another.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Touch {
    pub object: EntityId,
    pub other: EntityId,
    /// From the other object toward this one, with length 1. An object that
    /// stands on another one has a direction that points up.
    pub away: Vec2,
    /// Whether they did not touch in the tick before.
    pub is_new: bool,
}
hash_fields!(Touch { object, other, away, is_new });

/// Which objects touched during the last [`physics`]. Both need a collider.
#[derive(Clone, Default)]
pub struct Touches {
    all: Vec<Touch>,
    // What the next tick goes on from.
    grips: Vec<Grip>,
    holds: Vec<Hold>,
    exact: Vec<Exact>,
}
hash_fields!(Touches { all, grips, holds, exact });

/// Where a body is, before its place was rounded. Without it, slow movements
/// would get lost or pile up in one direction.
#[derive(Clone)]
struct Exact {
    object: EntityId,
    position: Fine2,
    turn: u32,
}
hash_fields!(Exact { object, position, turn });

/// Where a hinge got hold of the other object.
#[derive(Clone)]
struct Hold {
    object: EntityId,
    to: Option<EntityId>,
    at: Vec2,
    /// Seen from the other object, like its `Place` sees it.
    point: Vec2,
    /// How far the object was turned, seen from the other one.
    angle: Angle,
    push: Fine2,
}
hash_fields!(Hold { object, to, at, point, angle, push });

impl Touches {
    pub fn of(&self, id: EntityId) -> impl Iterator<Item = &Touch> {
        self.all.iter().filter(move |touch| touch.object == id)
    }

    /// Every pair, once for each of the two objects.
    pub fn iter(&self) -> impl Iterator<Item = &Touch> {
        self.all.iter()
    }

    pub fn between(&self, object: EntityId, other: EntityId) -> Option<&Touch> {
        let place =
            self.all.binary_search_by_key(&(object, other), |touch| (touch.object, touch.other));
        place.ok().and_then(|place| self.all.get(place))
    }
}

/// Moves every [`Body`], keeps solid colliders apart, holds hinges together, and
/// finds out what touches what. Put it into the list of systems, after those that
/// set velocities.
pub fn physics(world: &mut impl Project) {
    // This function is generic, so it is compiled as a part of the game. `advance`
    // is not, so it is compiled with the engine, which is optimized even while the
    // game is worked on.
    advance(world.moving());
}

fn advance(moving: Moving) {
    let Moving { objects, place, body, collider, hinge, touches } = moving;
    let mut group = Group::new(objects, place, body, collider, &touches.exact);
    let holds = group.hang(hinge, place, &touches.holds);
    group.find_pairs(&holds);
    let Group { objects, mut solver, bodies, .. } = group;

    touches.grips = solver.run(&touches.grips);
    for (id, mover) in &bodies {
        write_back(&solver.movers[*mover], *id, objects, place, body);
    }
    let exact = bodies.iter().map(|(id, mover)| {
        let Mover { position, turn, .. } = solver.movers[*mover];
        Exact { object: *id, position, turn }
    });
    touches.exact = exact.collect();
    touches.exact.sort_by_key(|exact| exact.object);
    touches.holds = holds;
    for (hold, pin) in touches.holds.iter_mut().zip(&solver.pins) {
        hold.push = pin.push;
    }
    let mut found = Vec::new();
    for pair in solver.pairs.iter() {
        let Some(away) = pair.touch else { continue };
        let [object, other] = pair.parts.map(|part| solver.parts[part].object);
        let is_new = touches.between(object, other).is_none();
        let away = away.to_vec();
        found.push(Touch { object, other, away, is_new });
        found.push(Touch { object: other, other: object, away: -away, is_new });
    }
    found.sort_by_key(|touch| (touch.object, touch.other));
    touches.all = found;
}

/// The world, the way the solver sees it.
struct Group<'a> {
    objects: &'a Objects,
    solver: Solver,
    /// Each body and its mover, outer objects first.
    bodies: Vec<(EntityId, u32)>,
    movers: Table<u32>,
}

impl<'a> Group<'a> {
    fn new(
        objects: &'a Objects,
        place: &Table<Place>,
        body: &Table<Body>,
        collider: &Table<Collider>,
        exact: &[Exact],
    ) -> Group<'a> {
        let mut movers = List::new();
        movers.push(Mover { along: Fine2::RIGHT, ..Mover::default() });
        let mut bodies = Vec::new();
        let mut indices = Table::new();
        for (id, body) in body.iter().filter(|(id, _)| place.has(*id)) {
            let place = objects.place(place, id);
            let known = exact.binary_search_by_key(&id, |exact| exact.object).ok();
            let known = known.and_then(|known| exact.get(known));
            // Rules may have moved it since.
            let known = known.filter(|exact| {
                exact.position.to_vec() == place.position && angle(exact.turn) == place.angle
            });
            let (position, turn) = known
                .map_or((place.position.into(), turn(place.angle)), |it| (it.position, it.turn));
            let index = movers.push(mover(body, position, turn));
            bodies.push((id, index));
            indices.set(id, index);
        }
        bodies.sort_by_key(|(id, _)| (depth(objects, *id), *id));
        let (parts, pairs, pins) = (List::new(), List::new(), Vec::new());
        let solver = Solver { movers, parts, pairs, pins };
        let mut group = Group { objects, solver, bodies, movers: indices };

        for (id, collider) in collider.iter() {
            if let Some(part) = group.part(id, collider, &objects.place(place, id)) {
                group.solver.parts.push(part);
            }
        }
        // All bodies at once, so that the parts are only gone through once.
        let mut spreads = List::new();
        for _ in group.solver.movers.iter() {
            spreads.push(Spread::default());
        }
        for part in group.solver.parts.iter().filter(|part| part.is_solid) {
            spreads[part.mover].add(part);
        }
        for (id, index) in &group.bodies {
            if !body[*id].upright {
                let mover = &mut group.solver.movers[*index];
                mover.turn_lightness = mover.lightness.over(spreads[*index].value());
            }
        }
        group
    }

    /// The mover that an object is a part of: its own, or that of the closest
    /// object around it. 0 if there is none.
    fn mover_of(&self, id: EntityId) -> u32 {
        let mut around = core::iter::once(id).chain(self.objects.parents(id));
        around.find_map(|id| self.movers.get(id)).copied().unwrap_or(0)
    }

    /// Nothing, if the collider has no size.
    fn part(&self, id: EntityId, collider: &Collider, place: &Place) -> Option<Part> {
        let half =
            |size: Fx, scale: Fx| (Fine::from(size) * Fine::from(scale)).abs() * Fine::ratio(1, 2);
        let mut half =
            Fine2::new(half(collider.size.x, place.scale.x), half(collider.size.y, place.scale.y));
        if half.x == Fine::ZERO || half.y == Fine::ZERO {
            return None;
        }
        let is_round = collider.form == Form::Round;
        if is_round {
            half = Fine2::new(half.x.max(half.y), half.x.max(half.y));
        }
        let mover = self.mover_of(id);
        let around = &self.solver.movers[mover];
        let offset = around.inner(place.position.into());
        Some(Part {
            object: id,
            mover,
            offset,
            reach: offset.length() + half.length(),
            turn: turn(place.angle).wrapping_sub(around.turn),
            half,
            is_round,
            is_solid: collider.solid,
            grip: Fine::from(collider.friction).root(),
        })
    }

    /// Adds the hinges. The first tick with a hinge decides where it holds.
    fn hang(&mut self, hinge: &Table<Hinge>, place: &Table<Place>, before: &[Hold]) -> Vec<Hold> {
        let mut holds = Vec::new();
        for (object, hinge) in hinge.iter() {
            let Hinge { to, at, spring } = *hinge;
            // Once the other object is gone, the hinge holds nothing.
            if to.is_some_and(|to| to == object || self.objects.get(to).is_none()) {
                continue;
            }
            let own = self.objects.place(place, object);
            let other = to.map(|to| self.objects.place(place, to)).unwrap_or_default();
            let hold =
                before.iter().find(|hold| (hold.object, hold.to, hold.at) == (object, to, at));
            let hold = hold.cloned().unwrap_or_else(|| {
                let distance = own.point(at) - other.position;
                let point = other.inner_distance(distance);
                let angle = own.angle - other.angle;
                Hold { object, to, at, point, angle, push: Fine2::ZERO }
            });
            let movers = [self.mover_of(object), to.map_or(0, |to| self.mover_of(to))];
            if movers[0] == movers[1] {
                continue;
            }
            let [a, b] = movers.map(|mover| &self.solver.movers[mover]);
            let points = [a.inner(own.point(at).into()), b.inner(other.point(hold.point).into())];
            // The spring is about the objects, and the solver about the movers.
            let own_turn = turn(own.angle).wrapping_sub(a.turn);
            let other_turn = turn(other.angle).wrapping_sub(b.turn);
            let rest = turn(hold.angle).wrapping_add(other_turn).wrapping_sub(own_turn);
            let (spring, push) = (spring.into(), hold.push);
            self.solver.pins.push(Pin { movers, points, rest, spring, push });
            holds.push(hold);
        }
        holds
    }

    /// Collects everything that could touch during this tick.
    fn find_pairs(&mut self, holds: &[Hold]) {
        let Solver { movers, parts, pairs, .. } = &mut self.solver;
        let mut boxes = Vec::new();
        for (index, part) in (0..).zip(parts.iter()) {
            let solid = part.solid(movers);
            // As far as it can get in the small steps of this tick, and in one more,
            // for what speeds up meanwhile. 1/10 is for what stands still at first.
            let steps = Fine::ratio(i64::from(STEPS) + 1, 1);
            let haste = movers[part.mover].haste(part.reach) * steps + Fine::ratio(1, 10);
            let reach = solid.reach() + Fine2::new(haste, haste);
            boxes.push((solid.center - reach, solid.center + reach, index, part));
        }
        boxes.sort_by_key(|(low, _, index, _)| (low.x, *index));

        let mut found: Vec<[u32; 2]> = Vec::new();
        let mut rest = boxes.as_slice();
        while let Some(((low, high, index, part), after)) = rest.split_first() {
            rest = after;
            for (other_low, other_high, other_index, other) in after {
                if other_low.x > high.x {
                    break;
                }
                let is_same = part.mover == other.mover && part.mover != 0;
                if !is_same && other_low.y <= high.y && other_high.y >= low.y {
                    found.push([*index.min(other_index), *index.max(other_index)]);
                }
            }
        }
        found.sort();
        for parts_of_pair in found {
            let [a, b] = parts_of_pair.map(|part| &parts[part]);
            let hangs = |a: &Part, b: &Part| {
                holds.iter().any(|hold| {
                    let own = self.movers.get(hold.object);
                    own == Some(&a.mover)
                        && hold.to.is_some_and(|to| {
                            to == b.object || b.mover != 0 && self.movers.get(to) == Some(&b.mover)
                        })
                })
            };
            let can_move = a.mover != 0 || b.mover != 0;
            let is_solid = a.is_solid && b.is_solid && can_move && !hangs(a, b) && !hangs(b, a);
            pairs.push(Pair { parts: parts_of_pair, is_solid, touch: None });
        }
    }
}

fn depth(objects: &Objects, id: EntityId) -> u32 {
    objects.parents(id).fold(0, |depth, _| depth + 1)
}

fn turn(angle: Angle) -> u32 {
    u32::from(angle.raw()) << 16
}

/// The closest angle.
fn angle(turn: u32) -> Angle {
    Angle::from_raw((turn.wrapping_add(1 << 15) >> 16) as u16)
}

fn mover(body: &Body, position: Fine2, turn: u32) -> Mover {
    Mover {
        position,
        turn,
        velocity: body.velocity.into(),
        spin: Fine::from(body.spin) * Fine::TURN * Fine::ratio(1, 360),
        lightness: Fine::ONE.over(body.weight.max(LIGHTEST).into()),
        turn_lightness: Fine::ZERO,
        gravity: body.gravity.into(),
        drag: body.drag.into(),
        bounce: body.bounce.into(),
        along: Fine2::from_turn(turn),
    }
}

/// How much further a body is to turn than to move, for each unit of weight.
/// It grows with the distance of its parts from the middle.
#[derive(Default)]
struct Spread {
    sum: Fine,
    /// The area of all parts.
    whole: Fine,
}

impl Spread {
    fn add(&mut self, part: &Part) {
        let area = part.half.x * part.half.y;
        let own = if part.is_round {
            part.half.x * part.half.x * Fine::ratio(1, 2)
        } else {
            part.half.dot(part.half) * Fine::ratio(1, 3)
        };
        self.sum += (own + part.offset.dot(part.offset)) * area;
        self.whole += area;
    }

    fn value(&self) -> Fine {
        if self.sum == Fine::ZERO {
            // As if it were a box with sides of 1.
            return Fine::ratio(1, 6);
        }
        self.sum.over(self.whole)
    }
}

fn write_back(
    mover: &Mover,
    id: EntityId,
    objects: &Objects,
    places: &mut Table<Place>,
    bodies: &mut Table<Body>,
) {
    let position = mover.position.to_vec();
    let position = Vec2::new(position.x.clamp(-EDGE, EDGE), position.y.clamp(-EDGE, EDGE));
    let angle = angle(mover.turn);
    // Objects around it may have moved as well, but it does not go with them.
    let now = objects.place(places, id);
    let outer = objects.parents(id).next().map(|parent| objects.place(places, parent));
    if let Some(place) = places.get_mut(id) {
        place.position = match outer {
            None => position,
            Some(outer) => place.position + outer.inner_distance(position - now.position),
        };
        place.angle += angle - now.angle;
    }
    if let Some(body) = bodies.get_mut(id) {
        body.velocity = mover.velocity.to_vec();
        body.spin = (mover.spin * Fine::ratio(360, 1)).over(Fine::TURN).to_fx();
    }
}
