use lindworm::prelude::*;

use crate::World;

/// Lets a camera shake when the player gets hurt.
#[derive(Component)]
pub struct Shake {
    /// How far it moves at most.
    #[default(0.35)]
    #[range(0..=2)]
    pub strength: Fx,
    /// Goes from 1 to 0.
    #[hidden]
    pub left: Fx,
    /// How far it is away from its own place right now.
    #[hidden]
    pub offset: Vec2,
}

pub fn start(world: &mut World) {
    for (_, shake) in world.shake.iter_mut() {
        shake.left = Fx::ONE;
    }
}

pub fn update(world: &mut World) {
    for (id, shake) in world.shake.iter_mut() {
        shake.left = (shake.left - STEP * fx!(3)).clamp(Fx::ZERO, Fx::ONE);
        let far = shake.strength * shake.left * shake.left;
        // Uneven steps, so that it does not look like a circle.
        let direction = Angle::degrees(world.tick as i32 % 360 * 137).direction();
        let offset = direction * far;
        world.place[id].position += offset - shake.offset;
        shake.offset = offset;
    }
}
