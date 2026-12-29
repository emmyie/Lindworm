//! What has to be true after every tick, whatever the player does.

use crate::World;

/// Nobody gets into a wall or out of the arena.
pub fn everyone_is_on_the_floor(world: &World) -> Option<String> {
    let players = world.player.iter().map(|(id, _)| id);
    let everyone: Vec<_> = players.chain(world.chaser.iter().map(|(id, _)| id)).collect();
    for (map, _) in world.tiles.iter() {
        let mut places =
            everyone.iter().map(|&id| (id, world.objects.place(&world.place, id).position));
        let found = places.find(|(_, position)| {
            let cell = world.cell_at(map, *position);
            world.tile(map, cell).is_none() || world.tile_kind(map, cell).is_some()
        });
        if let Some((id, position)) = found {
            return Some(format!("{} is at {position:?}", world.objects.name(id)));
        }
    }
    None
}
