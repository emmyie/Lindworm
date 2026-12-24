use lindworm::prelude::*;

use crate::{World, chaser};

/// Sends chasers through the gates, more in every wave. The next wave comes when
/// all of them are gone.
#[derive(Component)]
pub struct Waves {
    /// How many waves the player has to survive.
    #[default(5)]
    #[range(1..=20)]
    pub count: i32,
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
    /// Seconds until the next chaser or wave.
    #[hidden]
    pub countdown: Fx,
    #[hidden]
    pub kills: i32,
}

/// Chasers can come from here.
#[derive(Component)]
pub struct Gate;

pub fn update(world: &mut World) {
    for id in world.waves.ids() {
        let waves = &mut world.waves[id];
        if waves.countdown > Fx::ZERO {
            waves.countdown -= STEP;
        } else if waves.waiting > 0 {
            waves.waiting -= 1;
            waves.countdown = waves.gap;
            let number = waves.number;
            open_a_gate(world, number);
        } else if world.chaser.ids().is_empty() && waves.number < waves.count {
            waves.number += 1;
            waves.waiting = 2 + 4 * waves.number;
            waves.countdown = waves.pause;
            world.log.write(format!("Wave {} begins", waves.number));
        }
    }
}

fn open_a_gate(world: &mut World, wave: i32) {
    let gates = world.gate.ids();
    if gates.is_empty() {
        return;
    }
    let gate = gates[world.random.below(gates.len() as u32) as usize];
    let mut scatter = || world.random.between(fx!(-1), fx!(1));
    let scatter = Vec2::new(scatter(), scatter());
    // Later waves are a little faster.
    let speed = world.random.between(fx!(4), fx!(6)) + Fx::ratio(wave, 3);
    chaser::appear(world, world.place[gate].position + scatter, speed);
}

/// Whether every chaser of the last wave is gone.
pub fn are_survived(world: &World) -> bool {
    let is_last = |waves: &Waves| waves.number >= waves.count && waves.waiting == 0;
    world.waves.iter().all(|(_, waves)| is_last(waves)) && world.chaser.ids().is_empty()
}
