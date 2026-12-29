//! What a collider or a tile is made of, the way the solver sees it.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Vec2};

use super::area::Area;
use super::convex::{Convex, Weight, split};
use super::fine::{Fine, Fine2};
use super::map::Map;
use super::shapes::InCell;
use super::solver::{Mover, Part};
use super::{haste_of, turn};
use crate::{Cell, Collider, Form, Place, TileForm};

/// The mover that something belongs to, and its number.
pub type Owner<'a> = (u32, &'a Mover);

/// Calls `found` for all that a collider is made of: usually one part, and none if it has no
/// size.
pub fn each_part(
    id: EntityId,
    collider: &Collider,
    place: &Place,
    owner: Owner,
    mut found: impl FnMut(Part),
) {
    let place = &collider.placed(place);
    let scale = Fine2::from(place.scale);
    let half = half_of(collider, place);
    let is_flipped = (scale.x < Fine::ZERO) != (scale.y < Fine::ZERO);
    let forms = match collider.form {
        Form::Box | Form::Round => {
            return part(id, collider, place, owner, half, None).into_iter().for_each(found);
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
    for form in forms {
        let [low, high] = form.bounds();
        let half = (high - low) * Fine::ratio(1, 2);
        let form = Some((low + half, form));
        part(id, collider, place, owner, half, form).into_iter().for_each(&mut found);
    }
}

/// The same, as if nothing that the collider belongs to ever moved.
pub fn still_parts(id: EntityId, collider: &Collider, place: &Place) -> Vec<Part> {
    let mut parts = Vec::new();
    each_part(id, collider, place, (0, &Mover::still()), |part| parts.push(part));
    parts
}

/// Nothing, if it has no size. A form that is not a box comes with the middle of the box
/// around it, both seen from the object.
fn part(
    id: EntityId,
    collider: &Collider,
    place: &Place,
    (mover, around): Owner,
    half: Fine2,
    form: Option<(Fine2, Convex)>,
) -> Option<Part> {
    let is_round = collider.form == Form::Round;
    // A round collider is widened first, because widening can give it a size where
    // there was none, such as a circle with size (2, 0).
    let half = if is_round { half.widened() } else { half };
    if half.x == Fine::ZERO || half.y == Fine::ZERO {
        return None;
    }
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
        is_platform: collider.one_way,
        is_plain: collider.meets().is_plain(),
        grip: Fine::from(collider.friction).root(),
        tile: None,
        convex,
        sleeper: None,
        link: 0,
    })
}

impl Part {
    /// A point of a solid rope: a small circle around a mover of its own.
    pub fn link(object: EntityId, mover: u32, radius: Fine, number: u32) -> Part {
        let half = Fine2::new(radius, radius).widened();
        Part {
            object,
            mover,
            offset: Fine2::ZERO,
            reach: half.length(),
            turn: 0,
            half,
            is_round: true,
            is_solid: true,
            is_platform: false,
            is_plain: true,
            // The same as that of a collider that says nothing about friction.
            grip: Fine::ratio(1, 2).root(),
            tile: None,
            convex: None,
            sleeper: None,
            link: number,
        }
    }

    /// Around all places where it can be in this tick, if it belongs to this mover.
    pub fn area(&self, mover: &Mover) -> Area {
        let solid = self.solid_of(mover);
        let haste = haste_of(mover, self.reach);
        let reach = solid.reach() + Fine2::new(haste, haste);
        Area::between(solid.center - reach, solid.center + reach)
    }
}

/// What all solid tiles of a map have in common.
pub struct Tiling<'a> {
    map: &'a Map<'a>,
    around: &'a Mover,
    /// The place of the map, and where its right side points.
    position: Fine2,
    along: Fine2,
    /// How far a tile reaches out from its middle.
    reach: Fine,
    /// One of them in the middle of the mover.
    model: Part,
}

impl<'a> Tiling<'a> {
    /// `sleeper` is the body that the map belongs to, if that sleeps.
    pub fn new(map: &'a Map, (mover, around): Owner<'a>, sleeper: Option<EntityId>) -> Tiling<'a> {
        let half = map.tile_size() * Fine::ratio(1, 2);
        let model = Part {
            object: map.object,
            mover,
            offset: Fine2::ZERO,
            reach: Fine::ZERO,
            turn: turn(map.place.angle).wrapping_sub(around.turn),
            half,
            is_round: false,
            is_solid: map.is_solid,
            is_platform: false,
            is_plain: map.meets().is_plain(),
            grip: Fine::from(map.tiles.friction).root(),
            tile: None,
            convex: None,
            sleeper,
            link: 0,
        };
        let (position, along) = (map.place.position.into(), map.along());
        Tiling { map, around, position, along, reach: half.length(), model }
    }

    /// `form` is that of the tile.
    pub fn part(&self, cell: Cell, form: Option<TileForm>, tile: Option<InCell>) -> Part {
        let center = self.position + self.map.middle(cell).turned(self.along);
        let offset = self.around.inner(center);
        Part {
            offset,
            reach: offset.length() + self.reach,
            is_platform: form.is_some_and(TileForm::is_platform),
            tile,
            ..self.model.clone()
        }
    }
}

/// Half of the width and height of a collider with a form of its own.
pub fn half_of(collider: &Collider, place: &Place) -> Fine2 {
    let side = |size: Fx, scale: Fx| (Fine::from(size) * scale.into()).abs() * Fine::ratio(1, 2);
    Fine2::new(side(collider.size.x, place.scale.x), side(collider.size.y, place.scale.y))
}

/// Points, further away from the middle or closer to it.
fn stretched(points: &[Vec2], scale: Fine2) -> Vec<Fine2> {
    let point = |at: &Vec2| Fine2::new(Fine::from(at.x) * scale.x, Fine::from(at.y) * scale.y);
    points.iter().map(point).collect()
}

/// How much further a body is to turn than to move, for each unit of weight.
/// It grows with the distance of its parts from the middle.
#[derive(Default)]
pub struct Spread {
    sum: Fine,
    /// The area of all parts.
    whole: Fine,
}

impl Spread {
    pub fn add(&mut self, part: &Part) {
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

    /// Adds what was summed up apart from this. The order makes no difference.
    pub fn join(&mut self, other: &Spread) {
        self.sum += other.sum;
        self.whole += other.whole;
    }

    pub fn value(&self) -> Fine {
        if self.sum == Fine::ZERO {
            // As if it were a box with sides of 1.
            return Fine::ratio(1, 6);
        }
        self.sum.over(self.whole)
    }
}
