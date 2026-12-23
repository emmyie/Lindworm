use lindworm_sim::{Game, Sim};

use crate::{Crash, Replay, RunError, step_or_crash};

/// Ticks between stored snapshots. More snapshots make jumps faster but use
/// more memory.
const SNAPSHOT_EVERY: u32 = 60;

/// A run that can be looked at on any tick, and continued from there.
pub struct History<G: Game> {
    replay: Replay,
    /// The state at tick 0, then after every [`SNAPSHOT_EVERY`] ticks.
    snapshots: Vec<Sim<G>>,
    end: Sim<G>,
    crash: Option<Crash>,
}

impl<G: Game> History<G> {
    /// A new run without any ticks.
    pub fn new(seed: u64) -> History<G> {
        let start = Sim::new(seed);
        History {
            replay: Replay::new::<G>(seed),
            snapshots: vec![start.clone()],
            end: start,
            crash: None,
        }
    }

    /// Repeats a recording. If a rule panics, the history ends just before it,
    /// and [`History::crash`] tells what happened.
    ///
    /// # Errors
    ///
    /// If the recording is for another game.
    pub fn load(replay: &Replay) -> Result<History<G>, RunError> {
        if replay.game != G::NAME {
            return Err(RunError::WrongGame { expected: G::NAME, found: replay.game.clone() });
        }
        let mut history = History::new(replay.seed);
        for inputs in replay.ticks() {
            if history.push(&inputs).is_err() {
                break;
            }
        }
        Ok(history)
    }

    /// Adds one tick at the end.
    ///
    /// # Errors
    ///
    /// If a rule panics, now or earlier. The last good state is kept, and the
    /// recording includes the inputs that caused the panic.
    pub fn push(&mut self, inputs: &[G::Input]) -> Result<(), Crash> {
        if let Some(crash) = &self.crash {
            return Err(crash.clone());
        }
        self.replay.push(inputs);
        let mut next = self.end.clone();
        if let Err(crash) = step_or_crash(&mut next, inputs) {
            self.crash = Some(crash.clone());
            return Err(crash);
        }
        self.end = next;
        if self.end.tick().is_multiple_of(SNAPSHOT_EVERY) {
            self.snapshots.push(self.end.clone());
        }
        Ok(())
    }

    /// The state after `tick` ticks.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn at(&self, tick: u32) -> Sim<G> {
        assert!(tick <= self.last_tick(), "tick {tick} is after the end, {}", self.last_tick());
        let mut sim = self.snapshots[(tick / SNAPSHOT_EVERY) as usize].clone();
        while sim.tick() < tick {
            let inputs = self.replay.inputs_at(sim.tick()).expect("every past tick has inputs");
            sim.step(&inputs);
        }
        sim
    }

    /// A copy that ends at `tick`, to continue in a different way. This history
    /// stays as it is.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn branch(&self, tick: u32) -> History<G> {
        let end = self.at(tick);
        let mut replay = self.replay.clone();
        replay.truncate(tick);
        let snapshots = self.snapshots[..=(tick / SNAPSHOT_EVERY) as usize].to_vec();
        History { replay, snapshots, end, crash: None }
    }

    pub fn last_tick(&self) -> u32 {
        self.end.tick()
    }

    pub fn crash(&self) -> Option<&Crash> {
        self.crash.as_ref()
    }

    pub fn replay(&self) -> &Replay {
        &self.replay
    }
}
