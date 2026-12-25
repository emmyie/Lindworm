//! Plants faults in tiny games, to show that the checks notice them.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use lindworm_run::{History, Recording, RunError, check_independent, check_rollback, play};
use lindworm_sim::{Game, StateHash, StateHasher, System};

#[derive(Clone, Copy)]
struct Add(u8);

/// Adds up its input. `RULES` picks which fault to plant.
struct Counter<const RULES: u8> {
    total: u64,
}

const CORRECT: u8 = 0;
const HIDDEN_GLOBAL: u8 = 1;
const OVERFLOW: u8 = 2;
const LATE_OVERFLOW: u8 = 3;
/// Panics late, and when it is repeated, a little earlier.
const UNSTEADY: u8 = 4;
const COUNTS_COPIES: u8 = 5;
const COUNTS_TICKS: u8 = 6;
/// Goes another way each time, from tick 100 on.
const UNREPEATABLE: u8 = 7;

// Only one test uses each of these, because tests run at the same time.
static HIDDEN: AtomicU32 = AtomicU32::new(0);
static HAS_PANICKED: AtomicBool = AtomicBool::new(false);
static COPIES: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);
static TIMES: AtomicU32 = AtomicU32::new(0);

impl<const RULES: u8> Clone for Counter<RULES> {
    fn clone(&self) -> Self {
        if RULES == COUNTS_COPIES {
            COPIES.fetch_add(1, Ordering::Relaxed);
        }
        Counter { total: self.total }
    }
}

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
                COUNTS_TICKS => {
                    TICKS.fetch_add(1, Ordering::Relaxed);
                }
                UNREPEATABLE if tick.number >= 100 => {
                    game.total += u64::from(TIMES.fetch_add(1, Ordering::Relaxed));
                }
                OVERFLOW if tick.number == 3 => panic!("planted"),
                LATE_OVERFLOW if tick.number == 75 => panic!("planted"),
                UNSTEADY if tick.number == 75 || HAS_PANICKED.load(Ordering::Relaxed) => {
                    HAS_PANICKED.store(true, Ordering::Relaxed);
                    panic!("planted");
                }
                _ => {}
            },
        },
    ];

    fn new(seed: u64, start: &u64) -> Self {
        // A new game resets the global, so playing twice alone looks fine.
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
fn a_cut_is_the_same_as_a_branch() {
    let mut history = History::<Counter<CORRECT>>::new(7, &100);
    (0..200).for_each(|tick| history.push(&[Add(tick)]).unwrap());
    for tick in [200, 185, 121, 120, 119, 60, 0] {
        let mut branch = history.branch(tick);
        history.cut(tick);
        for add in 0..3 {
            assert_eq!(history.last_tick(), tick + u32::from(add));
            assert_eq!(history.end().hash(), branch.end().hash());
            assert_eq!(play(history.recording()).unwrap(), play(branch.recording()).unwrap());
            history.push(&[Add(add)]).unwrap();
            branch.push(&[Add(add)]).unwrap();
        }
    }
}

#[test]
fn a_long_run_is_the_same_with_few_old_snapshots() {
    let mut history = History::<Counter<CORRECT>>::new(7, &100);
    (0..8000).for_each(|tick| history.push(&[Add(tick as u8)]).unwrap());
    let hashes = play(history.recording()).unwrap();
    let check = |history: &History<_>, tick: u32| {
        assert_eq!(history.at(tick).hash(), hashes[tick as usize], "tick {tick}");
    };
    // Far enough apart to come through all parts of a gap, backwards and forwards.
    (0..=8000).rev().step_by(37).for_each(|tick| check(&history, tick));
    (0..=8000).step_by(91).for_each(|tick| check(&history, tick));

    for end in [4401, 4400, 1234, 1200, 1199] {
        let branch = history.branch(end);
        history.cut(end);
        for tick in [end, end - 1, end - 59, end - 60, end - 599, 601, 600, 599, 0] {
            check(&history, tick);
            check(&branch, tick);
        }
        (0..70).for_each(|_| history.push(&[Add(9)]).unwrap());
        let repeated = play(history.recording()).unwrap();
        for tick in [end, end + 1, end + 60, end + 70] {
            assert_eq!(history.at(tick).hash(), repeated[tick as usize], "{end} and then {tick}");
        }
        history.cut(end);
    }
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
fn a_walk_in_parts_finds_the_same_states() {
    let mut history = History::<Counter<CORRECT>>::new(7, &100);
    (0..8000).for_each(|tick| history.push(&[Add(tick as u8)]).unwrap());
    let hashes = play(history.recording()).unwrap();
    // Old and recent ticks, on and beside stored ones, and the end.
    for first in [0, 1, 599, 600, 601, 4321, 4400, 4401, 4459, 7999, 8000] {
        let mut sim = history.walk_from(first);
        assert!(sim.tick() <= first && first - sim.tick() < 600, "{first}: {}", sim.tick());
        while sim.tick() < 8000.min(first + 700) {
            history.walk_on(&mut sim);
            assert_eq!(sim.hash(), hashes[sim.tick() as usize], "from {first}");
        }
    }
    // The run may go on while a walk is half done.
    let mut sim = history.walk_from(4500);
    while sim.tick() < 8000 {
        history.walk_on(&mut sim);
        assert_eq!(sim.hash(), hashes[sim.tick() as usize]);
        if sim.tick().is_multiple_of(50) {
            history.push(&[Add(3)]).unwrap();
        }
    }
    assert_eq!(history.strays_from(), None);
}

#[test]
fn walking_notices_a_run_that_does_not_repeat() {
    let mut correct = History::<Counter<CORRECT>>::new(7, &100);
    let mut history = History::<Counter<UNREPEATABLE>>::new(7, &100);
    for tick in 0..200 {
        correct.push(&[Add(tick)]).unwrap();
        history.push(&[Add(tick)]).unwrap();
    }
    correct.walk(0, 200, |_| {});
    assert_eq!(correct.strays_from(), None);
    history.walk(0, 119, |_| {});
    assert_eq!(history.strays_from(), None, "no snapshot after it was reached");
    history.walk(130, 200, |_| {});
    assert_eq!(history.strays_from(), Some(180));
    history.walk(0, 200, |_| {});
    assert_eq!(history.strays_from(), Some(120), "the first one counts");
    assert_eq!(history.branch(150).strays_from(), Some(120));
    history.cut(119);
    assert_eq!(history.strays_from(), None);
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
    history.cut(3);
    assert_eq!(history.push(&[Add(1)]).unwrap_err().tick, 3, "it crashes there again");
    history.cut(2);
    assert!(history.push(&[Add(1)]).is_ok());
}

#[test]
#[cfg(panic = "unwind")]
fn a_crash_after_a_snapshot_leaves_the_last_good_state() {
    let mut history = History::<Counter<LATE_OVERFLOW>>::new(7, &100);
    (0..75).for_each(|tick| history.push(&[Add(tick)]).unwrap());
    let last_good = history.end().hash();
    let crash = history.push_or_break(&[Add(200)]).unwrap_err();
    assert_ne!(history.end().hash(), last_good, "the first system went through");
    history.repair();
    assert_eq!((history.last_tick(), history.end().hash()), (75, last_good));
    assert_eq!(history.push(&[Add(1)]), Err(crash), "it still cannot go on");
    assert_eq!((history.at(75).hash(), history.end().hash()), (last_good, last_good));
}

#[test]
#[cfg(panic = "unwind")]
fn rules_that_go_wrong_when_repeated_end_at_a_snapshot() {
    let mut history = History::<Counter<UNSTEADY>>::new(7, &100);
    (0..75).for_each(|tick| history.push(&[Add(tick)]).unwrap());
    let crash = history.push(&[Add(1)]).unwrap_err();
    assert_eq!((crash.tick, history.last_tick()), (75, 60));
    assert_eq!(history.end().hash(), history.at(60).hash());
}

#[test]
fn a_tick_without_a_snapshot_copies_nothing() {
    let mut history = History::<Counter<COUNTS_COPIES>>::new(7, &100);
    let copies = |history: &mut History<_>, ticks: u32| {
        let before = COPIES.load(Ordering::Relaxed);
        (0..ticks).for_each(|_| history.push(&[Add(1)]).unwrap());
        COPIES.load(Ordering::Relaxed) - before
    };
    assert_eq!(copies(&mut history, 59), 0);
    assert_eq!(copies(&mut history, 1), 1, "the snapshot of tick 60");

    // Ten minutes. A branch copies all snapshots, and the end.
    copies(&mut history, 36_000 - 60);
    let before = COPIES.load(Ordering::Relaxed);
    let branch = history.branch(36_000);
    let snapshots = COPIES.load(Ordering::Relaxed) - before - 1;
    assert_eq!(branch.last_tick(), 36_000);
    assert_eq!(snapshots, 60 + 55, "one for each second of the last minute, then every ten");
}

#[test]
fn a_known_state_saves_ticks_and_changes_nothing() {
    let mut history = History::<Counter<COUNTS_TICKS>>::new(7, &100);
    (0..200).for_each(|tick| history.push(&[Add(tick)]).unwrap());
    let hashes = play(history.recording()).unwrap();
    let start = TICKS.load(Ordering::Relaxed);
    let mut known = history.at(0);
    for tick in 0..=200 {
        known = history.at_from(known, tick);
        assert_eq!((known.tick(), known.hash()), (tick, hashes[tick as usize]));
    }
    let ticks = TICKS.load(Ordering::Relaxed) - start;
    assert!(ticks <= 200, "each tick once, and not {ticks}");

    for tick in [150, 149, 0, 60, 59, 61, 200, 3, 3] {
        known = history.at_from(known, tick);
        assert_eq!((known.tick(), known.hash()), (tick, hashes[tick as usize]));
    }

    // The same where old snapshots are gone.
    (200..6000).for_each(|tick| history.push(&[Add(tick as u8)]).unwrap());
    let cost = |ask: &mut dyn FnMut()| {
        let before = TICKS.load(Ordering::Relaxed);
        ask();
        TICKS.load(Ordering::Relaxed) - before
    };
    let mut known = history.at(0);
    let forwards = cost(&mut || {
        for tick in 0..=6000 {
            known = history.at_from(known.clone(), tick);
        }
    });
    assert!(forwards <= 6000, "each tick once, and not {forwards}");
    assert_eq!(cost(&mut || assert_eq!(history.at(1199).tick(), 1199)), 599);
    for tick in (600..1199).rev() {
        let ticks = cost(&mut || assert_eq!(history.at(tick).tick(), tick));
        assert!(ticks < 60, "{ticks} again for tick {tick}, close to the last one");
    }
}
