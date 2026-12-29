use lindworm::prelude::*;

use crate::swarm::Swarm;
use crate::{World, words};

/// Sends chasers through the gates, one wave after the other. The next wave comes when
/// all of them are gone. Every arena has its own waves.
#[derive(Component)]
pub struct Waves {
    /// The waves that the player has to survive, in this order.
    pub list: Vec<RowOf<Swarm>>,
    /// Seconds before each wave.
    #[default(1.25)]
    #[range(0..=10)]
    pub pause: Fx,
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

impl Waves {
    /// How many waves there are to survive.
    pub fn count(&self) -> i32 {
        self.list.len() as i32
    }
}

pub fn update(world: &mut World) {
    world.debug.value("Chasers", world.chaser.iter().count());
    let players = world.player.ids().len();
    let swarms = world.swarms.clone();
    for id in world.waves.ids() {
        let waves = &mut world.waves[id];
        waves.countdown.run();
        if waves.countdown.is_running() {
            continue;
        }
        if waves.waiting > 0 {
            let number = waves.number;
            let index = usize::try_from(number - 1).ok();
            let row = index.and_then(|index| waves.list.get(index));
            let swarm = row.and_then(|row| swarms.get(row.name()));
            let Some(swarm) = swarm else {
                world.log.write(format!("Wave {number} has no swarm to send"));
                continue;
            };
            let (gap, haste) = (swarm.gap, swarm.haste);
            // Only a chaser that came through a gate is one less to wait for.
            if open_a_gate(world, haste) {
                let waves = &mut world.waves[id];
                waves.waiting -= 1;
                waves.countdown.start(gap);
            }
        } else if world.chaser.ids().is_empty() && waves.number < waves.count() {
            let chasers = swarms[&waves.list[waves.number as usize]].chasers;
            waves.number += 1;
            // Half as many more for two players.
            waves.waiting = if players > 1 { chasers + chasers / 2 } else { chasers };
            waves.countdown.start(waves.pause);
            let (number, count) = (waves.number, waves.count());
            world.log.write(format!("Wave {number} begins"));
            words::announce_wave(world, number, number > 1 && number == count);
            world.sounds.play("wave.wav");
        }
    }
}

/// Opens a gate and sends a chaser through it. Whether one came out.
fn open_a_gate(world: &mut World, haste: Fx) -> bool {
    let gates = world.gate.ids();
    if gates.is_empty() {
        return false;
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
    true
}

/// Whether every chaser of the last wave is gone.
pub fn are_survived(world: &World) -> bool {
    let is_last = |waves: &Waves| waves.number >= waves.count() && waves.waiting == 0;
    world.waves.iter().all(|(_, waves)| is_last(waves)) && world.chaser.ids().is_empty()
}
