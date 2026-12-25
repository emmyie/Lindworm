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

#[cfg(test)]
mod tests {
    use lindworm_sim::{System, hash_fields};

    use super::*;

    #[derive(Clone)]
    struct Pair {
        sum: u32,
    }
    hash_fields!(Pair { sum });

    impl Game for Pair {
        const NAME: &'static str = "pair";
        const PLAYERS: u32 = 2;
        const SYSTEMS: &'static [System<Pair>] = &[];
        type Input = u8;
        type Start = ();

        fn new(_: u64, (): &()) -> Pair {
            Pair { sum: 0 }
        }
    }

    #[test]
    fn a_tick_has_an_input_of_every_player() {
        let mut recording = Recording::<Pair>::new(1, &());
        for inputs in [[1, 2], [3, 4], [5, 6]] {
            recording.push(&inputs);
        }
        assert_eq!(recording.inputs_at(1), Some(&[3, 4][..]));
        assert_eq!((recording.ticks().count(), recording.inputs_at(3)), (3, None));
        recording.truncate(2);
        assert!(recording.ticks().eq([[1, 2], [3, 4]]));
    }
}
