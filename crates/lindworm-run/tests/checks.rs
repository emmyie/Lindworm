//! Plants faults in tiny games, to show that the checks notice them.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use lindworm_run::{
    History, Recording, RunError, check_independent, check_rebuild, check_rollback,
    check_stored_hashes, compare, hashes_to_store, play,
};
use lindworm_sim::{Game, Sim, StateHash, StateHasher, System, Watch};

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
/// Mixes its total on every tick, and panics at the input 255.
const MIXES: u8 = 8;
const COUNTS_STEPS: u8 = 9;
/// Like [`HIDDEN_GLOBAL`], with a global of its own.
const HIDDEN_PART: u8 = 10;
/// Has a global that each run sets back when it begins, so that runs one after the other
/// all look fine.
const HIDDEN_FROM_THE_START: u8 = 11;
/// Like [`MIXES`], and its state says that it takes a lot of memory.
const HUGE: u8 = 12;
/// The same, and counts how many states there are at the same time.
const COUNTS_HUGE: u8 = 13;
/// Takes a lot of memory, apart from the first ticks of each second, and counts its copies.
const GROWS: u8 = 14;

// Only one test uses each of these, because tests run at the same time.
static HIDDEN: AtomicU32 = AtomicU32::new(0);
static HIDDEN_OF_PART: AtomicU32 = AtomicU32::new(0);
static HIDDEN_FROM_START: AtomicU32 = AtomicU32::new(0);
static HAS_PANICKED: AtomicBool = AtomicBool::new(false);
static COPIES: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);
static TIMES: AtomicU32 = AtomicU32::new(0);
static STEPS: AtomicU32 = AtomicU32::new(0);
static STEP_COPIES: AtomicU32 = AtomicU32::new(0);
static HUGE_ONES: AtomicU32 = AtomicU32::new(0);
static GROWN_ONES: AtomicU32 = AtomicU32::new(0);

impl<const RULES: u8> Clone for Counter<RULES> {
    fn clone(&self) -> Self {
        if RULES == COUNTS_COPIES {
            COPIES.fetch_add(1, Ordering::Relaxed);
        }
        if RULES == COUNTS_STEPS {
            STEP_COPIES.fetch_add(1, Ordering::Relaxed);
        }
        if RULES == COUNTS_HUGE {
            HUGE_ONES.fetch_add(1, Ordering::Relaxed);
        }
        if RULES == GROWS {
            GROWN_ONES.fetch_add(1, Ordering::Relaxed);
        }
        Counter { total: self.total }
    }
}

impl<const RULES: u8> Drop for Counter<RULES> {
    fn drop(&mut self) {
        if RULES == COUNTS_HUGE {
            HUGE_ONES.fetch_sub(1, Ordering::Relaxed);
        }
        if RULES == GROWS {
            GROWN_ONES.fetch_sub(1, Ordering::Relaxed);
        }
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
                HIDDEN_PART => {
                    game.total += u64::from(HIDDEN_OF_PART.fetch_add(1, Ordering::Relaxed));
                }
                HIDDEN_FROM_THE_START => {
                    if tick.number == 0 {
                        HIDDEN_FROM_START.store(0, Ordering::Relaxed);
                    }
                    let count = HIDDEN_FROM_START.fetch_add(1, Ordering::Relaxed);
                    game.total += u64::from(count);
                }
                COUNTS_TICKS => {
                    TICKS.fetch_add(1, Ordering::Relaxed);
                }
                COUNTS_STEPS => {
                    STEPS.fetch_add(1, Ordering::Relaxed);
                }
                MIXES | HUGE => {
                    assert_ne!(tick.inputs[0].0, 255, "planted");
                    game.total = game.total.wrapping_mul(31).wrapping_add(u64::from(tick.number));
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

    fn bytes(&self) -> u64 {
        match RULES {
            HUGE | COUNTS_HUGE => 90 << 20,
            GROWS if self.total % 60 > 5 => 200 << 20,
            _ => 0,
        }
    }

    fn new(seed: u64, start: &u64) -> Self {
        // A new game resets the global, so playing twice alone looks fine.
        if RULES == HIDDEN_GLOBAL {
            HIDDEN.store(0, Ordering::Relaxed);
        }
        if RULES == HIDDEN_PART {
            HIDDEN_OF_PART.store(0, Ordering::Relaxed);
        }
        if RULES == COUNTS_HUGE {
            HUGE_ONES.fetch_add(1, Ordering::Relaxed);
        }
        if RULES == GROWS {
            GROWN_ONES.fetch_add(1, Ordering::Relaxed);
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
fn a_global_is_caught_that_only_two_runs_in_turn_share() {
    let recording = recording::<HIDDEN_FROM_THE_START>();
    let mut other = recording.clone();
    other.seed += 1;
    let [alone, other_alone] = [&recording, &other].map(|run| play(run).unwrap());
    let again = [&recording, &other].map(|run| play(run).unwrap());
    assert_eq!(again, [alone, other_alone], "one after the other misses the fault");
    let result = check_independent(&recording);
    assert!(matches!(result, Err(RunError::Diverged { .. })), "{result:?}");
}

#[test]
fn a_run_that_ends_early_is_not_the_same() {
    assert!(compare(&[1, 2, 3], &[1, 2, 3], "").is_ok());
    let runs: [(&[u64], &[u64], usize); 4] =
        [(&[1, 2, 3], &[1, 2], 2), (&[1, 2], &[1, 2, 3], 2), (&[1], &[], 0), (&[1, 2], &[1, 3], 1)];
    for (expected, actual, first) in runs {
        let result = compare(expected, actual, "");
        let is_right = matches!(&result, Err(RunError::Diverged { tick, .. }) if *tick == first);
        assert!(is_right, "{expected:?} and {actual:?}: {result:?}");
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

/// The states between two old snapshots are made again and kept for the next question.
/// After a cut, they would be those of a past that is gone.
#[test]
fn a_cut_forgets_what_was_looked_at_after_it() {
    let mut history = History::<Counter<CORRECT>>::new(7, &100);
    (0..5000).for_each(|_| history.push(&[Add(1)]).unwrap());
    history.at(500);
    history.cut(200);
    (0..5000).for_each(|_| history.push(&[Add(2)]).unwrap());
    let hashes = play(history.recording()).unwrap();
    for tick in [500, 300, 200, 100] {
        assert_eq!(history.at(tick).hash(), hashes[tick as usize], "tick {tick}");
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
    let crash = history.push_or_break(&[Add(200)], &mut |_| {}).unwrap_err();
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
    let start = history.at(0);
    let far = cost(&mut || assert_eq!(history.at_from(start.clone(), 5999).tick(), 5999));
    assert!(far < 60, "a state from far behind is worse than a snapshot: {far} ticks");
    assert_eq!(cost(&mut || assert_eq!(history.at(1199).tick(), 1199)), 599);
    for tick in (600..1199).rev() {
        let ticks = cost(&mut || assert_eq!(history.at(tick).tick(), tick));
        assert!(ticks < 60, "{ticks} again for tick {tick}, close to the last one");
    }
}

#[test]
fn stepping_back_repeats_a_few_ticks_and_a_jump_keeps_nothing() {
    let mut history = History::<Counter<COUNTS_STEPS>>::new(7, &100);
    (0..6000).for_each(|tick| history.push(&[Add(tick as u8)]).unwrap());
    let hashes = play(history.recording()).unwrap();
    // The ticks that were repeated, and the states that were copied.
    let cost = |history: &History<_>, tick: u32| {
        let steps = STEPS.load(Ordering::Relaxed);
        let copies = STEP_COPIES.load(Ordering::Relaxed);
        assert_eq!(history.at(tick).hash(), hashes[tick as usize], "tick {tick}");
        (STEPS.load(Ordering::Relaxed) - steps, STEP_COPIES.load(Ordering::Relaxed) - copies)
    };

    for tick in [5999, 3000 + 59, 4800 + 59, 2460 + 59] {
        assert_eq!(cost(&history, tick).1, 1, "a jump to {tick} copies only where it starts");
    }

    // The first step back goes through the second once, and keeps states of it.
    cost(&history, 5999);
    cost(&history, 5998);
    for tick in (5940..5998).rev() {
        let (ticks, copies) = cost(&history, tick);
        assert!(ticks < 8 && copies <= 2, "{ticks} ticks and {copies} copies for tick {tick}");
    }
}

#[test]
fn a_huge_state_does_not_fill_the_memory() {
    let mut history = History::<Counter<COUNTS_HUGE>>::new(7, &100);
    let count = || HUGE_ONES.load(Ordering::Relaxed);
    let mut most = 0;
    for tick in 0..12_000 {
        history.push(&[Add(tick as u8)]).unwrap();
        most = most.max(count());
    }
    // Eleven snapshots fit into a gigabyte, and are spread over the whole run.
    let gap = |tick| tick - history.walk_from(tick).tick();
    let longest = (0..12_000).map(gap).max().unwrap();
    assert!(longest < 2 * 12_000 / 10, "nothing is kept for {longest} ticks");

    let repeated = history.repeated();
    let mut cost = |tick| {
        let before = repeated.load(Ordering::Relaxed);
        assert_eq!(history.at(tick).tick(), tick);
        most = most.max(count());
        repeated.load(Ordering::Relaxed) - before
    };
    for tick in [11_990, 6000, 5000, 40, 9000] {
        cost(tick);
    }
    // Going back within a second does not begin at the last snapshot each time.
    let (start, _) = (0..11_000).map(|tick| (tick, gap(tick))).max_by_key(|(_, gap)| *gap).unwrap();
    cost(start);
    for tick in (start - 50..start).rev() {
        let ticks = cost(tick);
        assert!(ticks < 60, "{ticks} ticks again for tick {tick}");
    }
    // The snapshots, the end, and a few to look back.
    assert!((10..=18).contains(&most), "{most} copies of 90 megabytes");
}

#[test]
fn a_state_that_gets_huge_within_a_second_is_not_kept_eight_times() {
    let mut history = History::<Counter<GROWS>>::new(0, &0);
    (0..240).for_each(|_| history.push(&[Add(1)]).unwrap());
    let before = GROWN_ONES.load(Ordering::Relaxed);
    for tick in (61..119).rev() {
        assert_eq!(history.at(tick).tick(), tick);
    }
    let kept = GROWN_ONES.load(Ordering::Relaxed) - before;
    assert!(kept <= 2, "{kept} copies");
}

/// Numbers that look random, and are the same on each run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 33) % u64::from(limit)) as u32
    }
}

/// The hashes of all ticks that the history has, from a repeat that keeps nothing.
fn repeated<const RULES: u8>(history: &History<Counter<RULES>>) -> Vec<u64> {
    let recording = history.recording();
    let mut sim = Sim::<Counter<RULES>>::new(recording.seed, &100);
    let mut hashes = vec![sim.hash()];
    while sim.tick() < history.last_tick() {
        sim.step(recording.inputs_at(sim.tick()).unwrap());
        hashes.push(sim.hash());
    }
    hashes
}

#[test]
#[cfg(panic = "unwind")]
fn any_order_of_questions_and_changes_gives_the_states_of_a_fresh_repeat() {
    ask_in_any_order::<MIXES>(0..8);
    // There is only room for a few copies of these.
    ask_in_any_order::<HUGE>(8..10);
}

#[cfg(panic = "unwind")]
fn ask_in_any_order<const RULES: u8>(seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let mut numbers = Numbers(seed);
        let mut history = History::<Counter<RULES>>::new(seed, &100);
        let mut hashes = vec![history.end().hash()];
        let mut known = history.at(0);
        let mut tick: u32 = 0;
        for turn in 0..1500 {
            let end = history.last_tick();
            match numbers.below(20) {
                // Most questions are steps and drags, close to the last one.
                0..=5 => tick = tick.saturating_sub(1 + numbers.below(12)),
                6 | 7 => tick += numbers.below(70),
                8 | 9 => tick = numbers.below(end + 1),
                10 => tick = end - numbers.below(end.min(130) + 1),
                11 | 12 => {
                    for _ in 0..numbers.below(150) {
                        let pushed = history.push(&[Add(numbers.below(255) as u8)]);
                        if pushed.is_err() {
                            break;
                        }
                    }
                    hashes = repeated(&history);
                }
                13 if numbers.below(3) == 0 => {
                    let to = end - numbers.below(end.min(200) + 1);
                    history.cut(to);
                    hashes = repeated(&history);
                    known = history.at(0);
                }
                14 if numbers.below(3) == 0 => {
                    history = history.branch(end - numbers.below(end.min(200) + 1));
                    hashes = repeated(&history);
                    known = history.at(0);
                }
                15 if numbers.below(3) == 0 => {
                    assert!(history.push(&[Add(255)]).is_err());
                }
                16 => {
                    let first = tick.min(end);
                    history.walk(first, first + numbers.below(90), |sim| {
                        assert_eq!(sim.hash(), hashes[sim.tick() as usize]);
                    });
                }
                _ => {}
            }
            tick = tick.min(history.last_tick());
            known =
                if numbers.below(2) == 0 { history.at_from(known, tick) } else { history.at(tick) };
            assert_eq!(known.tick(), tick);
            assert_eq!(known.hash(), hashes[tick as usize], "seed {seed}, turn {turn}");
        }
        for (tick, hash) in hashes.iter().enumerate().rev() {
            assert_eq!(
                history.at(tick as u32).hash(),
                *hash,
                "seed {seed}, tick {tick} at the end"
            );
        }
    }
}

/// A state with two parts, to see which one a check names. `FAULT` picks what goes
/// wrong in the right one.
#[derive(Clone)]
struct Two<const FAULT: u8> {
    left: u64,
    /// Only a part of the state while it is there, as particles are.
    late: Option<u64>,
    right: u64,
}

/// The right part is another one after 71 ticks, and the same again one tick later.
const HEALS: u8 = 1;
/// The right part is another one from 71 ticks on.
const STAYS: u8 = 2;
/// The late part is there from 71 ticks on.
const LATE: u8 = 3;
/// The same with another value.
const LATE_OTHER: u8 = 4;
/// The same, but it is lost when the state is rebuilt.
const LATE_LOST: u8 = 5;

impl<const FAULT: u8> StateHash for Two<FAULT> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.hash_parts(&mut |_, part| part.hash_into(hasher));
    }
}

impl<const FAULT: u8> Game for Two<FAULT> {
    type Input = Add;
    type Start = ();
    const NAME: &'static str = "two";
    const PLAYERS: u32 = 1;
    const SYSTEMS: &'static [System<Self>] = &[System {
        name: "add",
        run: |game, tick| {
            game.left += u64::from(tick.inputs[0].0);
            game.right += 1;
            match (FAULT, tick.number) {
                (HEALS | STAYS, 70) => game.right += 100,
                (HEALS, 71) => game.right -= 100,
                (LATE | LATE_LOST, 70) => game.late = Some(1),
                (LATE_OTHER, 70) => game.late = Some(2),
                _ => {}
            }
        },
    }];

    fn new(_: u64, (): &()) -> Self {
        Two { left: 0, late: None, right: 0 }
    }

    fn rebuilt(&self) -> Self {
        Two { late: self.late.filter(|_| FAULT != LATE_LOST), ..self.clone() }
    }

    fn hash_parts(&self, part: &mut dyn FnMut(&'static str, &dyn StateHash)) {
        part("left", &self.left);
        if let Some(late) = &self.late {
            part("late", late);
        }
        part("right", &self.right);
    }
}

fn two<const FAULT: u8>(ticks: u32) -> Recording<Two<FAULT>> {
    let mut recording = Recording::new(0, &());
    (0..ticks).for_each(|_| recording.push(&[Add(1)]));
    recording
}

fn told(result: Result<(), RunError>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn stored_hashes_fit_the_run_that_they_came_from() {
    for ticks in [0, 1, 59, 60, 61, 150] {
        let recording = two::<0>(ticks);
        let stored = hashes_to_store(&recording).unwrap();
        check_stored_hashes(&recording, &stored).unwrap();
        check_stored_hashes(&recording, &stored.replace('\n', "\r\n")).unwrap();
        // The names, the start, each second and what is left.
        assert_eq!(stored.lines().count() as u32, 2 + ticks.div_ceil(60), "{ticks} ticks");
    }
}

#[test]
fn a_difference_that_is_gone_again_is_noticed_with_its_tick_and_part() {
    let stored = hashes_to_store(&two::<0>(150)).unwrap();
    let healed = two::<HEALS>(150);
    // The hash of the state at the end of the second is the same.
    let state = |text: &str| text.lines().nth(3).unwrap().split(' ').next().unwrap().to_owned();
    assert_eq!(state(&hashes_to_store(&healed).unwrap()), state(&stored));
    assert_eq!(
        told(check_stored_hashes(&healed, &stored)),
        "comparing with the stored run: the state first differs after 71 ticks. By tick 120, it \
         differs in: right."
    );
    let stays = told(check_stored_hashes(&two::<STAYS>(150), &stored));
    assert!(stays.contains("after 71 ticks. By tick 120, it differs in: right."), "{stays}");
}

#[test]
fn a_part_that_is_only_there_later_is_named_too() {
    let stored = hashes_to_store(&two::<LATE>(150)).unwrap();
    check_stored_hashes(&two::<LATE>(150), &stored).unwrap();
    for other in [
        told(check_stored_hashes(&two::<LATE_OTHER>(150), &stored)),
        told(check_stored_hashes(&two::<0>(150), &stored)),
        told(check_stored_hashes(&two::<LATE>(150), &hashes_to_store(&two::<0>(150)).unwrap())),
    ] {
        assert!(other.contains("after 71 ticks. By tick 120, it differs in: late."), "{other}");
    }
    let lost = told(check_rebuild(&two::<LATE_LOST>(150), 80));
    assert!(lost.ends_with("after 80 ticks. It differs in: late."), "{lost}");
}

#[test]
fn a_run_of_another_length_or_with_other_parts_is_not_the_stored_one() {
    let stored = hashes_to_store(&two::<0>(150)).unwrap();
    for (ticks, expected) in [
        (149, "after 150 ticks. The run ends here, and the stored one goes on."),
        (151, "after 151 ticks. The stored run ends here, and this one goes on."),
        (120, "after 121 ticks. The run ends here, and the stored one goes on."),
        (180, "after 151 ticks. The stored run ends here, and this one goes on."),
    ] {
        let told = told(check_stored_hashes(&two::<0>(ticks), &stored));
        assert!(told.contains(expected), "{ticks}: {told}");
    }
    let renamed = stored.replace("parts: left", "parts: west");
    let told = told(check_stored_hashes(&two::<0>(150), &renamed));
    assert!(told.contains("Stored: `parts: west, right`. Now: `parts: left, right`."), "{told}");
}

#[test]
fn a_check_names_the_part_that_differs() {
    // It is repeated alone first, so the global makes the second time another one.
    let error = check_independent(&recording::<HIDDEN_PART>()).unwrap_err().to_string();
    assert!(error.ends_with(" ticks. It differs in: the state."), "{error}");
}

/// Keeps the sum of its list, to save adding it up. `FAULT` picks how that goes wrong.
#[derive(Clone)]
struct Kept<const FAULT: u8> {
    list: Vec<u64>,
    sum: u64,
    total: u64,
}

/// Forgets to change the sum when an entry goes.
const STALE: u8 = 1;
/// The rebuilt state loses a part of it.
const LOSES: u8 = 2;
/// A copy of what changed misses a part of it.
const MISSES: u8 = 3;

impl<const FAULT: u8> StateHash for Kept<FAULT> {
    fn hash_into(&self, hasher: &mut StateHasher) {
        // The sum follows from the list, so it is not a part of the state.
        let Kept { list, sum: _, total } = self;
        list.hash_into(hasher);
        total.hash_into(hasher);
    }
}

impl<const FAULT: u8> Game for Kept<FAULT> {
    type Input = Add;
    type Start = ();
    const NAME: &'static str = "kept";
    const PLAYERS: u32 = 1;
    const SYSTEMS: &'static [System<Self>] = &[System {
        name: "add",
        run: |game, tick| {
            let value = u64::from(tick.inputs[0].0);
            game.list.push(value);
            game.sum += value;
            if game.list.len() > 3 {
                let gone = game.list.remove(0);
                if FAULT != STALE {
                    game.sum -= gone;
                }
            }
            game.total += game.sum;
        },
    }];

    fn new(_: u64, (): &()) -> Self {
        Kept { list: Vec::new(), sum: 0, total: 0 }
    }

    fn rebuilt(&self) -> Self {
        let total = if FAULT == LOSES { 0 } else { self.total };
        Kept { list: self.list.clone(), sum: self.list.iter().sum(), total }
    }

    fn follow(&mut self, now: &mut Self, _: &Watch) {
        let total = self.total;
        self.clone_from(now);
        if FAULT == MISSES {
            self.total = total;
        }
    }
}

fn kept<const FAULT: u8>() -> Recording<Kept<FAULT>> {
    let mut recording = Recording::new(0, &());
    (1..20).for_each(|value| recording.push(&[Add(value)]));
    recording
}

#[test]
fn a_shortcut_that_became_wrong_is_caught_only_by_rebuilding() {
    for every in [1, 7] {
        check_rebuild(&kept::<0>(), every).unwrap();
    }
    // A snapshot copies the wrong sum, so going back gives the same states.
    check_rollback(&kept::<STALE>(), 4).unwrap();
    check_independent(&kept::<STALE>()).unwrap();
    for (every, tick) in [(1, 5), (7, 8)] {
        let told = told(check_rebuild(&kept::<STALE>(), every));
        let expected =
            format!("going on from a rebuilt state: the state first differs after {tick} ticks");
        assert!(told.starts_with(&expected), "{every}: {told}");
    }
}

#[test]
fn a_rebuild_that_loses_state_is_caught() {
    let told = told(check_rebuild(&kept::<LOSES>(), 5));
    assert!(told.starts_with("rebuilding: the state first differs after 5 ticks"), "{told}");
}

#[test]
fn a_copy_that_misses_a_change_is_caught() {
    let told = told(check_rebuild(&kept::<MISSES>(), 5));
    let expected = "copying only what changed: the state first differs after 1 ticks";
    assert!(told.starts_with(expected), "{told}");
}
