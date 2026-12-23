use lindworm_sim::{Angle, Fx, Game, Pool, Rng, StateHash, StateHasher, System, Vec2, hash_fields};

use crate::{ArenaInput, PLAYER_HEALTH, rules};

#[derive(Clone, Debug)]
pub struct Arena {
    pub player: Player,
    pub enemies: Pool<Enemy>,
    pub bullets: Pool<Bullet>,
    pub waves: Waves,
    pub kills: u32,
    pub outcome: Outcome,
    pub(crate) spawn_rng: Rng,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub position: Vec2,
    pub velocity: Vec2,
    pub aim: Angle,
    pub health: u8,
    /// Ticks until the next shot.
    pub reload: u8,
    /// Ticks during which nothing can hurt the player.
    pub safe_for: u8,
}

#[derive(Clone, Debug)]
pub struct Enemy {
    pub position: Vec2,
    pub velocity: Vec2,
    pub speed: Fx,
    pub health: u8,
    /// Ticks until it chases again after being hit.
    pub stunned_for: u8,
}

#[derive(Clone, Debug)]
pub struct Bullet {
    pub position: Vec2,
    pub velocity: Vec2,
    pub ticks_left: u8,
}

#[derive(Clone, Debug)]
pub struct Waves {
    /// The current wave, starting at 1. It is 0 before the first wave.
    pub number: u32,
    /// Enemies of this wave that have not appeared yet.
    pub waiting: u32,
    /// Ticks until the next enemy or wave.
    pub countdown: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Playing,
    Won,
    Lost,
}

hash_fields!(Arena { player, enemies, bullets, waves, kills, outcome, spawn_rng });
hash_fields!(Player { position, velocity, aim, health, reload, safe_for });
hash_fields!(Enemy { position, velocity, speed, health, stunned_for });
hash_fields!(Bullet { position, velocity, ticks_left });
hash_fields!(Waves { number, waiting, countdown });

impl StateHash for Outcome {
    fn hash_into(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_into(hasher);
    }
}

impl Game for Arena {
    type Input = ArenaInput;

    const NAME: &'static str = "arena";
    const PLAYERS: u32 = 1;
    const SYSTEMS: &'static [System<Arena>] = rules::SYSTEMS;

    fn new(seed: u64) -> Arena {
        Arena {
            player: Player {
                position: Vec2::ZERO,
                velocity: Vec2::ZERO,
                aim: Angle::default(),
                health: PLAYER_HEALTH,
                reload: 0,
                safe_for: 0,
            },
            enemies: Pool::new(),
            bullets: Pool::new(),
            waves: Waves { number: 0, waiting: 0, countdown: 0 },
            kills: 0,
            outcome: Outcome::Playing,
            spawn_rng: Rng::new(seed, 1),
        }
    }
}
