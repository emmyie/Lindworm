use lindworm_sim::{Game, Sim};

/// The start and every input of one run, which is enough to repeat it exactly.
#[derive(Clone)]
pub struct Recording<G: Game> {
    pub seed: u64,
    start: G::Start,
    /// Inputs for tick 0, then tick 1, and so on, one per player.
    inputs: Vec<G::Input>,
}

impl<G: Game> Recording<G> {
    pub fn new(seed: u64, start: &G::Start) -> Recording<G> {
        Recording { seed, start: start.clone(), inputs: Vec::new() }
    }

    /// The game before the first tick.
    pub fn first_state(&self) -> Sim<G> {
        Sim::new(self.seed, &self.start)
    }

    /// Adds one tick.
    ///
    /// # Panics
    ///
    /// If `inputs` does not hold one input per player.
    pub fn push(&mut self, inputs: &[G::Input]) {
        assert_eq!(inputs.len(), G::PLAYERS as usize, "a recording needs one input per player");
        self.inputs.extend(inputs);
    }

    /// The inputs that were given during one tick, or `None` after the end.
    pub fn inputs_at(&self, tick: u32) -> Option<&[G::Input]> {
        self.ticks().nth(tick as usize)
    }

    /// Keeps only the first `ticks` ticks.
    pub fn truncate(&mut self, ticks: u32) {
        self.inputs.truncate(ticks as usize * G::PLAYERS as usize);
    }

    /// The inputs of each tick, in order.
    pub fn ticks(&self) -> impl Iterator<Item = &[G::Input]> {
        self.inputs.chunks_exact(G::PLAYERS as usize)
    }
}
