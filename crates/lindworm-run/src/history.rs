use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use lindworm_sim::{Game, Sim};

use crate::crash::step_and_watch;
use crate::{Crash, Recording, step_or_crash};

/// Ticks between stored snapshots. More snapshots make jumps faster but use
/// more memory.
const SNAPSHOT_EVERY: u32 = 60;
/// For how many ticks at the end all of them are kept.
const RECENT: u32 = 60 * SNAPSHOT_EVERY;
/// Ticks between those that are kept of the time before that, because the state of a
/// large game has half a megabyte.
const OLD_EVERY: u32 = 10 * SNAPSHOT_EVERY;
/// How many bytes all snapshots may take. If they are larger, there are fewer of them, and
/// going back repeats more ticks. This happens with hundreds of thousands of particles.
pub(crate) const ROOM: u64 = 1 << 30;
/// The same for the copies that only make stepping and dragging faster.
const ROOM_NEAR: u64 = ROOM / 4;
/// Ticks between the states that are kept of the second that somebody steps through.
const NEAR_EVERY: u32 = 8;

/// A run that can be looked at on any tick, and continued from there.
pub struct History<G: Game> {
    recording: Recording<G>,
    /// The state at tick 0, then after every [`SNAPSHOT_EVERY`] ticks, and with larger
    /// gaps before the last [`RECENT`] ones. There are fewer of a very large state.
    snapshots: Vec<Sim<G>>,
    /// The snapshots of the last gap that somebody looked into, made again. The first one
    /// is where the gap starts.
    reopened: RefCell<Vec<Sim<G>>>,
    /// States of one second, [`NEAR_EVERY`] ticks apart. The first one is where the
    /// second starts.
    near: RefCell<Vec<Sim<G>>>,
    /// The past tick that was asked for last.
    asked: Cell<Option<u32>>,
    end: Sim<G>,
    crash: Option<Crash>,
    /// A rule stopped halfway through a tick, so `end` is half updated.
    is_broken: bool,
    /// See [`History::strays_from`].
    strays_from: Cell<Option<u32>>,
    /// See [`History::repeated`].
    repeated: Arc<AtomicU32>,
    /// How much memory the snapshots take, as they were counted last.
    bytes: u64,
}

impl<G: Game> History<G> {
    /// A new run without any ticks.
    pub fn new(seed: u64, start: &G::Start) -> History<G> {
        let first = Sim::new(seed, start);
        History {
            recording: Recording::new(seed, start),
            snapshots: vec![first.clone()],
            reopened: RefCell::default(),
            near: RefCell::default(),
            asked: Cell::new(None),
            end: first,
            crash: None,
            is_broken: false,
            strays_from: Cell::new(None),
            repeated: Arc::default(),
            bytes: 0,
        }
    }

    /// Roughly how much memory the states take that make it possible to go back.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Adds one tick at the end.
    ///
    /// # Errors
    ///
    /// If a rule panics, now or earlier. The history then ends with the last good
    /// state, and the recording includes the inputs that caused the panic.
    pub fn push(&mut self, inputs: &[G::Input]) -> Result<(), Crash> {
        let result = self.push_or_break(inputs, &mut |_| {});
        self.repair();
        result
    }

    /// Like [`History::push`], but a panic leaves a half updated state at the end,
    /// which must not be used before a call of [`History::repair`]. That one runs
    /// rules again, so the caller can hide what they print.
    ///
    /// `watch` gets the name of each system before it runs, and nothing after the last one.
    ///
    /// # Errors
    ///
    /// If a rule panics, now or earlier.
    pub fn push_or_break(
        &mut self,
        inputs: &[G::Input],
        watch: &mut dyn FnMut(Option<&'static str>),
    ) -> Result<(), Crash> {
        if let Some(crash) = &self.crash {
            return Err(crash.clone());
        }
        self.recording.push(inputs);
        // A copy of the state for every tick would take longer than most ticks.
        if let Err(crash) = step_and_watch(&mut self.end, inputs, watch) {
            self.crash = Some(crash.clone());
            self.is_broken = true;
            return Err(crash);
        }
        if self.end.tick().is_multiple_of(SNAPSHOT_EVERY) {
            self.snapshots.push(self.end.clone());
            self.thin_out();
            self.make_room();
            self.bytes = bytes_of(&self.snapshots);
        }
        Ok(())
    }

    /// Drops the snapshot that is not recent any more, unless that leaves too large a gap.
    fn thin_out(&mut self) {
        let Some(tick) = self.end.tick().checked_sub(RECENT) else { return };
        let place = self.last_before(tick);
        let is_it = place > 0 && self.snapshots[place].tick() == tick;
        if is_it && self.gap_without(place) <= OLD_EVERY {
            self.snapshots.remove(place);
        }
    }

    /// Drops snapshots as long as they take too much memory. Each time it is the one that
    /// leaves the smallest gap, so that the rest is spread over the whole run. The first and
    /// the last one stay.
    fn make_room(&mut self) {
        // Counted once and kept up to date, because counting all of them again after
        // every dropped one takes longer the more there are.
        let mut bytes = bytes_of(&self.snapshots);
        while self.snapshots.len() > 2 && bytes > ROOM {
            let between = 1..self.snapshots.len() - 1;
            let place = between.min_by_key(|place| self.gap_without(*place));
            let place = place.expect("there are more than two");
            bytes = bytes.saturating_sub(self.snapshots[place].game().bytes());
            self.snapshots.remove(place);
        }
    }

    /// How many ticks would be between two snapshots without the one in this place.
    fn gap_without(&self, place: usize) -> u32 {
        assert!(place > 0, "nothing is before the first snapshot");
        self.snapshots[place + 1].tick() - self.snapshots[place - 1].tick()
    }

    /// The place of the last snapshot that is not after `tick`.
    fn last_before(&self, tick: u32) -> usize {
        self.snapshots.partition_point(|snapshot| snapshot.tick() <= tick).saturating_sub(1)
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
            self.repeated.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The state after `tick` ticks.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn at(&self, tick: u32) -> Sim<G> {
        assert!(tick <= self.last_tick(), "tick {tick} is after the end, {}", self.last_tick());
        if tick == self.last_tick() && !self.is_broken {
            return self.end.clone();
        }
        let snapshot = &self.snapshots[self.last_before(tick)];
        if tick - snapshot.tick() < SNAPSHOT_EVERY {
            return self.go_near(snapshot.clone(), tick);
        }
        self.go_near(self.reopen(snapshot, tick), tick)
    }

    /// Goes on from `start`, the start of the second of `tick`. Steps and drags ask
    /// for one tick close to another, so then some states on the way are kept. A jump
    /// from further away would pay for those copies and might never use them.
    fn go_near(&self, start: Sim<G>, tick: u32) -> Sim<G> {
        let before = self.asked.replace(Some(tick));
        let is_close = before.is_some_and(|it| it.abs_diff(tick) < SNAPSHOT_EVERY)
            && has_room(&[], &start, ROOM_NEAR);
        let mut near = self.near.borrow_mut();
        if near.first().is_none_or(|first| first.tick() != start.tick()) {
            if !is_close {
                return self.go_on(start, tick);
            }
            *near = vec![start];
        }
        let place = ((tick - near[0].tick()) / NEAR_EVERY) as usize;
        let mut known = near[place.min(near.len() - 1)].clone();
        while is_close && near.len() <= place {
            let next = known.tick() + NEAR_EVERY;
            known = self.go_on(known, next);
            if !has_room(&near, &known, ROOM_NEAR) {
                break;
            }
            near.push(known.clone());
        }
        self.go_on(known, tick)
    }

    /// The state at the start of the second of `tick`, which is in the gap after
    /// `snapshot`. All until then are kept, because the next question is most likely
    /// about a tick close to this one.
    fn reopen(&self, snapshot: &Sim<G>, tick: u32) -> Sim<G> {
        let mut reopened = self.reopened.borrow_mut();
        if reopened.first().is_none_or(|first| first.tick() != snapshot.tick()) {
            *reopened = vec![snapshot.clone()];
        }
        let start = tick - (tick - snapshot.tick()) % SNAPSHOT_EVERY;
        let mut place = reopened.partition_point(|state| state.tick() <= start).saturating_sub(1);
        let mut state = reopened[place].clone();
        while state.tick() < start {
            let next = state.tick() + SNAPSHOT_EVERY;
            state = self.go_on(state, next);
            place += 1;
            reopened.insert(place, state.clone());
            while reopened.len() > 2 && bytes_of(&reopened) > ROOM_NEAR {
                // The first one stays, and else those that are the closest to `start`.
                let last = reopened.len() - 1;
                let is_last_further =
                    reopened[last].tick().abs_diff(start) > reopened[1].tick().abs_diff(start);
                let furthest = if is_last_further { last } else { 1 };
                reopened.remove(furthest);
                place -= usize::from(furthest <= place);
            }
        }
        state
    }

    /// Like [`History::at`], and quicker if `known` is a state of this run that is only
    /// a few ticks earlier.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn at_from(&self, known: Sim<G>, tick: u32) -> Sim<G> {
        let snapshot = self.snapshots[self.last_before(tick)].tick();
        let first = snapshot.max(tick.saturating_sub(SNAPSHOT_EVERY - 1));
        if (first..=tick).contains(&known.tick()) && tick <= self.last_tick() {
            self.asked.set(Some(tick));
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
        self.repeated.fetch_add(1, Ordering::Relaxed);
    }

    /// How many ticks were done again so far. Another thread can tell from it whether a long
    /// answer goes on, or whether a rule hangs.
    pub fn repeated(&self) -> Arc<AtomicU32> {
        self.repeated.clone()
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
            self.walk_on(&mut sim);
            visit(&sim);
        }
    }

    /// Where a walk can start that is done in parts, with [`History::walk_on`]: a
    /// stored state at or before `tick`. Unlike [`History::at`], it repeats nothing.
    ///
    /// # Panics
    ///
    /// If `tick` is after the end.
    pub fn walk_from(&self, tick: u32) -> Sim<G> {
        assert!(tick <= self.last_tick(), "tick {tick} is after the end, {}", self.last_tick());
        if tick == self.last_tick() && !self.is_broken {
            return self.end.clone();
        }
        self.snapshots[self.last_before(tick)].clone()
    }

    /// Takes a state of a walk one tick further, which must not be the end.
    pub fn walk_on(&self, sim: &mut Sim<G>) {
        self.repeat_next(sim);
        self.compare(sim);
    }

    /// Notices rules that do something else when they are repeated.
    fn compare(&self, sim: &Sim<G>) {
        let tick = sim.tick();
        if !tick.is_multiple_of(SNAPSHOT_EVERY) || self.strays_from().is_some_and(|it| it <= tick) {
            return;
        }
        let snapshot = &self.snapshots[self.last_before(tick)];
        if snapshot.tick() == tick && snapshot.hash() != sim.hash() {
            self.strays_from.set(Some(tick));
        }
    }

    /// The first tick where [`History::walk`] found another state than the one that was
    /// played, because the rules use something outside of it. Only the ticks with a
    /// snapshot are compared, so it began up to a second earlier, or ten if that is over
    /// a minute before the end.
    pub fn strays_from(&self) -> Option<u32> {
        self.strays_from.get()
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
        let snapshots = self.snapshots[..=self.last_before(tick)].to_vec();
        History {
            recording,
            snapshots,
            reopened: RefCell::default(),
            near: RefCell::default(),
            asked: Cell::new(None),
            end,
            crash: None,
            is_broken: false,
            strays_from: Cell::new(self.strays_from().filter(|it| *it <= tick)),
            repeated: self.repeated.clone(),
            bytes: self.bytes,
        }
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
        self.snapshots.truncate(self.last_before(tick) + 1);
        self.reopened.take();
        self.near.take();
        self.crash = None;
        self.strays_from.set(self.strays_from().filter(|it| *it <= tick));
    }

    pub fn last_tick(&self) -> u32 {
        self.end.tick()
    }

    pub fn recording(&self) -> &Recording<G> {
        &self.recording
    }
}

/// Roughly how much memory these states take.
pub(crate) fn bytes_of<G: Game>(states: &[Sim<G>]) -> u64 {
    states.iter().map(|state| state.game().bytes()).sum()
}

/// Whether one more state fits into so many bytes.
pub(crate) fn has_room<G: Game>(states: &[Sim<G>], next: &Sim<G>, room: u64) -> bool {
    bytes_of(states).saturating_add(next.game().bytes()) <= room
}
