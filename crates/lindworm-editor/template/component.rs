use lindworm::prelude::*;

use crate::World;

/// Say here what it does. The editor shows this text.
#[derive(Component)]
pub struct {Type} {
    /// Units per second.
    #[default(3)]
    #[range(0..=10)]
    pub speed: Fx,
}

/// Runs 60 times per second.
pub fn update(world: &mut World) {
    for (id, {table}) in world.{table}.iter() {
        // An example to replace: the arrow keys move the object.
        let direction = world.keys.direction();
        world.place[id].position += direction * {table}.speed * STEP;
    }
}
