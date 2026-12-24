use lindworm::prelude::*;

use crate::World;

/// How much of an arena can be seen. The camera goes after the player, and stops where
/// the room ends.
#[derive(Component)]
pub struct Room {
    /// Width and height around the middle of the world.
    #[default(35, 20)]
    pub size: Vec2,
}

pub fn follow(world: &mut World) {
    let player = world.player.ids().first().copied();
    let room = world.room.iter().next().map(|(_, room)| room.size);
    for (id, camera) in world.camera.iter_mut() {
        camera.follow = player;
        match room {
            Some(size) => camera.area = size,
            // The title and the end are in the middle.
            None => world.place[id].position = Vec2::ZERO,
        }
    }
}
