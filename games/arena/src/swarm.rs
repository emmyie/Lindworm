use lindworm::prelude::*;

/// One wave of chasers. Every arena picks its waves from the table `swarms`.
#[derive(Row)]
pub struct Swarm {
    /// How many chasers come through the gates.
    #[default(6)]
    #[range(1..=100)]
    pub chasers: i32,
    /// Makes them faster, in units per second.
    #[range(0..=5)]
    pub haste: Fx,
    /// Seconds between two of them.
    #[default(0.25)]
    #[range(0.05..=2)]
    pub gap: Fx,
}
