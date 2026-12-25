mod block;
mod convex;
mod fine;
mod list;
mod near;
mod shapes;
mod solid;
mod solver;

use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, Table, Vec2, fx, hash_fields};

use crate::blocks::{distance, moved};
use crate::sprite::sheet_of;
use crate::{Body, Cell, Collider, Form, Hinge, Objects, Place, Project, Sheet, Tile, Tiles};
use block::Block;
use convex::{Convex, Weight, split};
use fine::{Fine, Fine2};
use list::List;
pub use near::near;
use shapes::Shapes;
use solver::{Grip, Mover, Pair, Part, Pin, STEPS, Solver};

/// Bodies stop this far from the middle of the world. Up to here, two of their
/// positions can always be subtracted. The length of the difference can still be
/// too large for an `Fx`.
const EDGE: Fx = fx!(16000);

const LIGHTEST: Fx = fx!(0.01);

/// Two directions with an angle of less than about 14 degrees between them count as one.
const SAME_WAY: Fine = Fine::ratio(97, 100);

/// What [`physics`] reads and changes.
pub struct Moving<'a> {
    pub objects: &'a Objects,
    pub place: &'a mut Table<Place>,
    pub body: &'a mut Table<Body>,
    pub collider: &'a Table<Collider>,
    pub hinge: &'a Table<Hinge>,
    pub tiles: &'a Table<Tiles>,
    pub sheets: &'a [Sheet],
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
    /// Where they touched, if one of them is a map with [`Tiles`]. What stands on many
    /// tiles touches the map only once, with one of them here. It has a second touch if
    /// it also leans on a wall of the same map.
    pub cell: Option<Cell>,
}
hash_fields!(Touch { object, other, away, is_new, cell });

/// Which objects touched during the last [`physics`]. Both need a collider, or solid
/// tiles.
///
/// Two objects touch once. Only if one of them is a map or has a free form, they can touch
/// in several directions, such as a player who stands on it and leans on its wall. There is
/// one touch for each of them then.
#[derive(Clone, Default)]
pub struct Touches {
    /// Sorted by the object, and then by the other one.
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
        let start = self.all.partition_point(|touch| touch.object < id);
        self.all.iter().skip(start).take_while(move |touch| touch.object == id)
    }

    /// Every pair, once for each of the two objects.
    pub fn iter(&self) -> impl Iterator<Item = &Touch> {
        self.all.iter()
    }

    pub fn between(&self, object: EntityId, other: EntityId) -> Option<&Touch> {
        let pair = |touch: &Touch| (touch.object, touch.other);
        let place = self.all.partition_point(|touch| pair(touch) < (object, other));
        self.all.get(place).filter(|touch| pair(touch) == (object, other))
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
    let Moving { objects, place, body, collider, hinge, tiles, sheets, touches } = moving;
    let maps = tiles.iter().map(|(id, tiles)| {
        let sheet = sheet_of(sheets, &tiles.picture);
        let (place, size) = tiles.grid(&objects.place(place, id));
        Map { object: id, tiles, sheet, place, size }
    });
    // Without solid tiles, a map only is something to look at.
    let maps: Vec<Map> =
        maps.filter(|map| map.sheet.is_some_and(|sheet| !sheet.forms.is_empty())).collect();
    let mut group = Group::new(objects, place, body, collider, &maps, &touches.exact);
    let holds = group.hang(hinge, place, &touches.holds);
    group.find_pairs(&holds, &maps);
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
    let mut found: Vec<Touch> = Vec::new();
    for pair in solver.pairs.iter() {
        let Some(away) = pair.touch else { continue };
        let [object, other] = pair.parts.map(|part| solver.parts[part].object);
        if pair.is_convex && is_known(&found, [object, other], away, pair.is_solid) {
            continue;
        }
        let is_new = touches.between(object, other).is_none();
        let away = away.to_vec();
        let cell = solver.parts[pair.parts[1]].block.as_ref().map(|block| block.cell);
        found.push(Touch { object, other, away, is_new, cell });
        found.push(Touch { object: other, other: object, away: -away, is_new, cell });
    }
    found.sort_by_key(|touch| {
        (touch.object, touch.other, touch.cell.map(|_| (touch.away.x, touch.away.y)))
    });
    // Several tiles that hold something in the same way are one touch.
    found.dedup_by(|next, touch| {
        let is_same =
            (next.object, next.other, next.away) == (touch.object, touch.other, touch.away);
        is_same && next.cell.is_some() && touch.cell.is_some()
    });
    touches.all = found;
}

/// Whether another part of the same two objects touched already, in about the same
/// direction. If they do not stop each other, the direction does not matter.
fn is_known(found: &[Touch], objects: [EntityId; 2], away: Fine2, is_solid: bool) -> bool {
    let same = |touch: &&Touch| {
        [touch.object, touch.other] == objects || [touch.other, touch.object] == objects
    };
    // Each touch is there in both directions, the later one with the other sign.
    let mut before = found.iter().rev().take_while(same).filter(|touch| touch.object == objects[0]);
    before.any(|touch| !is_solid || away.dot(touch.away.into()) > SAME_WAY)
}

/// A map with solid tiles.
struct Map<'a> {
    object: EntityId,
    tiles: &'a Tiles,
    sheet: Option<&'a Sheet>,
    /// Both are those of its [`Tiles::grid`].
    place: Place,
    size: Vec2,
}

impl Map<'_> {
    /// Width and height of a tile in the world.
    fn size(&self) -> Fine2 {
        let (size, scale) = (Fine2::from(self.size), Fine2::from(self.place.scale));
        Fine2::new(size.x * scale.x, size.y * scale.y)
    }

    fn along(&self) -> Fine2 {
        Fine2::from_turn(turn(self.place.angle))
    }

    /// The tiles that a box around `center` reaches, which goes this far to all sides.
    fn cells_near(&self, center: Fine2, reach: Fine2) -> impl Iterator<Item = (Cell, Tile)> {
        let (size, along) = (self.size(), self.along());
        let middle = (center - self.place.position.into()).turned_back(along);
        // An upright box around it, as the map sees it.
        let (x, y) = (along.x.abs(), along.y.abs());
        let reach = Fine2::new(reach.x * x + reach.y * y, reach.x * y + reach.y * x);
        let cell = |at: Fine2| Cell::new(at.x.over(size.x).floor(), at.y.over(size.y).floor());
        let has_size = size.x > Fine::ZERO && size.y > Fine::ZERO;
        let tiles =
            has_size.then(|| self.tiles.cells.within(cell(middle - reach), cell(middle + reach)));
        tiles.into_iter().flatten()
    }

    /// Where the middle of a cell is, seen from the place of the map, but not turned.
    fn middle(&self, cell: Cell) -> Fine2 {
        let size = self.size();
        let middle = |cell: i32| Fine::ratio(2 * i64::from(cell) + 1, 2);
        Fine2::new(size.x * middle(cell.x), size.y * middle(cell.y))
    }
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
        maps: &[Map],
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
            for part in group.parts(id, collider, &objects.place(place, id)) {
                group.solver.parts.push(part);
            }
        }
        // All bodies at once, so that the parts are only gone through once.
        let mut spreads = List::new();
        for _ in group.solver.movers.iter() {
            spreads.push(Spread::default());
        }
        // What has no body is never turned.
        for part in group.solver.parts.iter().filter(|part| part.is_solid && part.mover != 0) {
            spreads[part.mover].add(part);
        }
        for map in maps.iter().filter(|map| group.mover_of(map.object) != 0) {
            for (cell, tile) in map.tiles.cells.iter() {
                if map.sheet.is_some_and(|sheet| sheet.form(tile.number).is_some()) {
                    // As if all of it were solid, which is close enough for turning.
                    let part = group.tile(map, cell, None);
                    spreads[part.mover].add(&part);
                }
            }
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

    /// What a collider is made of: usually one part, and nothing if it has no size.
    fn parts(&self, id: EntityId, collider: &Collider, place: &Place) -> Vec<Part> {
        let scale = Fine2::from(place.scale);
        let side = |size: Fx, scale: Fine| (Fine::from(size) * scale).abs() * Fine::ratio(1, 2);
        let half = Fine2::new(side(collider.size.x, scale.x), side(collider.size.y, scale.y));
        let is_flipped = (scale.x < Fine::ZERO) != (scale.y < Fine::ZERO);
        let forms = match collider.form {
            Form::Box | Form::Round => {
                return Vec::from_iter(self.part(id, collider, place, half, None));
            }
            Form::Capsule => Vec::from([Convex::capsule(half)]),
            Form::Triangle | Form::Ramp | Form::Diamond | Form::Hexagon => {
                let half = half.signed_as(scale);
                split(&stretched(&collider.form.corners(), half), &[], is_flipped)
            }
            Form::Free => {
                let corners = stretched(collider.points.corners(), scale);
                split(&corners, collider.points.parts(), is_flipped)
            }
        };
        let part = |form: Convex| {
            let [low, high] = form.bounds();
            let half = (high - low) * Fine::ratio(1, 2);
            self.part(id, collider, place, half, Some((low + half, form)))
        };
        forms.into_iter().filter_map(part).collect()
    }

    /// Nothing, if it has no size. A form that is not a box comes with the middle of the box
    /// around it, both seen from the object.
    fn part(
        &self,
        id: EntityId,
        collider: &Collider,
        place: &Place,
        mut half: Fine2,
        form: Option<(Fine2, Convex)>,
    ) -> Option<Part> {
        if half.x == Fine::ZERO || half.y == Fine::ZERO {
            return None;
        }
        let is_round = collider.form == Form::Round;
        if is_round {
            half = Fine2::new(half.x.max(half.y), half.x.max(half.y));
        }
        let mover = self.mover_of(id);
        let around = &self.solver.movers[mover];
        let mut offset = around.inner(place.position.into());
        let turn = turn(place.angle).wrapping_sub(around.turn);
        let convex = form.map(|(middle, form)| {
            offset += middle.turned(Fine2::from_turn(turn));
            form.moved(-middle)
        });
        Some(Part {
            object: id,
            mover,
            offset,
            reach: offset.length() + half.length(),
            turn,
            half,
            is_round,
            is_solid: collider.solid,
            grip: Fine::from(collider.friction).root(),
            block: None,
            convex,
        })
    }

    fn tile(&self, map: &Map, cell: Cell, block: Option<Block>) -> Part {
        let mover = self.mover_of(map.object);
        let around = &self.solver.movers[mover];
        let half = map.size() * Fine::ratio(1, 2);
        let center = Fine2::from(map.place.position) + map.middle(cell).turned(map.along());
        let offset = around.inner(center);
        Part {
            object: map.object,
            mover,
            offset,
            reach: offset.length() + half.length(),
            turn: turn(map.place.angle).wrapping_sub(around.turn),
            half,
            is_round: false,
            is_solid: true,
            grip: Fine::from(map.tiles.friction).root(),
            block,
            convex: None,
        }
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
                let point = other.inner_point(own.point(at));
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
    fn find_pairs(&mut self, holds: &[Hold], maps: &[Map]) {
        let Solver { movers, parts, .. } = &self.solver;
        let mut boxes = Vec::new();
        for (index, part) in (0..).zip(parts.iter()) {
            let solid = part.solid(movers);
            let haste = haste_of(&movers[part.mover], part.reach);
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
                let is_same =
                    part.object == other.object || part.mover == other.mover && part.mover != 0;
                if !is_same && other_low.y <= high.y && other_high.y >= low.y {
                    found.push([*index.min(other_index), *index.max(other_index)]);
                }
            }
        }
        for (index, tile) in self.near_tiles(maps) {
            let tile = self.solver.parts.push(tile);
            found.push([index, tile]);
        }
        // The grips have to be in the order of their objects. Without maps, that is the
        // same as the order of the parts.
        let parts = &self.solver.parts;
        found.sort_by_key(|pair| (pair.map(|part| parts[part].object), *pair));
        // Whatever meets a form with corners of its own has to be one as well.
        let is_convex = |pair: &[u32; 2]| pair.iter().any(|part| parts[*part].convex.is_some());
        let convex: Vec<bool> = found.iter().map(is_convex).collect();
        for part in found.iter().zip(&convex).filter(|(_, is)| **is).flat_map(|(pair, _)| pair) {
            let part = &mut self.solver.parts[*part];
            if part.convex.is_none() {
                part.convex = Some(part.as_convex());
            }
        }
        for (parts_of_pair, is_convex) in found.into_iter().zip(convex) {
            let [a, b] = parts_of_pair.map(|part| &self.solver.parts[part]);
            let can_move = a.mover != 0 || b.mover != 0;
            let is_solid = a.is_solid
                && b.is_solid
                && can_move
                && !self.hangs(holds, a, b)
                && !self.hangs(holds, b, a);
            let parts = parts_of_pair;
            self.solver.pairs.push(Pair { parts, is_solid, is_convex, can_move, touch: None });
        }
    }

    /// The tiles that parts could touch, each with the index of the part. A tile that
    /// is close to several parts is there for each of them. Maps do not touch each
    /// other.
    fn near_tiles(&self, maps: &[Map]) -> Vec<(u32, Part)> {
        let Solver { movers, parts, .. } = &self.solver;
        let mut near = Vec::new();
        for map in maps {
            let Some(sheet) = map.sheet else { continue };
            let mut shapes = Shapes::new(map.tiles, sheet, map.size());
            let mover = self.mover_of(map.object);
            for (index, part) in (0..).zip(parts.iter()).filter(|(_, part)| part.mover != mover) {
                let solid = part.solid(movers);
                let way = solid.center - movers[mover].position;
                let haste = haste_of(&movers[part.mover], part.reach)
                    + haste_of(&movers[mover], way.length() + part.half.length());
                let reach = solid.reach() + Fine2::new(haste, haste);
                for (cell, tile) in map.cells_near(solid.center, reach) {
                    if let Some(block) = shapes.block(cell, tile) {
                        near.push((index, self.tile(map, cell, Some(block))));
                    }
                }
            }
        }
        near
    }

    /// Whether the first of two parts hangs on the second.
    fn hangs(&self, holds: &[Hold], a: &Part, b: &Part) -> bool {
        holds.iter().any(|hold| {
            self.movers.get(hold.object) == Some(&a.mover)
                && hold.to.is_some_and(|to| {
                    to == b.object || b.mover != 0 && self.movers.get(to) == Some(&b.mover)
                })
        })
    }
}

/// How far a mover can get in the small steps of a tick, for something that reaches
/// this far out, and in one more step, for what speeds up meanwhile. 1/10 is for what
/// stands still at first.
fn haste_of(mover: &Mover, reach: Fine) -> Fine {
    mover.haste(reach) * Fine::ratio(i64::from(STEPS) + 1, 1) + Fine::ratio(1, 10)
}

fn depth(objects: &Objects, id: EntityId) -> u32 {
    objects.parents(id).fold(0, |depth, _| depth + 1)
}

/// Points, further away from the middle or closer to it.
fn stretched(points: &[Vec2], scale: Fine2) -> Vec<Fine2> {
    let point = |at: &Vec2| Fine2::new(Fine::from(at.x) * scale.x, Fine::from(at.y) * scale.y);
    points.iter().map(point).collect()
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
        bounce: body.bounce.clamp(Fx::ZERO, Fx::ONE).into(),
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
        if let Some(form) = &part.convex {
            return self.add_form(part, form);
        }
        let area = part.half.x * part.half.y;
        let own = if part.is_round {
            part.half.x * part.half.x * Fine::ratio(1, 2)
        } else {
            part.half.dot(part.half) * Fine::ratio(1, 3)
        };
        self.sum += (own + part.offset.dot(part.offset)) * area;
        self.whole += area;
    }

    fn add_form(&mut self, part: &Part, form: &Convex) {
        // Like the areas of boxes, which are worked out from half of their sides.
        let quarter = Fine::ratio(1, 4);
        let Weight { area, lean, spread } = form.weight();
        let lean = lean.turned(Fine2::from_turn(part.turn));
        let further = part.offset.dot(part.offset) * area + part.offset.dot(lean + lean);
        self.sum += (spread + further) * quarter;
        self.whole += area * quarter;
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
            Some(outer) => {
                moved(place.position, outer.inner_distance(distance(now.position, position)))
            }
        };
        place.angle += angle - now.angle;
    }
    if let Some(body) = bodies.get_mut(id) {
        body.velocity = mover.velocity.to_vec();
        body.spin = (mover.spin * Fine::ratio(360, 1)).over(Fine::TURN).to_fx();
    }
}
