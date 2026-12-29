use lindworm::prelude::*;

use crate::World;
use crate::chaser::{self, Hit};

/// Flies on until it hits something, or until its lifetime is over. The player adds
/// these while the game runs.
#[derive(Component)]
pub struct Bullet {
    /// Units per second.
    #[default(22)]
    #[range(1..=60)]
    pub speed: Fx,
    #[default(10)]
    pub damage: i32,
    /// How much more or less damage it can do.
    #[default(2)]
    #[range(0..=10)]
    pub spread: i32,
    /// How often it does three times as much, from never to always.
    #[default(0.08)]
    #[range(0..=1)]
    pub luck: Fx,
}

pub fn fire(world: &mut World, position: Vec2, angle: Angle) {
    let id = world.add_scene("parts/bullet", position);
    world.body[id].velocity = angle.direction() * world.bullet[id].speed;
    // Never quite the same, because it is heard so often.
    world.sounds.play(Sound { volume: fx!(0.35), vary: fx!(0.06), ..Sound::of("shoot.wav") });
}

pub fn update(world: &mut World) {
    for id in world.bullet.ids() {
        // Its collider says what it meets: chasers and walls, but not the player or a portal.
        let hit = world.touches.of(id).map(|touch| touch.other).next();
        if let Some(other) = hit.filter(|other| world.chaser.has(*other)) {
            let hit = roll(world, id);
            chaser::hit(world, other, &hit);
        }
        if hit.is_some() {
            let position = world.place[id].position;
            world.add_scene("parts/impact", position);
            world.objects.remove(id);
        }
    }
}

/// How much a bullet does is a matter of luck.
fn roll(world: &mut World, id: EntityId) -> Hit {
    let bullet = &world.bullet[id];
    let is_lucky = world.random.between(Fx::ZERO, Fx::ONE) < bullet.luck;
    // The spread stays in the range that the editor allows, whatever the file says.
    let spread = bullet.spread.clamp(0, 10);
    let more = world.random.below(spread.unsigned_abs() * 2 + 1).cast_signed();
    let damage = (bullet.damage - spread + more).max(1);
    Hit {
        direction: world.body[id].velocity.normalized_or(Vec2::ZERO),
        damage: if is_lucky { damage * 3 } else { damage },
        is_lucky,
    }
}
