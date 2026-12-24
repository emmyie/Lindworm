//! Plants faults in tiny games, to show that the checks notice them.

use std::sync::atomic::{AtomicU32, Ordering};

use lindworm_run::{History, Recording, RunError, check_independent, check_rollback, play};
use lindworm_sim::{Game, Input, StateHash, StateHasher, System};

#[derive(Clone, Copy, Default)]
struct Add(u8);

impl Input for Add {
    fn to_bits(self) -> u64 {
        self.0.into()
    }
    fn from_bits(bits: u64) -> Add {
        Add(bits as u8)
    }
}

/// Adds up its input. `RULES` picks which fault to plant.
#[derive(Clone)]
struct Counter<const RULES: u8> {
    total: u64,
}

const CORRECT: u8 = 0;
const HIDDEN_GLOBAL: u8 = 1;
const OVERFLOW: u8 = 2;

static HIDDEN: AtomicU32 = AtomicU32::new(0);

impl<const RULES: u8> StateHash for Counter<RULES> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.total.hash_into(hasher);
    }
}

impl<const RULES: u8> Game for Counter<RULES> {
    type Input = Add;
    /// Added to the total before the first tick.
    type Start = u64;
    const NAME: &'static str = "counter";
    const PLAYERS: u32 = 1;
    const SYSTEMS: &'static [System<Self>] = &[
        System { name: "add", run: |game, tick| game.total += u64::from(tick.inputs[0].0) },
        System {
            name: "faulty",
            run: |game, tick| match RULES {
                HIDDEN_GLOBAL => game.total += u64::from(HIDDEN.fetch_add(1, Ordering::Relaxed)),
                OVERFLOW if tick.number == 3 => panic!("planted"),
                _ => {}
            },
        },
    ];

    fn new(seed: u64, start: &u64) -> Self {
        // A new game resets the global, so playing twice alone looks fine.
        // Only one test uses this, because tests run at the same time.
        if RULES == HIDDEN_GLOBAL {
            HIDDEN.store(0, Ordering::Relaxed);
        }
        Counter { total: seed + start }
    }
}

fn recording<const RULES: u8>() -> Recording<Counter<RULES>> {
    let mut recording = Recording::new(7, &100);
    [1, 1, 1, 200, 0, 5].iter().for_each(|value| recording.push(&[Add(*value)]));
    recording
}

#[test]
fn a_correct_game_passes_every_check() {
    let recording = recording::<CORRECT>();
    assert_eq!(play(&recording).unwrap().len(), 7);
    check_rollback(&recording, 3).unwrap();
    check_independent(&recording).unwrap();
}

#[test]
fn hidden_global_state_is_caught() {
    let recording = recording::<HIDDEN_GLOBAL>();
    let alone = play(&recording).unwrap();
    assert_eq!(play(&recording).unwrap(), alone, "repeating it misses the fault");
    for result in [check_rollback(&recording, 3), check_independent(&recording)] {
        assert!(matches!(result, Err(RunError::Diverged { .. })), "{result:?}");
    }
}

#[test]
#[cfg(panic = "unwind")]
fn a_crash_names_the_tick_and_system() {
    let error = play(&recording::<OVERFLOW>()).unwrap_err();
    assert_eq!(error.to_string(), "the rules stopped at tick 3 in system `faulty`: planted");
}

#[test]
fn history_finds_every_tick_and_branches_without_changing_the_past() {
    // Long enough to cross several snapshots.
    let mut history = History::<Counter<CORRECT>>::new(7, &100);
    (0..200).for_each(|tick| history.push(&[Add(tick)]).unwrap());
    let hashes = play(history.recording()).unwrap();
    for (tick, hash) in (0..).zip(&hashes) {
        assert_eq!(history.at(tick).hash(), *hash, "tick {tick}");
    }

    for tick in [0, 59, 60, 61, 200] {
        let mut branch = history.branch(tick);
        (0..70).for_each(|_| branch.push(&[Add(1)]).unwrap());
        assert_eq!(branch.at(tick).hash(), hashes[tick as usize]);
        assert_eq!(branch.last_tick(), tick + 70);
        let repeated = play(branch.recording()).unwrap();
        assert_eq!(repeated.last(), Some(&branch.at(tick + 70).hash()));
    }
    assert_eq!(play(history.recording()).unwrap(), hashes);
}

#[test]
fn walking_visits_the_ticks_that_were_asked_for() {
    let mut history = History::<Counter<CORRECT>>::new(7, &100);
    (0..200).for_each(|tick| history.push(&[Add(tick)]).unwrap());
    let visited = |first, last| {
        let mut ticks = Vec::new();
        history.walk(first, last, |sim| ticks.push(sim.tick()));
        ticks
    };
    assert_eq!(visited(58, 62), [58, 59, 60, 61, 62]);
    assert_eq!(visited(198, u32::MAX), [198, 199, 200]);
    assert_eq!(visited(7, 7), [7]);
    assert!(visited(7, 6).is_empty());
}

#[test]
#[cfg(panic = "unwind")]
fn history_stops_before_a_crash() {
    let mut history = History::<Counter<OVERFLOW>>::new(7, &100);
    (0..3).for_each(|_| history.push(&[Add(1)]).unwrap());
    let crash = history.push(&[Add(1)]).unwrap_err();
    assert_eq!((history.last_tick(), crash.tick), (3, 3));
    assert_eq!(history.push(&[Add(1)]), Err(crash), "it cannot go on");
    assert!(history.branch(2).push(&[Add(1)]).is_ok());
}
