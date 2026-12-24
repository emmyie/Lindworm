//! Finds the objects around a place.

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Table, Vec2};

use super::Group;
use super::fine::{Fine, Fine2};
use super::list::List;
use super::solver::{Mover, Part, Solver};
use crate::{Blocks, Collider, Form, Place};

/// Everything with a collider that is at most `radius` away from `point`, the closest
/// first. Those that are equally far away are in the order of their IDs.
pub fn near(blocks: &Blocks, point: Vec2, radius: Fx) -> Vec<EntityId> {
    // Everything belongs to the mover that stands still, as if nothing had a body.
    let mut movers = List::new();
    movers.push(Mover { along: Fine2::RIGHT, ..Mover::default() });
    let solver = Solver { movers, parts: List::new(), pairs: List::new(), pins: Vec::new() };
    let group = Group { objects: blocks.objects, solver, bodies: Vec::new(), movers: Table::new() };

    let (point, radius) = (Fine2::from(point), Fine::from(radius));
    let mut found: Vec<(Fine, EntityId)> = Vec::new();
    for (id, collider) in blocks.collider.iter() {
        let place = blocks.objects.place(blocks.place, id);
        let way = point - place.position.into();
        // Most are far away, which is quick to find out.
        if way.x.abs().max(way.y.abs()) > radius + reach(collider, &place) {
            continue;
        }
        let parts = group.parts(id, collider, &place);
        let distances = parts.iter().map(|part| distance(part, &group.solver.movers, point));
        if let Some(distance) = distances.min().filter(|distance| *distance <= radius) {
            found.push((distance, id));
        }
    }
    found.sort();
    found.into_iter().map(|(_, id)| id).collect()
}

/// No part of the collider is further away from its place than this.
fn reach(collider: &Collider, place: &Place) -> Fine {
    let far = |at: Vec2, scale: Vec2| {
        let side = |at: Fx, scale: Fx| (Fine::from(at) * Fine::from(scale)).abs();
        side(at.x, scale.x) + side(at.y, scale.y)
    };
    match collider.form {
        Form::Free => {
            let corners = collider.points.corners().iter();
            corners.map(|corner| far(*corner, place.scale)).max().unwrap_or(Fine::ZERO)
        }
        // More than half of the size, which leaves room for what is rounded.
        _ => far(collider.size, place.scale),
    }
}

fn distance(part: &Part, movers: &List<Mover>, point: Fine2) -> Fine {
    let solid = part.solid(movers);
    match &part.convex {
        Some(form) => form.placed(&solid).distance_to(point),
        None => solid.distance_to(point),
    }
}
