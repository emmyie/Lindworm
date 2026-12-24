use lindworm::prelude::*;

use crate::World;

/// A dot that flies off and fades.
#[derive(Component)]
pub struct Spark {
    /// Goes from 1 to 0.
    #[default(1)]
    #[range(0..=1)]
    pub life: Fx,
    /// Units per second.
    pub velocity: Vec2,
}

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

/// Throws `count` sparks in all directions.
pub fn burst(world: &mut World, position: Vec2, color: Color, count: i32, speed: Fx) {
    for _ in 0..count {
        let id = world.objects.add("Spark");
        let direction = Angle::from_raw(world.random.next_u32() as u16).direction();
        let velocity = direction * speed * world.random.between(fx!(0.4), fx!(1));
        world.spark.set(id, Spark { velocity, ..Spark::default() });
        world.place.set(id, Place::at(position));
        let shape = Shape { form: Form::Round, color, order: 1, ..Shape::default() };
        world.shape.set(id, shape);
    }
}

pub fn fade_sparks(world: &mut World) {
    for (id, spark) in world.spark.iter_mut() {
        spark.life -= STEP * fx!(2.4);
        spark.velocity = spark.velocity * fx!(0.92);
        world.place[id].position += spark.velocity * STEP;
        let size = spark.life * fx!(0.24);
        world.shape[id].size = Vec2::new(size, size);
        world.shape[id].color = world.shape[id].color.with_opacity(spark.life);
        if spark.life <= Fx::ZERO {
            world.objects.remove(id);
        }
    }
}

pub fn start_shaking(world: &mut World) {
    for (_, shake) in world.shake.iter_mut() {
        shake.left = Fx::ONE;
    }
}

pub fn shake(world: &mut World) {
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
