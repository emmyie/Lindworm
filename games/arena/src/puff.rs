use lindworm::prelude::*;

use crate::World;

/// A cloud where a chaser was. It is gone after the last frame of its animation.
#[derive(Component)]
pub struct Puff;

pub fn update(world: &mut World) {
    for id in world.puff.ids() {
        if world.animation[id].is_over() {
            world.objects.remove(id);
        }
    }
}
