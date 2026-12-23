//! Rules of a small top-down shooter: survive every wave of chasers.
//!
//! The origin is in the middle of the arena, and `y` points up. Everything here
//! follows `docs/DETERMINISM.md`. Drawing lives in `arena-app`.

#![no_std]
#![forbid(unsafe_code)]

mod bot;
mod input;
mod rules;
mod state;
mod walls;

pub use bot::bot_input;
pub use input::ArenaInput;
pub use rules::{SAFE_TICKS, WAVE_COUNT};
pub use state::{Arena, Bullet, Enemy, Outcome, Player, Waves};
pub use walls::{ARENA_HALF, WALLS, Wall};

use lindworm_sim::Fx;

pub const TICKS_PER_SECOND: i32 = 60;
pub const PLAYER_RADIUS: Fx = Fx::ratio(1, 2);
pub const ENEMY_RADIUS: Fx = Fx::ratio(9, 20);
pub const BULLET_RADIUS: Fx = Fx::ratio(3, 20);
pub const PLAYER_HEALTH: u8 = 5;
