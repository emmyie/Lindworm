use lindworm::prelude::*;

use crate::World;

/// Stands in an arena and stops everything: a rock, a crystal, a pillar. Its collider has
/// the form of its picture.
#[derive(Component)]
pub struct Rock;

/// Where to go if a wall or a rock is in the way, and nothing if the way is free. That is
/// along it, with the wall on the right, or on the left if it `is_mirrored`.
pub fn way_around(world: &World, id: EntityId, way: Vec2, is_mirrored: bool) -> Option<Vec2> {
    let is_fixed = |id: EntityId| world.tiles.has(id) || world.rock.has(id);
    let walls = world.touches.of(id).filter(|touch| is_fixed(touch.other));
    let walls: Vec<Vec2> = walls.map(|touch| touch.away).collect();
    if walls.iter().all(|away| away.dot(way) >= Fx::ZERO) {
        return None;
    }
    let side = Angle::degrees(if is_mirrored { -90 } else { 90 });
    // In a corner, only one of the walls leads out of it.
    let leads_out = |along: Vec2| walls.iter().all(|away| away.dot(along) > fx!(-0.1));
    let away = walls.iter().find(|away| leads_out(away.turned_by(side)))?;
    // Leaning on it notices where it ends.
    Some(away.turned_by(side) - *away * fx!(0.2))
}
