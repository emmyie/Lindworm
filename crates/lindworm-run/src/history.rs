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
    /// A rule stopped halfway through a tick, so `end` is half updated.
    is_broken: bool,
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
            is_broken: false,
        }
    }

    /// Adds one tick at the end.
    ///
    /// # Errors
    ///
    /// If a rule panics, now or earlier. The history then ends with the last good
    /// state, and the recording includes the inputs that caused the panic.
    pub fn push(&mut self, inputs: &[G::Input]) -> Result<(), Crash> {
        let result = self.push_or_break(inputs);
        self.repair();
        result
    }

    /// Like [`History::push`], but a panic leaves a half updated state at the end,
    /// which must not be used before a call of [`History::repair`]. That one runs
    /// rules again, so the caller can hide what they print.
    ///
    /// # Errors
    ///
    /// If a rule panics, now or earlier.
    pub fn push_or_break(&mut self, inputs: &[G::Input]) -> Result<(), Crash> {
        if let Some(crash) = &self.crash {
            return Err(crash.clone());
        }
        self.recording.push(inputs);
        // A copy of the state for every tick would take longer than most ticks.
        if let Err(crash) = step_or_crash(&mut self.end, inputs) {
            self.crash = Some(crash.clone());
            self.is_broken = true;
            return Err(crash);
        }
        if self.end.tick().is_multiple_of(SNAPSHOT_EVERY) {
            self.snapshots.push(self.end.clone());
        }
        Ok(())
    }

    /// Repeats the ticks since the last snapshot, to end with the last good state
    /// again after a panic. Without one, it does nothing.
    pub fn repair(&mut self) {
        if !self.is_broken {
            return;
        }
        self.is_broken = false;
        let last_good = self.end.tick();
        let snapshot = self.snapshots.last().expect("there is one of tick 0");
        self.end = snapshot.clone();
        while self.end.tick() < last_good {
            let tick = self.end.tick();
            let inputs = self.recording.inputs_at(tick).expect("every past tick has inputs");
            if step_or_crash(&mut self.end, inputs).is_err() {
                // It went well the first time, so the rules are not deterministic.
                self.end = snapshot.clone();
                return;
            }
        }
    }

    /// The state after `tick` ticks.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn at(&self, tick: u32) -> Sim<G> {
        assert!(tick <= self.last_tick(), "tick {tick} is after the end, {}", self.last_tick());
        let snapshot = self.snapshots[(tick / SNAPSHOT_EVERY) as usize].clone();
        self.go_on(snapshot, tick)
    }

    /// Like [`History::at`], and quicker if `known` is a state of this run that is only
    /// a few ticks earlier.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn at_from(&self, known: Sim<G>, tick: u32) -> Sim<G> {
        let snapshot = tick - tick % SNAPSHOT_EVERY;
        if (snapshot..=tick).contains(&known.tick()) && tick <= self.last_tick() {
            return self.go_on(known, tick);
        }
        self.at(tick)
    }

    fn go_on(&self, mut sim: Sim<G>, tick: u32) -> Sim<G> {
        while sim.tick() < tick {
            self.repeat_next(&mut sim);
        }
        sim
    }

    fn repeat_next(&self, sim: &mut Sim<G>) {
        let inputs = self.recording.inputs_at(sim.tick()).expect("every past tick has inputs");
        sim.step(inputs);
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
            self.repeat_next(&mut sim);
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
        History { recording, snapshots, end, crash: None, is_broken: false }
    }

    /// Ends this history at `tick`, to continue in a different way. Unlike
    /// [`History::branch`], it copies nothing of a long run.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn cut(&mut self, tick: u32) {
        self.repair();
        if tick != self.last_tick() {
            self.end = self.at(tick);
        }
        // The inputs that caused a crash go as well.
        self.recording.truncate(tick);
        self.snapshots.truncate((tick / SNAPSHOT_EVERY) as usize + 1);
        self.crash = None;
    }

    pub fn last_tick(&self) -> u32 {
        self.end.tick()
    }

    pub fn recording(&self) -> &Recording<G> {
        &self.recording
    }
}
