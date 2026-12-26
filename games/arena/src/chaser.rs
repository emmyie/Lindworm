use lindworm::prelude::*;

use crate::{World, wall, words};

const COLOR: Color = Color::hex(0xFF5D5D);
const KNOCKBACK: Fx = fx!(9);
/// Seconds that it cannot steer after a hit.
const STUN: Fx = fx!(0.1);
/// How far around it a lucky hit pushes the others away.
const BLAST: Fx = fx!(3);

/// What a bullet does to it.
pub struct Hit {
    /// Where the bullet flew to.
    pub direction: Vec2,
    pub damage: i32,
    pub is_lucky: bool,
}

/// Runs after the player, and around walls and rocks. The waves add these while the game
/// runs.
#[derive(Component)]
pub struct Chaser {
    /// Units per second.
    #[default(5)]
    #[range(0..=20)]
    pub speed: Fx,
    /// How quickly it reaches that speed. Low values make wide turns.
    #[default(5)]
    #[range(1..=60)]
    pub grip: Fx,
    /// How much damage it can take.
    #[default(16)]
    pub health: i32,
    /// Runs until it can steer again.
    #[hidden]
    pub stunned: Timer,
    /// How often it changed the side on which it goes around walls. All begin with the
    /// same side.
    #[hidden]
    pub turns: i32,
}

pub fn update(world: &mut World) {
    let shows_ways = world.game.iter().any(|(_, game)| game.shows_ways);
    let target = world.player.ids().first().map(|id| world.objects.place(&world.place, *id));
    for id in world.chaser.ids() {
        let chaser = &mut world.chaser[id];
        chaser.stunned.run();
        let (speed, grip) = (chaser.speed, chaser.grip);
        let is_stunned = chaser.stunned.is_running();
        world.animation[id].play(if is_stunned { "hurt" } else { "hop" });
        // It lands. With so many of them, only those close to the view are heard.
        if !is_stunned && world.animation[id].reaches(1) {
            let step = Sound::of("step1.wav, step2.wav, step3.wav");
            let step = Sound { volume: fx!(0.16), vary: fx!(0.15), reach: fx!(11), ..step };
            world.sounds.play_at(step, world.place[id].position);
        }
        // The picture looks to the right.
        let across = world.body[id].velocity.x;
        if across.abs() > fx!(0.5) {
            world.sprite[id].flip = across < Fx::ZERO;
        }

        let way = match &target {
            Some(target) if !is_stunned => target.position - world.place[id].position,
            _ => Vec2::ZERO,
        };
        let way = way.normalized_or(Vec2::ZERO);
        let way = go_around(world, id, way);
        if shows_ways {
            let position = world.place[id].position;
            world.debug.line(position, position + way * fx!(2), COLOR);
        }
        let wanted = way * speed;
        let velocity = &mut world.body[id].velocity;
        *velocity += (wanted - *velocity) * (grip * STEP);
    }
}

/// The way to the player, or along what is in between.
fn go_around(world: &mut World, id: EntityId, way: Vec2) -> Vec2 {
    let turns = most_turns(world, id);
    let Some(along) = wall::way_around(world, id, way, turns % 2 != 0) else { return way };
    world.chaser[id].turns = turns;
    if along.dot(way) >= fx!(-0.5) {
        return along;
    }
    // It would go back, as in a corner between a rock and a wall. The other side is better.
    world.chaser[id].turns += 1;
    wall::way_around(world, id, way, turns % 2 == 0).unwrap_or(way)
}

/// Those that touch at a wall go the same way, or they would block each other. The one that
/// turned most often knows best which way leads out.
fn most_turns(world: &World, id: EntityId) -> i32 {
    let others = world.touches.of(id).filter_map(|touch| world.chaser.get(touch.other));
    others.map(|other| other.turns).fold(world.chaser[id].turns, i32::max)
}

/// A bullet hit it.
pub fn hit(world: &mut World, id: EntityId, hit: &Hit) {
    let chaser = &mut world.chaser[id];
    if chaser.health <= 0 {
        // Two bullets hit it in the same tick.
        return;
    }
    chaser.health -= hit.damage;
    chaser.stunned.start(STUN);
    let is_gone = chaser.health <= 0;
    world.body[id].velocity += hit.direction * KNOCKBACK;
    let position = world.place[id].position;
    words::show_damage(world, position, hit.damage, hit.is_lucky);
    if hit.is_lucky {
        push_away(world, position);
        world.rumble(fx!(0.4), fx!(0.12));
    }
    if is_gone {
        for (_, game) in world.game.iter_mut() {
            game.kills += 1;
        }
        world.add_scene("parts/explosion", position);
        // The cloud has a sound of its own.
        world.add_scene("parts/puff", position);
        world.objects.remove(id);
    } else {
        let sound = Sound { volume: fx!(0.6), vary: fx!(0.1), ..Sound::of("hit.wav") };
        world.sounds.play_at(sound, position);
    }
}

/// Throws every chaser around a place back, and stops it for a moment.
fn push_away(world: &mut World, position: Vec2) {
    for id in world.near(position, BLAST) {
        if let Some(chaser) = world.chaser.get_mut(id) {
            chaser.stunned.start(STUN);
            let way = (world.place[id].position - position).normalized_or(Vec2::ZERO);
            world.body[id].velocity += way * KNOCKBACK;
        }
    }
}
