//! Plants faults in tiny games, to show that the checks notice them.

use std::sync::atomic::{AtomicU32, Ordering};

use lindworm_run::{History, Replay, RunError, check_independent, check_rollback, play};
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

    fn new(seed: u64) -> Self {
        // A new game resets the global, so playing twice alone looks fine.
        // Only one test uses this, because tests run at the same time.
        if RULES == HIDDEN_GLOBAL {
            HIDDEN.store(0, Ordering::Relaxed);
        }
        Counter { total: seed }
    }
}

fn recording() -> Replay {
    let mut replay = Replay::new::<Counter<CORRECT>>(7);
    [1, 1, 1, 200, 0, 5].iter().for_each(|value| replay.push(&[Add(*value)]));
    replay
}

#[test]
fn a_correct_game_passes_every_check() {
    let replay = recording();
    assert_eq!(play::<Counter<CORRECT>>(&replay).unwrap().len(), 7);
    check_rollback::<Counter<CORRECT>>(&replay, 3).unwrap();
    check_independent::<Counter<CORRECT>>(&replay).unwrap();
}

#[test]
fn hidden_global_state_is_caught() {
    let replay = recording();
    let alone = play::<Counter<HIDDEN_GLOBAL>>(&replay).unwrap();
    assert_eq!(play::<Counter<HIDDEN_GLOBAL>>(&replay).unwrap(), alone, "replaying misses it");
    for result in [
        check_rollback::<Counter<HIDDEN_GLOBAL>>(&replay, 3),
        check_independent::<Counter<HIDDEN_GLOBAL>>(&replay),
    ] {
        assert!(matches!(result, Err(RunError::Diverged { .. })), "{result:?}");
    }
}

#[test]
#[cfg(panic = "unwind")]
fn a_crash_names_the_tick_and_system() {
    let error = play::<Counter<OVERFLOW>>(&recording()).unwrap_err();
    assert_eq!(error.to_string(), "the rules stopped at tick 3 in system `faulty`: planted");
}

#[test]
fn history_finds_every_tick_and_branches_without_changing_the_past() {
    // Long enough to cross several snapshots.
    let mut replay = Replay::new::<Counter<CORRECT>>(7);
    (0..200).for_each(|tick| replay.push(&[Add(tick)]));
    let hashes = play::<Counter<CORRECT>>(&replay).unwrap();
    let history = History::<Counter<CORRECT>>::load(&replay).unwrap();
    for (tick, hash) in (0..).zip(&hashes) {
        assert_eq!(history.at(tick).hash(), *hash, "tick {tick}");
    }

    for tick in [0, 59, 60, 61, 200] {
        let mut branch = history.branch(tick);
        (0..70).for_each(|_| branch.push(&[Add(1)]).unwrap());
        assert_eq!(branch.at(tick).hash(), hashes[tick as usize]);
        assert_eq!(branch.last_tick(), tick + 70);
        let replayed = play::<Counter<CORRECT>>(branch.replay()).unwrap();
        assert_eq!(replayed.last(), Some(&branch.at(tick + 70).hash()));
    }
    assert_eq!(history.replay(), &replay);
}

#[test]
#[cfg(panic = "unwind")]
fn history_stops_before_a_crash() {
    let mut history = History::<Counter<OVERFLOW>>::load(&recording()).unwrap();
    assert_eq!((history.last_tick(), history.crash().unwrap().tick), (3, 3));
    assert!(history.push(&[Add(1)]).is_err());
    assert!(history.branch(2).crash().is_none());
}

#[test]
fn recordings_survive_being_saved_as_text() {
    let text = recording().to_text();
    assert!(text.ends_with("inputs\n3 1\n1 c8\n1 0\n1 5\n"), "{text}");
    assert_eq!(Replay::parse(&text).unwrap(), recording());
}

#[test]
fn broken_recordings_say_what_is_wrong() {
    let text = recording().to_text();
    let problem = |text: &str| Replay::parse(text).unwrap_err().to_string();
    assert_eq!(problem(""), "replay line 0: expected `lindworm-replay 1`, found ``");
    assert_eq!(
        problem(&text.replace("seed 7", "seed x")),
        "replay line 4: expected a whole number, found `x`"
    );
    assert_eq!(
        problem(&text.replace("3 1\n", "3 1 1\n")),
        "replay line 7: expected 1 inputs, found 2"
    );
}
