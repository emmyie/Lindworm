//! Finds the objects around a place.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Table, Vec2};

use super::Group;
use super::areas::Area;
use super::fine::{Fine, Fine2};
use super::list::List;
use super::solver::{Mover, Part, Solver};
use crate::{Blocks, Collider, Form, Place};

/// Everything with a collider that is at most `radius` away from `point`, the closest
/// first. Those that are equally far away are in the order of their IDs.
pub fn near(blocks: &Blocks, point: Vec2, radius: Fx) -> Vec<EntityId> {
    blocks.index.note_question();
    let (point, radius) = (Fine2::from(point), Fine::from(radius));
    let colliders = blocks.collider;
    let mut found = match blocks.index.maybe_in(Area::around(point, radius), blocks) {
        Some(ids) => {
            let some = ids.into_iter().filter_map(|id| Some((id, colliders.get(id)?)));
            look_at(some, blocks, point, radius)
        }
        None => look_at(colliders.iter(), blocks, point, radius),
    };
    found.sort();
    // The index can name something twice, but it is equally far away both times.
    found.dedup();
    found.into_iter().map(|(_, id)| id).collect()
}

/// Those of the colliders that are at most `radius` away from `point`, and how far they are.
fn look_at<'a>(
    colliders: impl Iterator<Item = (EntityId, &'a Collider)>,
    blocks: &Blocks,
    point: Fine2,
    radius: Fine,
) -> Vec<(Fine, EntityId)> {
    // Everything belongs to the mover that stands still, as if nothing had a body.
    let mut movers = List::new();
    movers.push(Mover { along: Fine2::RIGHT, ..Mover::default() });
    let solver = Solver { movers, parts: List::new(), pairs: List::new(), pins: Vec::new() };
    let group = Group { objects: blocks.objects, solver, bodies: Vec::new(), movers: Table::new() };

    let mut found = Vec::new();
    for (id, collider) in colliders {
        let place = blocks.objects.place(blocks.place, id);
        let way = point - place.position.into();
        let far = way.x.abs().max(way.y.abs());
        // Most are far away, which is quick to find out. The index leaves out the same ones.
        if far > radius + reach_at_most(collider, &place) || far > radius + reach(collider, &place)
        {
            continue;
        }
        let parts = group.parts(id, collider, &place);
        let distances = parts.iter().map(|part| distance(part, &group.solver.movers, point));
        if let Some(distance) = distances.min().filter(|distance| *distance <= radius) {
            found.push((distance, id));
        }
    }
    found
}

/// At least as much as [`reach`], and quicker for a free form with many corners.
pub fn reach_at_most(collider: &Collider, place: &Place) -> Fine {
    match collider.form {
        Form::Free => far(collider.points.furthest(), place.scale),
        _ => reach(collider, place),
    }
}

/// No part of the collider is further away from its place than this.
fn reach(collider: &Collider, place: &Place) -> Fine {
    match collider.form {
        Form::Free => {
            let corners = collider.points.corners().iter();
            corners.map(|corner| far(*corner, place.scale)).max().unwrap_or(Fine::ZERO)
        }
        // More than half of the size, which leaves room for what is rounded.
        _ => far(collider.size, place.scale),
    }
}

/// Both sides of a scaled point together, which is more than its distance.
fn far(at: Vec2, scale: Vec2) -> Fine {
    let side = |at: Fx, scale: Fx| (Fine::from(at) * Fine::from(scale)).abs();
    side(at.x, scale.x) + side(at.y, scale.y)
}

fn distance(part: &Part, movers: &List<Mover>, point: Fine2) -> Fine {
    let solid = part.solid(movers);
    match &part.convex {
        Some(form) => form.placed(&solid).distance_to(point),
        None => solid.distance_to(point),
    }
}

#[cfg(test)]
mod tests;
