use lindworm_sim::{Game, Sim};

use crate::{Crash, Recording, step_or_crash};

/// Ticks between stored snapshots. More snapshots make jumps faster but use
/// more memory.
const SNAPSHOT_EVERY: u32 = 60;

/// A run that can be looked at on any tick, and continued from there.
pub struct History<G: Game> {
    recording: Recording<G>,
    /// The state at tick 0, then after every [`SNAPSHOT_EVERY`] ticks.
    snapshots: Vec<Sim<G>>,
    end: Sim<G>,
    crash: Option<Crash>,
}

impl<G: Game> History<G> {
    /// A new run without any ticks.
    pub fn new(seed: u64, start: &G::Start) -> History<G> {
        let first = Sim::new(seed, start);
        History {
            recording: Recording::new(seed, start),
            snapshots: vec![first.clone()],
            end: first,
            crash: None,
        }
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
        self.recording.push(inputs);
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
            let inputs = self.recording.inputs_at(sim.tick()).expect("every past tick has inputs");
            sim.step(inputs);
        }
        sim
    }

    /// Calls `visit` with the state after `first` ticks, and after every later one
    /// up to `last` or the end, whichever comes first. It is not called if `last` is
    /// before `first`.
    ///
    /// # Panics
    ///
    /// If `first` is after the end, unless `last` is before it.
    pub fn walk(&self, first: u32, last: u32, mut visit: impl FnMut(&Sim<G>)) {
        if last < first {
            return;
        }
        let mut sim = self.at(first);
        visit(&sim);
        while sim.tick() < last.min(self.last_tick()) {
            let inputs = self.recording.inputs_at(sim.tick()).expect("every past tick has inputs");
            sim.step(inputs);
            visit(&sim);
        }
    }

    /// The state at the end.
    pub fn end(&self) -> &Sim<G> {
        &self.end
    }

    /// A copy that ends at `tick`, to continue in a different way. This history
    /// stays as it is.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn branch(&self, tick: u32) -> History<G> {
        let end = self.at(tick);
        let mut recording = self.recording.clone();
        recording.truncate(tick);
        let snapshots = self.snapshots[..=(tick / SNAPSHOT_EVERY) as usize].to_vec();
        History { recording, snapshots, end, crash: None }
    }

    pub fn last_tick(&self) -> u32 {
        self.end.tick()
    }

    pub fn recording(&self) -> &Recording<G> {
        &self.recording
    }
}
