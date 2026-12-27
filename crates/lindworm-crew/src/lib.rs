//! Shares work between the cores of the computer.
//!
//! The rules of a game have to come to the same result on every computer. So a piece of work
//! is split up before anybody knows how many threads there are, and nothing in here tells it
//! which thread it runs on. What is left to the [`Work`] is that the blocks of one stage do not
//! depend on each other.
//!
//! The threads are made once and then wait for the next piece of work. Without any others, or
//! while somebody else keeps them busy, whoever asks does all of it alone.

#![forbid(unsafe_code)]

mod cores;
mod pool;
mod slot;
mod work;

pub use cores::{cores, cores_of_computer, limit_cores, use_cores};
pub use pool::{each, each_block, is_helper, run};
pub use slot::{Open, Seen, Slot};
pub use work::Work;
