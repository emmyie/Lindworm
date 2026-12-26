use lindworm::prelude::*;

use crate::World;

/// What the camera shows from top to bottom while one person plays.
const HEIGHT: Fx = fx!(20);

/// How much of an arena can be seen. The camera goes after the player, and stops where
/// the room ends. If two play, it shows the whole room.
#[derive(Component)]
pub struct Room {
    /// Width and height around the middle of the world.
    #[default(35, 20)]
    pub size: Vec2,
}

pub fn follow(world: &mut World) {
    let players = world.player.ids();
    let room = world.room.iter().next().map(|(_, room)| room.size);
    for (id, camera) in world.camera.iter_mut() {
        camera.height = HEIGHT;
        camera.follow = players.first().copied().filter(|_| players.len() == 1);
        if let Some(size) = room {
            camera.area = size;
            if players.len() > 1 {
                camera.height = size.y.max(HEIGHT);
            }
        }
        // The title and the end are in the middle too.
        if room.is_none() || players.len() > 1 {
            world.place[id].position = Vec2::ZERO;
        }
    }
}
