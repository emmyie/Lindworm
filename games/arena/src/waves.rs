use lindworm::prelude::*;

use crate::{World, words};

/// Sends chasers through the gates, more in every wave. The next wave comes when
/// all of them are gone. Every arena has its own.
#[derive(Component)]
pub struct Waves {
    /// How many waves the player has to survive.
    #[default(3)]
    #[range(1..=20)]
    pub count: i32,
    /// How many chasers come in the first wave.
    #[default(6)]
    #[range(1..=50)]
    pub first: i32,
    /// How many more come with every wave.
    #[default(4)]
    #[range(0..=20)]
    pub more: i32,
    /// Makes all chasers faster, in units per second.
    #[range(0..=5)]
    pub haste: Fx,
    /// Seconds before each wave.
    #[default(1.25)]
    #[range(0..=10)]
    pub pause: Fx,
    /// Seconds between two chasers.
    #[default(0.25)]
    #[range(0.05..=2)]
    pub gap: Fx,
    /// The current wave, starting at 1.
    #[hidden]
    pub number: i32,
    /// Chasers of this wave that have not appeared yet.
    #[hidden]
    pub waiting: i32,
    /// Runs until the next chaser or wave.
    #[hidden]
    pub countdown: Timer,
}

pub fn update(world: &mut World) {
    world.debug.value("Chasers", world.chaser.iter().count());
    let players = world.player.ids().len();
    for id in world.waves.ids() {
        let waves = &mut world.waves[id];
        waves.countdown.run();
        if waves.countdown.is_running() {
            continue;
        }
        if waves.waiting > 0 {
            waves.waiting -= 1;
            waves.countdown.start(waves.gap);
            // Later waves are a little faster.
            let haste = waves.haste + Fx::ratio(waves.number, 3);
            open_a_gate(world, haste);
        } else if world.chaser.ids().is_empty() && waves.number < waves.count {
            waves.number += 1;
            let chasers = waves.first + waves.more * (waves.number - 1);
            // Half as many more for two players.
            waves.waiting = if players > 1 { chasers + chasers / 2 } else { chasers };
            waves.countdown.start(waves.pause);
            let number = waves.number;
            let is_last = number > 1 && number == waves.count;
            world.log.write(format!("Wave {number} begins"));
            let words = if is_last { "Last wave".to_owned() } else { format!("Wave {number}") };
            words::announce(world, words);
            world.sounds.play("wave.wav");
        }
    }
}

fn open_a_gate(world: &mut World, haste: Fx) {
    let gates = world.gate.ids();
    if gates.is_empty() {
        return;
    }
    let gate = gates[world.random.below(gates.len() as u32) as usize];
    let mut scatter = || world.random.between(fx!(-1), fx!(1));
    let scatter = Vec2::new(scatter(), scatter());
    let position = world.objects.place(&world.place, gate).position + scatter;
    let chaser = world.add_scene("parts/chaser", position);
    let speed = world.random.between(fx!(4), fx!(6)) + haste;
    world.chaser[chaser].speed = speed;
    // Fast ones hop faster as well.
    world.animation[chaser].speed = speed / fx!(4);
}

/// Whether every chaser of the last wave is gone.
pub fn are_survived(world: &World) -> bool {
    let is_last = |waves: &Waves| waves.number >= waves.count && waves.waiting == 0;
    world.waves.iter().all(|(_, waves)| is_last(waves)) && world.chaser.ids().is_empty()
}
